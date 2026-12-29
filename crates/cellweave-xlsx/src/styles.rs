//! OOXML representation of Cellweave's deliberately bounded style vocabulary.
use super::{NS, Node, Result, XlsxError};
use cellweave_core::{CellStyle, Workbook};
use std::{collections::BTreeMap, fmt::Write as _};

pub(super) struct Styles {
    pub ids: BTreeMap<[u32; 7], usize>,
    pub xml: String,
    pub colors: BTreeMap<u32, usize>,
}
pub(super) fn write_styles(book: &Workbook) -> Result<Styles> {
    let mut ids = BTreeMap::from([(CellStyle::default().words(), 0)]);
    for (_, _, sheet) in book.sheets() {
        for (_, style) in sheet.styles() {
            let n = ids.len();
            ids.entry(style.words()).or_insert(n);
        }
    }
    // Excel's interoperable cell-format limit; no unbounded generated style table.
    if ids.len() > 4096 {
        return Err(XlsxError::Limit);
    }
    let mut ordered = vec![[0; 7]; ids.len()];
    for (&words, &id) in &ids {
        ordered[id] = words;
    }
    let n = ordered.len();
    let mut xml = format!(r#"<styleSheet xmlns="{NS}"><fonts count="{n}">"#);
    for &[flags, font, size, fg, _, _, _] in &ordered {
        xml.push_str("<font>");
        for (bit, tag) in [(1, "b"), (2, "i"), (4, "u")] {
            if flags & bit != 0 {
                write!(xml, "<{tag}/>").unwrap();
            }
        }
        let name = ["Arial", "Times New Roman", "Courier New"][font as usize];
        write!(
            xml,
            r#"<sz val="{size}"/><color rgb="FF{fg:06X}"/><name val="{name}"/></font>"#
        )
        .unwrap();
    }
    write!(xml, r#"</fonts><fills count="{}"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>"#, n+2).unwrap();
    for &[_, _, _, _, bg, _, _] in &ordered {
        if bg == 0x1000000 {
            xml.push_str(r#"<fill><patternFill patternType="none"/></fill>"#);
        } else {
            write!(xml, r#"<fill><patternFill patternType="solid"><fgColor rgb="FF{bg:06X}"/><bgColor indexed="64"/></patternFill></fill>"#).unwrap();
        }
    }
    xml.push_str(r#"</fills><borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border><border>"#);
    for side in ["left", "right", "top", "bottom"] {
        write!(xml, r#"<{side} style="thin"><color auto="1"/></{side}>"#).unwrap();
    }
    xml.push_str(r#"<diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#);
    write!(xml, r#"<cellXfs count="{n}">"#).unwrap();
    for (id, &[flags, _, _, _, bg, align, format]) in ordered.iter().enumerate() {
        let fmt = match format {
            0 => 0,
            1 => 2,
            2 => 164,
            3 => 10,
            4 => 14,
            6 => 11,
            7 => 21,
            8 => 46,
            _ => 200 + format,
        };
        let fill = if bg == 0x1000000 { 0 } else { id + 2 };
        let border = usize::from(flags & 16 != 0);
        let horizontal = ["general", "left", "center", "right"][align as usize];
        let wrap = u8::from(flags & 8 != 0);
        write!(xml,r#"<xf numFmtId="{fmt}" fontId="{id}" fillId="{fill}" borderId="{border}" xfId="0" applyFont="1" applyFill="1" applyBorder="1" applyNumberFormat="1" applyAlignment="1"><alignment horizontal="{horizontal}" wrapText="{wrap}"/></xf>"#).unwrap();
    }
    xml.push_str(r#"</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#);
    // numFmts precedes fonts in the schema.
    let index = xml.find("<fonts").unwrap();
    let mut formats = BTreeMap::from([(164, "$0.00".to_string())]);
    for words in &ordered {
        if let Some(code) = professional_code(words[6]) {
            formats.insert(200 + words[6], code);
        }
    }
    let mut format_xml = format!(r#"<numFmts count="{}">"#, formats.len());
    for (id, code) in formats {
        let code = super::xml_text(&code)?;
        write!(
            format_xml,
            r#"<numFmt numFmtId="{id}" formatCode="{code}"/>"#
        )
        .unwrap();
    }
    format_xml.push_str("</numFmts>");
    xml.insert_str(index, &format_xml);
    let mut colors = BTreeMap::new();
    for (_, _, sheet) in book.sheets() {
        for rule in sheet.conditional_rules() {
            let color = rule.parts().4;
            let n = colors.len();
            colors.entry(color).or_insert(n);
        }
        for rule in sheet.rich_conditions() {
            let (kind, _, _, _, _, high) = rule.parts();
            if kind < 2 {
                let n = colors.len();
                colors.entry(high).or_insert(n);
            }
        }
    }
    if !colors.is_empty() {
        let mut ordered = vec![0; colors.len()];
        for (&color, &i) in &colors {
            ordered[i] = color;
        }
        let mut dxfs = format!(r#"<dxfs count="{}">"#, colors.len());
        for color in ordered {
            write!(dxfs,r#"<dxf><fill><patternFill patternType="solid"><fgColor rgb="FF{color:06X}"/><bgColor rgb="FF{color:06X}"/></patternFill></fill></dxf>"#).unwrap();
        }
        dxfs.push_str("</dxfs>");
        let index = xml.find("</styleSheet>").unwrap();
        xml.insert_str(index, &dxfs);
    }
    Ok(Styles { ids, xml, colors })
}
fn index(n: &Node, attr: &str) -> Option<usize> {
    n.attr(attr).unwrap_or("0").parse().ok()
}
fn enabled(n: Option<&Node>) -> bool {
    n.is_some_and(|n| !matches!(n.attr("val"), Some("0" | "false")))
}
fn rgb(n: &Node) -> Option<u32> {
    let s = n.attr("rgb")?;
    if s.len() != 8 && s.len() != 6 {
        return None;
    }
    Some(u32::from_str_radix(s, 16).ok()? & 0xffffff)
}
fn font(n: &Node, w: &mut [u32; 7]) -> Option<()> {
    for (tag, flag) in [("b", 1), ("i", 2), ("u", 4)] {
        if enabled(n.child(tag)) {
            w[0] |= flag;
        }
    }
    if let Some(name) = n.child("name").and_then(|n| n.attr("val")) {
        let lower = name.to_ascii_lowercase();
        w[1] = if lower.contains("courier") || lower.contains("mono") {
            2
        } else if lower.contains("times") || lower.contains("serif") && !lower.contains("sans") {
            1
        } else {
            0
        };
    }
    if let Some(size) = n.child("sz").and_then(|n| n.attr("val")) {
        let size = size.parse::<f64>().ok()?;
        if !(8. ..=32.).contains(&size) {
            return None;
        }
        w[2] = size.round() as u32;
    }
    if let Some(color) = n.child("color") {
        w[3] = match (
            rgb(color),
            color.attr("theme"),
            color.attr("indexed"),
            color.attr("auto"),
        ) {
            (Some(c), _, _, _) => c,
            (_, Some("0"), _, _) => 0xffffff,
            (_, Some("1"), _, _) | (_, _, Some("64"), _) | (_, _, _, Some("1")) => 0x000000,
            _ => return None,
        };
    }
    Some(())
}
fn fill(n: &Node, w: &mut [u32; 7]) -> Option<()> {
    let p = n.child("patternFill")?;
    match p.attr("patternType").unwrap_or("none") {
        "none" => {}
        "solid" => w[4] = rgb(p.child("fgColor")?)?,
        _ => return None,
    }
    Some(())
}
fn border(n: &Node, w: &mut [u32; 7]) -> Option<()> {
    let mut count = 0;
    for side in ["left", "right", "top", "bottom"] {
        match n.child(side).and_then(|n| n.attr("style")) {
            None | Some("none") => {}
            Some("thin") => count += 1,
            _ => return None,
        }
    }
    if n.child("diagonal").and_then(|n| n.attr("style")).is_some() {
        return None;
    }
    match count {
        0 => {}
        4 => w[0] |= 16,
        _ => return None,
    }
    Some(())
}
fn professional_code(kind: u32) -> Option<String> {
    if kind == 5 {
        return Some(r##""$"#,##0.00;("$"#,##0.00);"$ —""##.into());
    }
    let (prefix, places, suffix) = match kind {
        10..=16 => ("0", kind - 10, ""),
        20..=26 => ("#,##0", kind - 20, ""),
        30..=36 => ("0", kind - 30, "%"),
        40..=46 => ("$0", kind - 40, ""),
        _ => return None,
    };
    let decimals = if places > 0 {
        format!(".{}", "0".repeat(places as usize))
    } else {
        String::new()
    };
    Some(format!("{prefix}{decimals}{suffix}"))
}
fn format_code(id: usize, custom: &BTreeMap<usize, &str>) -> Option<u32> {
    if let Some(code) = custom.get(&id) {
        return match *code {
            "General" => Some(0),
            "0.00" => Some(1),
            "#,##0.00" => Some(22),
            "$0.00" | "$#,##0.00" | r"\$0.00" | r##""$"#,##0.00"## => Some(2),
            "0.00%" => Some(3),
            "0.00E+00" => Some(6),
            "hh:mm:ss" | "h:mm:ss" => Some(7),
            "[h]:mm:ss" => Some(8),
            "yyyy-mm-dd" | "mm-dd-yy" | "m/d/yy" | "m/d/yyyy" => Some(4),
            _ => (5..=46).find(|&kind| professional_code(kind).is_some_and(|v| v == *code)),
        };
    }
    match id {
        0 => Some(0),
        1 => Some(10),
        2 | 4 => Some(1),
        3 => Some(20),
        9 => Some(30),
        10 => Some(3),
        11 => Some(6),
        14..=17 => Some(4),
        21 => Some(7),
        46 => Some(8),
        _ => None,
    }
}
pub(super) fn read_styles(root: &Node) -> Result<Vec<Option<CellStyle>>> {
    if root.name != "styleSheet" {
        return Err(XlsxError::Xml);
    }
    let fonts: Vec<_> = root.require("fonts")?.named("font").collect();
    let fills: Vec<_> = root.require("fills")?.named("fill").collect();
    let borders: Vec<_> = root.require("borders")?.named("border").collect();
    let mut custom = BTreeMap::new();
    if let Some(formats) = root.child("numFmts") {
        for n in formats.named("numFmt") {
            let id = index(n, "numFmtId").ok_or(XlsxError::Xml)?;
            let code = n.attr("formatCode").ok_or(XlsxError::Xml)?;
            if custom.insert(id, code).is_some() {
                return Err(XlsxError::Xml);
            }
        }
    }
    let xfs: Vec<_> = root.require("cellXfs")?.named("xf").collect();
    if xfs.is_empty() || xfs.len() > 4096 {
        return Err(XlsxError::Limit);
    }
    Ok(xfs
        .into_iter()
        .map(|xf| {
            let mut w = CellStyle::default().words();
            font(fonts.get(index(xf, "fontId")?)?, &mut w)?;
            fill(fills.get(index(xf, "fillId")?)?, &mut w)?;
            border(borders.get(index(xf, "borderId")?)?, &mut w)?;
            w[6] = format_code(index(xf, "numFmtId")?, &custom)?;
            if let Some(a) = xf.child("alignment") {
                w[5] = match a.attr("horizontal").unwrap_or("general") {
                    "general" => 0,
                    "left" => 1,
                    "center" => 2,
                    "right" => 3,
                    _ => return None,
                };
                if matches!(a.attr("wrapText"), Some("1" | "true")) {
                    w[0] |= 8;
                }
                if a.attr("textRotation").is_some_and(|v| v != "0")
                    || a.attr("indent").is_some_and(|v| v != "0")
                {
                    return None;
                }
            }
            CellStyle::from_words(w)
        })
        .collect())
}

pub(super) fn read_dxfs(root: &Node) -> Vec<Option<u32>> {
    root.child("dxfs").map_or_else(Vec::new, |n| {
        n.named("dxf")
            .map(|d| {
                if d.children.len() != 1 {
                    return None;
                }
                let p = d.child("fill")?.child("patternFill")?;
                rgb(p.child("fgColor").or_else(|| p.child("bgColor"))?)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_xml;
    fn read(font: &str, fill: &str, border: &str, xf: &str) -> Option<CellStyle> {
        let root=parse_xml(&format!("<styleSheet><fonts><font>{font}</font></fonts><fills><fill>{fill}</fill></fills><borders><border>{border}</border></borders><cellXfs>{xf}</cellXfs></styleSheet>")).unwrap();
        read_styles(&root).unwrap()[0]
    }
    #[test]
    fn common_font_and_number_encodings_and_unsupported_styles() {
        let normal = "<patternFill patternType='none'/>";
        for (name, expected) in [
            ("Noto Serif", 1),
            ("Some Sans Serif", 0),
            ("Liberation Mono", 2),
        ] {
            let s = read(
                &format!("<name val='{name}'/><color theme='1'/>"),
                normal,
                "",
                "<xf/>",
            )
            .unwrap();
            assert_eq!(s.words()[1], expected);
            assert_eq!(s.words()[3], 0);
        }
        let s = read("<color theme='0'/>", normal, "", "<xf numFmtId='10'/>").unwrap();
        assert_eq!(s.words()[3], 0xffffff);
        assert_eq!(s.words()[6], 3);
        assert!(read("<color rgb='123'/>", normal, "", "<xf/>").is_none());
        assert!(read("<color theme='4'/>", normal, "", "<xf/>").is_none());
        assert!(read("<sz val='40'/>", normal, "", "<xf/>").is_none());
        assert!(read("", "<patternFill patternType='gray125'/>", "", "<xf/>").is_none());
        assert!(read("", normal, "<diagonal style='thin'/>", "<xf/>").is_none());
        assert!(read("", normal, "<left style='thin'/>", "<xf/>").is_none());
        assert!(read("", normal, "<left style='thick'/>", "<xf/>").is_none());
        for xf in [
            "<xf numFmtId='999'/>",
            "<xf><alignment textRotation='20'/></xf>",
            "<xf><alignment indent='1'/></xf>",
            "<xf><alignment horizontal='justify'/></xf>",
        ] {
            assert!(read("", normal, "", xf).is_none());
        }
        assert_eq!(
            read_styles(&parse_xml("<bad/>").unwrap()).err(),
            Some(XlsxError::Xml)
        );
        let base = "<fonts/><fills/><borders/><cellXfs/>";
        assert_eq!(
            read_styles(&parse_xml(&format!("<styleSheet>{base}</styleSheet>")).unwrap()).err(),
            Some(XlsxError::Limit)
        );
        let root=parse_xml(&format!("<styleSheet><numFmts><numFmt numFmtId='164' formatCode='0'/><numFmt numFmtId='164' formatCode='0'/></numFmts>{base}</styleSheet>")).unwrap();
        assert_eq!(read_styles(&root).err(), Some(XlsxError::Xml));
        let root=parse_xml("<styleSheet><dxfs><dxf><font/><fill/></dxf><dxf><fill><patternFill><bgColor rgb='FFEEDDCC'/></patternFill></fill></dxf></dxfs></styleSheet>").unwrap();
        assert_eq!(read_dxfs(&root), vec![None, Some(0xeeddcc)]);
    }
}
