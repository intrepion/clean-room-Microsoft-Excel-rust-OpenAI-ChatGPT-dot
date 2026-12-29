//! Bounded, deterministic Office Open XML workbook interchange. No filesystem
//! extraction, network access, macro execution, or external entity resolution.
use cellweave_core::{Address, MAX_SHEETS, Sheet, Workbook};
use quick_xml::{Reader, events::Event};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{Cursor, Read, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const MAX_XLSX_BYTES: usize = 8 * 1024 * 1024;
const MAX_XML: usize = 16 * 1024 * 1024;
const MAX_TOTAL_XML: usize = 32 * 1024 * 1024;
const MAX_PARTS: usize = 256;
const MAX_NODES: usize = 600_000;
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XlsxError {
    Limit,
    Package,
    Xml,
    Unsupported,
    Workbook,
}
impl fmt::Display for XlsxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "XLSX exceeds safe size or workbook limits",
            Self::Package => "Invalid XLSX package",
            Self::Xml => "Invalid XLSX XML",
            Self::Unsupported => "XLSX contains an unsupported feature",
            Self::Workbook => "Invalid worksheet data",
        })
    }
}
impl std::error::Error for XlsxError {}
type Result<T> = std::result::Result<T, XlsxError>;

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', '\0', ':', '?', '#', '%'])
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}
fn target_path(base: &str, target: &str) -> Result<String> {
    if target.is_empty()
        || target.starts_with("//")
        || target.contains(['\\', '\0', ':', '?', '#', '%'])
    {
        return Err(XlsxError::Package);
    }
    let mut parts: Vec<_> = if target.starts_with('/') {
        Vec::new()
    } else {
        base.split('/').filter(|p| !p.is_empty()).collect()
    };
    for p in target.trim_start_matches('/').split('/') {
        match p {
            "" | "." => return Err(XlsxError::Package),
            ".." => {
                parts.pop().ok_or(XlsxError::Package)?;
            }
            _ => parts.push(p),
        }
    }
    let path = parts.join("/");
    if safe_path(&path) {
        Ok(path)
    } else {
        Err(XlsxError::Package)
    }
}
struct Package {
    parts: BTreeMap<String, String>,
}
impl Package {
    fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_XLSX_BYTES {
            return Err(XlsxError::Limit);
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| XlsxError::Package)?;
        if zip.len() > MAX_PARTS {
            return Err(XlsxError::Limit);
        }
        let mut total = 0usize;
        let mut parts = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for i in 0..zip.len() {
            let file = zip.by_index(i).map_err(|_| XlsxError::Package)?;
            let name = file.name().map_err(|_| XlsxError::Package)?.into_owned();
            if file.is_dir() {
                if !safe_path(name.trim_end_matches('/')) {
                    return Err(XlsxError::Package);
                }
                continue;
            }
            if !safe_path(&name) || !seen.insert(name.clone()) {
                return Err(XlsxError::Package);
            }
            let lower = name.to_ascii_lowercase();
            if lower.contains("vbaproject")
                || lower.contains("externallinks/")
                || lower.contains("activex/")
                || lower.contains("embeddings/")
            {
                return Err(XlsxError::Unsupported);
            }
            let size = usize::try_from(file.size()).map_err(|_| XlsxError::Limit)?;
            total = total.checked_add(size).ok_or(XlsxError::Limit)?;
            if size > MAX_XML || total > MAX_TOTAL_XML {
                return Err(XlsxError::Limit);
            }
            if !name.ends_with(".xml") && !name.ends_with(".rels") {
                continue;
            }
            let mut data = Vec::new();
            file.take((MAX_XML + 1) as u64)
                .read_to_end(&mut data)
                .map_err(|_| XlsxError::Package)?;
            if data.len() != size || data.len() > MAX_XML {
                return Err(XlsxError::Limit);
            }
            let text = String::from_utf8(data).map_err(|_| XlsxError::Xml)?;
            parts.insert(name, text);
        }
        Ok(Self { parts })
    }
    fn xml(&self, path: &str) -> Result<Node> {
        parse_xml(self.parts.get(path).ok_or(XlsxError::Package)?)
    }
}
#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}
impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|n| n.name == name)
    }
    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |n| n.name == name)
    }
    fn require(&self, name: &str) -> Result<&Node> {
        self.child(name).ok_or(XlsxError::Xml)
    }
}
fn parse_xml(text: &str) -> Result<Node> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        match reader.read_event().map_err(|_| XlsxError::Xml)? {
            Event::Start(e) => {
                count += 1;
                if count > MAX_NODES || stack.len() > 64 {
                    return Err(XlsxError::Limit);
                }
                let name = e.local_name().as_ref().to_owned();
                let mut attrs = BTreeMap::new();
                for a in e.attributes() {
                    let a = a.map_err(|_| XlsxError::Xml)?;
                    let key = a.key.as_ref().to_owned();
                    let value = a
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| XlsxError::Xml)?
                        .into_owned();
                    if attrs.insert(key, value).is_some() {
                        return Err(XlsxError::Xml);
                    }
                }
                stack.push(Node {
                    name,
                    attrs,
                    ..Node::default()
                });
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(XlsxError::Xml);
                }
                let node = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(node);
            }
            Event::Text(e) => stack
                .last_mut()
                .unwrap()
                .text
                .push_str(&e.xml_content(quick_xml::XmlVersion::Implicit1_0)),
            Event::CData(e) => stack
                .last_mut()
                .unwrap()
                .text
                .push_str(&e.xml_content(quick_xml::XmlVersion::Implicit1_0)),
            Event::GeneralRef(e) => {
                let raw = e.xml_content(quick_xml::XmlVersion::Implicit1_0);
                let escaped = format!("&{raw};");
                let resolved = quick_xml::escape::unescape(&escaped).map_err(|_| XlsxError::Xml)?;
                stack.last_mut().unwrap().text.push_str(&resolved);
            }
            Event::DocType(_) => return Err(XlsxError::Unsupported),
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 || stack[0].children.len() != 1 || !stack[0].text.trim().is_empty() {
        return Err(XlsxError::Xml);
    }
    Ok(stack.pop().unwrap().children.pop().unwrap())
}
fn relationship_map(root: &Node, base: &str) -> Result<BTreeMap<String, (String, String)>> {
    if root.name != "Relationships" {
        return Err(XlsxError::Xml);
    }
    let mut relations = BTreeMap::new();
    for n in root.named("Relationship") {
        if n.attr("TargetMode")
            .is_some_and(|v| v.eq_ignore_ascii_case("External"))
        {
            return Err(XlsxError::Unsupported);
        }
        let id = n.attr("Id").ok_or(XlsxError::Xml)?.to_owned();
        let kind = n.attr("Type").ok_or(XlsxError::Xml)?.to_owned();
        let target = target_path(base, n.attr("Target").ok_or(XlsxError::Xml)?)?;
        if relations.insert(id, (kind, target)).is_some() {
            return Err(XlsxError::Package);
        }
    }
    Ok(relations)
}
fn rich_text(n: &Node) -> String {
    let mut out = String::new();
    for part in &n.children {
        match part.name.as_str() {
            "t" => out.push_str(&part.text),
            "r" => {
                if let Some(t) = part.child("t") {
                    out.push_str(&t.text);
                }
            }
            _ => {}
        }
    }
    out
}
fn literal_input(text: &str) -> String {
    if text.starts_with(['=', '\''])
        || text.eq_ignore_ascii_case("true")
        || text.eq_ignore_ascii_case("false")
        || text.parse::<f64>().is_ok()
    {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}
fn workbook_name(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= 31
        && !name.contains(['[', ']', ':', '*', '?', '/', '\\'])
        && !name.starts_with('\'')
        && !name.ends_with('\'')
        && !name.chars().any(char::is_control)
}
fn parse_sheet(root: &Node, shared: &[String]) -> Result<Sheet> {
    if root.name != "worksheet" {
        return Err(XlsxError::Xml);
    }
    for name in [
        "mergeCells",
        "conditionalFormatting",
        "dataValidations",
        "autoFilter",
        "drawing",
        "tableParts",
    ] {
        if root.child(name).is_some() {
            return Err(XlsxError::Unsupported);
        }
    }
    let mut sheet = Sheet::default();
    let mut seen = BTreeSet::new();
    for row in root.require("sheetData")?.named("row") {
        for cell in row.named("c") {
            let address =
                Address::parse(cell.attr("r").ok_or(XlsxError::Xml)?).ok_or(XlsxError::Workbook)?;
            if !seen.insert(address) {
                return Err(XlsxError::Workbook);
            }
            if cell.attr("s").is_some_and(|v| v != "0") {
                return Err(XlsxError::Unsupported);
            }
            let raw = if let Some(formula) = cell.child("f") {
                if formula.text.is_empty()
                    || formula.attr("t").is_some_and(|t| t != "normal")
                    || formula.text.contains('[')
                {
                    return Err(XlsxError::Unsupported);
                }
                format!(
                    "={}",
                    formula.text.strip_prefix("_xlfn.").unwrap_or(&formula.text)
                )
            } else {
                let v = cell.child("v").map_or("", |v| v.text.as_str());
                match cell.attr("t").unwrap_or("n") {
                    "n" => {
                        if !v.is_empty() && v.parse::<f64>().ok().is_none_or(|n| !n.is_finite()) {
                            return Err(XlsxError::Workbook);
                        }
                        v.to_owned()
                    }
                    "b" => match v {
                        "0" => "FALSE".into(),
                        "1" => "TRUE".into(),
                        _ => return Err(XlsxError::Workbook),
                    },
                    "s" => {
                        let i = v.parse::<usize>().map_err(|_| XlsxError::Workbook)?;
                        literal_input(shared.get(i).ok_or(XlsxError::Workbook)?)
                    }
                    "inlineStr" => literal_input(&rich_text(cell.require("is")?)),
                    "str" => literal_input(v),
                    _ => return Err(XlsxError::Unsupported),
                }
            };
            sheet.set(address, &raw).map_err(|_| XlsxError::Workbook)?;
        }
    }
    Ok(sheet)
}
pub fn decode_xlsx(bytes: &[u8]) -> Result<Workbook> {
    let package = Package::read(bytes)?;
    let root = package.xml("_rels/.rels")?;
    let rels = relationship_map(&root, "")?;
    let (_, path) = rels
        .values()
        .find(|(kind, _)| kind == &format!("{REL}/officeDocument"))
        .ok_or(XlsxError::Package)?;
    let workbook = package.xml(path)?;
    if workbook.name != "workbook" {
        return Err(XlsxError::Xml);
    }
    if workbook
        .child("workbookPr")
        .and_then(|n| n.attr("date1904"))
        .is_some_and(|s| s == "1" || s == "true")
    {
        return Err(XlsxError::Unsupported);
    }
    let (base, file) = path.rsplit_once('/').unwrap_or(("", path));
    let rel_path = if base.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{base}/_rels/{file}.rels")
    };
    let rels = relationship_map(&package.xml(&rel_path)?, base)?;
    let shared = if let Some((_, path)) = rels
        .values()
        .find(|(kind, _)| kind == &format!("{REL}/sharedStrings"))
    {
        let root = package.xml(path)?;
        if root.name != "sst" {
            return Err(XlsxError::Xml);
        }
        root.named("si").map(rich_text).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut sheets = Vec::new();
    for node in workbook.require("sheets")?.named("sheet") {
        if sheets.len() >= MAX_SHEETS {
            return Err(XlsxError::Limit);
        }
        let name = node.attr("name").ok_or(XlsxError::Xml)?;
        if !workbook_name(name) {
            return Err(XlsxError::Workbook);
        }
        let id = node
            .attr("r:id")
            .or_else(|| node.attr("id"))
            .ok_or(XlsxError::Xml)?;
        let (kind, target) = rels.get(id).ok_or(XlsxError::Package)?;
        if kind != &format!("{REL}/worksheet") {
            return Err(XlsxError::Unsupported);
        }
        let sheet = parse_sheet(&package.xml(target)?, &shared)?;
        sheets.push(((sheets.len() + 1) as u32, name.to_owned(), sheet));
    }
    Workbook::from_sheets(sheets).map_err(|_| XlsxError::Workbook)
}
fn xml_text(text: &str) -> Result<String> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err(XlsxError::Unsupported);
    }
    Ok(quick_xml::escape::escape(text).into_owned())
}
fn add_part(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    name: &str,
    text: &str,
    total: &mut usize,
) -> Result<()> {
    *total = total.checked_add(text.len()).ok_or(XlsxError::Limit)?;
    if text.len() > MAX_XML || *total > MAX_TOTAL_XML {
        return Err(XlsxError::Limit);
    }
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|_| XlsxError::Package)?;
    zip.write_all(text.as_bytes())
        .map_err(|_| XlsxError::Package)
}
pub fn encode_xlsx(book: &Workbook) -> Result<Vec<u8>> {
    use fmt::Write as _;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut total = 0;
    let mut types = format!(
        r#"<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#
    );
    let mut wb = format!(r#"<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets>"#);
    let mut rels = format!(r#"<Relationships xmlns="{PKG_REL}">"#);
    for (i, (_, name, sheet)) in book.sheets().enumerate() {
        if !workbook_name(name) {
            return Err(XlsxError::Unsupported);
        }
        if sheet.has_presentation() {
            return Err(XlsxError::Unsupported);
        }
        let n = i + 1;
        let name = xml_text(name)?;
        write!(types,r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#).unwrap();
        write!(wb, r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#).unwrap();
        write!(
            rels,
            r#"<Relationship Id="rId{n}" Type="{REL}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        )
        .unwrap();
        let mut xml = format!(r#"<worksheet xmlns="{NS}"><sheetData>"#);
        let mut current = None;
        for (address, raw) in sheet.cells() {
            let row = address.row() + 1;
            if current != Some(row) {
                if current.is_some() {
                    xml.push_str("</row>");
                }
                write!(xml, r#"<row r="{row}">"#).unwrap();
                current = Some(row);
            }
            if let Some(formula) = raw.strip_prefix('=') {
                if formula.contains('[') {
                    return Err(XlsxError::Unsupported);
                }
                write!(xml, r#"<c r="{address}"><f>{}</f></c>"#, xml_text(formula)?).unwrap();
            } else if let Some(text) = raw.strip_prefix('\'') {
                write!(
                    xml,
                    r#"<c r="{address}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    xml_text(text)?
                )
                .unwrap();
            } else if raw.eq_ignore_ascii_case("true") || raw.eq_ignore_ascii_case("false") {
                write!(
                    xml,
                    r#"<c r="{address}" t="b"><v>{}</v></c>"#,
                    u8::from(raw.eq_ignore_ascii_case("true"))
                )
                .unwrap();
            } else if raw.parse::<f64>().is_ok_and(f64::is_finite) {
                write!(xml, r#"<c r="{address}"><v>{}</v></c>"#, xml_text(raw)?).unwrap();
            } else {
                write!(
                    xml,
                    r#"<c r="{address}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    xml_text(raw)?
                )
                .unwrap();
            }
            if xml.len() > MAX_XML {
                return Err(XlsxError::Limit);
            }
        }
        if current.is_some() {
            xml.push_str("</row>");
        }
        xml.push_str("</sheetData></worksheet>");
        add_part(
            &mut zip,
            &format!("xl/worksheets/sheet{n}.xml"),
            &xml,
            &mut total,
        )?;
    }
    types.push_str("</Types>");
    wb.push_str(r#"</sheets><calcPr fullCalcOnLoad="1" forceFullCalc="1"/></workbook>"#);
    rels.push_str("</Relationships>");
    add_part(&mut zip, "[Content_Types].xml", &types, &mut total)?;
    add_part(
        &mut zip,
        "_rels/.rels",
        &format!(
            r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
        &mut total,
    )?;
    add_part(&mut zip, "xl/workbook.xml", &wb, &mut total)?;
    add_part(&mut zip, "xl/_rels/workbook.xml.rels", &rels, &mut total)?;
    let bytes = zip.finish().map_err(|_| XlsxError::Package)?.into_inner();
    if bytes.len() > MAX_XLSX_BYTES {
        return Err(XlsxError::Limit);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cellweave_core::Value;
    fn a(text: &str) -> Address {
        Address::parse(text).unwrap()
    }
    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in parts {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    fn from_sheet(sheet: &str, shared: Option<&str>) -> Vec<u8> {
        let root = format!(
            r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="custom/book.xml"/></Relationships>"#
        );
        let wb = format!(
            r#"<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="4" r:id="abc"/></sheets></workbook>"#
        );
        let rels = format!(
            r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="abc" Type="{REL}/worksheet" Target="/custom/sheet.xml"/>{}</Relationships>"#,
            if shared.is_some() {
                format!(
                    r#"<Relationship Id="strings" Type="{REL}/sharedStrings" Target="strings.xml"/>"#
                )
            } else {
                String::new()
            }
        );
        let mut parts = vec![
            ("_rels/.rels", root.as_str()),
            ("custom/book.xml", wb.as_str()),
            ("custom/_rels/book.xml.rels", rels.as_str()),
            ("custom/sheet.xml", sheet),
        ];
        if let Some(strings) = shared {
            parts.push(("custom/strings.xml", strings));
        }
        package(&parts)
    }
    #[test]
    fn plain_workbook_roundtrip_formulas_literals_bool_and_unicode() {
        let mut book = Workbook::default();
        let one = book.first_sheet();
        let two = book.add_sheet("Data & café").unwrap();
        for (pos, raw) in [
            ("A1", "3"),
            ("B1", "=A1*2"),
            ("A2", "'<tag>&\n猫"),
            ("A3", "TRUE"),
            ("A4", "'FALSE"),
            ("A5", "'123"),
            ("A6", "'=A1"),
            ("A7", "''quote"),
            ("A8", "1.25"),
        ] {
            book.set(one, a(pos), raw).unwrap();
        }
        book.set(two, a("A1"), "='Sheet1'!B1+2").unwrap();
        let bytes = encode_xlsx(&book).unwrap();
        let loaded = decode_xlsx(&bytes).unwrap();
        assert_eq!(loaded.value(one, a("B1")), Value::Number(6.));
        assert_eq!(loaded.value(two, a("A1")), Value::Number(8.));
        for (cell, expected) in [
            ("A2", "<tag>&\n猫"),
            ("A4", "FALSE"),
            ("A5", "123"),
            ("A6", "=A1"),
            ("A7", "'quote"),
        ] {
            assert_eq!(loaded.value(one, a(cell)), Value::Text(expected.into()));
        }
        assert_eq!(loaded.value(one, a("A3")), Value::Bool(true));
        assert_eq!(loaded.value(one, a("A8")), Value::Number(1.25));
        assert_eq!(loaded.sheets().nth(1).unwrap().1, "Data & café");
    }
    #[test]
    fn shared_rich_strings_and_arbitrary_relative_package_locations() {
        let bytes = from_sheet(
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><r><t>one &amp; </t></r><r><t>two</t></r></is></c><c r="C1" t="str"><v>1</v></c><c r="D1"><f>3+5</f><v>99</v></c><c r="E1" t="b"><v>0</v></c></row></sheetData></worksheet>"#,
            Some("<sst><si><r><t>hé</t></r><r><t>&#x732b;</t></r></si></sst>"),
        );
        let book = decode_xlsx(&bytes).unwrap();
        let id = book.first_sheet();
        for (cell, value) in [
            ("A1", "hé猫"),
            ("B1", "one & two"),
            ("C1", "1"),
            ("D1", "8"),
            ("E1", "FALSE"),
        ] {
            assert_eq!(book.value(id, a(cell)).to_string(), value);
        }
        assert!(matches!(book.value(id, a("C1")), Value::Text(_)));
    }
    #[test]
    fn malformed_and_unsupported_packages_are_rejected() {
        assert_eq!(decode_xlsx(b"not zip").err(), Some(XlsxError::Package));
        assert_eq!(
            decode_xlsx(&vec![0; MAX_XLSX_BYTES + 1]).err(),
            Some(XlsxError::Limit)
        );
        assert_eq!(
            decode_xlsx(&package(&[("../bad.xml", "x")])).err(),
            Some(XlsxError::Package)
        );
        assert_eq!(
            decode_xlsx(&package(&[("xl/vbaProject.bin", "x")])).err(),
            Some(XlsxError::Unsupported)
        );
        assert_eq!(
            decode_xlsx(&package(&[("xl/externalLinks/externalLink1.xml", "x")])).err(),
            Some(XlsxError::Unsupported)
        );
        assert_eq!(
            decode_xlsx(&package(&[("_rels/.rels", "<!DOCTYPE a><a/>")])).err(),
            Some(XlsxError::Unsupported)
        );
        assert_eq!(
            decode_xlsx(&package(&[("_rels/.rels", "<a>&unknown;</a>")])).err(),
            Some(XlsxError::Xml)
        );
        assert_eq!(
            decode_xlsx(&package(&[("x.xml", "<x/>")])).err(),
            Some(XlsxError::Package)
        );
        for (xml, error) in [
            ("<bad/>", XlsxError::Xml),
            ("<worksheet/>", XlsxError::Xml),
            (
                "<worksheet><sheetData><row><c r='A0'/></row></sheetData></worksheet>",
                XlsxError::Workbook,
            ),
            (
                "<worksheet><sheetData><row><c r='A1'/><c r='A1'/></row></sheetData></worksheet>",
                XlsxError::Workbook,
            ),
            (
                "<worksheet><sheetData><row><c r='A1' t='s'><v>1</v></c></row></sheetData></worksheet>",
                XlsxError::Workbook,
            ),
            (
                "<worksheet><sheetData><row><c r='A1' t='b'><v>7</v></c></row></sheetData></worksheet>",
                XlsxError::Workbook,
            ),
            (
                "<worksheet><sheetData><row><c r='A1'><v>not number</v></c></row></sheetData></worksheet>",
                XlsxError::Workbook,
            ),
            (
                "<worksheet><sheetData><row><c r='A1' t='e'><v>#N/A</v></c></row></sheetData></worksheet>",
                XlsxError::Unsupported,
            ),
            (
                "<worksheet><sheetData><row><c r='A1'><f t='shared'/></c></row></sheetData></worksheet>",
                XlsxError::Unsupported,
            ),
            (
                "<worksheet><sheetData><row><c r='A1'><f>[other]A1</f></c></row></sheetData></worksheet>",
                XlsxError::Unsupported,
            ),
            (
                "<worksheet><sheetData><row><c r='A1' s='1'><v>2</v></c></row></sheetData></worksheet>",
                XlsxError::Unsupported,
            ),
            (
                "<worksheet><sheetData/><mergeCells/></worksheet>",
                XlsxError::Unsupported,
            ),
        ] {
            assert_eq!(
                decode_xlsx(&from_sheet(xml, None)).err(),
                Some(error),
                "{xml}"
            );
        }
        let mut book = Workbook::default();
        let id = book.first_sheet();
        book.set(id, a("A1"), "hello\0").unwrap();
        assert_eq!(encode_xlsx(&book), Err(XlsxError::Unsupported));
        book.set(id, a("A1"), "good").unwrap();
        book.format_range(id, a("A1"), a("A1"), 8, 1).unwrap();
        assert_eq!(encode_xlsx(&book), Err(XlsxError::Unsupported));
    }
    #[test]
    fn bounded_path_and_xml_parsing() {
        assert_eq!(
            target_path("xl", "../custom/a.xml"),
            Ok("custom/a.xml".into())
        );
        for path in [
            "",
            "../escape",
            "/../escape",
            "http://x",
            "//a",
            "a\\b",
            "a#b",
            "a/./b",
            "a//b",
            "%2e%2e",
        ] {
            assert_eq!(target_path("", path), Err(XlsxError::Package));
        }
        assert_eq!(
            parse_xml("<a><![CDATA[one & two]]></a>").unwrap().text,
            "one & two"
        );
        assert!(parse_xml("<a><b></a>").is_err());
        assert!(parse_xml("<a/><b/>").is_err());
        assert_eq!(
            parse_xml(&format!("{}z{}", "<a>".repeat(66), "</a>".repeat(66))).err(),
            Some(XlsxError::Limit)
        );
        assert_eq!(relationship_map(&parse_xml("<Relationships><Relationship Id='x' Type='r' Target='https://example.com' TargetMode='External'/></Relationships>").unwrap(),"").err(),Some(XlsxError::Unsupported));
    }
}
