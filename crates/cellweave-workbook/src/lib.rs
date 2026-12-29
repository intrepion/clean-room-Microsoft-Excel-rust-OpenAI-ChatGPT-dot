//! Portable workbook interchange (v1 single sheet, v2 named worksheets, v3 presentation).
use cellweave_core::{
    Address, Axis, CellRange, CellStyle, MAX_PRESENTATION_ITEMS, NamedRange, Sheet, SheetId,
    TableSpec, Workbook,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt};

pub const MAX_WORKBOOK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum WorkbookError {
    Limit,
    Format,
    Version,
    Address,
    Duplicate,
    Sheet,
}
impl fmt::Display for WorkbookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "Workbook exceeds size or cell limits",
            Self::Format => "Invalid workbook JSON",
            Self::Version => "Unsupported workbook version",
            Self::Address => "Invalid cell address",
            Self::Duplicate => "Duplicate cell address",
            Self::Sheet => "Invalid worksheet metadata",
        })
    }
}
impl std::error::Error for WorkbookError {}

#[derive(Deserialize)]
struct Input {
    version: u32,
    cells: Vec<(String, String)>,
}
#[derive(Serialize)]
struct Output<'a> {
    version: u32,
    title: &'static str,
    cells: Vec<(String, &'a str)>,
}

/// Parse a complete independent sheet before replacing any current document.
pub fn decode(json: &str) -> Result<Sheet, WorkbookError> {
    if json.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    let source: Input = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    if source.version != 1 {
        return Err(WorkbookError::Version);
    }
    decode_cells(source.cells)
}
fn decode_cells(cells: Vec<(String, String)>) -> Result<Sheet, WorkbookError> {
    if cells.len() > 100_000 {
        return Err(WorkbookError::Limit);
    }
    let mut sheet = Sheet::default();
    let mut seen = BTreeSet::new();
    for (key, value) in cells {
        let letters = key.bytes().take_while(u8::is_ascii_alphabetic).count();
        if !(1..=3).contains(&letters) || !(1..=7).contains(&(key.len() - letters)) {
            return Err(WorkbookError::Address);
        }
        let address = Address::parse(&key).ok_or(WorkbookError::Address)?;
        if !seen.insert(address) {
            return Err(WorkbookError::Duplicate);
        }
        sheet
            .set(address, &value)
            .map_err(|_| WorkbookError::Limit)?;
    }
    Ok(sheet)
}

pub fn encode(sheet: &Sheet) -> Result<String, WorkbookError> {
    if sheet.has_presentation() {
        return Err(WorkbookError::Version);
    }
    let out = serde_json::to_string(&Output {
        version: 1,
        title: "Workbook",
        cells: sheet.cells().map(|(a, v)| (a.to_string(), v)).collect(),
    })
    .map_err(|_| WorkbookError::Format)?;
    if out.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V2Input {
    version: u32,
    #[serde(default)]
    title: Option<String>,
    sheets: Vec<V2SheetInput>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V2SheetInput {
    id: SheetId,
    name: String,
    cells: Vec<(String, String)>,
}
#[derive(Serialize)]
struct V2Output<'a> {
    version: u32,
    title: &'static str,
    sheets: Vec<V2SheetOutput<'a>>,
}
#[derive(Serialize)]
struct V2SheetOutput<'a> {
    id: SheetId,
    name: &'a str,
    cells: Vec<(String, &'a str)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V3Input {
    version: u32,
    #[serde(default)]
    title: Option<String>,
    sheets: Vec<V3SheetInput>,
}
type AdvancedFilterRecord = (String, String, Vec<(u32, u8, String)>);
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PrintRecord {
    area: Option<(String, String)>,
    paper: u8,
    landscape: bool,
    margins: [u16; 4],
    gridlines: bool,
    row_breaks: Vec<u32>,
    column_breaks: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fit_width: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    header: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    footer: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    page_numbers: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repeat_rows: Option<(u32, u32)>,
}
impl From<&cellweave_core::PrintSettings> for PrintRecord {
    fn from(p: &cellweave_core::PrintSettings) -> Self {
        Self {
            area: p
                .area
                .map(|r| (r.first().to_string(), r.last().to_string())),
            paper: p.paper,
            landscape: p.landscape,
            margins: p.margins,
            gridlines: p.gridlines,
            row_breaks: p.row_breaks.clone(),
            column_breaks: p.column_breaks.clone(),
            scale: (p.scale != 100).then_some(p.scale),
            fit_width: p.fit_width,
            header: p.header.clone(),
            footer: p.footer.clone(),
            page_numbers: p.page_numbers,
            repeat_rows: p.repeat_rows,
        }
    }
}
impl PrintRecord {
    fn decode(self) -> Result<cellweave_core::PrintSettings, WorkbookError> {
        let area = self
            .area
            .map(|(a, b)| {
                Ok(cellweave_core::CellRange::new(
                    Address::parse(&a).ok_or(WorkbookError::Address)?,
                    Address::parse(&b).ok_or(WorkbookError::Address)?,
                ))
            })
            .transpose()?;
        let p = cellweave_core::PrintSettings {
            area,
            paper: self.paper,
            landscape: self.landscape,
            margins: self.margins,
            gridlines: self.gridlines,
            row_breaks: self.row_breaks,
            column_breaks: self.column_breaks,
            scale: self.scale.unwrap_or(100),
            fit_width: self.fit_width,
            header: self.header,
            footer: self.footer,
            page_numbers: self.page_numbers,
            repeat_rows: self.repeat_rows,
        };
        p.validate().map_err(|_| WorkbookError::Format)?;
        Ok(p)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AxisRecord {
    row_heights: Vec<(u32, u16)>,
    hidden_rows: Vec<u32>,
    hidden_columns: Vec<u32>,
    row_groups: Vec<(u32, u32, bool)>,
    column_groups: Vec<(u32, u32, bool)>,
}
impl AxisRecord {
    fn for_sheet(s: &Sheet) -> Option<Self> {
        let record = Self {
            row_heights: s.explicit_row_heights().collect(),
            hidden_rows: s.manual_hidden_axes(Axis::Row).collect(),
            hidden_columns: s.manual_hidden_axes(Axis::Column).collect(),
            row_groups: s
                .axis_groups(Axis::Row)
                .map(|g| (g.first, g.last, g.collapsed))
                .collect(),
            column_groups: s
                .axis_groups(Axis::Column)
                .map(|g| (g.first, g.last, g.collapsed))
                .collect(),
        };
        (!(record.row_heights.is_empty()
            && record.hidden_rows.is_empty()
            && record.hidden_columns.is_empty()
            && record.row_groups.is_empty()
            && record.column_groups.is_empty()))
        .then_some(record)
    }
    fn apply(self, s: &mut Sheet) -> Result<(), WorkbookError> {
        let mut seen = BTreeSet::new();
        for (row, height) in self.row_heights {
            if !seen.insert(row) {
                return Err(WorkbookError::Duplicate);
            }
            s.set_row_heights(row, row, Some(height))
                .map_err(|_| WorkbookError::Format)?;
        }
        for (axis, hidden, groups) in [
            (Axis::Row, self.hidden_rows, self.row_groups),
            (Axis::Column, self.hidden_columns, self.column_groups),
        ] {
            seen.clear();
            for i in hidden {
                if !seen.insert(i) {
                    return Err(WorkbookError::Duplicate);
                }
                s.set_hidden_axes(axis, i, i, true)
                    .map_err(|_| WorkbookError::Format)?;
            }
            let mut ranges = BTreeSet::new();
            for (first, last, collapsed) in groups {
                if !ranges.insert((first, last)) {
                    return Err(WorkbookError::Duplicate);
                }
                s.set_axis_group(axis, first, last, Some(collapsed))
                    .map_err(|_| WorkbookError::Format)?;
            }
        }
        Ok(())
    }
}
type RichConditionRecord = (String, String, u8, String, f64, f64, u32, u32);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V3SheetInput {
    id: SheetId,
    name: String,
    cells: Vec<(String, String)>,
    styles: Vec<(String, [u32; 7])>,
    widths: Vec<(u32, u16)>,
    #[serde(default)]
    axes: Option<AxisRecord>,
    #[serde(default)]
    conditions: Vec<(String, String, u8, f64, u32)>,
    #[serde(default)]
    rich_conditions: Vec<RichConditionRecord>,
    #[serde(default)]
    merges: Vec<(String, String)>,
    #[serde(default)]
    validations: Vec<(String, String, Vec<String>)>,
    #[serde(default)]
    numeric_validations: Vec<(String, String, u8, f64, f64)>,
    #[serde(default)]
    filter: Option<(String, String, u32, String)>,
    #[serde(default)]
    advanced_filter: Option<AdvancedFilterRecord>,
    #[serde(default)]
    print: Option<PrintRecord>,
    #[serde(default)]
    frozen: (u32, u32),
    #[serde(default)]
    charts: Vec<(String, String, u8, String)>,
    #[serde(default)]
    annotations: Vec<(String, String, String)>,
    #[serde(default)]
    protected: bool,
}
#[derive(Serialize)]
struct V3Output<'a> {
    version: u32,
    title: &'static str,
    sheets: Vec<V3SheetOutput<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    names: Vec<NameRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tables: Vec<TableRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pivots: Vec<PivotRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V4Input {
    version: u32,
    #[serde(default)]
    title: Option<String>,
    sheets: Vec<V3SheetInput>,
    #[serde(default)]
    names: Vec<NameRecord>,
    #[serde(default)]
    tables: Vec<TableRecord>,
    #[serde(default)]
    pivots: Vec<PivotRecord>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PivotLayoutRecord {
    additional_rows: Vec<u32>,
    additional_columns: Vec<u32>,
    subtotals: bool,
    slicers: Vec<(u32, Vec<String>)>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PivotRecord {
    name: String,
    sheet: SheetId,
    first: String,
    last: String,
    row_group: u32,
    column_group: Option<u32>,
    value: u32,
    aggregate: u8,
    filter: Option<(u32, String)>,
    table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<PivotLayoutRecord>,
}
impl From<&cellweave_core::PivotSpec> for PivotRecord {
    fn from(p: &cellweave_core::PivotSpec) -> Self {
        Self {
            name: p.name.clone(),
            sheet: p.sheet,
            first: p.range.first().to_string(),
            last: p.range.last().to_string(),
            row_group: p.row_group,
            column_group: p.column_group,
            value: p.value,
            aggregate: p.aggregate,
            filter: p.filter.clone(),
            table: p.table.clone(),
            layout: (!p.layout.is_default()).then(|| PivotLayoutRecord {
                additional_rows: p.layout.additional_rows.clone(),
                additional_columns: p.layout.additional_columns.clone(),
                subtotals: p.layout.subtotals,
                slicers: p.layout.slicers.clone(),
            }),
        }
    }
}
impl PivotRecord {
    fn decode(self) -> Result<cellweave_core::PivotSpec, WorkbookError> {
        Ok(cellweave_core::PivotSpec {
            name: self.name,
            sheet: self.sheet,
            range: CellRange::new(
                Address::parse(&self.first).ok_or(WorkbookError::Address)?,
                Address::parse(&self.last).ok_or(WorkbookError::Address)?,
            ),
            row_group: self.row_group,
            column_group: self.column_group,
            value: self.value,
            aggregate: self.aggregate,
            filter: self.filter,
            layout: self
                .layout
                .map_or_else(Default::default, |p| cellweave_core::PivotLayout {
                    additional_rows: p.additional_rows,
                    additional_columns: p.additional_columns,
                    subtotals: p.subtotals,
                    slicers: p.slicers,
                }),
            table: self.table,
        })
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TableRecord {
    name: String,
    sheet: SheetId,
    first: String,
    last: String,
    #[serde(default)]
    totals: bool,
}
impl TableRecord {
    fn decode(self) -> Result<TableSpec, WorkbookError> {
        Ok(TableSpec {
            name: self.name,
            sheet: self.sheet,
            totals: self.totals,
            range: CellRange::new(
                Address::parse(&self.first).ok_or(WorkbookError::Address)?,
                Address::parse(&self.last).ok_or(WorkbookError::Address)?,
            ),
        })
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NameRecord {
    name: String,
    scope: Option<SheetId>,
    sheet: SheetId,
    first: String,
    last: String,
}
impl NameRecord {
    fn decode(self) -> Result<NamedRange, WorkbookError> {
        Ok(NamedRange {
            name: self.name,
            scope: self.scope,
            sheet: self.sheet,
            range: CellRange::new(
                Address::parse(&self.first).ok_or(WorkbookError::Address)?,
                Address::parse(&self.last).ok_or(WorkbookError::Address)?,
            ),
        })
    }
}
fn decode_v4(json: &str) -> Result<Workbook, WorkbookError> {
    let doc: V4Input = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    debug_assert!(matches!(doc.version, 4..=7));
    if doc.version < 7
        && (doc.pivots.iter().any(|p| p.layout.is_some())
            || doc.sheets.iter().any(|s| s.charts.iter().any(|c| c.2 > 7)))
    {
        return Err(WorkbookError::Version);
    }
    if doc.version < 6
        && doc
            .sheets
            .iter()
            .any(|s| s.protected || !s.annotations.is_empty())
    {
        return Err(WorkbookError::Version);
    }
    if doc.version == 4
        && doc.sheets.iter().any(|s| {
            s.axes.is_some() || !s.numeric_validations.is_empty() || !s.rich_conditions.is_empty()
        })
    {
        return Err(WorkbookError::Version);
    }
    let _ = doc.title;
    if doc.sheets.is_empty()
        || doc.sheets.len() > cellweave_core::MAX_SHEETS
        || doc.names.len() > cellweave_core::MAX_NAMES
        || doc.tables.len() > cellweave_core::MAX_TABLES
        || doc.pivots.len() > cellweave_core::MAX_PIVOTS
    {
        return Err(WorkbookError::Limit);
    }
    let sheets = doc
        .sheets
        .into_iter()
        .map(decode_presentation)
        .collect::<Result<Vec<_>, _>>()?;
    let names = doc
        .names
        .into_iter()
        .map(NameRecord::decode)
        .collect::<Result<Vec<_>, _>>()?;
    let tables = doc
        .tables
        .into_iter()
        .map(TableRecord::decode)
        .collect::<Result<Vec<_>, _>>()?;
    let pivots = doc
        .pivots
        .into_iter()
        .map(PivotRecord::decode)
        .collect::<Result<Vec<_>, _>>()?;
    Workbook::from_sheets_with_analytics(sheets, names, tables, pivots).map_err(|e| match e {
        cellweave_core::WorkbookEditError::Limit => WorkbookError::Limit,
        _ => WorkbookError::Sheet,
    })
}
#[derive(Serialize)]
struct V3SheetOutput<'a> {
    id: SheetId,
    name: &'a str,
    cells: Vec<(String, &'a str)>,
    styles: Vec<(String, [u32; 7])>,
    widths: Vec<(u32, u16)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    axes: Option<AxisRecord>,
    conditions: Vec<(String, String, u8, f64, u32)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rich_conditions: Vec<RichConditionRecord>,
    merges: Vec<(String, String)>,
    validations: Vec<(String, String, Vec<String>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    numeric_validations: Vec<(String, String, u8, f64, f64)>,
    filter: Option<(String, String, u32, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    advanced_filter: Option<AdvancedFilterRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    print: Option<PrintRecord>,
    frozen: (u32, u32),
    charts: Vec<(String, String, u8, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<(String, String, String)>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    protected: bool,
}
fn decode_presentation(source: V3SheetInput) -> Result<(SheetId, String, Sheet), WorkbookError> {
    if source.styles.len()
        + source.widths.len()
        + source.conditions.len()
        + source.rich_conditions.len()
        + source.merges.len()
        + source.validations.len()
        + source.numeric_validations.len()
        + usize::from(source.filter.is_some() || source.advanced_filter.is_some())
        + usize::from(source.frozen != (0, 0))
        + usize::from(source.print.is_some())
        + source.charts.len()
        + source.annotations.len()
        + usize::from(source.protected)
        > MAX_PRESENTATION_ITEMS
    {
        return Err(WorkbookError::Limit);
    }
    let mut sheet = decode_cells(source.cells)?;
    let mut seen = BTreeSet::new();
    for (key, style) in source.styles {
        let address = Address::parse(&key).ok_or(WorkbookError::Address)?;
        if !seen.insert(address) {
            return Err(WorkbookError::Duplicate);
        }
        let style = CellStyle::from_words(style).ok_or(WorkbookError::Format)?;
        sheet
            .set_style(address, style)
            .map_err(|_| WorkbookError::Limit)?;
    }
    let mut seen_widths = BTreeSet::new();
    for (column, width) in source.widths {
        if !seen_widths.insert(column) {
            return Err(WorkbookError::Duplicate);
        }
        sheet
            .set_column_width(column, width)
            .map_err(|_| WorkbookError::Format)?;
    }
    for (first, last, comparison, threshold, color) in source.conditions {
        let first = Address::parse(&first).ok_or(WorkbookError::Address)?;
        let last = Address::parse(&last).ok_or(WorkbookError::Address)?;
        let rule = cellweave_core::ConditionalRule::new(first, last, comparison, threshold, color)
            .ok_or(WorkbookError::Format)?;
        sheet
            .add_conditional_rule(rule)
            .map_err(|_| WorkbookError::Limit)?;
    }
    for (a, b, kind, text, min, max, low, high) in source.rich_conditions {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let rule = cellweave_core::RichCondition::new(
            CellRange::new(a, b),
            kind,
            text,
            min,
            max,
            low,
            high,
        )
        .ok_or(WorkbookError::Format)?;
        sheet
            .add_rich_condition(rule)
            .map_err(|_| WorkbookError::Limit)?;
    }
    for (a, b) in source.merges {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        sheet
            .add_merged_range(cellweave_core::CellRange::new(a, b))
            .map_err(|_| WorkbookError::Format)?;
    }
    for (a, b, choices) in source.validations {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let rule =
            cellweave_core::ValidationRule::new(cellweave_core::CellRange::new(a, b), choices)
                .ok_or(WorkbookError::Format)?;
        sheet
            .add_validation(rule)
            .map_err(|_| WorkbookError::Format)?;
    }
    for (a, b, kind, min, max) in source.numeric_validations {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let rule = cellweave_core::ValidationRule::numeric(CellRange::new(a, b), kind, min, max)
            .ok_or(WorkbookError::Format)?;
        sheet
            .add_validation(rule)
            .map_err(|_| WorkbookError::Format)?;
    }
    if let Some((a, b, clauses)) = source.advanced_filter {
        if source.filter.is_some() {
            return Err(WorkbookError::Format);
        }
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let rule =
            cellweave_core::FilterRule::advanced(cellweave_core::CellRange::new(a, b), clauses)
                .ok_or(WorkbookError::Format)?;
        sheet
            .set_filter(Some(rule))
            .map_err(|_| WorkbookError::Format)?;
    }
    if let Some((a, b, column, query)) = source.filter {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let rule =
            cellweave_core::FilterRule::new(cellweave_core::CellRange::new(a, b), column, query)
                .ok_or(WorkbookError::Format)?;
        sheet
            .set_filter(Some(rule))
            .map_err(|_| WorkbookError::Format)?;
    }
    if let Some(p) = source.print {
        sheet
            .set_print_settings(Some(p.decode()?))
            .map_err(|_| WorkbookError::Format)?;
    }
    sheet
        .set_frozen(source.frozen.0, source.frozen.1)
        .map_err(|_| WorkbookError::Format)?;
    for (a, b, kind, title) in source.charts {
        let a = Address::parse(&a).ok_or(WorkbookError::Address)?;
        let b = Address::parse(&b).ok_or(WorkbookError::Address)?;
        let chart =
            cellweave_core::ChartSpec::new(cellweave_core::CellRange::new(a, b), kind, title)
                .ok_or(WorkbookError::Format)?;
        sheet.add_chart(chart).map_err(|_| WorkbookError::Limit)?;
    }
    if let Some(axes) = source.axes {
        axes.apply(&mut sheet)?;
    }
    let mut seen_annotations = BTreeSet::new();
    for (key, note, link) in source.annotations {
        let address = Address::parse(&key).ok_or(WorkbookError::Address)?;
        if !seen_annotations.insert(address) {
            return Err(WorkbookError::Duplicate);
        }
        let annotation =
            cellweave_core::CellAnnotation::new(&note, &link).ok_or(WorkbookError::Format)?;
        sheet
            .annotate(address, annotation)
            .map_err(|_| WorkbookError::Limit)?;
    }
    sheet.set_protected(source.protected);
    Ok((source.id, source.name, sheet))
}
fn decode_v3(json: &str) -> Result<Workbook, WorkbookError> {
    let document: V3Input = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    debug_assert_eq!(document.version, 3);
    if document.sheets.iter().any(|s| {
        s.axes.is_some()
            || !s.numeric_validations.is_empty()
            || !s.rich_conditions.is_empty()
            || s.protected
            || !s.annotations.is_empty()
            || s.charts.iter().any(|c| c.2 > 7)
    }) {
        return Err(WorkbookError::Version);
    }
    let _ = document.title;
    if document.sheets.is_empty() || document.sheets.len() > cellweave_core::MAX_SHEETS {
        return Err(WorkbookError::Limit);
    }
    let sheets = document
        .sheets
        .into_iter()
        .map(decode_presentation)
        .collect::<Result<Vec<_>, _>>()?;
    Workbook::from_sheets(sheets).map_err(|e| match e {
        cellweave_core::WorkbookEditError::Limit => WorkbookError::Limit,
        _ => WorkbookError::Sheet,
    })
}
fn encode_v3(book: &Workbook) -> Result<String, WorkbookError> {
    serde_json::to_string(&V3Output {
        version: if book.pivots().any(|p| !p.layout.is_default())
            || book
                .sheets()
                .any(|(_, _, s)| s.charts().any(|c| c.kind() > 7))
        {
            7
        } else if book
            .sheets()
            .any(|(_, _, s)| s.protected() || s.annotations().next().is_some())
        {
            6
        } else if book.sheets().any(|(_, _, s)| {
            AxisRecord::for_sheet(s).is_some()
                || s.validations().any(|r| r.numeric_bounds().is_some())
                || s.rich_conditions().next().is_some()
        }) {
            5
        } else if book.named_ranges().next().is_some()
            || book.tables().next().is_some()
            || book.pivots().next().is_some()
            || book.sheets().any(|(_, _, s)| {
                s.print_settings().is_some()
                    || s.filter()
                        .is_some_and(|f| f.clauses().len() != 1 || f.clauses()[0].1 != 0)
            })
        {
            4
        } else {
            3
        },
        title: "Workbook",
        pivots: book.pivots().map(PivotRecord::from).collect(),
        tables: book
            .tables()
            .map(|t| TableRecord {
                totals: t.totals,
                name: t.name.clone(),
                sheet: t.sheet,
                first: t.range.first().to_string(),
                last: t.range.last().to_string(),
            })
            .collect(),
        names: book
            .named_ranges()
            .map(|n| NameRecord {
                name: n.name.clone(),
                scope: n.scope,
                sheet: n.sheet,
                first: n.range.first().to_string(),
                last: n.range.last().to_string(),
            })
            .collect(),
        sheets: book
            .sheets()
            .map(|(id, name, sheet)| V3SheetOutput {
                id,
                name,
                protected: sheet.protected(),
                annotations: sheet
                    .annotations()
                    .map(|(a, n)| (a.to_string(), n.note().into(), n.link().into()))
                    .collect(),
                cells: sheet.cells().map(|(a, v)| (a.to_string(), v)).collect(),
                styles: sheet
                    .styles()
                    .map(|(a, s)| (a.to_string(), s.words()))
                    .collect(),
                widths: sheet.column_widths().collect(),
                axes: AxisRecord::for_sheet(sheet),
                conditions: sheet
                    .conditional_rules()
                    .map(|r| {
                        let (a, b, c, t, bg) = r.parts();
                        (a.to_string(), b.to_string(), c, t, bg)
                    })
                    .collect(),
                rich_conditions: sheet
                    .rich_conditions()
                    .map(|rule| {
                        let r = rule.range();
                        let (kind, text, min, max, low, high) = rule.parts();
                        (
                            r.first().to_string(),
                            r.last().to_string(),
                            kind,
                            text.to_owned(),
                            min,
                            max,
                            low,
                            high,
                        )
                    })
                    .collect(),
                merges: sheet
                    .merged_ranges()
                    .map(|range| (range.first().to_string(), range.last().to_string()))
                    .collect(),
                validations: sheet
                    .validations()
                    .filter(|r| r.numeric_bounds().is_none())
                    .map(|rule| {
                        let r = rule.range();
                        (
                            r.first().to_string(),
                            r.last().to_string(),
                            rule.choices().to_vec(),
                        )
                    })
                    .collect(),
                numeric_validations: sheet
                    .validations()
                    .filter_map(|rule| {
                        let (kind, min, max) = rule.numeric_bounds()?;
                        let r = rule.range();
                        Some((r.first().to_string(), r.last().to_string(), kind, min, max))
                    })
                    .collect(),
                filter: sheet
                    .filter()
                    .filter(|f| f.clauses().len() == 1 && f.clauses()[0].1 == 0)
                    .map(|rule| {
                        let r = rule.range();
                        (
                            r.first().to_string(),
                            r.last().to_string(),
                            rule.column(),
                            rule.query().to_owned(),
                        )
                    }),
                advanced_filter: sheet
                    .filter()
                    .filter(|f| f.clauses().len() != 1 || f.clauses()[0].1 != 0)
                    .map(|f| {
                        (
                            f.range().first().to_string(),
                            f.range().last().to_string(),
                            f.clauses().to_vec(),
                        )
                    }),
                print: sheet.print_settings().map(PrintRecord::from),
                frozen: sheet.frozen(),
                charts: sheet
                    .charts()
                    .map(|c| {
                        let r = c.range();
                        (
                            r.first().to_string(),
                            r.last().to_string(),
                            c.kind(),
                            c.title().to_owned(),
                        )
                    })
                    .collect(),
            })
            .collect(),
    })
    .map_err(|_| WorkbookError::Format)
}
#[derive(Deserialize)]
struct Version {
    version: u32,
}
/// Parse fully before a host replaces its active workbook. Never silently discard
/// worksheets when opening a newer document in a legacy single-sheet client.
pub fn decode_workbook(json: &str) -> Result<Workbook, WorkbookError> {
    if json.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    let header: Version = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    match header.version {
        1 => decode(json).map(Workbook::from_sheet),
        2 => {
            let document: V2Input =
                serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
            debug_assert_eq!(document.version, 2);
            let _ = document.title;
            if document.sheets.is_empty() || document.sheets.len() > cellweave_core::MAX_SHEETS {
                return Err(WorkbookError::Limit);
            }
            let sheets = document
                .sheets
                .into_iter()
                .map(|s| Ok((s.id, s.name, decode_cells(s.cells)?)))
                .collect::<Result<Vec<_>, WorkbookError>>()?;
            Workbook::from_sheets(sheets).map_err(|e| match e {
                cellweave_core::WorkbookEditError::Limit => WorkbookError::Limit,
                _ => WorkbookError::Sheet,
            })
        }
        3 => decode_v3(json),
        4..=7 => decode_v4(json),
        _ => Err(WorkbookError::Version),
    }
}
pub fn encode_workbook(book: &Workbook) -> Result<String, WorkbookError> {
    let out = if book.named_ranges().next().is_some()
        || book.tables().next().is_some()
        || book.pivots().next().is_some()
        || book.sheets().any(|(_, _, s)| s.has_presentation())
    {
        encode_v3(book)?
    } else {
        serde_json::to_string(&V2Output {
            version: 2,
            title: "Workbook",
            sheets: book
                .sheets()
                .map(|(id, name, sheet)| V2SheetOutput {
                    id,
                    name,
                    cells: sheet.cells().map(|(a, v)| (a.to_string(), v)).collect(),
                })
                .collect(),
        })
        .map_err(|_| WorkbookError::Format)?
    };
    if out.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shipped_web_fixture_preserves_inputs() {
        let mut sheet = decode(include_str!("../../../fixtures/v1-workbook.json")).unwrap();
        let a = Address::parse("C1").unwrap();
        assert_eq!(sheet.input(a), "=B1*2");
        assert_eq!(sheet.value(a).to_string(), "12");
        sheet.set(Address::parse("B1").unwrap(), "7").unwrap();
        let reopened = decode(&encode(&sheet).unwrap()).unwrap();
        assert_eq!(reopened.value(a).to_string(), "14");
        assert_eq!(
            reopened.input(Address::parse("XFD1048576").unwrap()),
            "遠い\ncell"
        );
    }
    #[test]
    fn malformed_documents() {
        for (json, expected) in [
            ("{}", WorkbookError::Format),
            (
                r#"{"version":1,"cells":[["A00000001","x"]]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":1,"cells":[["AAAA1","x"]]}"#,
                WorkbookError::Address,
            ),
            (r#"{"version":2,"cells":[]}"#, WorkbookError::Version),
            (
                r#"{"version":1,"cells":[["A0","x"]]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":1,"cells":[["A1","x"],["a01","y"]]}"#,
                WorkbookError::Duplicate,
            ),
        ] {
            assert_eq!(decode(json).err(), Some(expected));
        }
        assert_eq!(
            decode(&" ".repeat(MAX_WORKBOOK_BYTES + 1)).err(),
            Some(WorkbookError::Limit)
        );
        let oversized = format!(
            r#"{{"version":1,"cells":[["A1","{}"]]}}"#,
            "x".repeat(16_385)
        );
        assert_eq!(decode(&oversized).err(), Some(WorkbookError::Limit));
        assert_eq!(
            decode(&encode(&Sheet::default()).unwrap()).unwrap().len(),
            0
        );
    }
}

#[cfg(test)]
mod v2_tests {
    use super::*;
    #[test]
    fn migration_and_roundtrip() {
        let mut book = decode_workbook(include_str!("../../../fixtures/v1-workbook.json")).unwrap();
        let first = book.first_sheet();
        let data = book.add_sheet("Sales data").unwrap();
        let a = Address::parse("A1").unwrap();
        book.set(data, a, "7").unwrap();
        book.set(first, a, "='Sales data'!A1*3").unwrap();
        let raw = encode_workbook(&book).unwrap();
        assert!(decode(&raw).is_err());
        let copy = decode_workbook(&raw).unwrap();
        assert_eq!(copy.value(first, a).to_string(), "21");
        assert_eq!(copy.input(first, a), "='Sales data'!A1*3");
        assert_eq!(
            copy.sheets().map(|(id, n, _)| (id, n)).collect::<Vec<_>>(),
            vec![(first, "Sheet1"), (data, "Sales data")]
        );
        assert!(!copy.can_undo());
        assert_eq!(encode_workbook(&copy).unwrap(), raw);
    }
    #[test]
    fn reject_corrupt_v2() {
        for raw in [
            r#"{"version":2,"sheets":[]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[]},{"id":1,"name":"B","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[]},{"id":2,"name":"a","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[["A1","1"],["a01","2"]]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[["A0","1"]]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[],"unknown":1}]}"#,
            r#"{"version":3,"sheets":[]}"#,
            "{}",
        ] {
            assert!(decode_workbook(raw).is_err(), "{raw}");
        }
        assert!(decode_workbook(&" ".repeat(MAX_WORKBOOK_BYTES + 1)).is_err());
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;
    #[test]
    fn expanded_json_and_sheet_count_limits() {
        let mut sheet = Sheet::default();
        for row in 0..64 {
            sheet
                .set(Address::new(row, 0).unwrap(), &"\0".repeat(16384))
                .unwrap();
        }
        let book =
            Workbook::from_sheets(vec![(1, "A".into(), sheet.clone()), (2, "B".into(), sheet)])
                .unwrap();
        assert_eq!(encode_workbook(&book), Err(WorkbookError::Limit));
        let raw = format!(
            "{{\"version\":2,\"sheets\":[{}]}}",
            (0..33)
                .map(|i| format!("{{\"id\":{},\"name\":\"S{}\",\"cells\":[]}}", i + 1, i))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(decode_workbook(&raw).err(), Some(WorkbookError::Limit));
        let raw = format!(
            "{{\"version\":1,\"cells\":[{}]}}",
            vec!["[\"A1\",\"x\"]"; 100001].join(",")
        );
        assert_eq!(decode(&raw).err(), Some(WorkbookError::Limit));
    }
}

#[cfg(test)]
mod v3_tests {
    use super::*;
    #[test]
    fn presentation_v3_roundtrip_and_legacy_rejection() {
        let a = Address::parse("A1").unwrap();
        let mut book = Workbook::default();
        let id = book.first_sheet();
        assert!(encode_workbook(&book).unwrap().contains("\"version\":2"));
        book.set(id, a, "=2*8").unwrap();
        book.format_range(id, a, a, 6, 2).unwrap();
        book.resize_column(id, 0, 220).unwrap();
        let second = book.add_sheet("Demo").unwrap();
        book.format_range(second, a, a, 8, 1).unwrap();
        let encoded = encode_workbook(&book).unwrap();
        assert!(encoded.contains("\"version\":3"));
        let loaded = decode_workbook(&encoded).unwrap();
        assert_eq!(loaded.sheet(id).unwrap().column_width(0), 220);
        assert_eq!(
            loaded
                .sheet(id)
                .unwrap()
                .style(a)
                .display(&loaded.value(id, a)),
            "$16.00"
        );
        assert_eq!(loaded.sheet(second).unwrap().style(a).words()[0], 1);
        assert_eq!(encode_workbook(&loaded).unwrap(), encoded);
        assert_eq!(decode(&encoded).err(), Some(WorkbookError::Format)); // v3 has no top-level cells
        assert_eq!(
            encode(loaded.sheet(id).unwrap()).err(),
            Some(WorkbookError::Version)
        );
    }
    #[test]
    fn v3_metadata_rejected_atomically() {
        let good =
            r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[],"widths":[]}]}"#;
        assert!(decode_workbook(good).is_ok());
        let bad = [
            ("{}", WorkbookError::Format),
            (r#"{"version":3,"sheets":[]}"#, WorkbookError::Limit),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"","cells":[],"styles":[],"widths":[]}]}"#,
                WorkbookError::Sheet,
            ),
            (
                r#"{"version":3,"sheets":[{"id":0,"name":"A","cells":[],"styles":[],"widths":[]}]}"#,
                WorkbookError::Limit,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[["Z0","x"]],"styles":[],"widths":[]}]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[["Z0",[0,0,14,0,0,0,0]]],"widths":[]}]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[["A1",[0,0,14,0,0,0,0]],["a1",[0,0,14,0,0,0,0]]],"widths":[]}]}"#,
                WorkbookError::Duplicate,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[["A1",[0,0,99,0,0,0,0]]],"widths":[]}]}"#,
                WorkbookError::Format,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[],"widths":[[0,120],[0,140]]}]}"#,
                WorkbookError::Duplicate,
            ),
            (
                r#"{"version":3,"sheets":[{"id":1,"name":"A","cells":[],"styles":[],"widths":[[16384,120]]}]}"#,
                WorkbookError::Format,
            ),
        ];
        for (text, error) in bad {
            assert_eq!(decode_workbook(text).err(), Some(error), "{text}");
        }
        let oversized = good.replace(
            "\"styles\":[]",
            &format!(
                "\"styles\":[{}]",
                vec![r#"["A1",[0,0,14,0,0,0,0]]"#; MAX_PRESENTATION_ITEMS + 1].join(",")
            ),
        );
        assert_eq!(
            decode_workbook(&oversized).err(),
            Some(WorkbookError::Limit)
        );
    }
}

#[cfg(test)]
mod conditional_codec {
    use super::*;
    #[test]
    fn conditional_rules_roundtrip_and_reject_bad_fields() {
        let a = Address::parse("A1").unwrap();
        let b = Address::parse("B2").unwrap();
        let mut book = Workbook::default();
        let id = book.first_sheet();
        book.conditional_rule(
            id,
            cellweave_core::ConditionalRule::new(a, b, 0, 4., 0xffff00).unwrap(),
        )
        .unwrap();
        let data = encode_workbook(&book).unwrap();
        let loaded = decode_workbook(&data).unwrap();
        assert_eq!(
            loaded
                .sheet(id)
                .unwrap()
                .conditional_rules()
                .next()
                .unwrap()
                .parts(),
            (a, b, 0, 4., 0xffff00)
        );
        for (bad, error) in [
            ("[\"Z0\",\"B2\",0,4.0,16776960]", WorkbookError::Address),
            ("[\"A1\",\"Z0\",0,4.0,16776960]", WorkbookError::Address),
            ("[\"A1\",\"B2\",8,4.0,16776960]", WorkbookError::Format),
        ] {
            let invalid = data.replace("[\"A1\",\"B2\",0,4.0,16776960]", bad);
            assert_eq!(decode_workbook(&invalid).err(), Some(error), "{invalid}");
        }
        let too_many = data.replace(
            "[[\"A1\",\"B2\",0,4.0,16776960]]",
            &format!(
                "[{}]",
                vec!["[\"A1\",\"B2\",0,4.0,16776960]"; 257].join(",")
            ),
        );
        assert_eq!(decode_workbook(&too_many).err(), Some(WorkbookError::Limit));
    }
}

#[cfg(test)]
mod merge_codec {
    use super::*;
    #[test]
    fn merged_range_roundtrip_and_validation() {
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let a = Address::parse("A1").unwrap();
        let b = Address::parse("B2").unwrap();
        book.set(id, a, "Header").unwrap();
        book.merge(id, cellweave_core::CellRange::new(a, b))
            .unwrap();
        let data = encode_workbook(&book).unwrap();
        let loaded = decode_workbook(&data).unwrap();
        assert_eq!(
            loaded.sheet(id).unwrap().merged_range(b),
            Some(cellweave_core::CellRange::new(a, b))
        );
        for (bad, error) in [
            ("[\"Z0\",\"B2\"]", WorkbookError::Address),
            ("[\"A1\",\"Z0\"]", WorkbookError::Address),
            ("[\"A1\",\"A1\"]", WorkbookError::Format),
            ("[\"A1\",\"B2\"],[\"B2\",\"C3\"]", WorkbookError::Format),
        ] {
            let invalid = data.replace("[\"A1\",\"B2\"]", bad);
            assert_eq!(decode_workbook(&invalid).err(), Some(error));
        }
        let hidden = data.replace(
            "[\"A1\",\"Header\"]",
            "[\"A1\",\"Header\"],[\"B2\",\"Hidden\"]",
        );
        assert_eq!(decode_workbook(&hidden).err(), Some(WorkbookError::Format));
    }
}

#[cfg(test)]
mod data_tool_codec {
    use super::*;
    #[test]
    fn v3_data_rules_roundtrip_and_validate() {
        use cellweave_core::{CellRange, FilterRule, ValidationRule};
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let a = Address::parse("A1").unwrap();
        let b = Address::parse("B3").unwrap();
        book.freeze(id, 1, 1).unwrap();
        book.add_validation(
            id,
            ValidationRule::new(CellRange::new(a, b), vec!["yes".into(), "no".into()]).unwrap(),
        )
        .unwrap();
        book.filter(
            id,
            Some(FilterRule::new(CellRange::new(a, b), 0, "yes".into()).unwrap()),
        )
        .unwrap();
        book.set(id, a, "yes").unwrap();
        let raw = encode_workbook(&book).unwrap();
        let copy = decode_workbook(&raw).unwrap();
        assert_eq!(copy.sheet(id).unwrap().frozen(), (1, 1));
        assert_eq!(
            copy.sheet(id).unwrap().validation(b).unwrap().choices(),
            ["yes", "no"]
        );
        assert_eq!(copy.hidden_rows(id).unwrap(), vec![1, 2]);
        assert_eq!(encode_workbook(&copy).unwrap(), raw);
        for (old, new, e) in [
            (
                r#"["A1","B3",["yes","no"]]"#,
                r#"["A0","B3",["yes","no"]]"#,
                WorkbookError::Address,
            ),
            (
                r#"["A1","B3",["yes","no"]]"#,
                r#"["A1","Z0",["yes","no"]]"#,
                WorkbookError::Address,
            ),
            (
                r#"["A1","B3",["yes","no"]]"#,
                r#"["A1","B3",["yes","yes"]]"#,
                WorkbookError::Format,
            ),
            (r#"["A1","yes"]"#, r#"["A1","bad"]"#, WorkbookError::Format),
            (
                r#"["A1","B3",0,"yes"]"#,
                r#"["A0","B3",0,"yes"]"#,
                WorkbookError::Address,
            ),
            (
                r#"["A1","B3",0,"yes"]"#,
                r#"["A1","Z0",0,"yes"]"#,
                WorkbookError::Address,
            ),
            (
                r#"["A1","B3",0,"yes"]"#,
                r#"["A1","B3",5,"yes"]"#,
                WorkbookError::Format,
            ),
            (
                r#""frozen":[1,1]"#,
                r#""frozen":[100,1]"#,
                WorkbookError::Format,
            ),
        ] {
            let changed = raw.replace(old, new);
            assert_ne!(changed, raw);
            assert_eq!(decode_workbook(&changed).err(), Some(e), "{changed}");
        }
    }
}

#[cfg(test)]
mod chart_codec {
    use super::*;
    #[test]
    fn chart_spec_roundtrips() {
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let range = cellweave_core::CellRange::new(
            Address::parse("A1").unwrap(),
            Address::parse("B2").unwrap(),
        );
        book.edit_chart(
            id,
            0,
            Some(cellweave_core::ChartSpec::new(range, 3, "Budget".into()).unwrap()),
        )
        .unwrap();
        let data = encode_workbook(&book).unwrap();
        let copy = decode_workbook(&data).unwrap();
        assert_eq!(
            copy.sheet(id).unwrap().charts().next().unwrap().title(),
            "Budget"
        );
        assert_eq!(encode_workbook(&copy).unwrap(), data);
    }
}

/// Host-facing chart description and current calculated data. A chart whose
/// evaluation exceeds the budget remains editable and reports an unavailable
/// data payload; callers must not substitute zeros.
pub fn chart_snapshot(book: &Workbook, id: SheetId, index: usize) -> Result<String, WorkbookError> {
    let chart = book
        .sheet(id)
        .ok_or(WorkbookError::Sheet)?
        .charts()
        .nth(index)
        .ok_or(WorkbookError::Address)?;
    let range = chart.range();
    let data=book.chart_data(id,index).ok().and_then(|data|if chart.kind()==10{data.histogram()}else{Some(data)}).map(|data|{
        let combo=if chart.kind()==8 { data.combo_scales().map(|(a,b)|[a,b].map(|s|serde_json::json!({"unit":s.unit,"min":s.min,"max":s.max}))) }else{None};
        let trends=if chart.kind()==9 { (0..data.series.len()).map(|i|data.linear_trend(i)).collect::<Vec<_>>() }else{Vec::new()};
        let stack=if matches!(chart.kind(),6|7) {
            data.stacked().map(|s|serde_json::json!({"unit":s.unit,"min":s.min,"max":s.max,"segments":s.segments}))
        } else {None};
        serde_json::json!({
          "labels":data.labels,"x":data.x,
          "series":data.series.into_iter().map(|s|serde_json::json!({"name":s.name,"values":s.values})).collect::<Vec<_>>(),
          "stack":stack,"combo":combo,"trends":trends
        })
    });
    let json=serde_json::to_string(&serde_json::json!({"index":index,"kind":chart.kind(),"title":chart.title(),"range":[range.first().row(),range.first().col(),range.last().row(),range.last().col()],"data":data})).map_err(|_|WorkbookError::Format)?;
    if json.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    Ok(json)
}
#[cfg(test)]
mod snapshot_tests {
    use super::*;
    #[test]
    fn stacked_snapshot_and_workbook_roundtrip() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let a = |s| Address::parse(s).unwrap();
        for (address, value) in [
            ("A1", "Category"),
            ("B1", "X"),
            ("C1", "Y"),
            ("A2", "First"),
            ("B2", "10"),
            ("C2", "20"),
        ] {
            b.set(id, a(address), value).unwrap();
        }
        let spec = cellweave_core::ChartSpec::new(
            cellweave_core::CellRange::new(a("A1"), a("C2")),
            6,
            "Stacked".into(),
        )
        .unwrap();
        b.edit_chart(id, 0, Some(spec.clone())).unwrap();
        let snapshot: serde_json::Value =
            serde_json::from_str(&chart_snapshot(&b, id, 0).unwrap()).unwrap();
        assert_eq!(
            snapshot["data"]["stack"]["segments"],
            serde_json::json!([[[0., 0.5]], [[0.5, 1.5]]])
        );
        let copy = decode_workbook(&encode_workbook(&b).unwrap()).unwrap();
        assert_eq!(copy.sheet(id).unwrap().charts().next(), Some(&spec));
    }
    #[test]
    fn snapshots_keep_metadata_when_calculation_fails() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let a = Address::parse("A1").unwrap();
        let last = Address::parse("B2").unwrap();
        let chart = cellweave_core::ChartSpec::new(
            cellweave_core::CellRange::new(a, last),
            0,
            "Report".into(),
        )
        .unwrap();
        b.edit_chart(id, 0, Some(chart)).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&chart_snapshot(&b, id, 0).unwrap()).unwrap();
        assert_eq!(v["range"], serde_json::json!([0, 0, 1, 1]));
        assert_eq!(v["data"]["series"][0]["values"], serde_json::json!([null]));
        b.set(id, last, "=SUM(A1:XFD1048576)").unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&chart_snapshot(&b, id, 0).unwrap()).unwrap();
        assert!(v["data"].is_null());
        assert_eq!(v["title"], "Report");
        assert_eq!(chart_snapshot(&b, 999, 0), Err(WorkbookError::Sheet));
        assert_eq!(chart_snapshot(&b, id, 1), Err(WorkbookError::Address));
    }
}

#[cfg(test)]
mod named_range_tests {
    use super::*;
    #[test]
    fn v4_names_roundtrip_and_atomic_validation() {
        let mut book = Workbook::default();
        let first = book.first_sheet();
        let data = book.add_sheet("Data").unwrap();
        let a = |s| Address::parse(s).unwrap();
        book.set(data, a("A1"), "42").unwrap();
        book.define_name("Price", None, data, CellRange::new(a("A1"), a("A1")))
            .unwrap();
        book.define_name("Price", Some(first), data, CellRange::new(a("A1"), a("A1")))
            .unwrap();
        book.set(first, a("A1"), "=Price+1").unwrap();
        let encoded = encode_workbook(&book).unwrap();
        assert!(encoded.contains("\"version\":4"));
        let reopened = decode_workbook(&encoded).unwrap();
        assert_eq!(reopened.value(first, a("A1")).to_string(), "43");
        assert_eq!(reopened.named_ranges().count(), 2);
        assert!(!reopened.can_undo());
        assert_eq!(encode_workbook(&reopened).unwrap(), encoded);
        let mut bad: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        bad["names"][0]["sheet"] = 999.into();
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Sheet)
        );
        bad["names"][0]["first"] = "XFE9".into();
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Address)
        );
        let mut bad: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        bad["names"][0]["last"] = "A0".into();
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Address)
        );
        let mut bad: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        bad["names"] = serde_json::json!([bad["names"][0].clone(), bad["names"][0].clone()]);
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Sheet)
        );
        let mut bad: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        bad["names"] =
            serde_json::json!(vec![bad["names"][0].clone(); cellweave_core::MAX_NAMES + 1]);
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Limit)
        );
        bad["sheets"] = serde_json::json!([]);
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Limit)
        );
        assert_eq!(
            decode_workbook("{\"version\":4}").err(),
            Some(WorkbookError::Format)
        );
    }
}

#[cfg(test)]
mod table_codec_tests {
    use super::*;
    #[test]
    fn table_only_v4_roundtrip_and_validation() {
        let mut book = Workbook::default();
        let sheet = book.first_sheet();
        let a = |s| Address::parse(s).unwrap();
        book.set(sheet, a("A1"), "Sales").unwrap();
        book.set(sheet, a("A2"), "18").unwrap();
        book.define_table("Orders", sheet, CellRange::new(a("A1"), a("A2")))
            .unwrap();
        book.set(sheet, a("C1"), "=SUM(Orders[Sales])").unwrap();
        let text = encode_workbook(&book).unwrap();
        assert!(text.contains("\"version\":4"));
        let reopened = decode_workbook(&text).unwrap();
        assert_eq!(reopened.tables().count(), 1);
        assert_eq!(reopened.value(sheet, a("C1")).to_string(), "18");
        assert_eq!(encode_workbook(&reopened).unwrap(), text);
        assert!(!reopened.can_undo());
        let mut bad: serde_json::Value = serde_json::from_str(&text).unwrap();
        bad["tables"][0]["sheet"] = 999.into();
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Sheet)
        );
        bad["tables"][0]["first"] = "XFE1".into();
        assert_eq!(
            decode_workbook(&bad.to_string()).err(),
            Some(WorkbookError::Address)
        );
    }
}

/// JSON host boundary for validated pivot definitions and live snapshots.
pub fn decode_pivot(json: &str) -> Result<cellweave_core::PivotSpec, WorkbookError> {
    if json.len() > 16384 {
        return Err(WorkbookError::Limit);
    }
    serde_json::from_str::<PivotRecord>(json)
        .map_err(|_| WorkbookError::Format)?
        .decode()
}
pub fn pivot_list(book: &Workbook) -> String {
    // Metadata remains editable even if the source is temporarily invalid.
    let records: Vec<_> = book
        .pivots()
        .map(|p| {
            book.pivot_spec(&p.name).map_or_else(
                |_| PivotRecord::from(p),
                |resolved| PivotRecord::from(&resolved),
            )
        })
        .collect();
    // All fields are strings, integers and optional tuples, which cannot fail
    // JSON serialization into an owned String.
    serde_json::to_string(&records).expect("serializable pivot metadata")
}
pub fn pivot_snapshot(book: &Workbook, name: &str) -> Result<String, WorkbookError> {
    let data = book.pivot_data(name).map_err(|_| WorkbookError::Limit)?;
    serde_json::to_string(&serde_json::json!({"rows":data.rows,"columns":data.columns,"values":data.values,"row_totals":data.row_totals,"column_totals":data.column_totals,"grand_total":data.grand_total,"row_subtotals":data.row_subtotals,"column_subtotals":data.column_subtotals})).map_err(|_|WorkbookError::Format)
}

#[cfg(test)]
mod pivot_codec_tests {
    use super::*;
    #[test]
    fn pivot_json_and_snapshot_roundtrip() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let a = |s| Address::parse(s).unwrap();
        b.set(id, a("A1"), "Group").unwrap();
        b.set(id, a("B1"), "Amount").unwrap();
        b.set(id, a("A2"), "East").unwrap();
        b.set(id, a("B2"), "9").unwrap();
        let json = r#"{"name":"Report","sheet":1,"first":"A1","last":"B2","row_group":0,"column_group":null,"value":1,"aggregate":0,"filter":null,"table":null}"#;
        b.define_pivot(decode_pivot(json).unwrap()).unwrap();
        let saved = encode_workbook(&b).unwrap();
        let copy = decode_workbook(&saved).unwrap();
        assert_eq!(copy.pivots().count(), 1);
        assert_eq!(pivot_list(&b), pivot_list(&copy));
        assert_eq!(
            pivot_snapshot(&copy, "Report").unwrap(),
            pivot_snapshot(&b, "Report").unwrap()
        );
        assert!(pivot_snapshot(&copy, "missing").is_err());
        assert!(decode_pivot(&" ".repeat(16385)).is_err());
        assert!(decode_pivot("bad").is_err());
    }
}

#[cfg(test)]
mod advanced_filter_tests {
    use super::*;
    use cellweave_core::{CellRange, FilterRule};
    #[test]
    fn advanced_filter_json_round_trip_and_reject_conflicting_forms() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let a = Address::parse("A1").unwrap();
        let b = Address::parse("B4").unwrap();
        let rule = FilterRule::advanced(
            CellRange::new(a, b),
            vec![(0, 0, "West".into()), (1, 2, "10".into())],
        )
        .unwrap();
        w.filter(id, Some(rule.clone())).unwrap();
        let json = encode_workbook(&w).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap()["version"],
            4
        );
        assert_eq!(
            decode_workbook(&json).unwrap().sheet(id).unwrap().filter(),
            Some(&rule)
        );
        for replacement in ["[\"A1\",\"B4\",0,\"West\"]", "null"] {
            let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
            doc["sheets"][0]["filter"] = serde_json::from_str(replacement).unwrap();
            doc["sheets"][0]["advanced_filter"][0] = "bad".into();
            assert!(decode_workbook(&doc.to_string()).is_err());
        }
        for index in [1, 2] {
            let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
            doc["sheets"][0]["advanced_filter"][index] = "bad".into();
            assert!(decode_workbook(&doc.to_string()).is_err());
        }
        let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
        doc["sheets"][0]["advanced_filter"][2][0][1] = 9.into();
        assert!(decode_workbook(&doc.to_string()).is_err());
    }
}

#[cfg(test)]
mod print_codec_tests {
    use super::*;
    use cellweave_core::{CellRange, PrintSettings};
    #[test]
    fn print_settings_are_version_four_and_checked() {
        let a = |s| Address::parse(s).unwrap();
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let p = PrintSettings {
            area: Some(CellRange::new(a("B2"), a("D9"))),
            paper: 2,
            landscape: true,
            gridlines: false,
            margins: [200, 400, 500, 600],
            row_breaks: vec![4],
            column_breaks: vec![2],
            scale: 75,
            fit_width: true,
            header: "Revenue | Q1".into(),
            footer: "2026".into(),
            page_numbers: true,
            repeat_rows: Some((1, 2)),
        };
        book.set_print_settings(id, Some(p.clone())).unwrap();
        let text = encode_workbook(&book).unwrap();
        assert_eq!(
            decode_workbook(&text)
                .unwrap()
                .sheet(id)
                .unwrap()
                .print_settings(),
            Some(&p)
        );
        let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["version"], 4);
        doc["sheets"][0]["print"]["scale"] = 401.into();
        assert!(decode_workbook(&doc.to_string()).is_err());
        doc["sheets"][0]["print"]
            .as_object_mut()
            .unwrap()
            .remove("scale");
        assert_eq!(
            decode_workbook(&doc.to_string())
                .unwrap()
                .sheet(id)
                .unwrap()
                .print_settings()
                .unwrap()
                .scale,
            100
        );
        doc["sheets"][0]["print"]["area"][0] = "bad".into();
        assert!(decode_workbook(&doc.to_string()).is_err());
        doc["sheets"][0]["print"]["area"][0] = "B2".into();
        doc["sheets"][0]["print"]["area"][1] = "bad".into();
        assert!(decode_workbook(&doc.to_string()).is_err());
        doc["sheets"][0]["print"]["area"] = serde_json::Value::Null;
        doc["sheets"][0]["print"]["paper"] = 9.into();
        assert!(decode_workbook(&doc.to_string()).is_err());
        let no_area = PrintSettings {
            area: None,
            repeat_rows: None,
            ..p
        };
        book.set_print_settings(id, Some(no_area.clone())).unwrap();
        assert_eq!(
            decode_workbook(&encode_workbook(&book).unwrap())
                .unwrap()
                .sheet(id)
                .unwrap()
                .print_settings(),
            Some(&no_area)
        );
    }
}

#[cfg(test)]
mod analytics_example_tests {
    use super::*;
    #[test]
    fn northstar_example_is_live_and_deterministic() {
        let mut book = decode_workbook(include_str!(
            "../../../web/public/examples/northstar-analytics.json"
        ))
        .unwrap();
        let id = book.first_sheet();
        let a = |s| Address::parse(s).unwrap();
        assert_eq!(book.sheet(2).unwrap().len(), 24010);
        let west = book.value(id, a("G2")).to_string();
        assert_eq!(book.value(id, a("B19")).to_string(), west);
        assert_eq!(west, "138970");
        assert_eq!(book.value(id, a("B6")).to_string(), "14240");
        assert_eq!(book.spill_shape(id, a("F6")), Some((6, 1)));
        assert!(book.spill_shape(3, a("A2")).is_some());
        let pivot = book.pivot_data("Revenue by region and product").unwrap();
        assert_eq!(pivot.rows.len(), 4);
        assert_eq!(pivot.columns.len(), 6);
        book.set(id, a("B2"), "East").unwrap();
        let east = book.value(id, a("G2")).to_string();
        assert_eq!(east, "132678");
        assert_eq!(book.value(id, a("B6")).to_string(), "11454");
        assert_eq!(book.value(id, a("B19")).to_string(), east);
    }
}

#[cfg(test)]
mod axis_codec_tests {
    use super::*;
    #[test]
    fn v5_axis_layout_round_trips_and_rejects_mismatched_versions() {
        let mut book = Workbook::default();
        let sheet = book.first_sheet();
        book.resize_rows(sheet, 2, 4, Some(55)).unwrap();
        book.hide_axis(sheet, Axis::Column, 3, 4, true).unwrap();
        book.set_axis_group(sheet, Axis::Row, 5, 8, Some(true))
            .unwrap();
        let json = encode_workbook(&book).unwrap();
        let mut document: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(document["version"], 5);
        let decoded = decode_workbook(&json).unwrap();
        assert_eq!(encode_workbook(&decoded).unwrap(), json);
        document["version"] = 4.into();
        assert_eq!(
            decode_workbook(&document.to_string()).err(),
            Some(WorkbookError::Version)
        );
        document["version"] = 3.into();
        assert_eq!(
            decode_workbook(&document.to_string()).err(),
            Some(WorkbookError::Version)
        );
        document["version"] = 5.into();
        document["sheets"][0]["axes"]["hidden_columns"] = serde_json::json!([3, 3]);
        assert_eq!(
            decode_workbook(&document.to_string()).err(),
            Some(WorkbookError::Duplicate)
        );
    }
}

#[cfg(test)]
mod numeric_codec_tests {
    use super::*;
    #[test]
    fn v5_numeric_validation_roundtrip_and_version_limits() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let range = CellRange::new(Address::new(0, 0).unwrap(), Address::new(3, 0).unwrap());
        b.add_validation(
            id,
            cellweave_core::ValidationRule::numeric(range, 1, 0.5, 8.25).unwrap(),
        )
        .unwrap();
        let json = encode_workbook(&b).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(doc["version"], 5);
        let mut z = decode_workbook(&json).unwrap();
        assert!(z.set(id, range.first(), "0.4").is_err());
        assert!(z.set(id, range.first(), "0.75").is_ok());
        assert_eq!(
            z.sheet(id)
                .unwrap()
                .validations()
                .next()
                .unwrap()
                .numeric_bounds(),
            Some((1, 0.5, 8.25))
        );
        doc["version"] = 4.into();
        assert_eq!(
            decode_workbook(&doc.to_string()).err(),
            Some(WorkbookError::Version)
        );
        doc["version"] = 5.into();
        doc["sheets"][0]["numeric_validations"][0][4] = 0.into();
        assert_eq!(
            decode_workbook(&doc.to_string()).err(),
            Some(WorkbookError::Format)
        );
    }
}

#[cfg(test)]
mod rich_codec_tests {
    use super::*;
    #[test]
    fn rich_condition_json_roundtrip() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let a = Address::new(0, 0).unwrap();
        let range = CellRange::new(a, Address::new(2, 0).unwrap());
        b.set(id, a, "50").unwrap();
        let rule =
            cellweave_core::RichCondition::new(range, 3, String::new(), 0., 100., 0, 0xabcdef)
                .unwrap();
        b.rich_condition(id, rule).unwrap();
        let data = encode_workbook(&b).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(doc["version"], 5);
        let loaded = decode_workbook(&data).unwrap();
        assert_eq!(loaded.data_bar(id, a), Some((0xabcdef, 500)));
        assert_eq!(encode_workbook(&loaded).unwrap(), data);
        doc["version"] = 4.into();
        assert_eq!(
            decode_workbook(&doc.to_string()).err(),
            Some(WorkbookError::Version)
        );
        doc["version"] = 5.into();
        doc["sheets"][0]["rich_conditions"][0][2] = 9.into();
        assert_eq!(
            decode_workbook(&doc.to_string()).err(),
            Some(WorkbookError::Format)
        );
    }
}

#[cfg(test)]
mod professional_example_tests {
    use super::*;
    use cellweave_core::Value;
    #[test]
    fn original_harborlight_example_calculates_and_saves() {
        let source = include_str!("../../../web/public/examples/harborlight-planner.json");
        let mut b = decode_workbook(source).unwrap();
        let a = |s: &str| Address::parse(s).unwrap();
        assert_eq!(b.value(1, a("B4")), Value::Number(173100.));
        for address in ["B3", "B5", "B6", "B7", "B8", "B9", "B10"] {
            assert!(
                matches!(b.value(1, a(address)), Value::Number(_)),
                "{address}"
            );
        }
        let before = b.value(1, a("B7"));
        b.set(4, a("B3"), "0.08").unwrap();
        assert_ne!(b.value(1, a("B7")), before);
        assert!(b.set(4, a("B3"), "1").is_err());
        let json = encode_workbook(&b).unwrap();
        let z = decode_workbook(&json).unwrap();
        assert_eq!(z.value(1, a("B7")), b.value(1, a("B7")));
    }
}

#[cfg(test)]
mod reusable_templates {
    use super::*;
    use cellweave_core::Value;
    #[test]
    fn original_templates_recalculate_and_roundtrip() {
        let a = |s| Address::parse(s).unwrap();
        let mut cash = decode_workbook(include_str!(
            "../../../web/src/examples/cash-flow-template.json"
        ))
        .unwrap();
        cash.set(1, a("B2"), "100").unwrap();
        cash.set(1, a("C2"), "70").unwrap();
        cash.set(1, a("D2"), "30").unwrap();
        assert_eq!(cash.value(1, a("F13")), Value::Number(140.));
        assert_eq!(
            cash.chart_data(2, 0).unwrap().series[0].values[11],
            Some(140.)
        );
        let reopened = decode_workbook(&encode_workbook(&cash).unwrap()).unwrap();
        assert_eq!(reopened.value(2, a("B13")), Value::Number(140.));
        let mut project = decode_workbook(include_str!(
            "../../../web/src/examples/project-tracker-template.json"
        ))
        .unwrap();
        project.set(1, a("A2"), "Design").unwrap();
        project.set(1, a("D2"), "8").unwrap();
        project.set(1, a("E2"), "3").unwrap();
        assert_eq!(project.value(2, a("B4")), Value::Number(5.));
        assert_eq!(project.value(2, a("B6")), Value::Number(1.));
        project.set(1, a("C2"), "Done").unwrap();
        assert_eq!(project.value(2, a("B5")), Value::Number(1.));
        assert_eq!(project.value(2, a("B6")), Value::Number(0.));
    }
}

#[cfg(test)]
mod annotation_codec_tests {
    use super::*;
    #[test]
    fn v6_annotations_protection_and_older_versions() {
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let a = Address::parse("C3").unwrap();
        book.annotate(
            id,
            a,
            cellweave_core::CellAnnotation::new("line 1\nline 2", "https://example.org/sheet")
                .unwrap(),
        )
        .unwrap();
        book.protect_sheet(id, true).unwrap();
        let encoded = encode_workbook(&book).unwrap();
        assert!(encoded.contains("\"version\":6"));
        let decoded = decode_workbook(&encoded).unwrap();
        assert!(decoded.sheet(id).unwrap().protected());
        assert_eq!(
            decoded.sheet(id).unwrap().annotation(a).unwrap().note(),
            "line 1\nline 2"
        );
        assert_eq!(
            decoded.sheet(id).unwrap().annotation(a).unwrap().link(),
            "https://example.org/sheet"
        );
        for version in [3, 4, 5] {
            assert!(
                decode_workbook(
                    &encoded.replace("\"version\":6", &format!("\"version\":{version}"))
                )
                .is_err()
            );
        }
        assert!(
            decode_workbook(&encoded.replace("https://example.org/sheet", "javascript:bad"))
                .is_err()
        );
        let bad = encoded.replace(
            "[\"C3\",\"line 1\\nline 2\",\"https://example.org/sheet\"]",
            "[\"bad\",\"note\",\"\"]",
        );
        assert!(decode_workbook(&bad).is_err());
        let duplicate = encoded.replace(
            "[\"C3\",\"line 1\\nline 2\",\"https://example.org/sheet\"]",
            "[\"C3\",\"one\",\"\"],[\"C3\",\"two\",\"\"]",
        );
        assert!(decode_workbook(&duplicate).is_err());
    }
}

pub fn pivot_slicer_list(
    book: &Workbook,
    json: &str,
    offset: u32,
) -> Result<String, WorkbookError> {
    let spec = decode_pivot(json)?;
    let values = book
        .pivot_slicer_values(&spec, offset)
        .map_err(|_| WorkbookError::Limit)?;
    serde_json::to_string(&values).map_err(|_| WorkbookError::Format)
}
#[cfg(test)]
mod advanced_pivot_tests {
    use super::*;
    #[test]
    fn advanced_pivot_v7_roundtrip_and_version_rejection() {
        let mut b = Workbook::default();
        let s = b.first_sheet();
        let a = |x| Address::parse(x).unwrap();
        for (addr, val) in [
            ("A1", "Region"),
            ("B1", "Product"),
            ("C1", "Sales"),
            ("A2", "East"),
            ("B2", "A"),
            ("C2", "10"),
            ("A3", "East"),
            ("B3", "B"),
            ("C3", "90"),
        ] {
            b.set(s, a(addr), val).unwrap();
        }
        let p = r#"{"name":"Advanced","sheet":1,"first":"A1","last":"C3","row_group":0,"column_group":null,"value":2,"aggregate":2,"filter":null,"table":null,"layout":{"additional_rows":[1],"additional_columns":[],"subtotals":true,"slicers":[[1,["B"]]]}}"#;
        assert_eq!(pivot_slicer_list(&b, p, 1).unwrap(), r#"["A","B"]"#);
        assert!(pivot_slicer_list(&b, p, 3).is_err());
        b.define_pivot(decode_pivot(p).unwrap()).unwrap();
        let json = encode_workbook(&b).unwrap();
        assert!(json.starts_with("{\"version\":7"));
        let restored = decode_workbook(&json).unwrap();
        assert_eq!(
            restored.pivot_data("Advanced").unwrap().grand_total,
            Some(90.)
        );
        assert_eq!(
            pivot_snapshot(&restored, "Advanced").unwrap(),
            pivot_snapshot(&b, "Advanced").unwrap()
        );
        assert_eq!(
            decode_workbook(&json.replacen("\"version\":7", "\"version\":6", 1)).err(),
            Some(WorkbookError::Version)
        );
    }
}
