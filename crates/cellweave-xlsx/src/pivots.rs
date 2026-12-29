//! Standard worksheet-backed, single-row-axis pivot interchange. The cache
//! is deliberately bounded; unsupported shapes use the existing static report.
//! The public SpreadsheetML format describes the relationship and cache model:
//! https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/working-with-pivottables
use super::{Address, NS, PKG_REL, REL, Result, XlsxError, add_part, xml_text};
use cellweave_core::{PivotSpec, Sheet, SheetId, Value, Workbook};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::Cursor,
};
use zip::ZipWriter;

const MAX_CACHE_CELLS: u64 = 32_768;
#[derive(Debug)]
enum Items {
    Text(BTreeMap<String, u32>),
    Number(BTreeMap<String, u32>),
}
impl Items {
    fn insert(&mut self, value: Value) -> Option<()> {
        match (self, value) {
            (Self::Text(m), Value::Text(s)) if !s.is_empty() && s.len() <= 1024 => {
                m.entry(s).or_insert(0);
                Some(())
            }
            (Self::Number(m), Value::Number(n)) if n.is_finite() => {
                m.entry(n.to_string()).or_insert(0);
                Some(())
            }
            _ => None,
        }
    }
    fn map(&self) -> &BTreeMap<String, u32> {
        match self {
            Self::Text(m) | Self::Number(m) => m,
        }
    }
    fn assign(&mut self) {
        let m = match self {
            Self::Text(m) | Self::Number(m) => m,
        };
        for (i, v) in m.values_mut().enumerate() {
            *v = i as u32;
        }
    }
    fn index(&self, v: Value) -> Option<u32> {
        self.map().get(&v.to_string()).copied()
    }
}
#[derive(Debug)]
pub(super) struct NativePivot {
    report: SheetId,
    source_name: String,
    spec: PivotSpec,
    headers: Vec<String>,
    items: Vec<Items>,
    records: Vec<Vec<u32>>,
    output_rows: u32,
}
impl NativePivot {
    pub(super) fn prepare(book: &Workbook, p: &PivotSpec, report: SheetId) -> Option<Self> {
        let spec = book.pivot_spec(&p.name).ok()?;
        if !spec.layout.is_default()
            || spec.column_group.is_some()
            || spec.filter.is_some()
            || spec.aggregate != 0
            || spec.row_group == spec.value
            || spec.range.area() > MAX_CACHE_CELLS
            || spec.name.len() > 128
            || !spec
                .name
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            || !spec
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return None;
        }
        let source_name = book
            .sheets()
            .find(|(id, _, _)| *id == spec.sheet)?
            .1
            .to_owned();
        let start = spec.range.first();
        let end = spec.range.last();
        let mut fields = Vec::new();
        let mut headers = Vec::new();
        let mut names = BTreeSet::new();
        for col in start.col()..=end.col() {
            let Value::Text(header) = book.value(spec.sheet, Address::new(start.row(), col)?)
            else {
                return None;
            };
            if header.is_empty() || header.len() > 128 || !names.insert(header.to_ascii_lowercase())
            {
                return None;
            }
            let raw = book.input(spec.sheet, Address::new(start.row(), col)?);
            if raw.strip_prefix('\'').unwrap_or(raw) != header {
                // Native cache field names are plain worksheet headers.
                return None;
            }
            headers.push(header);
            let value = book.value(spec.sheet, Address::new(start.row() + 1, col)?);
            let items = match value {
                Value::Text(_) => Items::Text(BTreeMap::new()),
                Value::Number(_) => Items::Number(BTreeMap::new()),
                _ => return None,
            };
            fields.push(items);
        }
        if !matches!(fields[spec.row_group as usize], Items::Text(_))
            || !matches!(fields[spec.value as usize], Items::Number(_))
        {
            return None;
        }
        for row in start.row() + 1..=end.row() {
            for (offset, items) in fields.iter_mut().enumerate() {
                items.insert(
                    book.value(spec.sheet, Address::new(row, start.col() + offset as u32)?),
                )?;
            }
        }
        let groups = fields[spec.row_group as usize].map();
        // Excel-like case-insensitive groups cannot represent two differently
        // cased members without altering Cellweave's current grouping.
        if groups
            .keys()
            .map(|s| s.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != groups.len()
        {
            return None;
        }
        let output_rows = groups.len() as u32 + 2;
        for items in &mut fields {
            items.assign();
        }
        let mut records = Vec::new();
        for row in start.row() + 1..=end.row() {
            records.push(
                fields
                    .iter()
                    .enumerate()
                    .map(|(i, items)| {
                        items.index(
                            book.value(spec.sheet, Address::new(row, start.col() + i as u32)?),
                        )
                    })
                    .collect::<Option<Vec<_>>>()?,
            );
        }
        Some(Self {
            report,
            source_name,
            spec,
            headers,
            items: fields,
            records,
            output_rows,
        })
    }
    pub(super) fn report(&self) -> SheetId {
        self.report
    }
    pub(super) fn snapshot(&self, book: &Workbook) -> Result<Sheet> {
        let data = book
            .pivot_data(&self.spec.name)
            .map_err(|_| XlsxError::Workbook)?;
        let mut sheet = Sheet::default();
        let mut set = |r, c, v: &str| {
            sheet
                .set(Address::new(r, c).ok_or(XlsxError::Limit)?, v)
                .map_err(|_| XlsxError::Limit)
        };
        set(
            0,
            0,
            &format!("'{}", self.headers[self.spec.row_group as usize]),
        )?;
        set(
            0,
            1,
            &format!("'Sum of {}", self.headers[self.spec.value as usize]),
        )?;
        for (i, name) in data.rows.iter().enumerate() {
            set(i as u32 + 1, 0, &format!("'{name}"))?;
            set(
                i as u32 + 1,
                1,
                &data.row_totals[i].ok_or(XlsxError::Workbook)?.to_string(),
            )?;
        }
        set(self.output_rows - 1, 0, "'Grand Total")?;
        set(
            self.output_rows - 1,
            1,
            &data.grand_total.ok_or(XlsxError::Workbook)?.to_string(),
        )?;
        Ok(sheet)
    }
    pub(super) fn write(
        &self,
        (zip, total, types): (&mut ZipWriter<Cursor<Vec<u8>>>, &mut usize, &mut String),
        workbook_rels: &mut String,
        caches: &mut String,
        sheet_rels: &mut String,
        index: usize,
    ) -> Result<()> {
        let cache_type =
            "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
        let records_type =
            "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheRecords+xml";
        let table_type =
            "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
        let def_path = format!("xl/pivotCache/pivotCacheDefinition{index}.xml");
        let records_path = format!("xl/pivotCache/pivotCacheRecords{index}.xml");
        let table_path = format!("xl/pivotTables/pivotTable{index}.xml");
        for (path, kind) in [
            (&def_path, cache_type),
            (&records_path, records_type),
            (&table_path, table_type),
        ] {
            write!(
                types,
                r#"<Override PartName="/{path}" ContentType="{kind}"/>"#
            )
            .unwrap();
        }
        write!(workbook_rels,r#"<Relationship Id="pivotCache{index}" Type="{REL}/pivotCacheDefinition" Target="pivotCache/pivotCacheDefinition{index}.xml"/>"#).unwrap();
        write!(
            caches,
            r#"<pivotCache cacheId="{index}" r:id="pivotCache{index}"/>"#
        )
        .unwrap();
        write!(sheet_rels,r#"<Relationship Id="pivot{index}" Type="{REL}/pivotTable" Target="../pivotTables/pivotTable{index}.xml"/>"#).unwrap();
        let width = self.headers.len();
        let count = self.records.len();
        let source = super::sheet_options::range_text(self.spec.range);
        let sheet_name = xml_text(&self.source_name)?;
        let mut cache = format!(
            r#"<pivotCacheDefinition xmlns="{NS}" xmlns:r="{REL}" r:id="records" recordCount="{count}" createdVersion="3" refreshOnLoad="1"><cacheSource type="worksheet"><worksheetSource ref="{source}" sheet="{sheet_name}"/></cacheSource><cacheFields count="{width}">"#
        );
        for (header, items) in self.headers.iter().zip(&self.items) {
            let header = xml_text(header)?;
            let n = items.map().len();
            write!(cache, r#"<cacheField name="{header}" numFmtId="0">"#).unwrap();
            let (attr, tag) = match items {
                Items::Text(_) => ("", "s"),
                Items::Number(_) => (
                    r#" containsSemiMixedTypes="0" containsString="0" containsNumber="1""#,
                    "n",
                ),
            };
            write!(cache, r#"<sharedItems count="{n}"{attr}>"#).unwrap();
            for key in items.map().keys() {
                write!(cache, r#"<{tag} v="{}"/>"#, xml_text(key)?).unwrap();
            }
            cache.push_str("</sharedItems></cacheField>");
        }
        cache.push_str("</cacheFields></pivotCacheDefinition>");
        let mut records = format!(r#"<pivotCacheRecords xmlns="{NS}" count="{count}">"#);
        for row in &self.records {
            records.push_str("<r>");
            for item in row {
                write!(records, r#"<x v="{item}"/>"#).unwrap();
            }
            records.push_str("</r>");
        }
        records.push_str("</pivotCacheRecords>");
        let group = self.spec.row_group as usize;
        let value = self.spec.value as usize;
        let groups = self.items[group].map().len();
        let name = xml_text(&self.spec.name)?;
        let caption = xml_text(&format!("Sum of {}", self.headers[value]))?;
        let mut table = format!(
            r#"<pivotTableDefinition xmlns="{NS}" name="{name}" cacheId="{index}" dataCaption="Values" rowGrandTotals="1" colGrandTotals="1" compact="0" compactData="0" showHeaders="1"><location ref="A1:B{}" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/><pivotFields count="{width}">"#,
            self.output_rows
        );
        for i in 0..width {
            if i == group {
                write!(table,r#"<pivotField axis="axisRow" showAll="0" defaultSubtotal="0"><items count="{groups}">"#).unwrap();
                for member in 0..groups {
                    write!(table, r#"<item x="{member}"/>"#).unwrap();
                }
                table.push_str("</items></pivotField>");
            } else if i == value {
                table.push_str(r#"<pivotField dataField="1" showAll="0"/>"#);
            } else {
                table.push_str(r#"<pivotField showAll="0"/>"#);
            }
        }
        write!(table,r#"</pivotFields><rowFields count="1"><field x="{group}"/></rowFields><rowItems count="{}">"#,groups+1).unwrap();
        for member in 0..groups {
            write!(table, r#"<i><x v="{member}"/></i>"#).unwrap();
        }
        table.push_str(r#"<i t="grand"><x/></i></rowItems><colItems count="1"><i/></colItems>"#);
        write!(table,r#"<dataFields count="1"><dataField name="{caption}" fld="{value}" subtotal="sum" numFmtId="0"/></dataFields><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#).unwrap();
        add_part(zip, &def_path, &cache, total)?;
        add_part(zip, &records_path, &records, total)?;
        add_part(zip, &table_path, &table, total)?;
        add_part(
            zip,
            &format!("xl/pivotCache/_rels/pivotCacheDefinition{index}.xml.rels"),
            &format!(
                r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="records" Type="{REL}/pivotCacheRecords" Target="pivotCacheRecords{index}.xml"/></Relationships>"#
            ),
            total,
        )?;
        add_part(
            zip,
            &format!("xl/pivotTables/_rels/pivotTable{index}.xml.rels"),
            &format!(
                r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="cache" Type="{REL}/pivotCacheDefinition" Target="../pivotCache/pivotCacheDefinition{index}.xml"/></Relationships>"#
            ),
            total,
        )?;
        Ok(())
    }
}

use super::{Node, Package, charts};
use cellweave_core::CellRange;

pub(super) struct ImportedPivot {
    pub report: SheetId,
    pub location: CellRange,
    pub spec: PivotSpec,
    pub headers: Vec<String>,
}
fn number(node: &Node, key: &str) -> Result<u32> {
    node.attr(key)
        .ok_or(XlsxError::Xml)?
        .parse()
        .map_err(|_| XlsxError::Xml)
}
fn has_members(n: &Node, name: &str) -> bool {
    n.child(name).is_some_and(|v| !v.children.is_empty())
}
fn relationship_exists(package: &Package, path: &str) -> bool {
    let (base, file) = path.rsplit_once('/').unwrap_or(("", path));
    let rel = if base.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{base}/_rels/{file}.rels")
    };
    package.parts.contains_key(&rel)
}
fn simple_pivot(
    package: &Package,
    path: &str,
    report: SheetId,
    caches: &BTreeMap<u32, String>,
    sheets: &[(SheetId, String, String)],
) -> Result<ImportedPivot> {
    let node = package.xml(path)?;
    if node.name != "pivotTableDefinition" {
        return Err(XlsxError::Xml);
    }
    if [
        "colFields",
        "pageFields",
        "filters",
        "conditionalFormats",
        "calculatedItems",
    ]
    .iter()
    .any(|n| has_members(&node, n))
        || ["rowGrandTotals", "colGrandTotals"]
            .iter()
            .any(|key| matches!(node.attr(key), Some("0" | "false")))
    {
        return Err(XlsxError::Unsupported);
    }
    let cache = caches
        .get(&number(&node, "cacheId")?)
        .ok_or(XlsxError::Package)?;
    let relations = charts::rels(path, package)?;
    if !relations
        .values()
        .any(|(kind, target)| kind == &format!("{REL}/pivotCacheDefinition") && target == cache)
    {
        return Err(XlsxError::Package);
    }
    let definition = package.xml(cache)?;
    if definition.name != "pivotCacheDefinition" {
        return Err(XlsxError::Xml);
    }
    let source = definition.require("cacheSource")?;
    if source.attr("type") != Some("worksheet") {
        return Err(XlsxError::Unsupported);
    }
    let source = source.require("worksheetSource")?;
    let name = source.attr("sheet").ok_or(XlsxError::Unsupported)?;
    let sheet = sheets
        .iter()
        .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
        .ok_or(XlsxError::Workbook)?
        .0;
    let range = super::sheet_options::range(source.attr("ref").ok_or(XlsxError::Unsupported)?)?;
    if range.area() > MAX_CACHE_CELLS || range.first().row() == range.last().row() {
        return Err(XlsxError::Unsupported);
    }
    let width = (range.last().col() - range.first().col() + 1) as usize;
    let cache_fields = definition.require("cacheFields")?;
    let fields = cache_fields.named("cacheField").collect::<Vec<_>>();
    if fields.len() != width {
        return Err(XlsxError::Workbook);
    }
    let mut headers = Vec::new();
    let mut sizes = Vec::new();
    let mut kinds = Vec::new();
    for field in fields {
        if field.child("fieldGroup").is_some() || field.attr("formula").is_some() {
            return Err(XlsxError::Unsupported);
        }
        let name = field.attr("name").ok_or(XlsxError::Xml)?;
        if name.is_empty() || name.len() > 128 {
            return Err(XlsxError::Unsupported);
        }
        headers.push(name.to_owned());
        let items = field.require("sharedItems")?;
        if items.children.is_empty() {
            return Err(XlsxError::Unsupported);
        }
        let kind = items.children[0].name.as_str();
        if !matches!(kind, "s" | "n") || items.children.iter().any(|v| v.name != kind) {
            return Err(XlsxError::Unsupported);
        }
        for value in &items.children {
            let raw = value.attr("v").ok_or(XlsxError::Xml)?;
            if kind == "n" && raw.parse::<f64>().ok().is_none_or(|n| !n.is_finite()) {
                return Err(XlsxError::Workbook);
            }
            if raw.len() > 1024 {
                return Err(XlsxError::Limit);
            }
        }
        kinds.push(kind.to_owned());
        sizes.push(items.children.len());
    }
    let rows = node
        .require("rowFields")?
        .named("field")
        .collect::<Vec<_>>();
    let values = node
        .require("dataFields")?
        .named("dataField")
        .collect::<Vec<_>>();
    if rows.len() != 1
        || values.len() != 1
        || values[0].attr("subtotal").is_some_and(|v| v != "sum")
    {
        return Err(XlsxError::Unsupported);
    }
    let row_group = number(rows[0], "x")?;
    let value = number(values[0], "fld")?;
    if row_group == value || row_group as usize >= width || value as usize >= width {
        return Err(XlsxError::Workbook);
    }
    if kinds[row_group as usize] != "s" || kinds[value as usize] != "n" {
        return Err(XlsxError::Unsupported);
    }
    let pf = node
        .require("pivotFields")?
        .named("pivotField")
        .collect::<Vec<_>>();
    if pf.len() != width {
        return Err(XlsxError::Workbook);
    }
    if pf.iter().enumerate().any(|(i, f)| {
        f.attr("axis")
            .is_some_and(|v| i != row_group as usize || v != "axisRow")
            || f.child("items").is_some_and(|items| {
                items
                    .named("item")
                    .any(|item| matches!(item.attr("h"), Some("1" | "true")))
            })
    }) {
        return Err(XlsxError::Unsupported);
    }
    // Validate bounded cache records, but recompute the live report from source
    // cells, never from the possibly stale/corrupt cache values.
    let records_path = charts::relation(
        &definition,
        &charts::rels(cache, package)?,
        "pivotCacheRecords",
    )?
    .to_owned();
    let records = package.xml(&records_path)?;
    if records.name != "pivotCacheRecords" {
        return Err(XlsxError::Xml);
    }
    let count = number(&records, "count")? as usize;
    if count != records.children.len()
        || count
            .checked_mul(width)
            .is_none_or(|n| n > MAX_CACHE_CELLS as usize)
    {
        return Err(XlsxError::Limit);
    }
    for row in records.children {
        if row.name != "r" || row.children.len() != width {
            return Err(XlsxError::Workbook);
        }
        for (i, item) in row.children.iter().enumerate() {
            if item.name != "x" {
                return Err(XlsxError::Unsupported);
            }
            if number(item, "v")? as usize >= sizes[i] {
                return Err(XlsxError::Workbook);
            }
        }
    }
    let location = super::sheet_options::range(
        node.require("location")?
            .attr("ref")
            .ok_or(XlsxError::Xml)?,
    )?;
    if location.area() > MAX_CACHE_CELLS || (sheet == report && range.intersects(location)) {
        return Err(XlsxError::Unsupported);
    }
    let name = node.attr("name").ok_or(XlsxError::Xml)?.to_owned();
    Ok(ImportedPivot {
        report,
        location,
        headers,
        spec: PivotSpec {
            name,
            sheet,
            range,
            row_group,
            column_group: None,
            value,
            aggregate: 0,
            filter: None,
            layout: Default::default(),
            table: None,
        },
    })
}
pub(super) fn read(
    package: &Package,
    workbook: &Node,
    rels: &BTreeMap<String, (String, String)>,
    sheets: &[(SheetId, String, String)],
) -> Result<Vec<ImportedPivot>> {
    let mut caches = BTreeMap::new();
    if let Some(list) = workbook.child("pivotCaches") {
        for cache in list.named("pivotCache") {
            let id = number(cache, "cacheId")?;
            let target = charts::relation(cache, rels, "pivotCacheDefinition")?.to_owned();
            if caches.insert(id, target).is_some() {
                return Err(XlsxError::Package);
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (report, _, path) in sheets {
        if !relationship_exists(package, path) {
            continue;
        }
        let map = charts::rels(path, package)?;
        for (kind, target) in map.values() {
            if kind != &format!("{REL}/pivotTable") {
                continue;
            }
            if !seen.insert(target.clone()) {
                return Err(XlsxError::Package);
            }
            match simple_pivot(package, target, *report, &caches, sheets) {
                Ok(p) => out.push(p),
                Err(XlsxError::Unsupported) => {} // Keep the cached worksheet cells.
                Err(e) => return Err(e),
            }
            if out.len() > cellweave_core::MAX_PIVOTS {
                return Err(XlsxError::Limit);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Package, decode_xlsx, encode_xlsx};
    fn fixture() -> Workbook {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let a = |s| Address::parse(s).unwrap();
        for (pos, value) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "West"),
            ("B2", "12"),
            ("A3", "West"),
            ("B3", "40"),
            ("A4", "East"),
            ("B4", "19"),
        ] {
            b.set(id, a(pos), value).unwrap();
        }
        b.define_table("Orders", id, CellRange::new(a("A1"), a("B4")))
            .unwrap();
        b.define_pivot(PivotSpec {
            name: "Revenue".into(),
            sheet: id,
            range: CellRange::new(a("A1"), a("B4")),
            row_group: 0,
            column_group: None,
            value: 1,
            aggregate: 0,
            filter: None,
            layout: Default::default(),
            table: Some("Orders".into()),
        })
        .unwrap();
        b
    }
    fn rewrite(bytes: &[u8], part: &str, old: &str, new: &str) -> Vec<u8> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..archive.len() {
            use std::io::{Read, Write};
            let mut file = archive.by_index(i).unwrap();
            let name = file.name().unwrap().into_owned();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            if name == part {
                let text = String::from_utf8(content).unwrap();
                assert!(text.contains(old));
                content = text.replacen(old, new, 1).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(&content).unwrap();
        }
        out.finish().unwrap().into_inner()
    }
    #[test]
    fn native_pivot_cache_and_refresh_round_trip() {
        let b = fixture();
        let bytes = encode_xlsx(&b).unwrap();
        let package = Package::read(&bytes).unwrap();
        assert!(
            package
                .parts
                .contains_key("xl/pivotCache/pivotCacheRecords1.xml")
        );
        assert!(package.parts.contains_key("xl/pivotTables/pivotTable1.xml"));
        let mut restored = decode_xlsx(&bytes).unwrap();
        assert_eq!(
            restored.pivot_spec("Revenue").unwrap().table.as_deref(),
            Some("Orders")
        );
        let p = restored.pivot_data("Revenue").unwrap();
        assert_eq!(p.row_totals, [Some(19.), Some(52.)]);
        assert_eq!(p.grand_total, Some(71.));
        restored
            .set(1, Address::parse("B2").unwrap(), "20")
            .unwrap();
        let p = restored.pivot_data("Revenue").unwrap();
        assert_eq!(p.row_totals, [Some(19.), Some(60.)]);
        assert_eq!(p.grand_total, Some(79.));
        // Cache output on the report remains an ordinary snapshot in Cellweave;
        // the live pivot definition always queries its current worksheet source.
    }
    #[test]
    fn corrupt_cache_relationship_or_record_index_is_rejected() {
        let bytes = encode_xlsx(&fixture()).unwrap();
        for (part, old, new) in [
            (
                "xl/pivotTables/pivotTable1.xml",
                r#"cacheId="1""#,
                r#"cacheId="999""#,
            ),
            (
                "xl/pivotCache/pivotCacheRecords1.xml",
                r#"<x v="1"/>"#,
                r#"<x v="999"/>"#,
            ),
            (
                "xl/pivotCache/pivotCacheRecords1.xml",
                r#"count="3""#,
                r#"count="999""#,
            ),
            (
                "xl/pivotTables/_rels/pivotTable1.xml.rels",
                "../pivotCache/pivotCacheDefinition1.xml",
                "../../../../invalid.xml",
            ),
        ] {
            assert!(
                decode_xlsx(&rewrite(&bytes, part, old, new)).is_err(),
                "{part}"
            );
        }
        let unsupported = rewrite(
            &bytes,
            "xl/pivotTables/pivotTable1.xml",
            r#"subtotal="sum""#,
            r#"subtotal="count""#,
        );
        let b = decode_xlsx(&unsupported).unwrap();
        assert_eq!(b.pivots().count(), 0);
        assert_eq!(
            b.value(2, Address::parse("B4").unwrap()),
            Value::Number(71.)
        );
    }
    #[test]
    fn unsupported_source_shapes_are_not_exported_as_native() {
        for (pos, value) in [
            ("A1", "17"),
            ("A1", ""),
            ("A1", "=\"Region\""),
            ("A1", "amount"),
            ("A2", "12"),
            ("B2", "text"),
            ("B2", ""),
            ("A3", ""),
            ("B3", "text"),
            ("A3", "west"),
        ] {
            let mut b = fixture();
            b.set(1, Address::parse(pos).unwrap(), value).unwrap();
            let p = b.pivots().next().unwrap();
            assert!(NativePivot::prepare(&b, p, 2).is_none(), "{pos}={value}");
        }
        for (pos, value) in [("A1", "x".repeat(129)), ("A3", "x".repeat(1025))] {
            let mut b = fixture();
            b.set(1, Address::parse(pos).unwrap(), &value).unwrap();
            assert!(NativePivot::prepare(&b, b.pivots().next().unwrap(), 2).is_none());
        }
        for variant in 0..7 {
            let mut b = fixture();
            let mut p = b.pivot_spec("Revenue").unwrap();
            match variant {
                0 => p.column_group = Some(1),
                1 => p.filter = Some((0, "West".into())),
                2 => p.aggregate = 1,
                3 => p.value = 0,
                4 => p.name = "1Revenue".into(),
                5 => p.name = "Net Revenue".into(),
                _ => {
                    p.table = None;
                    p.range = CellRange::new(
                        Address::parse("A1").unwrap(),
                        Address::parse("B17000").unwrap(),
                    );
                }
            }
            b.define_pivot(p.clone()).unwrap();
            assert!(NativePivot::prepare(&b, &p, 2).is_none(), "{variant}");
        }
    }

    #[test]
    fn unsupported_and_malformed_native_shapes_keep_snapshot_or_reject() {
        let bytes = encode_xlsx(&fixture()).unwrap();
        let table = "xl/pivotTables/pivotTable1.xml";
        let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
        let records = "xl/pivotCache/pivotCacheRecords1.xml";
        for (part, old, new) in [
            (
                table,
                "</rowFields>",
                "</rowFields><colFields><field x=\"1\"/></colFields>",
            ),
            (table, "rowGrandTotals=\"1\"", "rowGrandTotals=\"0\""),
            (table, "<item x=\"0\"/>", "<item x=\"0\" h=\"1\"/>"),
            (table, "axis=\"axisRow\"", "axis=\"axisCol\""),
            (
                table,
                "<field x=\"0\"/>",
                "<field x=\"0\"/><field x=\"1\"/>",
            ),
            (
                table,
                "<dataFields count=\"1\">",
                "<dataFields count=\"2\"><dataField fld=\"1\"/>",
            ),
            (cache, "type=\"worksheet\"", "type=\"external\""),
            (cache, "ref=\"A1:B4\"", "ref=\"A1:B17000\""),
            (cache, "ref=\"A1:B4\"", "ref=\"A1:B1\""),
            (cache, "name=\"Region\"", "name=\"\""),
            (
                cache,
                "<cacheField name=\"Region\"",
                "<cacheField formula=\"A1\" name=\"Region\"",
            ),
            (cache, "<s v=\"East\"/>", "<n v=\"5\"/>"),
            (records, "<x v=\"1\"/>", "<n v=\"1\"/>"),
            (table, "ref=\"A1:B4\"", "ref=\"A1:B17000\""),
        ] {
            let result = decode_xlsx(&rewrite(&bytes, part, old, new)).unwrap();
            assert_eq!(result.pivots().count(), 0, "{old} -> {new}");
        }
        for (part, old, new) in [
            (table, "<field x=\"0\"/>", "<field x=\"2\"/>"),
            (table, "fld=\"1\"", "fld=\"0\""),
            (table, "fld=\"1\"", "fld=\"2\""),
            (cache, "ref=\"A1:B4\"", "ref=\"A1:C4\""),
            (cache, "<n v=\"12\"/>", "<n v=\"NaN\"/>"),
            (cache, "sheet=\"Sheet1\"", "sheet=\"Missing\""),
            (records, "<r>", "<r><x v=\"0\"/>"),
            (records, "<r>", "<q>"),
            (table, "<pivotField dataField=\"1\" showAll=\"0\"/>", ""),
        ] {
            assert!(
                decode_xlsx(&rewrite(&bytes, part, old, new)).is_err(),
                "{old} -> {new}"
            );
        }
    }
    #[test]
    fn multiple_native_pivots_and_literal_headers_round_trip() {
        let mut b = fixture();
        b.set(1, Address::parse("A1").unwrap(), "'Region").unwrap();
        let mut another = b.pivot_spec("Revenue").unwrap();
        another.name = "Revenue2".into();
        b.define_pivot(another).unwrap();
        let bytes = encode_xlsx(&b).unwrap();
        let restored = decode_xlsx(&bytes).unwrap();
        assert_eq!(restored.pivots().count(), 2);
        assert_eq!(
            restored.pivot_data("Revenue2").unwrap().grand_total,
            Some(71.)
        );

        let wrong_header = rewrite(
            &bytes,
            "xl/pivotCache/pivotCacheDefinition1.xml",
            "name=\"Region\"",
            "name=\"Stale\"",
        );
        let restored = decode_xlsx(&wrong_header).unwrap();
        assert_eq!(restored.pivots().count(), 1);
        assert!(restored.pivot_spec("Revenue").is_err());
    }
}
