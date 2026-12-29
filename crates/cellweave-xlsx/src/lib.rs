//! Bounded, deterministic Office Open XML workbook interchange. No filesystem
//! extraction, network access, macro execution, or external entity resolution.
use cellweave_core::{Address, CellStyle, MAX_SHEETS, Sheet, Workbook};
mod annotations;
mod charts;
mod dynamic;
mod names;
mod pivots;
mod sheet_options;
mod styles;
mod tables;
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
        let id = n.attr("Id").ok_or(XlsxError::Xml)?.to_owned();
        let kind = n.attr("Type").ok_or(XlsxError::Xml)?.to_owned();
        let raw = n.attr("Target").ok_or(XlsxError::Xml)?;
        let target = if n
            .attr("TargetMode")
            .is_some_and(|v| v.eq_ignore_ascii_case("External"))
        {
            if kind != format!("{REL}/hyperlink")
                || !raw.starts_with("http")
                || cellweave_core::CellAnnotation::new("", raw).is_none()
            {
                return Err(XlsxError::Unsupported);
            }
            raw.to_owned()
        } else {
            target_path(base, raw)?
        };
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
/// Translate known future-function identifiers anywhere in a formula, without
/// changing literal strings, quoted sheet names, or non-function identifiers.
fn translate_functions(formula: &str, export: bool) -> String {
    let b = formula.as_bytes();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if matches!(b[i], b'\"' | b'\'') {
            let quote = b[i];
            i += 1;
            while i < b.len() {
                if b[i] == quote {
                    i += 1;
                    if b.get(i) == Some(&quote) {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push_str(&formula[start..i]);
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.')) {
                i += 1;
            }
            let token = &formula[start..i];
            let function = formula[i..].trim_start().starts_with('(');
            let plain = if export {
                token
            } else {
                token
                    .strip_prefix("_xlfn._xlws.")
                    .or_else(|| token.strip_prefix("_xlfn."))
                    .unwrap_or(token)
            };
            if function
                && (plain.eq_ignore_ascii_case("XLOOKUP")
                    || plain.eq_ignore_ascii_case("CONCAT")
                    || plain.eq_ignore_ascii_case("LET")
                    || [
                        "FILTER",
                        "SORT",
                        "SORTBY",
                        "TAKE",
                        "DROP",
                        "XMATCH",
                        "UNIQUE",
                        "SEQUENCE",
                        "ANCHORARRAY",
                        "STDEV.S",
                        "STDEV.P",
                        "VAR.S",
                        "VAR.P",
                        "IFNA",
                        "TEXTJOIN",
                        "DAYS",
                        "MINIFS",
                        "MAXIFS",
                        "IFS",
                        "SWITCH",
                        "PERCENTILE.INC",
                        "QUARTILE.INC",
                    ]
                    .iter()
                    .any(|n| plain.eq_ignore_ascii_case(n)))
            {
                if export {
                    out.push_str(
                        if ["FILTER", "SORT"]
                            .iter()
                            .any(|n| plain.eq_ignore_ascii_case(n))
                        {
                            "_xlfn._xlws."
                        } else {
                            "_xlfn."
                        },
                    );
                }
                out.push_str(plain);
            } else {
                out.push_str(token);
            }
        } else {
            let ch = formula[i..]
                .chars()
                .next()
                .expect("valid character boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if export {
        dynamic::export_hash_refs(&out)
    } else {
        out
    }
}
fn parse_sheet(
    root: &Node,
    shared: &[String],
    styles: &[Option<CellStyle>],
    dxfs: &[Option<u32>],
    dynamic_metadata: bool,
    pivot_output: &[cellweave_core::CellRange],
) -> Result<Sheet> {
    if root.name != "worksheet" {
        return Err(XlsxError::Xml);
    }
    let mut sheet = Sheet::default();
    let mut seen = BTreeSet::new();
    let sheet_data = root.require("sheetData")?;
    let (spill_children, spill_anchors) = dynamic::cached_children(sheet_data, dynamic_metadata)?;
    for row in sheet_data.named("row") {
        for cell in row.named("c") {
            let address =
                Address::parse(cell.attr("r").ok_or(XlsxError::Xml)?).ok_or(XlsxError::Workbook)?;
            if !seen.insert(address) {
                return Err(XlsxError::Workbook);
            }
            let style = cell
                .attr("s")
                .unwrap_or("0")
                .parse::<usize>()
                .map_err(|_| XlsxError::Xml)?;
            let style = match *styles.get(style).ok_or(XlsxError::Unsupported)? {
                Some(style) => style,
                None if pivot_output.iter().any(|range| range.contains(address)) => {
                    CellStyle::default()
                }
                None => return Err(XlsxError::Unsupported),
            };
            sheet
                .set_style(address, style)
                .map_err(|_| XlsxError::Workbook)?;
            let raw = if spill_children.contains(&address) {
                if cell.child("f").is_some() {
                    return Err(XlsxError::Workbook);
                }
                String::new()
            } else if let Some(formula) = cell.child("f") {
                if formula.text.is_empty()
                    || formula.attr("t").is_some_and(|t| {
                        t != "normal" && !(t == "array" && spill_anchors.contains_key(&address))
                    })
                    || tables::unsupported_brackets(&formula.text)
                {
                    return Err(XlsxError::Unsupported);
                }
                format!("={}", translate_functions(&formula.text, false))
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
    sheet_options::read_options(root, &mut sheet, dxfs)?;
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
    let (styles, dxfs) = if let Some((_, path)) = rels
        .values()
        .find(|(kind, _)| kind == &format!("{REL}/styles"))
    {
        {
            let root = package.xml(path)?;
            (styles::read_styles(&root)?, styles::read_dxfs(&root))
        }
    } else {
        (vec![Some(CellStyle::default())], Vec::new())
    };
    let dynamic_metadata = if let Some((_, path)) = rels
        .values()
        .find(|(kind, _)| kind == &format!("{REL}/sheetMetadata"))
    {
        dynamic::recognized(&package.xml(path)?)
    } else {
        false
    };
    let mut sheet_parts = Vec::new();
    for node in workbook.require("sheets")?.named("sheet") {
        if sheet_parts.len() >= MAX_SHEETS {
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
        sheet_parts.push((
            (sheet_parts.len() + 1) as u32,
            name.to_owned(),
            target.to_owned(),
        ));
    }
    let imported = pivots::read(&package, &workbook, &rels, &sheet_parts)?;
    let mut sheets = Vec::new();
    let mut table_specs = Vec::new();
    for (sheet_id, name, target) in &sheet_parts {
        let root = package.xml(target)?;
        let locations = imported
            .iter()
            .filter(|p| p.report == *sheet_id)
            .map(|p| p.location)
            .collect::<Vec<_>>();
        let mut sheet = parse_sheet(&root, &shared, &styles, &dxfs, dynamic_metadata, &locations)?;
        charts::read(&package, target, &root, name, &mut sheet)?;
        tables::read(
            &package,
            target,
            &root,
            *sheet_id,
            &mut sheet,
            &mut table_specs,
        )?;
        annotations::read(&package, target, &root, name, &mut sheet)?;
        sheets.push((*sheet_id, name.clone(), sheet));
    }
    let mut pivot_specs = Vec::new();
    for mut p in imported {
        let source = &sheets
            .iter()
            .find(|(id, _, _)| *id == p.spec.sheet)
            .ok_or(XlsxError::Workbook)?
            .2;
        let first = p.spec.range.first();
        if p.headers.iter().enumerate().any(|(i, h)| {
            let raw = source
                .input(Address::new(first.row(), first.col() + i as u32).expect("validated width"));
            raw.strip_prefix('\'').unwrap_or(raw) != h
        }) {
            continue;
        }
        p.spec.table = table_specs
            .iter()
            .find(|t| t.sheet == p.spec.sheet && t.range == p.spec.range)
            .map(|t| t.name.clone());
        pivot_specs.push(p.spec);
    }
    let names = names::read(&workbook, &sheets)?;
    names::read_print_areas(&workbook, &mut sheets)?;
    names::read_print_titles(&workbook, &mut sheets)?;
    Workbook::from_sheets_with_analytics(sheets, names, table_specs, pivot_specs)
        .map_err(|_| XlsxError::Workbook)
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
/// Export supported worksheet-based pivots as editable native reports. Other
/// pivot layouts keep the existing separate values-only report and chart.
pub fn encode_xlsx(book: &Workbook) -> Result<Vec<u8>> {
    let histograms = book
        .sheets()
        .any(|(_, _, s)| s.charts().any(|c| c.kind() == 10));
    if book.pivots().next().is_none() && !histograms {
        return encode_plain_xlsx(book, &[]);
    }
    let mut sheets: Vec<_> = book
        .sheets()
        .map(|(id, name, sheet)| (id, name.to_owned(), sheet.clone()))
        .collect();
    let mut next = sheets
        .iter()
        .map(|(id, _, _)| *id)
        .max()
        .ok_or(XlsxError::Workbook)?;
    let mut serial = 0;
    let mut native = Vec::new();
    let mut histogram_serial = 0;
    for (id, _, original) in book.sheets() {
        let histogram_indices: Vec<_> = original
            .charts()
            .enumerate()
            .filter(|(_, c)| c.kind() == 10)
            .map(|(i, _)| i)
            .collect();
        for &i in histogram_indices.iter().rev() {
            let original_chart = original.charts().nth(i).ok_or(XlsxError::Workbook)?;
            let data = book
                .chart_data(id, i)
                .map_err(|_| XlsxError::Workbook)?
                .histogram()
                .ok_or(XlsxError::Unsupported)?;
            if sheets.len() >= MAX_SHEETS {
                return Err(XlsxError::Limit);
            }
            next = next.checked_add(1).ok_or(XlsxError::Limit)?;
            let name = loop {
                histogram_serial += 1;
                let candidate = format!("Histogram {histogram_serial}");
                if !sheets
                    .iter()
                    .any(|(_, n, _)| n.eq_ignore_ascii_case(&candidate))
                {
                    break candidate;
                }
            };
            let mut snapshot = Sheet::default();
            snapshot
                .set(Address::new(0, 0).unwrap(), "Bin (snapshot)")
                .map_err(|_| XlsxError::Limit)?;
            snapshot
                .set(Address::new(0, 1).unwrap(), "Frequency")
                .map_err(|_| XlsxError::Limit)?;
            for (j, label) in data.labels.iter().enumerate() {
                snapshot
                    .set(Address::new(j as u32 + 1, 0).unwrap(), &format!("'{label}"))
                    .map_err(|_| XlsxError::Limit)?;
                snapshot
                    .set(
                        Address::new(j as u32 + 1, 1).unwrap(),
                        &data.series[0].values[j].unwrap_or_default().to_string(),
                    )
                    .map_err(|_| XlsxError::Limit)?;
            }
            let title = format!("Histogram snapshot: {}", original_chart.title());
            let title = title[..title.floor_char_boundary(128)].to_owned();
            snapshot
                .add_chart(
                    cellweave_core::ChartSpec::new(
                        cellweave_core::CellRange::new(
                            Address::new(0, 0).unwrap(),
                            Address::new(data.labels.len() as u32, 1).unwrap(),
                        ),
                        0,
                        title,
                    )
                    .ok_or(XlsxError::Workbook)?,
                )
                .map_err(|_| XlsxError::Workbook)?;
            sheets
                .iter_mut()
                .find(|(sheet, _, _)| *sheet == id)
                .ok_or(XlsxError::Workbook)?
                .2
                .remove_chart(i)
                .map_err(|_| XlsxError::Workbook)?;
            sheets.push((next, name, snapshot));
        }
    }
    for p in book.pivots() {
        if sheets.len() >= MAX_SHEETS {
            return Err(XlsxError::Limit);
        }
        next = next.checked_add(1).ok_or(XlsxError::Limit)?;
        let name = loop {
            serial += 1;
            let candidate = format!("Pivot {serial}");
            if !sheets
                .iter()
                .any(|(_, name, _)| name.eq_ignore_ascii_case(&candidate))
            {
                break candidate;
            }
        };
        if let Some(plan) = pivots::NativePivot::prepare(book, p, next) {
            let sheet = plan.snapshot(book)?;
            sheets.push((next, name, sheet));
            native.push(plan);
            continue;
        }
        let data = book.pivot_data(&p.name).map_err(|_| XlsxError::Workbook)?;
        let mut sheet = Sheet::default();
        for (r, row) in data.snapshot_rows().into_iter().enumerate() {
            for (c, value) in row.into_iter().enumerate() {
                sheet
                    .set(
                        Address::new(r as u32, c as u32).ok_or(XlsxError::Limit)?,
                        &value,
                    )
                    .map_err(|_| XlsxError::Limit)?;
            }
        }
        if !p.layout.subtotals
            && let Some(chart) = cellweave_core::ChartSpec::new(
                cellweave_core::CellRange::new(
                    Address::new(0, 0).unwrap(),
                    Address::new(data.rows.len() as u32, data.columns.len() as u32).unwrap(),
                ),
                0,
                p.name.clone(),
            )
        {
            sheet.add_chart(chart).map_err(|_| XlsxError::Workbook)?;
        }
        sheets.push((next, name, sheet));
    }
    let export = Workbook::from_sheets_with_metadata(
        sheets,
        book.named_ranges().cloned().collect(),
        book.tables().cloned().collect(),
    )
    .map_err(|_| XlsxError::Limit)?;
    encode_plain_xlsx(&export, &native)
}
fn encode_plain_xlsx(book: &Workbook, native: &[pivots::NativePivot]) -> Result<Vec<u8>> {
    use fmt::Write as _;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut total = 0;
    let mut types = format!(
        r#"<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#
    );
    let mut wb = format!(
        r#"<workbook xmlns="{NS}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets>"#
    );
    let mut rels = format!(r#"<Relationships xmlns="{PKG_REL}">"#);
    let mut caches = String::new();
    let styles = styles::write_styles(book)?;
    types.push_str(r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#);
    write!(
        rels,
        r#"<Relationship Id="style" Type="{REL}/styles" Target="styles.xml"/>"#
    )
    .unwrap();
    add_part(&mut zip, "xl/styles.xml", &styles.xml, &mut total)?;
    let has_dynamic = book.sheets().any(|(id, _, s)| {
        !book.spill_shapes(id).is_empty()
            || s.cells()
                .any(|(_, raw)| raw.starts_with('=') && dynamic::formula_may_spill(raw))
    });
    if has_dynamic {
        types.push_str(r#"<Override PartName="/xl/metadata.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"/>"#);
        write!(
            rels,
            r#"<Relationship Id="metadata" Type="{REL}/sheetMetadata" Target="metadata.xml"/>"#
        )
        .unwrap();
        add_part(&mut zip, "xl/metadata.xml", dynamic::METADATA, &mut total)?;
    }
    let count = book
        .sheets()
        .map(|(_, _, s)| {
            1 + if s.charts().next().is_some() {
                3 + s.charts().count()
            } else {
                0
            }
        })
        .sum::<usize>()
        + 5
        + book.tables().count() * 2
        + usize::from(has_dynamic);
    if count + native.len() * 5 > MAX_PARTS {
        return Err(XlsxError::Limit);
    }
    let mut serial = 0;
    let mut table_serial = 0;
    for (i, (id, name, sheet)) in book.sheets().enumerate() {
        if !workbook_name(name) {
            return Err(XlsxError::Unsupported);
        }
        let n = i + 1;
        let escaped_name = xml_text(name)?;
        write!(types,r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#).unwrap();
        write!(
            wb,
            r#"<sheet name="{escaped_name}" sheetId="{n}" r:id="rId{n}"/>"#
        )
        .unwrap();
        write!(
            rels,
            r#"<Relationship Id="rId{n}" Type="{REL}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        )
        .unwrap();
        let mut xml = format!(r#"<worksheet xmlns="{NS}" xmlns:r="{REL}">"#);
        sheet_options::write_before_data(&mut xml, sheet);
        xml.push_str("<sheetData>");
        let hidden: BTreeSet<_> = book
            .hidden_rows(id)
            .map_err(|_| XlsxError::Workbook)?
            .into_iter()
            .chain(sheet.hidden_axes(cellweave_core::Axis::Row))
            .collect();
        let heights: BTreeMap<_, _> = sheet.explicit_row_heights().collect();
        let outlined: BTreeSet<_> = sheet
            .axis_groups(cellweave_core::Axis::Row)
            .flat_map(|g| g.first..=g.last)
            .collect();
        let collapsed: BTreeSet<_> = sheet
            .axis_groups(cellweave_core::Axis::Row)
            .filter(|g| g.collapsed && g.last + 1 < cellweave_core::ROWS)
            .map(|g| g.last + 1)
            .collect();
        let mut current = None;
        let spill_values: BTreeMap<_, _> = book.spill_values(id).into_iter().collect();
        let spill_shapes: BTreeMap<_, _> = book
            .spill_shapes(id)
            .into_iter()
            .map(|(a, r, c)| (a, (r, c)))
            .collect();
        let addresses: BTreeSet<_> = sheet
            .cells()
            .map(|(a, _)| a)
            .chain(sheet.styles().map(|(a, _)| a))
            .chain(spill_values.keys().copied())
            .chain(
                hidden
                    .iter()
                    .chain(heights.keys())
                    .chain(outlined.iter())
                    .chain(collapsed.iter())
                    .filter_map(|&r| Address::new(r, 0)),
            )
            .collect();
        for address in addresses {
            let raw = sheet.input(address);
            let style = styles.ids[&sheet.style(address).words()];
            let row = address.row() + 1;
            if current != Some(row) {
                if current.is_some() {
                    xml.push_str("</row>");
                }
                write!(xml, r#"<row r="{row}""#).unwrap();
                if hidden.contains(&(row - 1)) {
                    xml.push_str(r#" hidden="1""#);
                }
                if let Some(px) = heights.get(&(row - 1)) {
                    write!(
                        xml,
                        r#" ht="{:.4}" customHeight="1""#,
                        f64::from(*px) * 0.75
                    )
                    .unwrap();
                }
                if outlined.contains(&(row - 1)) {
                    xml.push_str(r#" outlineLevel="1""#);
                }
                if collapsed.contains(&(row - 1)) {
                    xml.push_str(r#" collapsed="1""#);
                }
                xml.push('>');
                current = Some(row);
            }
            if let Some(value) = spill_values.get(&address) {
                use cellweave_core::Value;
                let (kind, value) = match value {
                    Value::Blank => ("n", String::new()),
                    Value::Number(n) => ("n", n.to_string()),
                    Value::Bool(b) => ("b", u8::from(*b).to_string()),
                    Value::Text(s) => ("str", s.clone()),
                    Value::Error(e) => ("e", e.to_string()),
                    Value::Array(_) => return Err(XlsxError::Workbook),
                };
                write!(
                    xml,
                    r#"<c r="{address}" s="{style}" t="{kind}"><v>{}</v></c>"#,
                    xml_text(&value)?
                )
                .unwrap();
            } else if raw.is_empty() {
                write!(xml, r#"<c r="{address}" s="{style}"/>"#).unwrap();
            } else if let Some(formula) = raw.strip_prefix('=') {
                if tables::unsupported_brackets(formula) {
                    return Err(XlsxError::Unsupported);
                }
                let translated = xml_text(&translate_functions(formula, true))?;
                let shape = spill_shapes.get(&address).copied().or_else(|| {
                    if dynamic::formula_may_spill(formula)
                        && matches!(
                            book.value(id, address),
                            cellweave_core::Value::Error(
                                cellweave_core::CellError::Spill | cellweave_core::CellError::Calc
                            )
                        )
                    {
                        Some((1, 1))
                    } else {
                        None
                    }
                });
                if let Some((rows, cols)) = shape {
                    let end = Address::new(address.row() + rows - 1, address.col() + cols - 1)
                        .ok_or(XlsxError::Workbook)?;
                    write!(xml,r#"<c r="{address}" s="{style}" cm="1"><f t="array" ref="{address}:{end}">{translated}</f></c>"#).unwrap();
                } else {
                    write!(
                        xml,
                        r#"<c r="{address}" s="{style}"><f>{translated}</f></c>"#
                    )
                    .unwrap();
                }
            } else if let Some(text) = raw.strip_prefix('\'') {
                write!(
                    xml,
                    r#"<c r="{address}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    xml_text(text)?
                )
                .unwrap();
            } else if raw.eq_ignore_ascii_case("true") || raw.eq_ignore_ascii_case("false") {
                write!(
                    xml,
                    r#"<c r="{address}" s="{style}" t="b"><v>{}</v></c>"#,
                    u8::from(raw.eq_ignore_ascii_case("true"))
                )
                .unwrap();
            } else if raw.parse::<f64>().is_ok_and(f64::is_finite) {
                write!(
                    xml,
                    r#"<c r="{address}" s="{style}"><v>{}</v></c>"#,
                    xml_text(raw)?
                )
                .unwrap();
            } else {
                write!(
                    xml,
                    r#"<c r="{address}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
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
        xml.push_str("</sheetData>");
        sheet_options::write_after_data(&mut xml, sheet, &styles.colors)?;
        let mut sheet_rels = String::new();
        if charts::write(
            &mut zip,
            &mut total,
            &mut types,
            book,
            (id, name, sheet, n),
            &mut serial,
        )? {
            xml.push_str(r#"<drawing r:id="drawing"/>"#);
            write!(sheet_rels,r#"<Relationship Id="drawing" Type="{REL}/drawing" Target="../drawings/drawing{n}.xml"/>"#).unwrap();
        }
        annotations::write_parts(
            &mut zip,
            &mut total,
            &mut types,
            sheet,
            n,
            &mut sheet_rels,
            &mut xml,
        )?;
        tables::write(
            &mut zip,
            &mut total,
            &mut types,
            book,
            id,
            &mut table_serial,
            &mut xml,
            &mut sheet_rels,
        )?;
        for (index, pivot) in native.iter().enumerate().filter(|(_, p)| p.report() == id) {
            pivot.write(
                (&mut zip, &mut total, &mut types),
                &mut rels,
                &mut caches,
                &mut sheet_rels,
                index + 1,
            )?;
        }
        if !sheet_rels.is_empty() {
            add_part(
                &mut zip,
                &format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
                &format!(r#"<Relationships xmlns="{PKG_REL}">{sheet_rels}</Relationships>"#),
                &mut total,
            )?;
        }
        xml.push_str("</worksheet>");
        add_part(
            &mut zip,
            &format!("xl/worksheets/sheet{n}.xml"),
            &xml,
            &mut total,
        )?;
    }
    types.push_str("</Types>");
    wb.push_str("</sheets>");
    names::write(&mut wb, book)?;
    wb.push_str(r#"<calcPr fullCalcOnLoad="1" forceFullCalc="1"/>"#);
    if !caches.is_empty() {
        write!(wb, "<pivotCaches>{caches}</pivotCaches>").unwrap();
    }
    wb.push_str("</workbook>");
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
            r#"<workbook xmlns="{NS}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets><sheet name="Data" sheetId="4" r:id="abc"/></sheets></workbook>"#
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
        let bytes = encode_xlsx(&book).unwrap();
        let loaded = decode_xlsx(&bytes).unwrap();
        assert_eq!(
            loaded.sheets().next().unwrap().2.style(a("A1")),
            book.sheets().next().unwrap().2.style(a("A1"))
        );
    }
    #[test]
    fn nested_future_functions_preserve_literals_and_recalculate() {
        let bytes = from_sheet(
            r#"<worksheet><sheetData><row><c r="A1" t="inlineStr"><is><t>one</t></is></c><c r="B1"><v>3</v></c><c r="A2" t="inlineStr"><is><t>two</t></is></c><c r="B2"><v>7</v></c><c r="C1"><f>IF(1=1,_xlfn.XLOOKUP("two",A1:A2,B1:B2),0)</f><v>999</v></c><c r="C2"><f>_xlfn.CONCAT("猫","_xlfn.XLOOKUP(")</f></c></row></sheetData></worksheet>"#,
            None,
        );
        let book = decode_xlsx(&bytes).unwrap();
        assert_eq!(book.value(1, a("C1")), Value::Number(7.));
        assert_eq!(
            book.value(1, a("C2")),
            Value::Text("猫_xlfn.XLOOKUP(".into())
        );
        let exported = encode_xlsx(&book).unwrap();
        let part = Package::read(&exported).unwrap();
        let xml = &part.parts["xl/worksheets/sheet1.xml"];
        assert!(xml.contains("_xlfn.XLOOKUP"));
        assert_eq!(
            decode_xlsx(&exported).unwrap().value(1, a("C1")),
            Value::Number(7.)
        );
        assert_eq!(
            translate_functions("'XLOOKUP'!A1+XLOOKUP(A1,B1:B2,C1:C2)", true),
            "'XLOOKUP'!A1+_xlfn.XLOOKUP(A1,B1:B2,C1:C2)"
        );
    }
    #[test]
    fn modern_analysis_functions_roundtrip_with_spill_children() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        for (address, formula) in [
            ("A1", "=TAKE(SEQUENCE(3,2),-2)"),
            ("D1", "=DROP(SEQUENCE(3,2),1)"),
            ("G1", "=SORTBY(SEQUENCE(3),SEQUENCE(3),-1)"),
            ("I1", "=XMATCH(2,SEQUENCE(3))"),
            ("K1", "-100"),
            ("K2", "110"),
            ("L1", "=DATE(2025,1,1)"),
            ("L2", "=DATE(2026,1,1)"),
            ("M1", "=IRR(K1:K2)"),
            ("M2", "=XIRR(K1:K2,L1:L2)"),
            ("M3", "=XNPV(0.1,K1:K2,L1:L2)"),
        ] {
            b.set(id, a(address), formula).unwrap();
        }
        let bytes = encode_xlsx(&b).unwrap();
        let package = Package::read(&bytes).unwrap();
        for name in ["TAKE", "DROP", "SORTBY", "XMATCH"] {
            assert!(package.parts["xl/worksheets/sheet1.xml"].contains(&format!("_xlfn.{name}(")));
        }
        let loaded = decode_xlsx(&bytes).unwrap();
        for addr in ["A1", "B2", "D1", "E2", "G1", "G3", "I1", "M1", "M2", "M3"] {
            assert_eq!(loaded.value(id, a(addr)), b.value(id, a(addr)), "{addr}");
        }
        assert_eq!(loaded.spill_shape(id, a("A1")), Some((2, 2)));
        assert_eq!(loaded.spill_shape(id, a("G1")), Some((3, 1)));
    }
    #[test]
    fn professional_future_functions_roundtrip_exact_formulas() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        for (address, formula, expected) in [
            ("A1", "=STDEV.S(1,3)", Value::Number(2_f64.sqrt())),
            ("A2", "=VAR.P(1,3)", Value::Number(1.)),
            ("A3", "=IFNA(NA(),5)", Value::Number(5.)),
            (
                "A4",
                r#"=TEXTJOIN("|",TRUE,"a","b")"#,
                Value::Text("a|b".into()),
            ),
            (
                "A5",
                "=DAYS(DATE(2024,1,3),DATE(2024,1,1))",
                Value::Number(2.),
            ),
            ("A6", "=STDEV.P(1,3)", Value::Number(1.)),
            ("A7", "=VAR.S(1,3)", Value::Number(2.)),
            (
                "A8",
                r#"="TEXTJOIN(x) _xlfn.VAR.S(1,2)""#,
                Value::Text("TEXTJOIN(x) _xlfn.VAR.S(1,2)".into()),
            ),
        ] {
            b.set(id, a(address), formula).unwrap();
            assert_eq!(b.value(id, a(address)), expected);
        }
        let bytes = encode_xlsx(&b).unwrap();
        let package = Package::read(&bytes).unwrap();
        for name in [
            "STDEV.S", "VAR.P", "IFNA", "TEXTJOIN", "DAYS", "STDEV.P", "VAR.S",
        ] {
            assert!(package.parts["xl/worksheets/sheet1.xml"].contains(&format!("_xlfn.{name}(")));
        }
        let loaded = decode_xlsx(&bytes).unwrap();
        for row in 0..8 {
            let address = Address::new(row, 0).unwrap();
            assert_eq!(loaded.value(id, address), b.value(id, address));
            assert_eq!(
                loaded.sheet(id).unwrap().input(address),
                b.sheet(id).unwrap().input(address)
            );
        }
    }
    #[test]
    fn analytical_future_functions_preserve_input_and_results() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        for (address, value) in [
            ("A1", "2"),
            ("A2", "4"),
            ("A3", "6"),
            ("B1", "East"),
            ("B2", "West"),
            ("B3", "East"),
        ] {
            b.set(id, a(address), value).unwrap();
        }
        let formulas = [
            (r#"=AVERAGEIFS(A1:A3,B1:B3,"East")"#, 4.),
            (r#"=MINIFS(A1:A3,B1:B3,"East")"#, 2.),
            (r#"=MAXIFS(A1:A3,B1:B3,"East")"#, 6.),
            ("=IFS(FALSE(),1/0,TRUE(),7)", 7.),
            (r#"=SWITCH("West","East",1/0,"West",8)"#, 8.),
            ("=PERCENTILE.INC(A1:A3,0.25)", 3.),
            ("=QUARTILE.INC(A1:A3,2)", 4.),
            ("=CORREL(A1:A3,A1:A3)", 1.),
            ("=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9))", 5.),
        ];
        for (i, (formula, value)) in formulas.iter().enumerate() {
            let address = Address::new(i as u32, 2).unwrap();
            b.set(id, address, formula).unwrap();
            assert_eq!(b.value(id, address), Value::Number(*value));
        }
        let bytes = encode_xlsx(&b).unwrap();
        let package = Package::read(&bytes).unwrap();
        for name in [
            "MINIFS",
            "MAXIFS",
            "IFS",
            "SWITCH",
            "PERCENTILE.INC",
            "QUARTILE.INC",
        ] {
            assert!(package.parts["xl/worksheets/sheet1.xml"].contains(&format!("_xlfn.{name}(")));
        }
        let loaded = decode_xlsx(&bytes).unwrap();
        for (i, (formula, value)) in formulas.iter().enumerate() {
            let address = Address::new(i as u32, 2).unwrap();
            assert_eq!(loaded.input(id, address), *formula);
            assert_eq!(loaded.value(id, address), Value::Number(*value));
        }
    }
    #[test]
    fn advanced_chart_ooxml_combo_trend_and_explicit_fallbacks() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        for (addr, val) in [
            ("A1", "Month"),
            ("B1", "Revenue"),
            ("C1", "Margin"),
            ("A2", "Jan"),
            ("B2", "100"),
            ("C2", "0.1"),
            ("A3", "Feb"),
            ("B3", "200"),
            ("C3", "0.2"),
            ("A4", "Mar"),
            ("B4", "300"),
            ("C4", "0.3"),
        ] {
            b.set(id, a(addr), val).unwrap();
        }
        for (i, kind) in [8, 9, 10, 11].into_iter().enumerate() {
            let last = if kind <= 9 { a("C4") } else { a("B4") };
            b.edit_chart(
                id,
                i,
                Some(
                    cellweave_core::ChartSpec::new(
                        cellweave_core::CellRange::new(a("A1"), last),
                        kind,
                        format!("Chart {kind}"),
                    )
                    .unwrap(),
                ),
            )
            .unwrap();
        }
        let xlsx = encode_xlsx(&b).unwrap();
        let p = Package::read(&xlsx).unwrap();
        let chart1 = &p.parts["xl/charts/chart1.xml"];
        assert!(
            chart1.contains("<c:barChart>")
                && chart1.contains("<c:lineChart>")
                && chart1.contains(r#"<c:axPos val="r""#)
        );
        let chart2 = &p.parts["xl/charts/chart2.xml"];
        assert!(chart2.contains(r#"<c:trendlineType val="linear""#));
        let restored = decode_xlsx(&xlsx).unwrap();
        let source = restored.sheet(id).unwrap();
        assert_eq!(
            source.charts().map(|c| c.kind()).collect::<Vec<_>>(),
            vec![8, 9, 2]
        );
        assert!(
            source
                .charts()
                .last()
                .unwrap()
                .title()
                .contains("sparkline exported as line chart")
        );
        let hist = restored
            .sheets()
            .find(|(_, name, _)| name.starts_with("Histogram "))
            .unwrap();
        assert_eq!(hist.2.input(a("A1")), "Bin (snapshot)");
        assert_eq!(hist.2.charts().next().unwrap().kind(), 0);
        assert_eq!(b.sheet(id).unwrap().charts().count(), 4);
    }
    #[test]
    fn rich_workbook_roundtrip_and_eight_chart_types() {
        use cellweave_core::{CellRange, ChartSpec, ConditionalRule, FilterRule, ValidationRule};
        let mut sheet = Sheet::default();
        for (pos, v) in [
            ("A1", "Category"),
            ("B1", "Price"),
            ("C1", "Units"),
            ("A2", "1"),
            ("A3", "2"),
            ("B2", "2.5"),
            ("B3", "=B2*3"),
            ("C2", "7"),
            ("C3", "3"),
            ("E6", "Pick"),
            ("E4", "Yes"),
        ] {
            sheet.set(a(pos), v).unwrap();
        }
        for (i, pos) in ["B1", "B2", "B3", "C2", "C3"].iter().enumerate() {
            let style = CellStyle::from_words([
                31,
                i as u32 % 3,
                16 + i as u32,
                0x123456,
                0xabcdef,
                i as u32 % 4,
                i as u32,
            ])
            .unwrap();
            sheet.set_style(a(pos), style).unwrap();
        }
        sheet
            .set_style(
                a("F5"),
                CellStyle::from_words([0, 0, 12, 0, 0x1000000, 0, 0]).unwrap(),
            )
            .unwrap();
        sheet.set_column_width(0, 210).unwrap();
        sheet.set_column_width(3, 40).unwrap();
        sheet.set_frozen(1, 1).unwrap();
        sheet
            .add_merged_range(CellRange::new(a("E6"), a("F6")))
            .unwrap();
        for i in 0..6 {
            sheet
                .add_conditional_rule(
                    ConditionalRule::new(a("B2"), a("B3"), i, 3.0, 0xff0000 + i as u32).unwrap(),
                )
                .unwrap();
        }
        sheet
            .add_validation(
                ValidationRule::new(
                    CellRange::new(a("E4"), a("E5")),
                    vec!["Yes".into(), "No".into()],
                )
                .unwrap(),
            )
            .unwrap();
        sheet
            .set_filter(Some(
                FilterRule::new(CellRange::new(a("A1"), a("C3")), 0, "1".into()).unwrap(),
            ))
            .unwrap();
        for kind in 0..8 {
            sheet
                .add_chart(
                    ChartSpec::new(
                        CellRange::new(a("A1"), a(if kind == 5 { "B3" } else { "C3" })),
                        kind,
                        format!("Chart {kind} & 猫"),
                    )
                    .unwrap(),
                )
                .unwrap();
        }
        let book = Workbook::from_sheets(vec![(1, "O'Brien data".into(), sheet)]).unwrap();
        let bytes = encode_xlsx(&book).unwrap();
        let loaded = decode_xlsx(&bytes).unwrap();
        let s = book.sheet(1).unwrap();
        let t = loaded.sheet(1).unwrap();
        assert_eq!(s.cells().collect::<Vec<_>>(), t.cells().collect::<Vec<_>>());
        assert_eq!(
            s.styles().collect::<Vec<_>>(),
            t.styles().collect::<Vec<_>>()
        );
        assert_eq!(
            s.column_widths().collect::<Vec<_>>(),
            t.column_widths().collect::<Vec<_>>()
        );
        assert_eq!(
            s.conditional_rules().collect::<Vec<_>>(),
            t.conditional_rules().collect::<Vec<_>>()
        );
        assert_eq!(
            s.merged_ranges().collect::<Vec<_>>(),
            t.merged_ranges().collect::<Vec<_>>()
        );
        assert_eq!(
            s.validations().collect::<Vec<_>>(),
            t.validations().collect::<Vec<_>>()
        );
        assert_eq!(s.filter(), t.filter());
        assert_eq!(s.frozen(), t.frozen());
        assert_eq!(
            s.charts().collect::<Vec<_>>(),
            t.charts().collect::<Vec<_>>()
        );
        assert_eq!(loaded.hidden_rows(1).unwrap(), vec![2]);
        for i in 0..8 {
            assert_eq!(
                book.chart_data(1, i).unwrap(),
                loaded.chart_data(1, i).unwrap()
            );
        }
    }
    #[test]
    fn real_example_workbooks_keep_values_and_presentation() {
        for json in [
            include_str!("../../../web/src/examples/household-budget.json"),
            include_str!("../../../web/src/examples/sales-dashboard.json"),
            include_str!("../../../web/src/examples/service-analysis.json"),
        ] {
            let book = cellweave_workbook::decode_workbook(json).unwrap();
            let loaded = decode_xlsx(&encode_xlsx(&book).unwrap()).unwrap();
            for ((id, name, s), (other, other_name, t)) in book.sheets().zip(loaded.sheets()) {
                assert_eq!(name, other_name);
                for (a, _) in s.cells() {
                    assert_eq!(book.value(id, a), loaded.value(other, a), "{name} {a}");
                }
                assert_eq!(
                    s.styles().collect::<Vec<_>>(),
                    t.styles().collect::<Vec<_>>()
                );
                assert_eq!(
                    s.column_widths().collect::<Vec<_>>(),
                    t.column_widths().collect::<Vec<_>>()
                );
                assert_eq!(
                    s.charts().collect::<Vec<_>>(),
                    t.charts().collect::<Vec<_>>()
                );
                assert_eq!(
                    s.validations().collect::<Vec<_>>(),
                    t.validations().collect::<Vec<_>>()
                );
            }
        }
    }
    #[test]
    fn malformed_metadata_and_package_limits_fail_closed() {
        for bad in ["", "/a", "a:b", "a//b", "a/./b", "a/../b"] {
            assert!(!safe_path(bad), "{bad}");
        }
        for path in ["xl/activeX/a.xml", "xl/embeddings/a.bin"] {
            assert_eq!(
                Package::read(&package(&[(path, "x")])).err(),
                Some(XlsxError::Unsupported)
            );
        }
        let list = (0..MAX_PARTS + 1)
            .map(|i| format!("p{i}.xml"))
            .collect::<Vec<_>>();
        let parts = list.iter().map(|s| (s.as_str(), "x")).collect::<Vec<_>>();
        assert_eq!(
            Package::read(&package(&parts)).err(),
            Some(XlsxError::Limit)
        );
        let invalid = from_sheet("<worksheet><sheetData/><tableParts/></worksheet>", None);
        assert_eq!(decode_xlsx(&invalid).err(), Some(XlsxError::Unsupported));
        let invalid = from_sheet("<worksheet><sheetData/></worksheet>", Some("<bad/>"));
        assert_eq!(decode_xlsx(&invalid).err(), Some(XlsxError::Xml));
        let empty = decode_xlsx(&from_sheet("<worksheet><sheetData/></worksheet>", None)).unwrap();
        assert!(encode_xlsx(&empty).is_ok());
        for name in [
            "",
            "Long name more than thirty-one characters",
            "'start",
            "end'",
            "A:B",
            "A\0B",
        ] {
            assert!(!workbook_name(name), "{name}");
        }
        assert_eq!(
            translate_functions("IF(A1=1,\"double \"\"quote\",CONCAT(\"x\"))", true),
            "IF(A1=1,\"double \"\"quote\",_xlfn.CONCAT(\"x\"))"
        );
        let d = parse_xml("<bad/>").unwrap();
        assert_eq!(relationship_map(&d, "").err(), Some(XlsxError::Xml));
        let d=parse_xml("<Relationships><Relationship Id='a' Type='r' Target='x'/><Relationship Id='a' Type='r' Target='y'/></Relationships>").unwrap();
        assert_eq!(relationship_map(&d, "").err(), Some(XlsxError::Package));
        let original =
            Package::read(&from_sheet("<worksheet><sheetData/></worksheet>", None)).unwrap();
        for (replacement, error) in [
            ("<bad/>", XlsxError::Xml),
            (
                "<workbook><workbookPr date1904='1'/><sheets/></workbook>",
                XlsxError::Unsupported,
            ),
            (
                "<workbook><sheets><sheet name='A:B' r:id='abc'/></sheets></workbook>",
                XlsxError::Workbook,
            ),
        ] {
            let entries = original
                .parts
                .iter()
                .map(|(n, s)| {
                    (
                        n.as_str(),
                        if n == "custom/book.xml" {
                            replacement
                        } else {
                            s.as_str()
                        },
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(decode_xlsx(&package(&entries)).err(), Some(error));
        }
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

#[cfg(test)]
mod pivot_export_tests {
    use super::*;
    use cellweave_core::{CellRange, PivotSpec, Value};
    #[test]
    fn xlsx_pivot_snapshot_is_separate_and_does_not_mutate_book() {
        let a = |s| Address::parse(s).unwrap();
        let mut b = Workbook::default();
        let id = b.first_sheet();
        b.set_many(
            id,
            &[
                (a("A1"), "Region".into()),
                (a("B1"), "Value".into()),
                (a("A2"), "West".into()),
                (a("B2"), "17".into()),
            ],
        )
        .unwrap();
        b.add_sheet("Pivot 1").unwrap();
        b.define_pivot(PivotSpec {
            name: "Revenue".into(),
            sheet: id,
            range: CellRange::new(a("A1"), a("B2")),
            row_group: 0,
            column_group: None,
            value: 1,
            aggregate: 0,
            filter: Some((0, "West".into())),
            layout: Default::default(),
            table: None,
        })
        .unwrap();
        let bytes = encode_xlsx(&b).unwrap();
        assert_eq!(b.sheets().count(), 2);
        assert_eq!(b.pivots().count(), 1);
        let r = decode_xlsx(&bytes).unwrap();
        assert_eq!(r.sheets().count(), 3);
        assert_eq!(r.pivots().count(), 0);
        let (id, _, sheet) = r.sheets().find(|(_, name, _)| *name == "Pivot 2").unwrap();
        assert_eq!(r.value(id, a("B2")), Value::Number(17.));
        assert_eq!(sheet.charts().count(), 1);
    }
}
