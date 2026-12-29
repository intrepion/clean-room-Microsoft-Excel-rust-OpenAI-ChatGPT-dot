//! Deterministic bounded two-axis summaries over a worksheet rectangle.
//! No source data is copied into a pivot definition.
use super::{
    Address, BookData, CellRange, CellRef, Evaluation, MAX_WORK, SheetId, Source, Value,
    WorkbookEditError,
};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_PIVOTS: usize = 32;
pub const MAX_PIVOT_ROWS: usize = 256;
pub const MAX_PIVOT_COLUMNS: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PivotLayout {
    pub additional_rows: Vec<u32>,
    pub additional_columns: Vec<u32>,
    pub subtotals: bool,
    /// Each slicer accepts any selected value; different slicers combine with AND.
    pub slicers: Vec<(u32, Vec<String>)>,
}
impl PivotLayout {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub(super) fn weight(&self) -> usize {
        48 + 4 * (self.additional_rows.len() + self.additional_columns.len())
            + self
                .slicers
                .iter()
                .map(|(_, v)| 48 + v.iter().map(|s| 32 + s.len()).sum::<usize>())
                .sum::<usize>()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotSpec {
    pub name: String,
    pub sheet: SheetId,
    pub range: CellRange,
    /// Column offsets relative to the source rectangle.
    pub row_group: u32,
    pub column_group: Option<u32>,
    pub value: u32,
    /// 0 Sum, 1 Count (nonblanks), 2 Average, 3 Minimum, 4 Maximum.
    pub aggregate: u8,
    pub filter: Option<(u32, String)>,
    /// A live source may follow an expanding structured table.
    pub table: Option<String>,
    pub layout: PivotLayout,
}
impl PivotSpec {
    pub(super) fn valid(&self) -> bool {
        let width = self.range.last().col() - self.range.first().col() + 1;
        !self.name.trim().is_empty()
            && self.name.len() <= 128
            && !self.name.chars().any(char::is_control)
            && self.range.first().row() < self.range.last().row()
            && self.range.area() <= super::MAX_BOOK_CELLS as u64
            && self.row_group < width
            && self.column_group.is_none_or(|v| v < width)
            && self.value < width
            && self.layout.additional_rows.len() <= 3
            && self.layout.additional_columns.len() <= 3
            && (self.column_group.is_some() || self.layout.additional_columns.is_empty())
            && self.layout.slicers.len() <= 8
            && {
                let rows = std::iter::once(self.row_group)
                    .chain(self.layout.additional_rows.iter().copied());
                let columns = self
                    .column_group
                    .into_iter()
                    .chain(self.layout.additional_columns.iter().copied());
                let rows: Vec<_> = rows.collect();
                let columns: Vec<_> = columns.collect();
                rows.iter().chain(&columns).all(|c| *c < width)
                    && rows.iter().collect::<BTreeSet<_>>().len() == rows.len()
                    && columns.iter().collect::<BTreeSet<_>>().len() == columns.len()
                    && self.layout.slicers.iter().all(|(c, values)| {
                        *c < width
                            && !values.is_empty()
                            && values.len() <= 16
                            && values.iter().all(|v| v.len() <= 128)
                    })
                    && self
                        .layout
                        .slicers
                        .iter()
                        .map(|(c, _)| c)
                        .collect::<BTreeSet<_>>()
                        .len()
                        == self.layout.slicers.len()
            }
            && self.aggregate <= 4
            && self
                .filter
                .as_ref()
                .is_none_or(|(col, s)| *col < width && s.len() <= 128)
    }
    pub(super) fn resolved(&self, data: &BookData) -> Result<Self, WorkbookEditError> {
        let mut result = self.clone();
        if let Some(table) = &self.table {
            let (sheet, range, _) = data.table(table).ok_or(WorkbookEditError::InvalidName)?;
            result.sheet = sheet;
            result.range = range;
        }
        if !result.valid() {
            return Err(WorkbookEditError::Limit);
        }
        if data.sheet(result.sheet).is_none() {
            return Err(WorkbookEditError::MissingSheet);
        }
        Ok(result)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct PivotData {
    pub rows: Vec<String>,
    pub columns: Vec<String>,
    pub values: Vec<Vec<Option<f64>>>,
    pub row_totals: Vec<Option<f64>>,
    pub column_totals: Vec<Option<f64>>,
    pub grand_total: Option<f64>,
    pub row_subtotals: Vec<bool>,
    pub column_subtotals: Vec<bool>,
}
impl PivotData {
    pub fn snapshot_rows(&self) -> Vec<Vec<String>> {
        let mut rows = Vec::new();
        let mut header = vec!["'Group".to_owned()];
        header.extend(self.columns.iter().map(|s| format!("'{s}")));
        header.push("'Total".into());
        rows.push(header);
        let number = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        for (i, label) in self.rows.iter().enumerate() {
            let mut row = vec![format!("'{label}")];
            row.extend(self.values[i].iter().copied().map(number));
            row.push(number(self.row_totals[i]));
            rows.push(row);
        }
        let mut total = vec!["'Grand total".to_owned()];
        total.extend(self.column_totals.iter().copied().map(number));
        total.push(number(self.grand_total));
        rows.push(total);
        rows
    }
}
#[derive(Default)]
struct Stats {
    sum: f64,
    numeric: usize,
    count: usize,
    min: Option<f64>,
    max: Option<f64>,
}
impl Stats {
    fn add(&mut self, value: &Value) -> Result<(), WorkbookEditError> {
        if *value != Value::Blank {
            self.count += 1;
        }
        if let Value::Number(n) = value {
            self.sum += n;
            if !self.sum.is_finite() {
                return Err(WorkbookEditError::Limit);
            }
            self.numeric += 1;
            self.min = Some(self.min.map_or(*n, |v| v.min(*n)));
            self.max = Some(self.max.map_or(*n, |v| v.max(*n)));
        }
        Ok(())
    }
    fn result(&self, mode: u8) -> Option<f64> {
        match mode {
            0 => Some(self.sum),
            1 => Some(self.count as f64),
            2 => (self.numeric > 0).then(|| self.sum / self.numeric as f64),
            3 => self.min,
            4 => self.max,
            _ => None,
        }
    }
}
fn label(value: Value) -> String {
    if value == Value::Blank {
        "(blank)".into()
    } else {
        value.to_string()
    }
}
pub(super) fn calculate(data: &BookData, spec: &PivotSpec) -> Result<PivotData, WorkbookEditError> {
    let spec = spec.resolved(data)?;
    if !spec.layout.is_default() {
        return calculate_advanced(data, &spec);
    }
    let start = spec.range.first();
    let mut evaluation = Evaluation {
        trace: None,
        source: Source::Book(data),
        spills: super::arrays::build(Source::Book(data)),
        building: None,
        visited: None,
        active: BTreeSet::new(),
        cache: BTreeMap::new(),
        work: MAX_WORK * 4,
        depth: 0,
    };
    let mut grouped = BTreeMap::new();
    let mut rows = BTreeMap::<String, Stats>::new();
    let mut columns = BTreeMap::<String, Stats>::new();
    let mut grand = Stats::default();
    let mut size = 0usize;
    for row in start.row() + 1..=spec.range.last().row() {
        let mut get = |offset: u32| {
            evaluation
                .cell(CellRef {
                    sheet: spec.sheet,
                    address: Address::new(row, start.col() + offset).unwrap(),
                })
                .map_err(|_| WorkbookEditError::Limit)
        };
        if let Some((column, keyword)) = &spec.filter
            && !get(*column)?.to_string().eq_ignore_ascii_case(keyword)
        {
            evaluation.cache.clear();
            continue;
        }
        let r = label(get(spec.row_group)?);
        let c = if let Some(group) = spec.column_group {
            label(get(group)?)
        } else {
            "Value".into()
        };
        let value = get(spec.value)?;
        size = size.saturating_add(r.len() + c.len());
        if size > super::MAX_BOOK_INPUT {
            return Err(WorkbookEditError::Limit);
        }
        rows.entry(r.clone()).or_default().add(&value)?;
        columns.entry(c.clone()).or_default().add(&value)?;
        if rows.len() > MAX_PIVOT_ROWS || columns.len() > MAX_PIVOT_COLUMNS {
            return Err(WorkbookEditError::Limit);
        }
        let stats: &mut Stats = grouped.entry((r, c)).or_default();
        stats.add(&value)?;
        grand.add(&value)?;
        evaluation.cache.clear();
    }
    let values = rows
        .keys()
        .map(|r| {
            columns
                .keys()
                .map(|c| {
                    grouped
                        .get(&(r.clone(), c.clone()))
                        .and_then(|v| v.result(spec.aggregate))
                })
                .collect()
        })
        .collect();
    Ok(PivotData {
        rows: rows.keys().cloned().collect(),
        columns: columns.keys().cloned().collect(),
        values,
        row_totals: rows.values().map(|s| s.result(spec.aggregate)).collect(),
        column_totals: columns.values().map(|s| s.result(spec.aggregate)).collect(),
        grand_total: grand.result(spec.aggregate),
        row_subtotals: vec![false; rows.len()],
        column_subtotals: vec![false; columns.len()],
    })
}

/// Keep typed tuple keys until report display (literal "(blank)" and real
/// blank values, or labels containing separators, cannot merge groups).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct GroupPart {
    text: String,
    kind: u8,
}
fn group(value: Value) -> GroupPart {
    let kind = match value {
        Value::Blank => 0,
        Value::Number(_) => 1,
        Value::Bool(_) => 2,
        Value::Text(_) => 3,
        _ => 4,
    };
    GroupPart {
        text: label(value),
        kind,
    }
}
fn group_label(parts: &[GroupPart], depth: usize) -> String {
    let name = parts
        .iter()
        .map(|p| {
            if p.text.contains(" / ") || (p.kind != 0 && p.text == "(blank)") {
                format!("{:?}", p.text)
            } else {
                p.text.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" / ");
    if parts.len() < depth {
        format!("{name} (subtotal)")
    } else {
        name
    }
}
fn calculate_advanced(data: &BookData, spec: &PivotSpec) -> Result<PivotData, WorkbookEditError> {
    let start = spec.range.first();
    let row_axes: Vec<_> = std::iter::once(spec.row_group)
        .chain(spec.layout.additional_rows.iter().copied())
        .collect();
    let column_axes: Vec<_> = spec
        .column_group
        .into_iter()
        .chain(spec.layout.additional_columns.iter().copied())
        .collect();
    let mut evaluation = Evaluation {
        trace: None,
        source: Source::Book(data),
        spills: super::arrays::build(Source::Book(data)),
        building: None,
        visited: None,
        active: BTreeSet::new(),
        cache: BTreeMap::new(),
        work: MAX_WORK * 4,
        depth: 0,
    };
    let mut rows = BTreeMap::<Vec<GroupPart>, Stats>::new();
    let mut columns = BTreeMap::<Vec<GroupPart>, Stats>::new();
    let mut grouped = BTreeMap::<(Vec<GroupPart>, Vec<GroupPart>), Stats>::new();
    let mut grand = Stats::default();
    let mut size = 0usize;
    for row in start.row() + 1..=spec.range.last().row() {
        let mut get = |offset: u32| {
            evaluation
                .cell(CellRef {
                    sheet: spec.sheet,
                    address: Address::new(row, start.col() + offset).unwrap(),
                })
                .map_err(|_| WorkbookEditError::Limit)
        };
        if let Some((c, keyword)) = &spec.filter
            && !get(*c)?.to_string().eq_ignore_ascii_case(keyword)
        {
            evaluation.cache.clear();
            continue;
        }
        let mut include = true;
        for (c, selected) in &spec.layout.slicers {
            let value = get(*c)?.to_string();
            if !selected.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                include = false;
                break;
            }
        }
        if !include {
            evaluation.cache.clear();
            continue;
        }
        let r = row_axes
            .iter()
            .map(|&c| get(c).map(group))
            .collect::<Result<Vec<_>, _>>()?;
        let c = if column_axes.is_empty() {
            vec![GroupPart {
                text: "Value".into(),
                kind: 3,
            }]
        } else {
            column_axes
                .iter()
                .map(|&c| get(c).map(group))
                .collect::<Result<Vec<_>, _>>()?
        };
        let value = get(spec.value)?;
        let row_start = if spec.layout.subtotals { 1 } else { r.len() };
        let col_start = if spec.layout.subtotals { 1 } else { c.len() };
        let work = (r.len() - row_start + 1) * (c.len() - col_start + 1);
        evaluation
            .charge(work)
            .map_err(|_| WorkbookEditError::Limit)?;
        size = size
            .saturating_add((r.iter().chain(&c).map(|p| p.text.len() + 32).sum::<usize>()) * work);
        if size > super::MAX_BOOK_INPUT {
            return Err(WorkbookEditError::Limit);
        }
        for ri in row_start..=r.len() {
            rows.entry(r[..ri].to_vec()).or_default().add(&value)?;
            for ci in col_start..=c.len() {
                grouped
                    .entry((r[..ri].to_vec(), c[..ci].to_vec()))
                    .or_default()
                    .add(&value)?;
            }
        }
        for ci in col_start..=c.len() {
            columns.entry(c[..ci].to_vec()).or_default().add(&value)?;
        }
        if rows.len() > MAX_PIVOT_ROWS || columns.len() > MAX_PIVOT_COLUMNS {
            return Err(WorkbookEditError::Limit);
        }
        grand.add(&value)?;
        evaluation.cache.clear();
    }
    let cd = column_axes.len().max(1);
    let values = rows
        .keys()
        .map(|r| {
            columns
                .keys()
                .map(|c| {
                    grouped
                        .get(&(r.clone(), c.clone()))
                        .and_then(|s| s.result(spec.aggregate))
                })
                .collect()
        })
        .collect();
    Ok(PivotData {
        rows: rows
            .keys()
            .map(|r| group_label(r, row_axes.len()))
            .collect(),
        columns: columns.keys().map(|c| group_label(c, cd)).collect(),
        values,
        row_totals: rows.values().map(|s| s.result(spec.aggregate)).collect(),
        column_totals: columns.values().map(|s| s.result(spec.aggregate)).collect(),
        grand_total: grand.result(spec.aggregate),
        row_subtotals: rows.keys().map(|r| r.len() < row_axes.len()).collect(),
        column_subtotals: columns.keys().map(|c| c.len() < cd).collect(),
    })
}
