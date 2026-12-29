//! Standard DrawingML charts with live, same-sheet table references.
//! Import recognizes contiguous source tables, not arbitrary chart formulas.
use super::{
    Address, Node, PKG_REL, Package, REL, Result, XlsxError, add_part, relationship_map, xml_text,
};
use cellweave_core::{CellRange, ChartSpec, Sheet, SheetId, Workbook};
use std::{fmt::Write as _, io::Cursor};
use zip::ZipWriter;

const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

fn absolute(a: Address) -> String {
    let s = a.to_string();
    let split = s.find(|c: char| c.is_ascii_digit()).expect("address");
    format!("${}${}", &s[..split], &s[split..])
}
fn reference(name: &str, a: Address, b: Address) -> Result<String> {
    let sheet = name.replace('\'', "''");
    let r = if a == b {
        absolute(a)
    } else {
        format!("{}:{}", absolute(a), absolute(b))
    };
    xml_text(&format!("'{sheet}'!{r}"))
}
fn str_ref(xml: &mut String, reference: &str, values: &[String]) -> Result<()> {
    write!(
        xml,
        r#"<c:strRef><c:f>{reference}</c:f><c:strCache><c:ptCount val="{}"/>"#,
        values.len()
    )
    .unwrap();
    for (i, value) in values.iter().enumerate() {
        write!(
            xml,
            r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
            xml_text(value)?
        )
        .unwrap();
    }
    xml.push_str("</c:strCache></c:strRef>");
    Ok(())
}
fn num_ref(xml: &mut String, reference: &str, values: &[Option<f64>]) {
    write!(xml,r#"<c:numRef><c:f>{reference}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,values.len()).unwrap();
    for (i, value) in values.iter().enumerate() {
        if let Some(v) = value {
            write!(xml, r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#).unwrap();
        }
    }
    xml.push_str("</c:numCache></c:numRef>");
}
fn title(xml: &mut String, text: &str) -> Result<()> {
    write!(xml,r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:layout/><c:overlay val="0"/></c:title>"#,xml_text(text)?).unwrap();
    Ok(())
}
fn axis(xml: &mut String, kind: &str, id: u32, cross: u32, pos: &str) {
    write!(xml,r#"<c:{kind}><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{pos}"/><c:tickLblPos val="nextTo"/><c:crossAx val="{cross}"/><c:crosses val="autoZero"/>"#).unwrap();
    if kind == "catAx" {
        xml.push_str(r#"<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/>"#);
    }
    write!(xml, "</c:{kind}>").unwrap();
}
fn chart_xml(
    book: &Workbook,
    id: SheetId,
    index: usize,
    name: &str,
    spec: &ChartSpec,
) -> Result<String> {
    let data = book
        .chart_data(id, index)
        .map_err(|_| XlsxError::Workbook)?;
    let r = spec.range();
    let first = r.first();
    let last = r.last();
    let addr = |row, col| Address::new(row, col).expect("chart range");
    let tag = match spec.kind() {
        0 | 1 | 6..=8 => "barChart",
        2 | 9 | 11 => "lineChart",
        3 => "pieChart",
        5 => "areaChart",
        _ => "scatterChart",
    };
    let mut xml = format!(r#"<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{REL}"><c:chart>"#);
    let heading = if spec.kind() == 11 {
        {
            const SUFFIX: &str = " (sparkline exported as line chart)";
            let end = spec.title().floor_char_boundary(128 - SUFFIX.len());
            format!("{}{SUFFIX}", &spec.title()[..end])
        }
    } else {
        spec.title().into()
    };
    title(&mut xml, &heading)?;
    write!(xml, r#"<c:plotArea><c:layout/><c:{tag}>"#).unwrap();
    match spec.kind() {
        0 | 1 | 6..=8 => write!(
            xml,
            r#"<c:barDir val="{}"/><c:grouping val="{}"/>"#,
            if matches!(spec.kind(), 0 | 6 | 8) {
                "col"
            } else {
                "bar"
            },
            if matches!(spec.kind(), 6 | 7) {
                "stacked"
            } else {
                "clustered"
            }
        )
        .unwrap(),
        2 | 5 | 9 | 11 => xml.push_str(r#"<c:grouping val="standard"/>"#),
        3 => xml.push_str(r#"<c:varyColors val="1"/>"#),
        _ => xml.push_str(r#"<c:scatterStyle val="marker"/>"#),
    }
    let category = reference(
        name,
        addr(first.row() + 1, first.col()),
        addr(last.row(), first.col()),
    )?;
    for (i, series) in data.series.iter().enumerate() {
        if spec.kind() == 8 && i == 1 {
            xml.push_str(r#"<c:axId val="101"/><c:axId val="102"/></c:barChart><c:lineChart><c:grouping val="standard"/>"#);
        }
        let line = matches!(spec.kind(), 2 | 4 | 9 | 11) || (spec.kind() == 8 && i > 0);
        let col = first.col() + 1 + i as u32;
        let head = addr(first.row(), col);
        let values = reference(name, addr(first.row() + 1, col), addr(last.row(), col))?;
        write!(
            xml,
            r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx>"#
        )
        .unwrap();
        str_ref(
            &mut xml,
            &reference(name, head, head)?,
            std::slice::from_ref(&series.name),
        )?;
        xml.push_str("</c:tx>");
        let palette = [
            "236751", "3977B8", "CA7537", "8B62A5", "9C493D", "4C9896", "8C832D", "626E88",
        ];
        let color = palette[i % palette.len()];
        if line {
            write!(xml,r#"<c:spPr><a:ln w="28575"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></a:ln></c:spPr>"#).unwrap();
        } else {
            write!(
                xml,
                r#"<c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr>"#
            )
            .unwrap();
        }
        if line {
            write!(xml,r#"<c:marker><c:symbol val="circle"/><c:size val="5"/><c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr></c:marker>"#).unwrap();
        }
        if spec.kind() == 3 {
            for point in 0..data.labels.len() {
                let color = palette[point % palette.len()];
                write!(xml,r#"<c:dPt><c:idx val="{point}"/><c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr></c:dPt>"#).unwrap();
            }
        }
        if spec.kind() == 9 {
            xml.push_str(r#"<c:trendline><c:trendlineType val="linear"/></c:trendline>"#);
        }
        if spec.kind() == 4 {
            xml.push_str("<c:xVal>");
            num_ref(&mut xml, &category, &data.x);
            xml.push_str("</c:xVal><c:yVal>");
            num_ref(&mut xml, &values, &series.values);
            xml.push_str("</c:yVal>");
        } else {
            xml.push_str("<c:cat>");
            str_ref(&mut xml, &category, &data.labels)?;
            xml.push_str("</c:cat><c:val>");
            num_ref(&mut xml, &values, &series.values);
            xml.push_str("</c:val>");
        }
        xml.push_str("</c:ser>");
    }
    if matches!(spec.kind(), 6 | 7) {
        xml.push_str(r#"<c:overlap val="100"/>"#);
    }
    if spec.kind() == 8 {
        xml.push_str(r#"<c:axId val="103"/><c:axId val="104"/></c:lineChart>"#);
    } else {
        if spec.kind() != 3 {
            xml.push_str(r#"<c:axId val="101"/><c:axId val="102"/>"#);
        }
        write!(xml, "</c:{tag}>").unwrap();
    }
    if spec.kind() != 3 {
        let (x, y) = if matches!(spec.kind(), 1 | 7) {
            ("l", "b")
        } else {
            ("b", "l")
        };
        axis(
            &mut xml,
            if spec.kind() == 4 { "valAx" } else { "catAx" },
            101,
            102,
            x,
        );
        axis(&mut xml, "valAx", 102, 101, y);
        if spec.kind() == 8 {
            xml.push_str(r#"<c:catAx><c:axId val="103"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:tickLblPos val="none"/><c:crossAx val="104"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx>"#);
            axis(&mut xml, "valAx", 104, 103, "r");
        }
    }
    xml.push_str(r#"</c:plotArea><c:legend><c:legendPos val="r"/><c:layout/><c:overlay val="0"/></c:legend><c:plotVisOnly val="0"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#);
    Ok(xml)
}

pub(super) fn rels(
    path: &str,
    package: &Package,
) -> Result<std::collections::BTreeMap<String, (String, String)>> {
    let (base, file) = path.rsplit_once('/').unwrap_or(("", path));
    let rp = if base.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{base}/_rels/{file}.rels")
    };
    relationship_map(&package.xml(&rp)?, base)
}
pub(super) fn relation<'a>(
    node: &Node,
    map: &'a std::collections::BTreeMap<String, (String, String)>,
    kind: &str,
) -> Result<&'a str> {
    let id = node
        .attr("r:id")
        .or_else(|| node.attr("id"))
        .ok_or(XlsxError::Xml)?;
    let (ty, target) = map.get(id).ok_or(XlsxError::Package)?;
    if ty != &format!("{REL}/{kind}") {
        return Err(XlsxError::Unsupported);
    }
    Ok(target)
}
fn formula_range(node: &Node, name: &str) -> Result<CellRange> {
    let f = node
        .child("strRef")
        .or_else(|| node.child("numRef"))
        .ok_or(XlsxError::Unsupported)?
        .require("f")?;
    let (sheet, range) = f.text.rsplit_once('!').ok_or(XlsxError::Unsupported)?;
    let sheet = sheet
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .map_or_else(|| sheet.to_owned(), |s| s.replace("''", "'"));
    if !sheet.eq_ignore_ascii_case(name) {
        return Err(XlsxError::Unsupported);
    }
    super::sheet_options::range(range)
}
fn collect_title(n: &Node, out: &mut String) {
    if n.name == "t" {
        out.push_str(&n.text);
    }
    for child in &n.children {
        collect_title(child, out);
    }
}
fn read_chart(root: &Node, name: &str) -> Result<ChartSpec> {
    if root.name != "chartSpace" {
        return Err(XlsxError::Xml);
    }
    let chart = root.require("chart")?;
    let mut title = String::new();
    if let Some(n) = chart.child("title") {
        collect_title(n, &mut title);
    }
    let plot = chart.require("plotArea")?;
    let mut types = plot.children.iter().filter(|n| n.name.ends_with("Chart"));
    let n = types.next().ok_or(XlsxError::Unsupported)?;
    let secondary = types.next();
    if types.next().is_some() {
        return Err(XlsxError::Unsupported);
    }
    let kind = if let Some(line) = secondary {
        if n.name != "barChart"
            || n.require("barDir")?.attr("val") != Some("col")
            || n.require("grouping")?.attr("val") != Some("clustered")
            || line.name != "lineChart"
            || n.named("ser").count() != 1
            || line.named("ser").count() == 0
        {
            return Err(XlsxError::Unsupported);
        }
        let p: Vec<_> = n.named("axId").filter_map(|x| x.attr("val")).collect();
        let q: Vec<_> = line.named("axId").filter_map(|x| x.attr("val")).collect();
        if p.len() != 2
            || q.len() != 2
            || p.iter().any(|x| q.contains(x))
            || !q.iter().any(|id| {
                plot.named("valAx").any(|a| {
                    a.child("axId").and_then(|x| x.attr("val")) == Some(*id)
                        && a.child("axPos").and_then(|x| x.attr("val")) == Some("r")
                })
            })
        {
            return Err(XlsxError::Unsupported);
        }
        8
    } else {
        match n.name.as_str() {
            "barChart" => {
                let horizontal = match n.require("barDir")?.attr("val") {
                    Some("col") => 0,
                    Some("bar") => 1,
                    _ => return Err(XlsxError::Unsupported),
                };
                match n.child("grouping").and_then(|n| n.attr("val")) {
                    None | Some("clustered") => horizontal,
                    Some("stacked") => horizontal + 6,
                    _ => return Err(XlsxError::Unsupported),
                }
            }
            "lineChart" => {
                let count = n
                    .named("ser")
                    .filter(|s| s.child("trendline").is_some())
                    .count();
                if count == 0 {
                    2
                } else if count == n.named("ser").count()
                    && n.named("ser").all(|s| {
                        s.named("trendline").count() == 1
                            && s.child("trendline")
                                .and_then(|t| t.child("trendlineType"))
                                .and_then(|t| t.attr("val"))
                                == Some("linear")
                    })
                {
                    9
                } else {
                    return Err(XlsxError::Unsupported);
                }
            }
            "pieChart" => 3,
            "scatterChart" => 4,
            "areaChart" if n.require("grouping")?.attr("val") == Some("standard") => 5,
            _ => return Err(XlsxError::Unsupported),
        }
    };
    let mut source = None;
    for s in n
        .named("ser")
        .chain(secondary.into_iter().flat_map(|n| n.named("ser")))
    {
        let cat = formula_range(s.require(if kind == 4 { "xVal" } else { "cat" })?, name)?;
        let vals = formula_range(s.require(if kind == 4 { "yVal" } else { "val" })?, name)?;
        let head = formula_range(s.require("tx")?, name)?;
        let a = cat.first();
        let b = cat.last();
        let x = vals.first();
        let y = vals.last();
        if a.row() == 0
            || a.col() != b.col()
            || x.col() != y.col()
            || a.row() != x.row()
            || b.row() != y.row()
            || head.area() != 1
            || head.first().col() != x.col()
            || head.first().row() != a.row() - 1
        {
            return Err(XlsxError::Unsupported);
        }
        let first = Address::new(a.row() - 1, a.col()).ok_or(XlsxError::Workbook)?;
        let prev: Option<CellRange> = source;
        let expected = prev.map_or(a.col() + 1, |r| r.last().col() + 1);
        if x.col() != expected
            || prev.is_some_and(|r| r.first() != first || r.last().row() != y.row())
        {
            return Err(XlsxError::Unsupported);
        }
        source = Some(CellRange::new(first, y));
    }
    ChartSpec::new(source.ok_or(XlsxError::Unsupported)?, kind, title).ok_or(XlsxError::Workbook)
}
pub(super) fn read(
    package: &Package,
    path: &str,
    root: &Node,
    name: &str,
    sheet: &mut Sheet,
) -> Result<()> {
    let Some(drawing) = root.child("drawing") else {
        return Ok(());
    };
    let map = rels(path, package)?;
    let path = relation(drawing, &map, "drawing")?;
    let root = package.xml(path)?;
    if root.name != "wsDr" {
        return Err(XlsxError::Xml);
    }
    let map = rels(path, package)?;
    for anchor in &root.children {
        if !matches!(
            anchor.name.as_str(),
            "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor"
        ) {
            return Err(XlsxError::Unsupported);
        }
        let chart = anchor
            .require("graphicFrame")?
            .require("graphic")?
            .require("graphicData")?
            .require("chart")?;
        let target = relation(chart, &map, "chart")?;
        let spec = read_chart(&package.xml(target)?, name)?;
        sheet.add_chart(spec).map_err(|_| XlsxError::Workbook)?;
    }
    Ok(())
}
pub(super) fn write(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    total: &mut usize,
    types: &mut String,
    book: &Workbook,
    (id, name, sheet, n): (SheetId, &str, &Sheet, usize),
    serial: &mut usize,
) -> Result<bool> {
    if sheet.charts().next().is_none() {
        return Ok(false);
    }
    let mut drawing =
        format!(r#"<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:c="{C}" xmlns:r="{REL}">"#);
    let mut rels = format!(r#"<Relationships xmlns="{PKG_REL}">"#);
    for (i, spec) in sheet.charts().enumerate() {
        *serial += 1;
        let k = *serial;
        write!(types,r#"<Override PartName="/xl/charts/chart{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#).unwrap();
        write!(
            rels,
            r#"<Relationship Id="rId{k}" Type="{REL}/chart" Target="../charts/chart{k}.xml"/>"#
        )
        .unwrap();
        let col = (spec.range().last().col() + 2).min(cellweave_core::COLS - 9);
        let end = col + 8;
        let row = i * 16;
        let bottom = row + 15;
        write!(drawing,r#"<xdr:twoCellAnchor><xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>{end}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{bottom}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="{k}" name="Chart {k}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{C}"><c:chart r:id="rId{k}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>"#).unwrap();
        add_part(
            zip,
            &format!("xl/charts/chart{k}.xml"),
            &chart_xml(book, id, i, name, spec)?,
            total,
        )?;
    }
    drawing.push_str("</xdr:wsDr>");
    rels.push_str("</Relationships>");
    write!(types,r#"<Override PartName="/xl/drawings/drawing{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#).unwrap();
    add_part(zip, &format!("xl/drawings/drawing{n}.xml"), &drawing, total)?;
    add_part(
        zip,
        &format!("xl/drawings/_rels/drawing{n}.xml.rels"),
        &rels,
        total,
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_xml;
    fn series(cat: &str, val: &str, head: &str) -> String {
        format!(
            "<ser><tx><strRef><f>{head}</f></strRef></tx><cat><strRef><f>{cat}</f></strRef></cat><val><numRef><f>{val}</f></numRef></val></ser>"
        )
    }
    fn parse(s: &str) -> Result<ChartSpec> {
        let root = parse_xml(&format!(
            "<chartSpace><chart><plotArea><barChart><barDir val='col'/>{s}</barChart></plotArea></chart></chartSpace>"
        ))?;
        read_chart(&root, "Data")
    }
    #[test]
    fn bar_groupings_match_supported_chart_modes() {
        let data = series("Data!A2:A4", "Data!B2:B4", "Data!B1")
            + &series("Data!A2:A4", "Data!C2:C4", "Data!C1");
        assert_eq!(
            parse(&format!("<grouping val='clustered'/>{data}"))
                .unwrap()
                .kind(),
            0
        );
        assert_eq!(
            parse(&format!("<grouping val='stacked'/>{data}"))
                .unwrap()
                .kind(),
            6
        );
        assert_eq!(
            parse(&format!("<grouping val='percentStacked'/>{data}")),
            Err(XlsxError::Unsupported)
        );
    }
    #[test]
    fn unsupported_chart_source_shapes_rejected() {
        let valid = series("Data!A2:A4", "Data!B2:B4", "Data!B1");
        assert_eq!(parse(&valid).unwrap().title(), "");
        for (cat, val, head) in [
            ("Data!A1:A3", "Data!B1:B3", "Data!B1"),
            ("Data!A2:B4", "Data!C2:C4", "Data!C1"),
            ("Data!A2:A4", "Data!B2:C4", "Data!B1"),
            ("Data!A2:A4", "Data!B3:B4", "Data!B2"),
            ("Data!A2:A4", "Data!B2:B5", "Data!B1"),
            ("Data!A2:A4", "Data!B2:B4", "Data!B1:C1"),
            ("Data!A2:A4", "Data!B2:B4", "Data!C1"),
            ("Data!A2:A4", "Data!B2:B4", "Data!B2"),
            ("Data!A2:A4", "Data!C2:C4", "Data!C1"),
            ("Other!A2:A4", "Data!B2:B4", "Data!B1"),
            ("Data!A2:A4", "Data!B2:B4", "B1"),
        ] {
            assert_eq!(parse(&series(cat, val, head)), Err(XlsxError::Unsupported));
        }
        let bad = valid.clone() + &series("Data!A3:A4", "Data!C3:C4", "Data!C2");
        assert_eq!(parse(&bad), Err(XlsxError::Unsupported));
        let bad = valid + &series("Data!A2:A3", "Data!C2:C3", "Data!C1");
        assert_eq!(parse(&bad), Err(XlsxError::Unsupported));
        assert_eq!(
            read_chart(&parse_xml("<chart/>").unwrap(), "Data"),
            Err(XlsxError::Xml)
        );
        for tag in [
            "<pieChart/><lineChart/>",
            "<radarChart/>",
            "<barChart><barDir val='other'/></barChart>",
        ] {
            let root = parse_xml(&format!(
                "<chartSpace><chart><plotArea>{tag}</plotArea></chart></chartSpace>"
            ))
            .unwrap();
            assert_eq!(read_chart(&root, "Data"), Err(XlsxError::Unsupported));
        }
        let mut xml = String::new();
        num_ref(&mut xml, "Data!A1:A2", &[Some(2.), None]);
        assert!(xml.contains("ptCount val=\"2\""));
        assert!(!xml.contains("idx=\"1\""));
    }
}

#[cfg(test)]
mod advanced_import_edges {
    use super::*;
    use crate::parse_xml;
    fn series(column: &str, trend: &str) -> String {
        format!(
            "<ser><tx><strRef><f>Data!{column}1</f></strRef></tx>{trend}<cat><strRef><f>Data!A2:A4</f></strRef></cat><val><numRef><f>Data!{column}2:{column}4</f></numRef></val></ser>"
        )
    }
    fn read(body: &str) -> Result<ChartSpec> {
        read_chart(
            &parse_xml(&format!(
                "<chartSpace><chart><plotArea>{body}</plotArea></chart></chartSpace>"
            ))?,
            "Data",
        )
    }
    #[test]
    fn rejects_incompatible_multi_type_axes_and_trends() {
        let primary = format!(
            "<barChart><barDir val='col'/><grouping val='clustered'/>{}<axId val='101'/><axId val='102'/></barChart>",
            series("B", "")
        );
        let second = format!(
            "<lineChart><grouping val='standard'/>{}<axId val='103'/><axId val='104'/></lineChart>",
            series("C", "")
        );
        let axis = "<valAx><axId val='104'/><axPos val='r'/></valAx>";
        assert_eq!(read(&format!("{primary}{second}{axis}")).unwrap().kind(), 8);
        for malformed in [
            format!("{primary}{second}{second}{axis}"),
            format!(
                "{}{}{}",
                primary.replace("barDir val='col'", "barDir val='bar'"),
                second,
                axis
            ),
            format!(
                "{}{}{}",
                primary.replace("clustered", "stacked"),
                second,
                axis
            ),
            format!(
                "{}{}{}",
                primary,
                second.replace("lineChart", "scatterChart"),
                axis
            ),
            format!(
                "{}{}{}",
                primary.replace(&series("B", ""), ""),
                second,
                axis
            ),
            format!(
                "{}{}{}",
                primary,
                second.replace(&series("C", ""), ""),
                axis
            ),
            format!(
                "{}{}{}",
                primary.replace("<axId val='101'/>", ""),
                second,
                axis
            ),
            format!(
                "{}{}{}",
                primary,
                second.replace("<axId val='103'/>", ""),
                axis
            ),
            format!("{}{}{}", primary, second.replace("103", "101"), axis),
            format!("{primary}{second}"),
        ] {
            assert_eq!(read(&malformed), Err(XlsxError::Unsupported));
        }
        let linear = "<trendline><trendlineType val='linear'/></trendline>";
        let trends = |a: &str, b: &str| {
            format!(
                "<lineChart>{}{}</lineChart>",
                series("B", a),
                series("C", b)
            )
        };
        assert_eq!(read(&trends(linear, linear)).unwrap().kind(), 9);
        assert_eq!(read(&trends(linear, "")), Err(XlsxError::Unsupported));
        assert_eq!(
            read(&trends(
                linear,
                "<trendline><trendlineType val='poly'/></trendline>"
            )),
            Err(XlsxError::Unsupported)
        );
        assert_eq!(
            read(&trends(linear, &format!("{linear}{linear}"))),
            Err(XlsxError::Unsupported)
        );
    }
}
