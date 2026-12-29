//! Bounded OOXML ListObject parts and table-aware formula validation.
//! No external workbook references, arbitrary connection queries or macros.
use super::{Address, Node, Package, REL, Result, XlsxError, add_part, charts, xml_text};
use cellweave_core::{CellRange, Sheet, SheetId, TableSpec, Workbook};
use std::{fmt::Write as _, io::Cursor};
use zip::ZipWriter;

fn range(s: &str) -> Result<CellRange> {
    let (first, last) = s.split_once(':').ok_or(XlsxError::Xml)?;
    Ok(CellRange::new(
        Address::parse(first).ok_or(XlsxError::Workbook)?,
        Address::parse(last).ok_or(XlsxError::Workbook)?,
    ))
}
fn reference(r: CellRange) -> String {
    format!("{}:{}", r.first(), r.last())
}

/// Distinguish named table brackets from external workbook references.
pub(super) fn unsupported_brackets(formula: &str) -> bool {
    let mut chars = formula.char_indices().peekable();
    let mut prev = ' ';
    let mut depth = 0;
    let mut quote = None;
    while let Some((_, c)) = chars.next() {
        if let Some(q) = quote {
            if q == '\'' && (c == '[' || c == ']') {
                return true;
            }
            if c == q {
                if chars.peek().is_some_and(|(_, n)| *n == q) {
                    chars.next();
                } else {
                    quote = None;
                }
            }
        } else if c == '[' {
            if depth == 0 && !(prev.is_ascii_alphanumeric() || prev == '_') {
                return true;
            }
            depth += 1;
        } else if c == ']' {
            if depth == 0 {
                return true;
            }
            depth -= 1;
            if depth == 0 && chars.peek().is_some_and(|(_, n)| *n == '!') {
                return true;
            }
        } else if depth == 0 && (c == '"' || c == '\'') {
            quote = Some(c);
        }
        prev = c;
    }
    depth != 0
}
pub(super) fn read(
    package: &Package,
    path: &str,
    root: &Node,
    sheet_id: SheetId,
    sheet: &mut Sheet,
    out: &mut Vec<TableSpec>,
) -> Result<()> {
    let Some(parts) = root.child("tableParts") else {
        return Ok(());
    };
    if parts.children.is_empty() {
        return Err(XlsxError::Unsupported);
    }
    let map = charts::rels(path, package)?;
    for node in parts.named("tablePart") {
        if out.len() >= cellweave_core::MAX_TABLES {
            return Err(XlsxError::Limit);
        }
        let target = charts::relation(node, &map, "table")?;
        let n = package.xml(target)?;
        if n.name != "table" {
            return Err(XlsxError::Xml);
        }
        if n.attr("headerRowCount").unwrap_or("1") != "1"
            || n.attr("tableType").is_some_and(|v| v != "worksheet")
        {
            return Err(XlsxError::Unsupported);
        }
        let totals = match n.attr("totalsRowCount").unwrap_or("0") {
            "0" => false,
            "1" => true,
            _ => return Err(XlsxError::Unsupported),
        };
        let extent = range(n.attr("ref").ok_or(XlsxError::Xml)?)?;
        let last = Address::new(
            extent
                .last()
                .row()
                .checked_sub(u32::from(totals))
                .ok_or(XlsxError::Workbook)?,
            extent.last().col(),
        )
        .ok_or(XlsxError::Workbook)?;
        if last.row() <= extent.first().row() {
            return Err(XlsxError::Workbook);
        }
        let range = CellRange::new(extent.first(), last);
        if extent.area() > cellweave_core::MAX_BOOK_CELLS as u64 {
            return Err(XlsxError::Limit);
        }
        if let Some(filter) = n.child("autoFilter")
            && !filter.children.is_empty()
        {
            return Err(XlsxError::Unsupported);
        }
        let name = n
            .attr("displayName")
            .or_else(|| n.attr("name"))
            .ok_or(XlsxError::Xml)?;
        let columns: Vec<_> = n.require("tableColumns")?.named("tableColumn").collect();
        if columns.len() != (range.last().col() - range.first().col() + 1) as usize {
            return Err(XlsxError::Workbook);
        }
        for (i, column) in columns.iter().enumerate() {
            let col = range.first().col() + i as u32;
            let header = Address::new(range.first().row(), col).unwrap();
            let label = column.attr("name").ok_or(XlsxError::Xml)?;
            // Column labels in the table part are authoritative, but don't
            // overwrite an existing conflicting worksheet value.
            let header_raw = sheet.input(header);
            if header_raw.is_empty() {
                sheet
                    .set(header, &super::literal_input(label))
                    .map_err(|_| XlsxError::Workbook)?;
            } else if header_raw.strip_prefix('\'').unwrap_or(header_raw) != label {
                return Err(XlsxError::Workbook);
            }
            if let Some(calc) = column.child("calculatedColumnFormula") {
                if unsupported_brackets(&calc.text) {
                    return Err(XlsxError::Unsupported);
                }
                for row in range.first().row() + 1..=range.last().row() {
                    let address = Address::new(row, col).unwrap();
                    if sheet.input(address).is_empty() {
                        // The structured same-row reference is relative to each cell.
                        // Other relative refs require per-row translation.
                        let formula = super::translate_functions(&calc.text, false);
                        let offset = (row - range.first().row() - 1) as i32;
                        let translated =
                            cellweave_core::translate_formula(&format!("={formula}"), offset, 0);
                        sheet
                            .set(address, &translated)
                            .map_err(|_| XlsxError::Workbook)?;
                    }
                }
            }
            if totals {
                let address = Address::new(extent.last().row(), col).unwrap();
                if sheet.input(address).is_empty() {
                    if let Some(label) = column.attr("totalsRowLabel") {
                        sheet
                            .set(address, &super::literal_input(label))
                            .map_err(|_| XlsxError::Workbook)?;
                    } else if let Some(f) = column.child("totalsRowFormula") {
                        if unsupported_brackets(&f.text) {
                            return Err(XlsxError::Unsupported);
                        }
                        sheet
                            .set(
                                address,
                                &format!("={}", super::translate_functions(&f.text, false)),
                            )
                            .map_err(|_| XlsxError::Workbook)?;
                    } else if let Some(function) = column.attr("totalsRowFunction") {
                        let f = match function {
                            "sum" => "SUM",
                            "average" => "AVERAGE",
                            "countNums" => "COUNT",
                            "max" => "MAX",
                            "min" => "MIN",
                            "none" => continue,
                            _ => return Err(XlsxError::Unsupported),
                        };
                        sheet
                            .set(address, &format!("={f}({name}[{label}])"))
                            .map_err(|_| XlsxError::Workbook)?;
                    }
                }
            }
        }
        out.push(TableSpec {
            name: name.into(),
            sheet: sheet_id,
            range,
            totals,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    total: &mut usize,
    types: &mut String,
    book: &Workbook,
    id: SheetId,
    serial: &mut usize,
    xml: &mut String,
    rels: &mut String,
) -> Result<()> {
    let tables: Vec<_> = book.tables().filter(|t| t.sheet == id).collect();
    if tables.is_empty() {
        return Ok(());
    }
    write!(xml, r#"<tableParts count="{}">"#, tables.len()).unwrap();
    let sheet = book.sheet(id).expect("existing worksheet");
    for t in tables {
        *serial += 1;
        let k = *serial;
        let name = xml_text(&t.name)?;
        let extent = reference(t.extent().ok_or(XlsxError::Workbook)?);
        let cols = t.range.last().col() - t.range.first().col() + 1;
        let totals = u8::from(t.totals);
        let mut part = format!(
            r#"<table xmlns="{}" id="{k}" name="{name}" displayName="{name}" ref="{extent}" headerRowCount="1" totalsRowCount="{totals}"><autoFilter ref="{}"/><tableColumns count="{cols}">"#,
            super::NS,
            reference(t.range)
        );
        let mut headers = std::collections::BTreeSet::new();
        for (i, col) in (t.range.first().col()..=t.range.last().col()).enumerate() {
            let a = Address::new(t.range.first().row(), col).unwrap();
            let raw = sheet.input(a);
            let header = raw.strip_prefix('\'').unwrap_or(raw);
            if header.is_empty()
                || header.starts_with('=')
                || !headers.insert(header.to_ascii_lowercase())
            {
                return Err(XlsxError::Workbook);
            }
            let label = xml_text(header)?;
            write!(part, r#"<tableColumn id="{}" name="{label}""#, i + 1).unwrap();
            if t.totals {
                let input = sheet.input(Address::new(t.range.last().row() + 1, col).unwrap());
                if let Some(formula) = input.strip_prefix('=') {
                    write!(part,r#" totalsRowFunction="custom"><totalsRowFormula>{}</totalsRowFormula></tableColumn>"#,xml_text(&super::translate_functions(formula,true))?).unwrap();
                } else if !input.is_empty() {
                    write!(
                        part,
                        r#" totalsRowLabel="{}"/>"#,
                        xml_text(input.strip_prefix('\'').unwrap_or(input))?
                    )
                    .unwrap();
                } else {
                    part.push_str("/>");
                }
            } else {
                part.push_str("/>");
            }
        }
        part.push_str(r#"</tableColumns><tableStyleInfo name="TableStyleMedium4" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>"#);
        write!(types,r#"<Override PartName="/xl/tables/table{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>"#).unwrap();
        write!(
            rels,
            r#"<Relationship Id="table{k}" Type="{REL}/table" Target="../tables/table{k}.xml"/>"#
        )
        .unwrap();
        write!(xml, r#"<tablePart r:id="table{k}"/>"#).unwrap();
        add_part(zip, &format!("xl/tables/table{k}.xml"), &part, total)?;
    }
    xml.push_str("</tableParts>");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_roundtrip_with_chart_and_custom_totals() {
        use cellweave_core::ChartSpec;
        let a = |s| Address::parse(s).unwrap();
        let mut book = Workbook::default();
        let id = book.first_sheet();
        book.set_many(
            id,
            &[
                (a("A1"), "Region".into()),
                (a("B1"), "Revenue".into()),
                (a("A2"), "West".into()),
                (a("B2"), "8".into()),
                (a("A3"), "East".into()),
                (a("B3"), "12".into()),
            ],
        )
        .unwrap();
        let r = CellRange::new(a("A1"), a("B3"));
        book.define_table("Sales", id, r).unwrap();
        book.table_totals("Sales", true).unwrap();
        book.set(id, a("D1"), "=SUM(Sales[Revenue])").unwrap();
        let spec = ChartSpec::new(r, 0, "Revenue".into()).unwrap();
        book.edit_chart(id, 0, Some(spec)).unwrap();
        let bytes = super::super::encode_xlsx(&book).unwrap();
        let imported = super::super::decode_xlsx(&bytes).unwrap();
        let id = imported.first_sheet();
        assert_eq!(imported.tables().next().unwrap().range, r);
        assert!(imported.tables().next().unwrap().totals);
        assert_eq!(
            imported.value(id, a("B4")),
            cellweave_core::Value::Number(20.)
        );
        assert_eq!(
            imported.value(id, a("D1")),
            cellweave_core::Value::Number(20.)
        );
        assert_eq!(imported.sheet(id).unwrap().charts().count(), 1);
    }
    fn fixture(part: &str, sheet_xml: &str) -> (Package, Node) {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut total = 0;
        add_part(&mut zip,"xl/worksheets/_rels/sheet1.xml.rels",&format!(r#"<Relationships xmlns="{}"><Relationship Id="table1" Type="{REL}/table" Target="../tables/table1.xml"/></Relationships>"#,super::super::PKG_REL),&mut total).unwrap();
        add_part(&mut zip, "xl/tables/table1.xml", part, &mut total).unwrap();
        let data = zip.finish().unwrap().into_inner();
        (
            Package::read(&data).unwrap(),
            super::super::parse_xml(sheet_xml).unwrap(),
        )
    }
    fn load(part: &str, sheet: &mut Sheet) -> Result<Vec<TableSpec>> {
        let (p, n) = fixture(
            part,
            r#"<worksheet xmlns:r="r"><tableParts><tablePart r:id="table1"/></tableParts></worksheet>"#,
        );
        let mut result = Vec::new();
        read(&p, "xl/worksheets/sheet1.xml", &n, 1, sheet, &mut result)?;
        Ok(result)
    }
    #[test]
    fn external_table_columns_and_totals_metadata() {
        let a = |s| Address::parse(s).unwrap();
        let mut sheet = Sheet::default();
        sheet.set(a("B2"), "9").unwrap();
        let part = r#"<table name="Orders" ref="A1:E4" totalsRowCount="1" tableType="worksheet"><tableColumns count="5">
        <tableColumn name="Area" totalsRowLabel="Total"/>
        <tableColumn name="Value" totalsRowFunction="sum"><calculatedColumnFormula>ROW1+1</calculatedColumnFormula></tableColumn>
        <tableColumn name="Bonus" totalsRowFunction="custom"><totalsRowFormula>SUM(Orders[Bonus])</totalsRowFormula></tableColumn>
        <tableColumn name="Empty" totalsRowFunction="none"/>
        <tableColumn name="Peak" totalsRowFunction="max"/>
        </tableColumns></table>"#;
        let table = load(part, &mut sheet).unwrap().pop().unwrap();
        assert!(table.totals);
        assert_eq!(sheet.input(a("B2")), "9");
        assert_eq!(sheet.input(a("B3")), "=ROW2+1");
        assert_eq!(sheet.input(a("A4")), "Total");
        assert_eq!(sheet.input(a("B4")), "=SUM(Orders[Value])");
        assert_eq!(sheet.input(a("C4")), "=SUM(Orders[Bonus])");
        assert_eq!(sheet.input(a("D4")), "");
        assert_eq!(sheet.input(a("E4")), "=MAX(Orders[Peak])");
        for (function, expected) in [
            ("average", "AVERAGE"),
            ("countNums", "COUNT"),
            ("min", "MIN"),
        ] {
            let mut sheet = Sheet::default();
            let part = format!(
                r#"<table displayName="Orders" ref="A1:A3" totalsRowCount="1"><tableColumns><tableColumn name="Value" totalsRowFunction="{function}"/></tableColumns></table>"#
            );
            load(&part, &mut sheet).unwrap();
            assert_eq!(sheet.input(a("A3")), format!("={expected}(Orders[Value])"));
        }
        for part in [
            r#"<bad/>"#,
            r#"<table headerRowCount="0"/>"#,
            r#"<table tableType="queryTable"/>"#,
            r#"<table totalsRowCount="2"/>"#,
            r#"<table name="X" ref="A1:A1"/>"#,
            r#"<table name="X" ref="A1:A1" totalsRowCount="1"/>"#,
            r#"<table name="X" ref="A1:XFD1048576"/>"#,
            r#"<table name="X" ref="A1:A3"><autoFilter><filterColumn/></autoFilter></table>"#,
            r#"<table name="X" ref="A1:A3"><tableColumns/></table>"#,
            r#"<table name="Orders" ref="A1:A3"><tableColumns><tableColumn name="Mismatched"/></tableColumns></table>"#,
            r#"<table name="X" ref="B1:B3"><tableColumns><tableColumn name="Value"><calculatedColumnFormula>[Book]Sheet!A1</calculatedColumnFormula></tableColumn></tableColumns></table>"#,
            r#"<table name="X" ref="B1:B5" totalsRowCount="1"><tableColumns><tableColumn name="Value"><totalsRowFormula>[Book]Sheet!A1</totalsRowFormula></tableColumn></tableColumns></table>"#,
            r#"<table name="X" ref="B1:B5" totalsRowCount="1"><tableColumns><tableColumn name="Value" totalsRowFunction="invalid"/></tableColumns></table>"#,
        ] {
            assert!(load(part, &mut sheet).is_err(), "{part}");
        }
        let (p, n) = fixture(
            part,
            r#"<worksheet xmlns:r="r"><tableParts><tablePart r:id="table1"/></tableParts></worksheet>"#,
        );
        let mut out = vec![table; cellweave_core::MAX_TABLES];
        assert_eq!(
            read(&p, "xl/worksheets/sheet1.xml", &n, 1, &mut sheet, &mut out),
            Err(XlsxError::Limit)
        );
    }
    #[test]
    fn plain_table_and_invalid_header_exports() {
        let a = |s| Address::parse(s).unwrap();
        let mut book = Workbook::default();
        let id = book.first_sheet();
        book.set(id, a("A1"), "Region").unwrap();
        book.set(id, a("B1"), "Value").unwrap();
        book.define_table("Sales", id, CellRange::new(a("A1"), a("B2")))
            .unwrap();
        let bytes = super::super::encode_xlsx(&book).unwrap();
        assert!(
            !super::super::decode_xlsx(&bytes)
                .unwrap()
                .tables()
                .next()
                .unwrap()
                .totals
        );
        book.table_totals("Sales", true).unwrap();
        book.set(id, a("B3"), "").unwrap();
        assert!(super::super::encode_xlsx(&book).is_ok());
        for bad in ["", "=1", "Region"] {
            book.set(id, a("B1"), bad).unwrap();
            assert_eq!(super::super::encode_xlsx(&book), Err(XlsxError::Workbook));
        }
    }
    #[test]
    fn external_and_malformed_brackets_are_rejected() {
        for bad in [
            "[Book.xlsx]Sheet!A1",
            "'[Book.xlsx]Sheet'!A1",
            "Sales[Revenue]!",
            "x]",
            "Sales[Revenue",
        ] {
            assert!(unsupported_brackets(bad), "{bad}");
        }
        for good in [
            "SUM(Sales[Revenue])",
            "Sales[[#Totals],[Revenue]]",
            "IF(A1=1,\"[text]\",0)",
            "Sales[@Revenue]",
            "'Other'!A1",
        ] {
            assert!(!unsupported_brackets(good), "{good}");
        }
        assert!(range("A1").is_err());
        assert!(range("A0:B2").is_err());
        assert!(range("A1:B0").is_err());
    }
}
