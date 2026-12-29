//! Multi-sheet state, bounded edit history, and dependency-indexed calculation.
use super::{Address, CellError, CellRef, Evaluation, MAX_WORK, Sheet, Source, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub type SheetId = u32;
pub const MAX_SHEETS: usize = 32;
pub const MAX_NAMES: usize = 256;
pub const MAX_TABLES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSpec {
    pub name: String,
    pub sheet: SheetId,
    /// Inclusive header and data rectangle (does not include a totals row).
    pub range: super::CellRange,
    pub totals: bool,
}
impl TableSpec {
    pub fn extent(&self) -> Option<super::CellRange> {
        Some(super::CellRange::new(
            self.range.first(),
            Address::new(
                self.range.last().row() + u32::from(self.totals),
                self.range.last().col(),
            )?,
        ))
    }
}

/// A case-insensitive workbook or worksheet name targeting a stable sheet ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRange {
    pub name: String,
    pub scope: Option<SheetId>,
    pub sheet: SheetId,
    pub range: super::CellRange,
}
pub const MAX_BOOK_INPUT: usize = 4 * 1024 * 1024;
pub const MAX_BOOK_CELLS: usize = 100_000;
const MAX_HISTORY: usize = 128;
const MAX_HISTORY_BYTES: usize = 12 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 4096;
const MAX_CACHE_EDGES: usize = 200_000;

fn split_delimited(raw: &str, delimiter: char) -> Result<Vec<String>, WorkbookEditError> {
    let mut result = Vec::new();
    let mut field = String::new();
    let mut chars = raw.chars().peekable();
    let (mut quoted, mut closed) = (false, false);
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                field.push(ch);
            }
        } else if ch == delimiter {
            result.push(std::mem::take(&mut field));
            closed = false;
        } else if ch == '"' && field.is_empty() && !closed {
            quoted = true;
        } else if closed {
            return Err(WorkbookEditError::Limit);
        } else {
            field.push(ch);
        }
    }
    if quoted {
        return Err(WorkbookEditError::Limit);
    }
    result.push(field);
    Ok(result)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkbookEditError {
    MissingSheet,
    InvalidName,
    DuplicateName,
    Limit,
    LastSheet,
    NoHistory,
    PartialReference,
    MergedCells,
    Protected,
}
struct RangeCopy {
    annotations: Vec<(Address, super::CellAnnotation)>,
    source: super::CellRange,
    edits: Vec<(Address, String)>,
    formats: Vec<(Address, super::CellStyle)>,
    merges: Vec<super::CellRange>,
    rules: Vec<super::ConditionalRule>,
    rich_rules: Vec<super::RichCondition>,
    validations: Vec<super::ValidationRule>,
}
#[derive(Clone)]
struct NamedSheet {
    id: SheetId,
    name: String,
    sheet: Sheet,
}
#[derive(Clone)]
pub(super) struct BookData {
    sheets: Vec<NamedSheet>,
    next_id: SheetId,
    names: Vec<NamedRange>,
    tables: Vec<TableSpec>,
    pivots: Vec<super::PivotSpec>,
}
impl BookData {
    pub(super) fn named_array_candidate(&self, id: SheetId, address: Address) -> bool {
        self.sheet(id).is_some_and(|s| {
            s.named_let_candidates.contains(&address)
                && super::arrays::let_uses_range(s.input(address), self, id)
        })
    }
    pub(super) fn has_arrays(&self) -> bool {
        self.sheets
            .iter()
            .any(|s| !s.sheet.array_candidates.is_empty())
            || (self.names.iter().any(|n| n.range.area() > 1)
                && self
                    .sheets
                    .iter()
                    .any(|s| !s.sheet.named_let_candidates.is_empty()))
    }
    pub(super) fn array_cells(&self) -> Vec<CellRef> {
        self.sheets
            .iter()
            .flat_map(|s| {
                s.sheet
                    .array_candidates
                    .iter()
                    .copied()
                    .chain(
                        s.sheet
                            .named_let_candidates
                            .iter()
                            .copied()
                            .filter(|a| self.named_array_candidate(s.id, *a)),
                    )
                    .map(|address| CellRef {
                        sheet: s.id,
                        address,
                    })
            })
            .collect()
    }
    pub(super) fn table_intersects(&self, id: SheetId, range: super::CellRange) -> bool {
        self.tables
            .iter()
            .any(|t| t.sheet == id && t.extent().is_some_and(|r| r.intersects(range)))
    }
    pub(super) fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id).map(|s| &s.sheet)
    }
    fn sheet_mut(&mut self, id: SheetId) -> Option<&mut Sheet> {
        self.sheets
            .iter_mut()
            .find(|s| s.id == id)
            .map(|s| &mut s.sheet)
    }
    pub(super) fn find(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| s.id)
    }
    pub(super) fn has_names(&self) -> bool {
        !self.names.is_empty() || !self.tables.is_empty()
    }
    pub(super) fn table(&self, name: &str) -> Option<(SheetId, super::CellRange, bool)> {
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .map(|t| (t.sheet, t.range, t.totals))
    }
    pub(super) fn named_range(
        &self,
        scope: SheetId,
        name: &str,
    ) -> Option<(SheetId, super::CellRange)> {
        let matching = |n: &&NamedRange| n.name.eq_ignore_ascii_case(name);
        let found = self
            .names
            .iter()
            .filter(matching)
            .find(|n| n.scope == Some(scope))
            .or_else(|| {
                self.names
                    .iter()
                    .filter(matching)
                    .find(|n| n.scope.is_none())
            })?;
        Some((found.sheet, found.range))
    }
    fn bytes(&self) -> usize {
        self.sheets.iter().map(|s| s.sheet.bytes).sum()
    }
    fn count(&self) -> usize {
        self.sheets.iter().map(|s| s.sheet.len()).sum()
    }
    fn presentation_count(&self) -> usize {
        self.sheets.iter().map(|s| s.sheet.presentation.len()).sum()
    }
    fn weight(&self) -> usize {
        self.bytes()
            + self.names.iter().map(|n| 96 + n.name.len()).sum::<usize>()
            + self.tables.iter().map(|t| 96 + t.name.len()).sum::<usize>()
            + self
                .pivots
                .iter()
                .map(|p| {
                    128 + p.name.len()
                        + p.layout.weight()
                        + p.filter.as_ref().map_or(0, |(_, s)| s.len())
                        + p.table.as_ref().map_or(0, |s| s.len())
                })
                .sum::<usize>()
            + self
                .sheets
                .iter()
                .map(|s| s.sheet.len() * 64 + s.name.len() + s.sheet.presentation.weight())
                .sum::<usize>()
    }
}
#[derive(Clone)]
enum Change {
    Cell {
        cell: CellRef,
        before: String,
        after: String,
    },
    Batch {
        sheet: SheetId,
        edits: Vec<(Address, String, String)>,
        styles: Vec<(Address, super::CellStyle, super::CellStyle)>,
    },
    Presentation {
        sheet: SheetId,
        before: Box<super::presentation::Presentation>,
        after: Box<super::presentation::Presentation>,
    },
    Structure {
        before: BookData,
        after: BookData,
    },
}
impl Change {
    fn weight(&self) -> usize {
        match self {
            Self::Cell { before, after, .. } => 64 + before.len() + after.len(),
            Self::Batch { edits, styles, .. } => {
                128 + edits
                    .iter()
                    .map(|(_, before, after)| 96 + before.len() + after.len())
                    .sum::<usize>()
                    + styles.len() * 96
            }
            Self::Presentation { before, after, .. } => before.weight() + after.weight() + 128,
            Self::Structure { before, after } => before.weight() + after.weight() + 128,
        }
    }
}
#[derive(Default)]
struct CalculationCache {
    values: BTreeMap<CellRef, (Value, BTreeSet<CellRef>)>,
    reverse: BTreeMap<CellRef, BTreeSet<CellRef>>,
    edges: usize,
    calculations: u64,
    spills: Option<std::rc::Rc<super::arrays::SpillState>>,
}
impl CalculationCache {
    fn clear(&mut self) {
        self.values.clear();
        self.reverse.clear();
        self.edges = 0;
        self.spills = None;
    }
    fn remove(&mut self, root: CellRef) {
        let (_, deps) = self
            .values
            .remove(&root)
            .expect("reverse index roots exist");
        self.edges -= deps.len();
        for dep in deps {
            let users = self
                .reverse
                .get_mut(&dep)
                .expect("root dependencies indexed");
            users.remove(&root);
            if users.is_empty() {
                self.reverse.remove(&dep);
            }
        }
    }
    fn invalidate(&mut self, changed: CellRef) {
        if let Some(roots) = self.reverse.get(&changed).cloned() {
            for root in roots {
                self.remove(root);
            }
        }
    }
    fn insert(&mut self, root: CellRef, value: Value, deps: BTreeSet<CellRef>) {
        // An evaluation visits at most MAX_WORK cells, smaller than the edge budget.
        debug_assert!(deps.len() <= MAX_CACHE_EDGES);
        if self.values.len() >= MAX_CACHE_ENTRIES || self.edges + deps.len() > MAX_CACHE_EDGES {
            let spills = self.spills.take();
            self.clear();
            self.spills = spills;
        }
        for &dep in &deps {
            self.reverse.entry(dep).or_default().insert(root);
        }
        self.edges += deps.len();
        self.values.insert(root, (value, deps));
    }
}
pub struct Workbook {
    data: BookData,
    cache: RefCell<CalculationCache>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    history_bytes: usize,
}
impl Default for Workbook {
    fn default() -> Self {
        Self::from_sheet(Sheet::default())
    }
}
impl Workbook {
    pub fn from_sheet(sheet: Sheet) -> Self {
        Self::with_data(BookData {
            sheets: vec![NamedSheet {
                id: 1,
                name: "Sheet1".into(),
                sheet,
            }],
            next_id: 2,
            names: Vec::new(),
            tables: Vec::new(),
            pivots: Vec::new(),
        })
    }
    fn with_data(data: BookData) -> Self {
        Self {
            data,
            cache: RefCell::new(CalculationCache::default()),
            undo: VecDeque::new(),
            redo: Vec::new(),
            history_bytes: 0,
        }
    }
    pub fn from_sheets(sheets: Vec<(SheetId, String, Sheet)>) -> Result<Self, WorkbookEditError> {
        Self::from_sheets_and_names(sheets, Vec::new())
    }
    pub fn from_sheets_and_names(
        sheets: Vec<(SheetId, String, Sheet)>,
        names: Vec<NamedRange>,
    ) -> Result<Self, WorkbookEditError> {
        Self::from_sheets_with_metadata(sheets, names, Vec::new())
    }
    pub fn from_sheets_with_metadata(
        sheets: Vec<(SheetId, String, Sheet)>,
        names: Vec<NamedRange>,
        tables: Vec<TableSpec>,
    ) -> Result<Self, WorkbookEditError> {
        Self::from_sheets_with_analytics(sheets, names, tables, Vec::new())
    }
    pub fn from_sheets_with_analytics(
        sheets: Vec<(SheetId, String, Sheet)>,
        names: Vec<NamedRange>,
        tables: Vec<TableSpec>,
        pivots: Vec<super::PivotSpec>,
    ) -> Result<Self, WorkbookEditError> {
        if sheets.is_empty() || sheets.len() > MAX_SHEETS {
            return Err(WorkbookEditError::Limit);
        }
        let mut data = BookData {
            sheets: Vec::new(),
            next_id: 1,
            names: Vec::new(),
            tables: Vec::new(),
            pivots: Vec::new(),
        };
        for (id, name, sheet) in sheets {
            Self::check_name(&data, &name, None)?;
            if id == 0 || data.sheet(id).is_some() {
                return Err(WorkbookEditError::Limit);
            }
            data.next_id = data
                .next_id
                .max(id.checked_add(1).ok_or(WorkbookEditError::Limit)?);
            data.sheets.push(NamedSheet { id, name, sheet });
        }
        if data.bytes() > MAX_BOOK_INPUT
            || data.count() > MAX_BOOK_CELLS
            || data.presentation_count() > super::MAX_PRESENTATION_ITEMS
        {
            return Err(WorkbookEditError::Limit);
        }
        if names.len() > MAX_NAMES {
            return Err(WorkbookEditError::Limit);
        }
        for name in names {
            Self::validate_named_range(&data, &name.name, name.scope, name.sheet)?;
            if data
                .names
                .iter()
                .any(|n| n.scope == name.scope && n.name.eq_ignore_ascii_case(&name.name))
            {
                return Err(WorkbookEditError::DuplicateName);
            }
            data.names.push(name);
        }
        for table in tables {
            Self::validate_table(&data, &table.name, table.sheet, table.range, table.totals)?;
            data.tables.push(table);
        }
        if pivots.len() > super::MAX_PIVOTS {
            return Err(WorkbookEditError::Limit);
        }
        for pivot in pivots {
            pivot.resolved(&data)?;
            if data
                .pivots
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(&pivot.name))
            {
                return Err(WorkbookEditError::DuplicateName);
            }
            data.pivots.push(pivot);
        }
        Ok(Self::with_data(data))
    }
    pub fn pivots(&self) -> impl Iterator<Item = &super::PivotSpec> {
        self.data.pivots.iter()
    }
    pub fn define_pivot(&mut self, mut pivot: super::PivotSpec) -> Result<(), WorkbookEditError> {
        if pivot.table.is_none() {
            pivot.table = self
                .tables()
                .find(|t| t.sheet == pivot.sheet && t.range == pivot.range)
                .map(|t| t.name.clone());
        }
        pivot.resolved(&self.data)?;
        let mut after = self.data.clone();
        if let Some(old) = after
            .pivots
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&pivot.name))
        {
            if *old == pivot {
                return Ok(());
            }
            *old = pivot;
        } else {
            if after.pivots.len() >= super::MAX_PIVOTS {
                return Err(WorkbookEditError::Limit);
            }
            after.pivots.push(pivot);
        }
        self.structure(after)
    }
    pub fn remove_pivot(&mut self, name: &str) -> Result<(), WorkbookEditError> {
        let mut after = self.data.clone();
        let before = after.pivots.len();
        after.pivots.retain(|p| !p.name.eq_ignore_ascii_case(name));
        if before == after.pivots.len() {
            return Err(WorkbookEditError::InvalidName);
        }
        self.structure(after)
    }
    pub fn pivot_data(&self, name: &str) -> Result<super::PivotData, WorkbookEditError> {
        let pivot = self
            .pivots()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or(WorkbookEditError::InvalidName)?;
        super::pivot::calculate(&self.data, pivot)
    }
    pub fn pivot_spec(&self, name: &str) -> Result<super::PivotSpec, WorkbookEditError> {
        self.pivots()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or(WorkbookEditError::InvalidName)?
            .resolved(&self.data)
    }
    /// Write a values-only snapshot (not a second live pivot) into an empty rectangle.
    pub fn materialize_pivot(
        &mut self,
        name: &str,
        id: SheetId,
        target: Address,
    ) -> Result<(), WorkbookEditError> {
        let rows = self.pivot_data(name)?.snapshot_rows();
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut edits = Vec::new();
        for (r, row) in rows.into_iter().enumerate() {
            for (c, value) in row.into_iter().enumerate() {
                let address = Address::new(target.row() + r as u32, target.col() + c as u32)
                    .ok_or(WorkbookEditError::Limit)?;
                if !sheet.input(address).is_empty() || sheet.merged_range(address).is_some() {
                    return Err(WorkbookEditError::PartialReference);
                }
                edits.push((address, value));
            }
        }
        self.set_many(id, &edits)
    }
    fn validate_named_range(
        data: &BookData,
        name: &str,
        scope: Option<SheetId>,
        sheet: SheetId,
    ) -> Result<(), WorkbookEditError> {
        if !super::advanced_formulas::valid_identifier(name) {
            return Err(WorkbookEditError::InvalidName);
        }
        if data.sheet(sheet).is_none() || scope.is_some_and(|id| data.sheet(id).is_none()) {
            return Err(WorkbookEditError::MissingSheet);
        }
        Ok(())
    }
    pub fn tables(&self) -> impl Iterator<Item = &TableSpec> {
        self.data.tables.iter()
    }
    fn validate_table(
        data: &BookData,
        name: &str,
        sheet: SheetId,
        range: super::CellRange,
        totals: bool,
    ) -> Result<(), WorkbookEditError> {
        if !super::advanced_formulas::valid_identifier(name) {
            return Err(WorkbookEditError::InvalidName);
        }
        let extent = TableSpec {
            name: name.into(),
            sheet,
            range,
            totals,
        }
        .extent()
        .ok_or(WorkbookEditError::Limit)?;
        if data.tables.len() >= MAX_TABLES
            || extent.area() > MAX_BOOK_CELLS as u64
            || range.first().row() == range.last().row()
        {
            return Err(WorkbookEditError::Limit);
        }
        if data.tables.iter().any(|t| {
            t.name.eq_ignore_ascii_case(name)
                || (t.sheet == sheet && t.extent().is_some_and(|r| r.intersects(extent)))
        }) || data.names.iter().any(|n| n.name.eq_ignore_ascii_case(name))
        {
            return Err(WorkbookEditError::DuplicateName);
        }
        if data.sheet(sheet).is_none() {
            return Err(WorkbookEditError::MissingSheet);
        }
        Ok(())
    }
    pub fn define_table(
        &mut self,
        name: &str,
        sheet: SheetId,
        range: super::CellRange,
    ) -> Result<(), WorkbookEditError> {
        Self::validate_table(&self.data, name, sheet, range, false)?;
        let target = self.sheet(sheet).ok_or(WorkbookEditError::MissingSheet)?;
        let mut headers = BTreeSet::new();
        for col in range.first().col()..=range.last().col() {
            let header = target.input(Address::new(range.first().row(), col).unwrap());
            if header.is_empty()
                || header.len() > 128
                || header.starts_with(['=', '@', '#'])
                || header.contains(['[', ']', ',', '\n', '\r'])
                || !headers.insert(header.to_ascii_lowercase())
            {
                return Err(WorkbookEditError::InvalidName);
            }
        }
        let mut after = self.data.clone();
        after.tables.push(TableSpec {
            name: name.into(),
            sheet,
            range,
            totals: false,
        });
        self.structure(after)
    }
    fn table_total_input(table: &TableSpec, sheet: &Sheet, col: u32) -> String {
        if col == table.range.first().col() && col != table.range.last().col() {
            "Total".into()
        } else {
            let header = sheet.input(Address::new(table.range.first().row(), col).unwrap());
            format!("=SUM({}[{}])", table.name, header)
        }
    }
    /// Add an editable totals row, refusing to overwrite unrelated cells.
    /// Removing it clears only the generated cells, never user-edited contents.
    pub fn table_totals(&mut self, name: &str, enabled: bool) -> Result<(), WorkbookEditError> {
        let mut after = self.data.clone();
        let i = after
            .tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or(WorkbookEditError::InvalidName)?;
        let table = after.tables[i].clone();
        if table.totals == enabled {
            return Ok(());
        }
        let row = table
            .range
            .last()
            .row()
            .checked_add(1)
            .filter(|r| *r < super::ROWS)
            .ok_or(WorkbookEditError::Limit)?;
        let sheet = after.sheet_mut(table.sheet).expect("table sheet");
        for col in table.range.first().col()..=table.range.last().col() {
            let a = Address::new(row, col).unwrap();
            let generated = Self::table_total_input(&table, sheet, col);
            let existing = sheet.input(a);
            if enabled && !existing.is_empty()
                || !enabled && !existing.is_empty() && existing != generated
            {
                return Err(WorkbookEditError::PartialReference);
            }
            sheet
                .set(a, if enabled { &generated } else { "" })
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        after.tables[i].totals = enabled;
        self.structure(after)
    }
    /// Insert a data row immediately before a totals row, or extend into
    /// an empty adjacent row when the table has no totals.
    pub fn table_add_row(&mut self, name: &str) -> Result<(), WorkbookEditError> {
        let table = self
            .tables()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or(WorkbookEditError::InvalidName)?;
        let row = table.range.last().row() + 1;
        if table.totals {
            return self.edit_axis(table.sheet, super::Axis::Row, row, true);
        }
        let a = Address::new(row, table.range.last().col()).ok_or(WorkbookEditError::Limit)?;
        let mut after = self.data.clone();
        after
            .tables
            .iter_mut()
            .find(|t| t.name == table.name)
            .unwrap()
            .range = super::CellRange::new(table.range.first(), a);
        self.structure(after)
    }
    /// Sort table data only; header and optional totals row stay in place.
    pub fn sort_table(
        &mut self,
        name: &str,
        key: u32,
        descending: bool,
    ) -> Result<(), WorkbookEditError> {
        let table = self
            .tables()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or(WorkbookEditError::InvalidName)?;
        let start = Address::new(table.range.first().row() + 1, table.range.first().col())
            .expect("valid table");
        self.sort_rows(
            table.sheet,
            super::CellRange::new(start, table.range.last()),
            key,
            descending,
        )
    }
    /// One live filter per worksheet, scoped to the selected table.
    pub fn filter_table(
        &mut self,
        name: &str,
        criterion: Option<(u32, u8, String)>,
    ) -> Result<(), WorkbookEditError> {
        let table = self
            .tables()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or(WorkbookEditError::InvalidName)?;
        let rule = if let Some(clause) = criterion {
            Some(
                super::FilterRule::advanced(table.range, vec![clause])
                    .ok_or(WorkbookEditError::Limit)?,
            )
        } else {
            if self
                .sheet(table.sheet)
                .and_then(|s| s.filter())
                .is_some_and(|f| f.range() != table.range)
            {
                return Err(WorkbookEditError::PartialReference);
            }
            None
        };
        self.filter(table.sheet, rule)
    }
    pub fn remove_table(&mut self, name: &str) -> Result<(), WorkbookEditError> {
        let mut after = self.data.clone();
        let before = after.tables.len();
        if let Some(t) = after
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
        {
            for p in &mut after.pivots {
                if p.table
                    .as_ref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
                {
                    p.table = None;
                    p.sheet = t.sheet;
                    p.range = t.range;
                }
            }
        }
        after.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
        if before == after.tables.len() {
            return Err(WorkbookEditError::InvalidName);
        }
        self.structure(after)
    }
    pub fn named_ranges(&self) -> impl Iterator<Item = &NamedRange> {
        self.data.names.iter()
    }
    pub fn define_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        sheet: SheetId,
        range: super::CellRange,
    ) -> Result<(), WorkbookEditError> {
        Self::validate_named_range(&self.data, name, scope, sheet)?;
        if self.data.table(name).is_some() {
            return Err(WorkbookEditError::DuplicateName);
        }
        let mut after = self.data.clone();
        let named = NamedRange {
            name: name.into(),
            scope,
            sheet,
            range,
        };
        if let Some(existing) = after
            .names
            .iter_mut()
            .find(|n| n.scope == scope && n.name.eq_ignore_ascii_case(name))
        {
            if *existing == named {
                return Ok(());
            }
            *existing = named;
        } else {
            if after.names.len() >= MAX_NAMES {
                return Err(WorkbookEditError::Limit);
            }
            after.names.push(named);
        }
        self.structure(after)
    }
    pub fn remove_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self.data.clone();
        let old_len = after.names.len();
        after
            .names
            .retain(|n| !(n.scope == scope && n.name.eq_ignore_ascii_case(name)));
        if old_len == after.names.len() {
            return Err(WorkbookEditError::InvalidName);
        }
        self.structure(after)
    }
    pub fn first_sheet(&self) -> SheetId {
        self.data.sheets[0].id
    }
    pub fn sheets(&self) -> impl Iterator<Item = (SheetId, &str, &Sheet)> {
        self.data
            .sheets
            .iter()
            .map(|s| (s.id, s.name.as_str(), &s.sheet))
    }
    pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.data.sheet(id)
    }
    pub fn input(&self, id: SheetId, address: Address) -> &str {
        self.sheet(id).map_or("", |s| s.input(address))
    }
    pub fn calculations(&self) -> u64 {
        self.cache.borrow().calculations
    }
    fn spill_state(&self) -> Option<std::rc::Rc<super::arrays::SpillState>> {
        if !self.data.has_arrays() {
            return None;
        }
        let mut cache = self.cache.borrow_mut();
        if cache.spills.is_none() {
            cache.spills = super::arrays::build(Source::Book(&self.data));
        }
        cache.spills.clone()
    }
    /// A spill result is derived, not a saved input cell.
    pub fn spill_owner(&self, id: SheetId, address: Address) -> Option<Address> {
        self.spill_state()
            .and_then(|s| s.owner(CellRef { sheet: id, address }).map(|a| a.address))
    }
    pub fn spill_values(&self, id: SheetId) -> Vec<(Address, Value)> {
        self.spill_state().map_or_else(Vec::new, |s| {
            s.cells(id).map(|(a, v)| (a, v.clone())).collect()
        })
    }
    pub fn spill_shapes(&self, id: SheetId) -> Vec<(Address, u32, u32)> {
        self.spill_state()
            .map_or_else(Vec::new, |s| s.shapes(id).collect())
    }
    pub fn spill_shape(&self, id: SheetId, address: Address) -> Option<(u32, u32)> {
        self.spill_state().and_then(|s| {
            s.matrix(CellRef { sheet: id, address })
                .map(|m| (m.rows(), m.cols()))
        })
    }
    fn invalidate_cell(&mut self, cell: CellRef) {
        if self.data.has_arrays() || self.cache.get_mut().spills.is_some() {
            self.cache.get_mut().clear();
        } else {
            self.cache.get_mut().invalidate(cell);
        }
    }
    pub fn value(&self, id: SheetId, address: Address) -> Value {
        if self.sheet(id).is_none() {
            return Value::Error(CellError::Ref);
        }
        let cell = CellRef { sheet: id, address };
        let spills = self.spill_state();
        if let Some(v) = spills.as_ref().and_then(|s| s.value(cell)) {
            return v.unwrap_or_else(Value::Error);
        }
        let mut cache = self.cache.borrow_mut();
        if let Some((value, _)) = cache.values.get(&cell) {
            return value.clone();
        }
        let mut eval = Evaluation {
            trace: None,
            source: Source::Book(&self.data),
            spills,
            building: None,
            visited: Some(BTreeSet::new()),
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work: MAX_WORK,
            depth: 0,
        };
        let value = eval.cell(cell).unwrap_or_else(Value::Error);
        // Keep the cache for formulas, not strings or the visible blank grid.
        if self.input(id, address).starts_with('=') {
            cache.calculations = cache.calculations.saturating_add(1);
            cache.insert(
                cell,
                value.clone(),
                eval.visited.take().expect("workbook dependency collection"),
            );
        }
        value
    }
    /// Editor references, including an unsaved formula. This is a lexical
    /// audit, not the incremental evaluator's transitive dependency cache.
    pub fn formula_references(
        &self,
        id: SheetId,
        origin: Address,
        formula: &str,
    ) -> Result<Vec<super::FormulaReference>, CellError> {
        if self.sheet(id).is_none() {
            return Err(CellError::Ref);
        }
        if formula.len() > super::MAX_INPUT {
            return Err(CellError::Limit);
        }
        let mut eval = self.audit_evaluation(MAX_WORK);
        super::references::formula_references(&mut eval, id, origin, formula)
    }
    /// Explain evaluation of a committed formula without changing data,
    /// history or the normal incremental calculation cache.
    pub fn evaluate_formula_steps(
        &self,
        id: SheetId,
        origin: Address,
    ) -> Result<super::FormulaTrace, CellError> {
        let sheet = self.sheet(id).ok_or(CellError::Ref)?;
        if !sheet.input(origin).starts_with('=') {
            return Err(CellError::Value);
        }
        let target = CellRef {
            sheet: id,
            address: origin,
        };
        let mut eval = self.audit_evaluation(MAX_WORK);
        eval.trace = Some(super::TraceRecorder {
            target,
            steps: Vec::new(),
            truncated: false,
        });
        let result = eval.cell(target).unwrap_or_else(Value::Error).to_string();
        let trace = eval.trace.take().expect("audit recorder present");
        Ok(super::FormulaTrace {
            steps: trace.steps,
            result,
            truncated: trace.truncated,
        })
    }
    pub(super) fn audit_evaluation(&self, work: usize) -> Evaluation<'_> {
        Evaluation {
            trace: None,
            source: Source::Book(&self.data),
            spills: self.spill_state(),
            building: None,
            visited: None,
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work,
            depth: 0,
        }
    }
    /// Direct formula users anywhere in the workbook. Matches ranges without
    /// enumerating cells, with a single work budget and a 256-result cap.
    pub fn formula_dependents(
        &self,
        id: SheetId,
        origin: Address,
    ) -> Result<Vec<(SheetId, Address)>, CellError> {
        if self.sheet(id).is_none() {
            return Err(CellError::Ref);
        }
        let mut eval = self.audit_evaluation(MAX_BOOK_INPUT + MAX_WORK);
        let mut result = Vec::new();
        for (sheet, _, data) in self.sheets() {
            for (address, raw) in data.cells() {
                if !raw.starts_with('=') {
                    continue;
                }
                let refs = super::references::formula_references(&mut eval, sheet, address, raw)?;
                if refs
                    .iter()
                    .any(|r| r.sheet == id && r.range.contains(origin))
                {
                    if result.len() >= 256 {
                        return Err(CellError::Limit);
                    }
                    result.push((sheet, address));
                }
                eval.cache.clear();
            }
        }
        Ok(result)
    }
    fn check_name(
        data: &BookData,
        name: &str,
        except: Option<SheetId>,
    ) -> Result<(), WorkbookEditError> {
        if name.is_empty()
            || name.len() > 128
            || name.trim() != name
            || name.chars().any(char::is_control)
        {
            return Err(WorkbookEditError::InvalidName);
        }
        if data.find(name).is_some_and(|id| Some(id) != except) {
            return Err(WorkbookEditError::DuplicateName);
        }
        Ok(())
    }
    fn record(&mut self, change: Change) {
        self.history_bytes -= self.redo.iter().map(Change::weight).sum::<usize>();
        self.redo.clear();
        let weight = change.weight();
        // If one structural transaction is too large for the history budget,
        // reject it before mutation in structure(); ordinary cell edits fit.
        debug_assert!(weight <= MAX_HISTORY_BYTES);
        while self.undo.len() >= MAX_HISTORY || self.history_bytes + weight > MAX_HISTORY_BYTES {
            self.history_bytes -= self.undo.pop_front().expect("nonempty history").weight();
        }
        self.history_bytes += weight;
        self.undo.push_back(change);
    }
    pub fn set(
        &mut self,
        id: SheetId,
        address: Address,
        input: &str,
    ) -> Result<(), WorkbookEditError> {
        if self.sheet(id).is_some_and(Sheet::protected) {
            return Err(WorkbookEditError::Protected);
        }
        let before = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .input(address)
            .to_owned();
        if before == input {
            return Ok(());
        }
        if self.spill_owner(id, address).is_some() {
            return Err(WorkbookEditError::PartialReference);
        }
        if self.data.bytes() - before.len() + input.len() > MAX_BOOK_INPUT
            || (before.is_empty() && !input.is_empty() && self.data.count() >= MAX_BOOK_CELLS)
        {
            return Err(WorkbookEditError::Limit);
        }
        if let Some(tables) = self.expanded_tables(id, std::iter::once((address, input))) {
            let mut after = self.data.clone();
            after.tables = tables;
            after
                .sheet_mut(id)
                .unwrap()
                .set(address, input)
                .map_err(|_| WorkbookEditError::Limit)?;
            return self.structure(after);
        }
        self.data
            .sheet_mut(id)
            .unwrap()
            .set(address, input)
            .map_err(|_| WorkbookEditError::Limit)?;
        let cell = CellRef { sheet: id, address };
        self.invalidate_cell(cell);
        self.record(Change::Cell {
            cell,
            before,
            after: input.into(),
        });
        Ok(())
    }
    fn expanded_tables<'a>(
        &self,
        id: SheetId,
        inputs: impl Iterator<Item = (Address, &'a str)>,
    ) -> Option<Vec<TableSpec>> {
        if !self.data.tables.iter().any(|t| t.sheet == id && !t.totals) {
            return None;
        }
        let edited: Vec<_> = inputs
            .filter(|(_, v)| !v.is_empty())
            .map(|(a, _)| a)
            .collect();
        let mut tables = self.data.tables.clone();
        let mut changed = false;
        for table in tables.iter_mut().filter(|t| t.sheet == id && !t.totals) {
            let rows: BTreeSet<_> = edited
                .iter()
                .filter(|a| {
                    a.row() > table.range.last().row()
                        && (table.range.first().col()..=table.range.last().col()).contains(&a.col())
                })
                .map(|a| a.row())
                .collect();
            let mut last = table.range.last().row();
            for row in rows {
                if row != last + 1 {
                    break;
                }
                last = row;
            }
            if last != table.range.last().row() {
                changed = true;
                table.range = super::CellRange::new(
                    table.range.first(),
                    Address::new(last, table.range.last().col()).unwrap(),
                );
            }
        }
        changed.then_some(tables)
    }
    /// Apply a bounded range edit as one undoable transaction. Repeated
    /// addresses use the final input, and no mutation occurs on validation error.
    pub fn set_many(
        &mut self,
        id: SheetId,
        inputs: &[(Address, String)],
    ) -> Result<(), WorkbookEditError> {
        self.set_many_styled(id, inputs, &[])
    }
    /// One atomic clipboard/fill edit can change values and formatting together.
    pub fn set_many_styled(
        &mut self,
        id: SheetId,
        inputs: &[(Address, String)],
        formats: &[(Address, super::CellStyle)],
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        if sheet.protected() {
            return Err(WorkbookEditError::Protected);
        }
        if formats.len() > MAX_BOOK_CELLS
            || inputs.len() > MAX_BOOK_CELLS
            || inputs
                .iter()
                .try_fold(0_usize, |sum, (_, input)| sum.checked_add(input.len()))
                .is_none_or(|sum| sum > MAX_BOOK_INPUT)
        {
            return Err(WorkbookEditError::Limit);
        }
        let latest: BTreeMap<_, _> = inputs
            .iter()
            .map(|(a, value)| (*a, value.as_str()))
            .collect();
        if let Some(spills) = self.spill_state() {
            for (&address, &value) in &latest {
                if let Some(owner) = spills.owner(CellRef { sheet: id, address })
                    && (!value.is_empty() || latest.get(&owner.address) != Some(&""))
                {
                    return Err(WorkbookEditError::PartialReference);
                }
            }
        }
        let edits: Vec<_> = latest
            .into_iter()
            .filter_map(|(a, after)| {
                let before = sheet.input(a);
                (before != after).then(|| (a, before.to_owned(), after.to_owned()))
            })
            .collect();
        let latest_styles: BTreeMap<_, _> = formats.iter().copied().collect();
        let styles: Vec<_> = latest_styles
            .into_iter()
            .filter_map(|(a, after)| {
                let before = sheet.style(a);
                (before != after).then_some((a, before, after))
            })
            .collect();
        if edits.is_empty() && styles.is_empty() {
            return Ok(());
        }
        let mut staged = sheet.clone();
        let change = Change::Batch {
            sheet: id,
            edits,
            styles,
        };
        if change.weight() > MAX_HISTORY_BYTES {
            return Err(WorkbookEditError::Limit);
        }
        let Change::Batch { edits, styles, .. } = &change else {
            unreachable!()
        };
        apply_batch(&mut staged, edits, true).map_err(|_| WorkbookEditError::Limit)?;
        apply_batch_styles(&mut staged, styles, true).map_err(|_| WorkbookEditError::Limit)?;
        if self.data.bytes() - sheet.bytes + staged.bytes > MAX_BOOK_INPUT
            || self.data.count() - sheet.len() + staged.len() > MAX_BOOK_CELLS
            || self.data.presentation_count() - sheet.presentation.len() + staged.presentation.len()
                > super::MAX_PRESENTATION_ITEMS
        {
            return Err(WorkbookEditError::Limit);
        }
        if let Some(tables) =
            self.expanded_tables(id, edits.iter().map(|(a, _, v)| (*a, v.as_str())))
        {
            let mut after = self.data.clone();
            after.tables = tables;
            *after.sheet_mut(id).expect("validated worksheet") = staged;
            return self.structure(after);
        }
        *self.data.sheet_mut(id).expect("validated worksheet") = staged;
        for (address, _, _) in edits {
            self.invalidate_cell(CellRef {
                sheet: id,
                address: *address,
            });
        }
        self.record(change);
        Ok(())
    }

    /// Copy a rectangle, taking a snapshot before changing overlapping cells.
    /// Relative formula references shift with their cell; absolute anchors stay.
    pub fn copy_range(
        &mut self,
        from: SheetId,
        first: Address,
        last: Address,
        to: SheetId,
        target: Address,
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(from).ok_or(WorkbookEditError::MissingSheet)?;
        let payload = Self::capture_range(sheet, first, last, target)?;
        self.apply_copy(payload, to, target)
    }

    /// Paste a previously captured sheet snapshot, not the live source.
    /// Useful for native clipboard transfers after the original is edited.
    pub fn copy_snapshot(
        &mut self,
        sheet: &Sheet,
        source: super::CellRange,
        to: SheetId,
        target: Address,
    ) -> Result<(), WorkbookEditError> {
        let payload = Self::capture_range(sheet, source.first(), source.last(), target)?;
        self.apply_copy(payload, to, target)
    }
    fn capture_range(
        sheet: &Sheet,
        first: Address,
        last: Address,
        target: Address,
    ) -> Result<RangeCopy, WorkbookEditError> {
        let top = first.row.min(last.row);
        let left = first.col.min(last.col);
        let rows = first.row.abs_diff(last.row) + 1;
        let cols = first.col.abs_diff(last.col) + 1;
        if u64::from(rows) * u64::from(cols) > MAX_BOOK_CELLS as u64
            || Address::new(target.row + rows - 1, target.col + cols - 1).is_none()
        {
            return Err(WorkbookEditError::Limit);
        }
        let delta_row = target.row as i32 - top as i32;
        let delta_col = target.col as i32 - left as i32;
        let mut edits = Vec::with_capacity((rows * cols) as usize);
        let mut formats = Vec::with_capacity((rows * cols) as usize);
        for r in 0..rows {
            for c in 0..cols {
                let source = Address {
                    row: top + r,
                    col: left + c,
                };
                let dest = Address {
                    row: target.row + r,
                    col: target.col + c,
                };
                formats.push((dest, sheet.style(source)));
                edits.push((
                    dest,
                    super::translate_formula(sheet.input(source), delta_row, delta_col),
                ));
            }
        }
        let source = super::CellRange::new(first, last);
        if sheet
            .merged_ranges()
            .any(|r| r.intersects(source) && !source.contains_range(r))
        {
            return Err(WorkbookEditError::MergedCells);
        }
        let merges: Vec<_> = sheet
            .merged_ranges()
            .filter(|r| source.contains_range(*r))
            .collect();
        let rules: Vec<_> = sheet
            .conditional_rules()
            .filter(|rule| {
                let (a, b, _, _, _) = rule.parts();
                source.contains_range(super::CellRange::new(a, b))
            })
            .collect();
        let validations: Vec<_> = sheet
            .validations()
            .filter(|r| source.contains_range(r.range()))
            .cloned()
            .collect();
        Ok(RangeCopy {
            annotations: sheet
                .annotations()
                .filter(|(a, _)| source.contains(*a))
                .map(|(a, n)| (source.translate(a, target), n.clone()))
                .collect(),
            source,
            edits,
            formats,
            merges,
            rules,
            rich_rules: sheet
                .rich_conditions()
                .filter(|r| source.contains_range(r.range()))
                .cloned()
                .collect(),
            validations,
        })
    }

    fn apply_copy(
        &mut self,
        payload: RangeCopy,
        to: SheetId,
        target: Address,
    ) -> Result<(), WorkbookEditError> {
        let RangeCopy {
            annotations,
            source,
            edits,
            formats,
            merges,
            rules,
            rich_rules,
            validations,
        } = payload;
        let dest = source.at(target).ok_or(WorkbookEditError::Limit)?;
        if let Some(spills) = self.spill_state()
            && spills.cells(to).any(|(a, _)| dest.contains(a))
        {
            return Err(WorkbookEditError::PartialReference);
        }
        let target_sheet = self.sheet(to).ok_or(WorkbookEditError::MissingSheet)?;
        if target_sheet
            .merged_ranges()
            .any(|r| r.intersects(dest) && !dest.contains_range(r))
        {
            return Err(WorkbookEditError::MergedCells);
        }
        if annotations.is_empty()
            && !target_sheet.annotations().any(|(a, _)| dest.contains(a))
            && merges.is_empty()
            && rules.is_empty()
            && rich_rules.is_empty()
            && validations.is_empty()
            && !target_sheet.merged_ranges().any(|r| r.intersects(dest))
        {
            return self.set_many_styled(to, &edits, &formats);
        }
        let mut after = self.data.clone();
        if let Some(tables) = self.expanded_tables(to, edits.iter().map(|(a, v)| (*a, v.as_str())))
        {
            after.tables = tables;
        }
        let staged = after.sheet_mut(to).expect("target sheet");
        staged.presentation.merges.retain(|r| !r.intersects(dest));
        staged
            .presentation
            .annotations
            .retain(|a, _| !dest.contains(*a));
        for (a, n) in annotations {
            staged
                .annotate(a, n)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        if !validations.is_empty() {
            staged
                .presentation
                .validations
                .retain(|r| !dest.contains_range(r.range()));
        }
        for (address, _) in &edits {
            staged
                .set(*address, "")
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for (address, _) in &formats {
            staged
                .set_style(*address, super::CellStyle::default())
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for (address, input) in &edits {
            staged
                .set(*address, input)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for (address, style) in formats {
            staged
                .set_style(address, style)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for range in merges {
            staged
                .add_merged_range(super::CellRange::new(
                    source.translate(range.first(), target),
                    source.translate(range.last(), target),
                ))
                .map_err(|_| WorkbookEditError::MergedCells)?;
        }
        for rule in rules {
            let (a, b, op, t, bg) = rule.parts();
            staged
                .add_conditional_rule(
                    super::ConditionalRule::new(
                        source.translate(a, target),
                        source.translate(b, target),
                        op,
                        t,
                        bg,
                    )
                    .expect("translated rule"),
                )
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for rule in rich_rules {
            let r = rule.range();
            let moved = super::CellRange::new(
                source.translate(r.first(), target),
                source.translate(r.last(), target),
            );
            staged
                .add_rich_condition(rule.with_range(moved).ok_or(WorkbookEditError::Limit)?)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for rule in validations {
            let r = rule.range();
            let moved = super::CellRange::new(
                source.translate(r.first(), target),
                source.translate(r.last(), target),
            );
            staged
                .add_validation(rule.with_range(moved))
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        self.structure(after)
    }

    /// Cut a rectangle as one transaction, moving inputs, styles and references.
    /// Reject a range formula that would become a disjoint union rather than
    /// silently changing its meaning.
    pub fn move_range(
        &mut self,
        from: SheetId,
        source: super::CellRange,
        to: SheetId,
        target: Address,
    ) -> Result<(), WorkbookEditError> {
        let source_name = self
            .data
            .sheets
            .iter()
            .find(|s| s.id == from)
            .ok_or(WorkbookEditError::MissingSheet)?
            .name
            .clone();
        let target_name = self
            .data
            .sheets
            .iter()
            .find(|s| s.id == to)
            .ok_or(WorkbookEditError::MissingSheet)?
            .name
            .clone();
        if source.area() > MAX_BOOK_CELLS as u64 {
            return Err(WorkbookEditError::Limit);
        }
        let dest = source.at(target).ok_or(WorkbookEditError::Limit)?;
        if let Some(spills) = self.spill_state() {
            let bounds = |(anchor, rows, cols): (Address, u32, u32)| {
                super::CellRange::new(
                    anchor,
                    Address::new(anchor.row() + rows - 1, anchor.col() + cols - 1)
                        .expect("bounded spill"),
                )
            };
            if spills
                .shapes(from)
                .map(bounds)
                .any(|r| r.intersects(source) && !source.contains_range(r))
                || spills.shapes(to).map(bounds).any(|r| {
                    r.intersects(dest)
                        && !(from == to && source.contains_range(r))
                        && !dest.contains_range(r)
                })
            {
                return Err(WorkbookEditError::PartialReference);
            }
            if spills.cells(from).any(|(a, _)| {
                source.contains(a)
                    && spills
                        .owner(CellRef {
                            sheet: from,
                            address: a,
                        })
                        .is_some_and(|owner| !source.contains(owner.address))
            }) {
                return Err(WorkbookEditError::PartialReference);
            }
            if spills
                .cells(to)
                .any(|(a, _)| dest.contains(a) && !(from == to && source.contains(a)))
            {
                return Err(WorkbookEditError::PartialReference);
            }
        }
        if from == to && source.first() == target {
            return Ok(());
        }
        let edit = super::references::MoveEdit {
            source,
            source_name: &source_name,
            target,
            target_name: &target_name,
        };
        let mut after = self.data.clone();
        for name in &mut after.names {
            if name.sheet == from && name.range.intersects(source) {
                if !source.contains_range(name.range) {
                    return Err(WorkbookEditError::PartialReference);
                }
                name.range = super::CellRange::new(
                    source.translate(name.range.first(), target),
                    source.translate(name.range.last(), target),
                );
                name.sheet = to;
            }
        }
        for pivot in &mut after.pivots {
            if pivot.table.is_none() && pivot.sheet == from && pivot.range.intersects(source) {
                if !source.contains_range(pivot.range) {
                    return Err(WorkbookEditError::PartialReference);
                }
                pivot.range = super::CellRange::new(
                    source.translate(pivot.range.first(), target),
                    source.translate(pivot.range.last(), target),
                );
                pivot.sheet = to;
            }
        }
        for table in &mut after.tables {
            if table.sheet == from
                && table
                    .extent()
                    .ok_or(WorkbookEditError::Limit)?
                    .intersects(source)
            {
                if !source.contains_range(table.extent().ok_or(WorkbookEditError::Limit)?) {
                    return Err(WorkbookEditError::PartialReference);
                }
                table.range = super::CellRange::new(
                    source.translate(table.range.first(), target),
                    source.translate(table.range.last(), target),
                );
                table.sheet = to;
            } else if table.sheet == to
                && table
                    .extent()
                    .ok_or(WorkbookEditError::Limit)?
                    .intersects(dest)
            {
                return Err(WorkbookEditError::PartialReference);
            }
        }
        if after.tables.iter().enumerate().any(|(i, t)| {
            after.tables[..i].iter().any(|other| {
                other.sheet == t.sheet
                    && other
                        .extent()
                        .zip(t.extent())
                        .is_some_and(|(a, b)| a.intersects(b))
            })
        }) {
            return Err(WorkbookEditError::PartialReference);
        }
        let source_sheet = self.sheet(from).expect("source sheet");
        let target_sheet = self.sheet(to).expect("target sheet");
        if source_sheet
            .merged_ranges()
            .any(|r| r.intersects(source) && !source.contains_range(r))
            || target_sheet.merged_ranges().any(|r| {
                r.intersects(dest)
                    && !(from == to && source.contains_range(r))
                    && !dest.contains_range(r)
            })
        {
            return Err(WorkbookEditError::MergedCells);
        }
        let moved_annotations: Vec<_> = source_sheet
            .annotations()
            .filter(|(a, _)| source.contains(*a))
            .map(|(a, n)| (source.translate(a, target), n.clone()))
            .collect();
        after
            .sheet_mut(from)
            .expect("source sheet")
            .presentation
            .annotations
            .retain(|a, _| !source.contains(*a));
        let dest_sheet = after.sheet_mut(to).expect("target sheet");
        dest_sheet
            .presentation
            .annotations
            .retain(|a, _| !dest.contains(*a));
        for (a, n) in moved_annotations {
            dest_sheet
                .annotate(a, n)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        let moved_merges: Vec<_> = source_sheet
            .merged_ranges()
            .filter(|r| source.contains_range(*r))
            .collect();
        let moved_rules: Vec<_> = source_sheet
            .conditional_rules()
            .filter(|rule| {
                let (a, b, _, _, _) = rule.parts();
                source.contains_range(super::CellRange::new(a, b))
            })
            .collect();
        if source_sheet
            .charts()
            .any(|c| c.range().intersects(source) && !source.contains_range(c.range()))
        {
            return Err(WorkbookEditError::PartialReference);
        }
        let moved_rich: Vec<_> = source_sheet
            .rich_conditions()
            .filter(|r| source.contains_range(r.range()))
            .cloned()
            .collect();
        let moved_charts: Vec<_> = source_sheet
            .charts()
            .filter(|c| source.contains_range(c.range()))
            .cloned()
            .collect();
        let moved_validations: Vec<_> = source_sheet
            .validations()
            .filter(|r| source.contains_range(r.range()))
            .cloned()
            .collect();
        for named in &mut after.sheets {
            named.sheet.cells.clear();
            named.sheet.array_candidates.clear();
            named.sheet.bytes = 0;
            if named.id == from {
                named
                    .sheet
                    .presentation
                    .styles
                    .retain(|a, _| !source.contains(*a));
                named
                    .sheet
                    .presentation
                    .merges
                    .retain(|r| !source.contains_range(*r));
                named
                    .sheet
                    .presentation
                    .conditions
                    .retain(|rule| !moved_rules.contains(rule));
                named
                    .sheet
                    .presentation
                    .rich_conditions
                    .retain(|r| !moved_rich.contains(r));
                named
                    .sheet
                    .presentation
                    .validations
                    .retain(|r| !source.contains_range(r.range()));
                named
                    .sheet
                    .presentation
                    .charts
                    .retain(|c| !source.contains_range(c.range()));
            }
            if named.id == to {
                named
                    .sheet
                    .presentation
                    .styles
                    .retain(|a, _| !dest.contains(*a));
                named
                    .sheet
                    .presentation
                    .merges
                    .retain(|r| !r.intersects(dest));
                if !moved_validations.is_empty() {
                    named
                        .sheet
                        .presentation
                        .validations
                        .retain(|r| !dest.contains_range(r.range()));
                }
            }
        }
        for named in &self.data.sheets {
            for (address, input) in named.sheet.cells() {
                let moved = named.id == from && source.contains(address);
                if !moved && named.id == to && dest.contains(address) {
                    continue;
                }
                let (id, address, local) = if moved {
                    (to, source.translate(address, target), target_name.as_str())
                } else {
                    (named.id, address, named.name.as_str())
                };
                let rewritten = super::references::rewrite_move(input, &named.name, local, &edit)?;
                after
                    .sheet_mut(id)
                    .expect("existing sheet")
                    .set(address, &rewritten)
                    .map_err(|_| WorkbookEditError::Limit)?;
            }
        }
        for (address, style) in self.sheet(from).expect("source sheet").styles() {
            if source.contains(address) {
                after
                    .sheet_mut(to)
                    .expect("target sheet")
                    .set_style(source.translate(address, target), style)
                    .map_err(|_| WorkbookEditError::Limit)?;
            }
        }
        let target_sheet = after.sheet_mut(to).expect("target sheet");
        for range in moved_merges {
            let moved = super::CellRange::new(
                source.translate(range.first(), target),
                source.translate(range.last(), target),
            );
            target_sheet
                .add_merged_range(moved)
                .map_err(|_| WorkbookEditError::MergedCells)?;
        }
        for rule in moved_rules {
            let (a, b, op, t, bg) = rule.parts();
            target_sheet
                .add_conditional_rule(
                    super::ConditionalRule::new(
                        source.translate(a, target),
                        source.translate(b, target),
                        op,
                        t,
                        bg,
                    )
                    .expect("translated rule"),
                )
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for rule in moved_rich {
            let r = rule.range();
            let moved = super::CellRange::new(
                source.translate(r.first(), target),
                source.translate(r.last(), target),
            );
            target_sheet
                .add_rich_condition(rule.with_range(moved).ok_or(WorkbookEditError::Limit)?)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for chart in moved_charts {
            let r = chart.range();
            let moved = super::CellRange::new(
                source.translate(r.first(), target),
                source.translate(r.last(), target),
            );
            target_sheet
                .add_chart(
                    super::ChartSpec::new(moved, chart.kind(), chart.title().to_owned())
                        .expect("translated chart"),
                )
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        for rule in moved_validations {
            let r = rule.range();
            let moved = super::CellRange::new(
                source.translate(r.first(), target),
                source.translate(r.last(), target),
            );
            target_sheet
                .add_validation(rule.with_range(moved))
                .map_err(|_| WorkbookEditError::Limit)?;
        }
        self.structure(after)
    }

    /// Stable sort by a column within a selected rectangle. Blank keys stay
    /// last in either direction. Inputs and formats travel together, relative
    /// references in moved formulas are translated just like a row copy.
    pub fn sort_rows(
        &mut self,
        id: SheetId,
        range: super::CellRange,
        key: u32,
        descending: bool,
    ) -> Result<(), WorkbookEditError> {
        self.sort_rows_by(id, range, &[(key, descending)])
    }

    /// Stable lexicographic order by up to eight selected key columns.
    pub fn sort_rows_by(
        &mut self,
        id: SheetId,
        range: super::CellRange,
        keys: &[(u32, bool)],
    ) -> Result<(), WorkbookEditError> {
        self.validate_data_range(id, range, &keys.iter().map(|k| k.0).collect::<Vec<_>>())?;
        let mut rows = self.data_keys(id, range, &keys.iter().map(|k| k.0).collect::<Vec<_>>())?;
        rows.sort_by(|(_, a), (_, b)| {
            let rank = |v: &Value| match v {
                Value::Blank => 2,
                Value::Error(_) => 1,
                _ => 0,
            };
            for ((a, b), (_, descending)) in a.iter().zip(b).zip(keys) {
                let rank_order = rank(a).cmp(&rank(b));
                if !rank_order.is_eq() {
                    return rank_order;
                }
                let order = super::compare_values(a, b);
                if !order.is_eq() {
                    return if *descending { order.reverse() } else { order };
                }
            }
            std::cmp::Ordering::Equal
        });
        self.rewrite_data_rows(
            id,
            range,
            &rows.into_iter().map(|(r, _)| r).collect::<Vec<_>>(),
        )
    }

    fn validate_data_range(
        &self,
        id: SheetId,
        range: super::CellRange,
        keys: &[u32],
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        if range.area() > MAX_BOOK_CELLS as u64
            || keys.is_empty()
            || keys.len() > 8
            || keys
                .iter()
                .any(|&k| k < range.first().col() || k > range.last().col())
            || keys.iter().collect::<BTreeSet<_>>().len() != keys.len()
        {
            return Err(WorkbookEditError::Limit);
        }
        if sheet.merged_ranges().any(|r| r.intersects(range)) {
            return Err(WorkbookEditError::MergedCells);
        }
        if self.spill_state().is_some_and(|sp| {
            (range.first().row()..=range.last().row()).any(|row| {
                (range.first().col()..=range.last().col()).any(|col| {
                    sp.owner(CellRef {
                        sheet: id,
                        address: Address { row, col },
                    })
                    .is_some()
                })
            })
        }) {
            return Err(WorkbookEditError::PartialReference);
        }
        Ok(())
    }

    fn data_keys(
        &self,
        id: SheetId,
        range: super::CellRange,
        keys: &[u32],
    ) -> Result<Vec<(u32, Vec<Value>)>, WorkbookEditError> {
        // Share a budget across all columns and rows; don't retain a per-key cache.
        let mut eval = Evaluation {
            trace: None,
            source: Source::Book(&self.data),
            spills: self.spill_state(),
            building: None,
            visited: None,
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work: MAX_WORK * 4,
            depth: 0,
        };
        let mut text_bytes = 0;
        let mut result = Vec::new();
        for row in range.first().row()..=range.last().row() {
            let mut values = Vec::with_capacity(keys.len());
            for &col in keys {
                let value = match eval.cell(CellRef {
                    sheet: id,
                    address: Address { row, col },
                }) {
                    Ok(v) => v,
                    Err(CellError::Limit) => return Err(WorkbookEditError::Limit),
                    Err(e) => Value::Error(e),
                };
                if let Value::Text(ref text) = value {
                    text_bytes += text.len();
                    if text_bytes > MAX_BOOK_INPUT {
                        return Err(WorkbookEditError::Limit);
                    }
                }
                values.push(value);
                eval.cache.clear();
            }
            result.push((row, values));
        }
        Ok(result)
    }

    fn rewrite_data_rows(
        &mut self,
        id: SheetId,
        range: super::CellRange,
        rows: &[u32],
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut inputs = Vec::new();
        let mut styles = Vec::new();
        let mut bytes = 0;
        for to in range.first().row()..=range.last().row() {
            let from = rows.get((to - range.first().row()) as usize).copied();
            if from == Some(to) {
                continue;
            }
            for col in range.first().col()..=range.last().col() {
                let dest = Address { row: to, col };
                let (raw, style) = from.map_or_else(
                    || (String::new(), super::CellStyle::default()),
                    |from| {
                        let addr = Address { row: from, col };
                        (
                            super::translate_formula(sheet.input(addr), to as i32 - from as i32, 0),
                            sheet.style(addr),
                        )
                    },
                );
                bytes += raw.len();
                if bytes > MAX_BOOK_INPUT {
                    return Err(WorkbookEditError::Limit);
                }
                inputs.push((dest, raw));
                styles.push((dest, style));
            }
        }
        if sheet.annotations().any(|(a, _)| range.contains(a)) {
            let mut after = self.data.clone();
            let staged = after.sheet_mut(id).expect("validated sheet");
            let edits: Vec<_> = inputs
                .iter()
                .map(|(a, v)| (*a, sheet.input(*a).to_owned(), v.clone()))
                .collect();
            let style_edits: Vec<_> = styles
                .iter()
                .map(|(a, v)| (*a, sheet.style(*a), *v))
                .collect();
            apply_batch(staged, &edits, true).map_err(|_| WorkbookEditError::Limit)?;
            apply_batch_styles(staged, &style_edits, true).map_err(|_| WorkbookEditError::Limit)?;
            staged
                .presentation
                .annotations
                .retain(|a, _| !range.contains(*a));
            let positions: BTreeMap<_, _> = rows
                .iter()
                .enumerate()
                .map(|(i, &from)| (from, range.first().row() + i as u32))
                .collect();
            for (a, n) in sheet.annotations().filter(|(a, _)| range.contains(*a)) {
                if let Some(&to) = positions.get(&a.row()) {
                    staged
                        .annotate(
                            Address {
                                row: to,
                                col: a.col(),
                            },
                            n.clone(),
                        )
                        .map_err(|_| WorkbookEditError::Limit)?;
                }
            }
            return self.structure(after);
        }
        self.set_many_styled(id, &inputs, &styles)
    }

    /// Compact the selected rectangle, keeping the first occurrence of each
    /// calculated key tuple. Contents outside this rectangle are not shifted.
    pub fn remove_duplicates(
        &mut self,
        id: SheetId,
        range: super::CellRange,
        keys: &[u32],
    ) -> Result<usize, WorkbookEditError> {
        self.validate_data_range(id, range, keys)?;
        let rows = self.data_keys(id, range, keys)?;
        let mut seen = BTreeSet::new();
        let unique: Vec<_> = rows
            .into_iter()
            .filter_map(|(row, vs)| {
                let tuple: Vec<_> = vs
                    .iter()
                    .map(|v| v.to_string().to_ascii_lowercase())
                    .collect();
                seen.insert(tuple).then_some(row)
            })
            .collect();
        let removed = (range.last().row() - range.first().row() + 1) as usize - unique.len();
        self.rewrite_data_rows(id, range, &unique)?;
        Ok(removed)
    }

    /// Split literal text in a single column by a specified delimiter. Quotes
    /// protect embedded delimiters and doubled quotes form one literal quote.
    /// Refuse occupied output cells, formulas, merged cells and spill children.
    pub fn text_to_columns(
        &mut self,
        id: SheetId,
        range: super::CellRange,
        delimiter: char,
    ) -> Result<usize, WorkbookEditError> {
        self.validate_data_range(id, range, &[range.first().col()])?;
        if range.first().col() != range.last().col()
            || matches!(delimiter, '\n' | '\r' | '"' | '\0')
        {
            return Err(WorkbookEditError::Limit);
        }
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut edits = Vec::new();
        let mut bytes = 0;
        let mut width = 1;
        for row in range.first().row()..=range.last().row() {
            let raw = sheet.input(Address {
                row,
                col: range.first().col(),
            });
            if raw.starts_with('=') {
                return Err(WorkbookEditError::PartialReference);
            }
            let fields = split_delimited(raw.strip_prefix('\'').unwrap_or(raw), delimiter)?;
            width = width.max(fields.len());
            for (offset, mut value) in fields.into_iter().enumerate() {
                let address = Address::new(row, range.first().col() + offset as u32)
                    .ok_or(WorkbookEditError::Limit)?;
                if offset > 0
                    && (!sheet.input(address).is_empty()
                        || sheet.merged_ranges().any(|r| r.contains(address)))
                {
                    return Err(WorkbookEditError::PartialReference);
                }
                // Never interpret a new text field as an executable formula.
                if value.starts_with(['=', '\'']) {
                    value.insert(0, '\'');
                }
                bytes += value.len();
                if edits.len() >= MAX_BOOK_CELLS || bytes > MAX_BOOK_INPUT {
                    return Err(WorkbookEditError::Limit);
                }
                edits.push((address, value));
            }
        }
        self.set_many(id, &edits)?;
        Ok(width)
    }
    /// Find the next occupied cell containing a literal in the raw input.
    /// Starts after the anchor and wraps once; ASCII case folding is optional.
    pub fn find_next(
        &self,
        id: SheetId,
        query: &str,
        after: Address,
        case_sensitive: bool,
    ) -> Result<Option<Address>, WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        if query.is_empty() || query.len() > super::MAX_INPUT {
            return Err(WorkbookEditError::Limit);
        }
        let query = if case_sensitive {
            query.to_owned()
        } else {
            query.to_ascii_lowercase()
        };
        let contains = |text: &str| {
            if case_sensitive {
                text.contains(&query)
            } else {
                text.to_ascii_lowercase().contains(&query)
            }
        };
        Ok(sheet
            .cells()
            .filter(|(a, _)| *a > after)
            .chain(sheet.cells().filter(|(a, _)| *a <= after))
            .find(|(_, text)| contains(text))
            .map(|(a, _)| a))
    }
    /// Workbook order, then row-major occupied cells; wrap back to the anchor.
    pub fn find_next_workbook(
        &self,
        id: SheetId,
        query: &str,
        after: Address,
        case_sensitive: bool,
    ) -> Result<Option<(SheetId, Address)>, WorkbookEditError> {
        let Some(index) = self.data.sheets.iter().position(|s| s.id == id) else {
            return Err(WorkbookEditError::MissingSheet);
        };
        if query.is_empty() || query.len() > super::MAX_INPUT {
            return Err(WorkbookEditError::Limit);
        }
        let query = if case_sensitive {
            query.to_owned()
        } else {
            query.to_ascii_lowercase()
        };
        let matches = |text: &str| {
            if case_sensitive {
                text.contains(&query)
            } else {
                text.to_ascii_lowercase().contains(&query)
            }
        };
        let current = &self.data.sheets[index].sheet;
        if let Some((address, _)) = current
            .cells()
            .find(|(a, text)| *a > after && matches(text))
        {
            return Ok(Some((id, address)));
        }
        for named in self.data.sheets[index + 1..]
            .iter()
            .chain(&self.data.sheets[..index])
        {
            if let Some((address, _)) = named.sheet.cells().find(|(_, text)| matches(text)) {
                return Ok(Some((named.id, address)));
            }
        }
        Ok(current
            .cells()
            .find(|(a, text)| *a <= after && matches(text))
            .map(|(address, _)| (id, address)))
    }

    /// Replace literal occurrences across occupied raw inputs, not displayed
    /// calculated text. The entire operation validates before changing cells.
    pub fn replace_all(
        &mut self,
        id: SheetId,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
    ) -> Result<usize, WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let edits = replacement_edits(sheet, query, replacement, case_sensitive)?;
        let count = edits.len();
        let edits = edits
            .into_iter()
            .map(|(a, _, v)| (a, v))
            .collect::<Vec<_>>();
        self.set_many(id, &edits)?;
        Ok(count)
    }
    /// Replace raw inputs on all sheets, validating every sheet before an
    /// atomic workbook history entry. No new addresses or table rows are added.
    pub fn replace_all_workbook(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
    ) -> Result<usize, WorkbookEditError> {
        let mut staged = self.data.clone();
        let mut count = 0;
        for named in &mut staged.sheets {
            let edits = replacement_edits(&named.sheet, query, replacement, case_sensitive)?;
            count += edits.len();
            apply_batch(&mut named.sheet, &edits, true).map_err(|_| WorkbookEditError::Limit)?;
        }
        if count > 0 {
            self.structure(staged)?;
        }
        Ok(count)
    }

    /// Insert or delete a row or column, shifting occupied cells and rewriting
    /// references on every worksheet. The structural action is undoable.
    pub fn edit_axis(
        &mut self,
        id: SheetId,
        axis: super::Axis,
        index: u32,
        insert: bool,
    ) -> Result<(), WorkbookEditError> {
        if self.sheet(id).is_some_and(Sheet::protected) {
            return Err(WorkbookEditError::Protected);
        }
        let target = self
            .data
            .sheets
            .iter()
            .find(|s| s.id == id)
            .ok_or(WorkbookEditError::MissingSheet)?;
        if index >= axis.limit() {
            return Err(WorkbookEditError::Limit);
        }
        let edit = super::references::AxisEdit {
            axis,
            index,
            insert,
        };
        let mut after = self.data.clone();
        for name in &mut after.names {
            if name.sheet != id {
                continue;
            }
            let first = edit.endpoint(name.range.first(), name.range.last());
            let last = edit.endpoint(name.range.last(), name.range.first());
            match (first, last) {
                (Some(a), Some(b)) => name.range = super::CellRange::new(a, b),
                _ if insert => return Err(WorkbookEditError::Limit),
                _ => name.sheet = 0, // Deleted entire named range; remove below.
            }
        }
        after.names.retain(|n| n.sheet != 0);
        for table in &mut after.tables {
            if table.sheet != id {
                continue;
            }
            if table.totals && axis == super::Axis::Row && index == table.range.last().row() + 1 {
                if insert {
                    let end = Address::new(index, table.range.last().col())
                        .ok_or(WorkbookEditError::Limit)?;
                    table.range = super::CellRange::new(table.range.first(), end);
                } else {
                    table.totals = false;
                }
            } else if !insert && axis == super::Axis::Row && index == table.range.first().row() {
                table.sheet = 0;
            } else {
                match table.range.shifted(&edit) {
                    Some(range) if range.first().row() != range.last().row() => table.range = range,
                    _ if !insert => table.sheet = 0,
                    _ => return Err(WorkbookEditError::Limit),
                }
            }
        }
        after.tables.retain(|t| t.sheet != 0);
        for pivot in &mut after.pivots {
            let old = pivot.resolved(&self.data)?;
            if old.sheet != id {
                continue;
            }
            let Some(range) = old.range.shifted(&edit) else {
                pivot.sheet = 0;
                continue;
            };
            if !insert && axis == super::Axis::Row && index == old.range.first().row()
                || range.first().row() == range.last().row()
            {
                pivot.sheet = 0;
                continue;
            }
            let col = |offset: u32| -> Option<u32> {
                edit.move_address(Address::new(
                    old.range.first().row(),
                    old.range.first().col() + offset,
                )?)
                .map(|a| a.col() - range.first().col())
            };
            if axis == super::Axis::Column {
                let Some(row_group) = col(old.row_group) else {
                    return Err(WorkbookEditError::PartialReference);
                };
                let Some(value) = col(old.value) else {
                    return Err(WorkbookEditError::PartialReference);
                };
                pivot.layout.additional_rows = old
                    .layout
                    .additional_rows
                    .into_iter()
                    .map(|c| col(c).ok_or(WorkbookEditError::PartialReference))
                    .collect::<Result<Vec<_>, _>>()?;
                pivot.layout.additional_columns = old
                    .layout
                    .additional_columns
                    .into_iter()
                    .map(|c| col(c).ok_or(WorkbookEditError::PartialReference))
                    .collect::<Result<Vec<_>, _>>()?;
                pivot.layout.slicers = old
                    .layout
                    .slicers
                    .into_iter()
                    .map(|(c, v)| Ok((col(c).ok_or(WorkbookEditError::PartialReference)?, v)))
                    .collect::<Result<Vec<_>, WorkbookEditError>>()?;
                pivot.row_group = row_group;
                pivot.value = value;
                pivot.column_group = match old.column_group {
                    Some(c) => Some(col(c).ok_or(WorkbookEditError::PartialReference)?),
                    None => None,
                };
                pivot.filter = match old.filter {
                    Some((c, s)) => Some((col(c).ok_or(WorkbookEditError::PartialReference)?, s)),
                    None => None,
                };
            }
            pivot.sheet = old.sheet;
            pivot.range = range;
            if pivot
                .table
                .as_ref()
                .is_some_and(|n| !after.tables.iter().any(|t| t.name.eq_ignore_ascii_case(n)))
            {
                pivot.table = None;
            }
        }
        after.pivots.retain(|p| p.sheet != 0);
        for named in &mut after.sheets {
            let previous = self.data.sheet(named.id).expect("existing sheet");
            let mut next = Sheet::default();
            for (address, input) in previous.cells() {
                let destination = if named.id == id {
                    match edit.move_address(address) {
                        Some(a) => a,
                        None if !insert => continue,
                        None => return Err(WorkbookEditError::Limit),
                    }
                } else {
                    address
                };
                let rewritten =
                    super::references::rewrite_axis(input, &named.name, &target.name, &edit);
                next.set(destination, &rewritten)
                    .map_err(|_| WorkbookEditError::Limit)?;
            }
            next.presentation = if named.id == id {
                previous
                    .presentation
                    .shifted(&edit)
                    .map_err(|_| WorkbookEditError::Limit)?
            } else {
                previous.presentation.clone()
            };
            named.sheet = next;
        }
        self.structure(after)
    }

    pub fn set_print_settings(
        &mut self,
        id: SheetId,
        settings: Option<super::PrintSettings>,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .set_print(settings)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }

    pub fn annotate(
        &mut self,
        id: SheetId,
        address: Address,
        value: super::CellAnnotation,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .annotate(address, value)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn protect_sheet(&mut self, id: SheetId, value: bool) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after.protected = value;
        self.presentation_edit(id, after)
    }
    fn presentation_edit(
        &mut self,
        id: SheetId,
        after: super::presentation::Presentation,
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        if sheet.protected() {
            let mut unlocked = sheet.presentation.clone();
            unlocked.protected = after.protected;
            if unlocked != after {
                return Err(WorkbookEditError::Protected);
            }
        }
        if sheet.presentation == after {
            return Ok(());
        }
        if self.data.presentation_count() - sheet.presentation.len() + after.len()
            > super::MAX_PRESENTATION_ITEMS
        {
            return Err(WorkbookEditError::Limit);
        }
        let before = sheet.presentation.clone();
        let change = Change::Presentation {
            sheet: id,
            before: Box::new(before),
            after: Box::new(after.clone()),
        };
        if change.weight() > MAX_HISTORY_BYTES {
            return Err(WorkbookEditError::Limit);
        }
        self.data
            .sheet_mut(id)
            .expect("validated worksheet")
            .presentation = after;
        if self.data.has_arrays() {
            self.cache.get_mut().clear();
        }
        self.record(change);
        Ok(())
    }
    /// Set one presentation field or reset selected cells atomically.
    /// Field 7 is reset; otherwise values use CellStyle::words order.
    pub fn format_range(
        &mut self,
        id: SheetId,
        first: Address,
        last: Address,
        field: usize,
        value: u32,
    ) -> Result<(), WorkbookEditError> {
        self.format_ranges(id, &[super::CellRange::new(first, last)], field, value)
    }
    pub fn format_ranges(
        &mut self,
        id: SheetId,
        ranges: &[super::CellRange],
        field: usize,
        value: u32,
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        if ranges.is_empty()
            || ranges.len() > 16
            || ranges.iter().map(|r| r.area()).sum::<u64>() > super::MAX_PRESENTATION_ITEMS as u64
        {
            return Err(WorkbookEditError::Limit);
        }
        let mut after = sheet.presentation.clone();
        for range in ranges {
            for row in range.first().row()..=range.last().row() {
                for col in range.first().col()..=range.last().col() {
                    let address = Address { row, col };
                    let style = if field == 7 {
                        super::CellStyle::default()
                    } else if field == 8 || field == 9 {
                        if value == 0 || value > 16 || !value.is_power_of_two() {
                            return Err(WorkbookEditError::Limit);
                        }
                        let current = sheet.style(address);
                        let flags = current.words()[0];
                        current
                            .with_field(
                                0,
                                if field == 8 {
                                    flags | value
                                } else {
                                    flags & !value
                                },
                            )
                            .ok_or(WorkbookEditError::Limit)?
                    } else {
                        sheet
                            .style(address)
                            .with_field(field, value)
                            .ok_or(WorkbookEditError::Limit)?
                    };
                    after
                        .set_style(address, style)
                        .map_err(|_| WorkbookEditError::Limit)?;
                }
            }
        }
        self.presentation_edit(id, after)
    }
    /// Merge only if all covered cells except the top-left are empty.
    /// No hidden data loss; callers may clear cells explicitly first.
    pub fn merge(&mut self, id: SheetId, range: super::CellRange) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut staged = sheet.clone();
        staged.add_merged_range(range).map_err(|e| match e {
            CellError::Limit => WorkbookEditError::Limit,
            _ => WorkbookEditError::MergedCells,
        })?;
        self.presentation_edit(id, staged.presentation)
    }
    pub fn unmerge(
        &mut self,
        id: SheetId,
        range: super::CellRange,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after.merges.retain(|r| !r.intersects(range));
        self.presentation_edit(id, after)
    }
    pub fn display_style(&self, id: SheetId, address: Address) -> super::CellStyle {
        let Some(sheet) = self.sheet(id) else {
            return super::CellStyle::default();
        };
        let mut base = sheet.style(address);
        if let Some(table) = self
            .tables()
            .find(|t| t.sheet == id && t.extent().is_some_and(|r| r.contains(address)))
        {
            let emphasis = address.row() == table.range.first().row()
                || (table.totals && address.row() == table.range.last().row() + 1);
            let mut words = base.words();
            if words[4] == super::DEFAULT_BACKGROUND {
                words[4] = if emphasis {
                    0xd6e9e3
                } else if (address.row() - table.range.first().row()).is_multiple_of(2) {
                    0xf2f8f5
                } else {
                    0xffffff
                };
            }
            if emphasis {
                words[0] |= 1;
            }
            base = super::CellStyle::from_words(words).expect("bounded table styling");
        }
        base = self.rich_display_style(id, address, base);
        let mut applicable = sheet
            .presentation
            .conditions
            .iter()
            .rev()
            .filter(|r| r.contains(address))
            .peekable();
        if applicable.peek().is_none() {
            return base;
        }
        let Value::Number(value) = self.value(id, address) else {
            return base;
        };
        applicable
            .find(|rule| rule.matches(value))
            .map_or(base, |rule| rule.fill(base))
    }
    pub fn rich_condition(
        &mut self,
        id: SheetId,
        rule: super::RichCondition,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .add_rich_condition(rule)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn conditional_rule(
        &mut self,
        id: SheetId,
        rule: super::ConditionalRule,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .add_condition(rule)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn clear_conditions(
        &mut self,
        id: SheetId,
        first: Address,
        last: Address,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .conditions
            .retain(|rule| !rule.intersects(first, last));
        after
            .rich_conditions
            .retain(|r| !r.range().intersects(super::CellRange::new(first, last)));
        self.presentation_edit(id, after)
    }
    /// List validation uses exact raw values (blank is always allowed).
    pub fn add_validation(
        &mut self,
        id: SheetId,
        rule: super::ValidationRule,
    ) -> Result<(), WorkbookEditError> {
        let mut staged = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .clone();
        staged
            .add_validation(rule)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, staged.presentation)
    }
    pub fn clear_validation(
        &mut self,
        id: SheetId,
        range: super::CellRange,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after.validations.retain(|r| !r.range().intersects(range));
        self.presentation_edit(id, after)
    }
    pub fn freeze(&mut self, id: SheetId, rows: u32, cols: u32) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .set_frozen(rows, cols)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn filter(
        &mut self,
        id: SheetId,
        rule: Option<super::FilterRule>,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        if let Some(filter) = &rule {
            self.filter_rows(id, filter)?;
        }
        after
            .set_filter(rule)
            .map_err(|_| WorkbookEditError::MergedCells)?;
        self.presentation_edit(id, after)
    }
    fn filter_rows(
        &self,
        id: SheetId,
        rule: &super::FilterRule,
    ) -> Result<Vec<(u32, Vec<Value>)>, WorkbookEditError> {
        let r = rule.range();
        let data = super::CellRange::new(
            Address {
                row: r.first().row() + 1,
                col: r.first().col(),
            },
            r.last(),
        );
        self.data_keys(
            id,
            data,
            &rule.clauses().iter().map(|c| c.0).collect::<Vec<_>>(),
        )
    }
    /// Evaluates only the bounded table's key column. Rows outside the table
    /// and the table's header remain visible; hidden rows are not deleted.
    pub fn hidden_rows(&self, id: SheetId) -> Result<Vec<u32>, WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let Some(rule) = sheet.filter() else {
            return Ok(Vec::new());
        };
        Ok(self
            .filter_rows(id, rule)?
            .into_iter()
            .filter(|(_, v)| !rule.matches(v))
            .map(|(r, _)| r)
            .collect())
    }

    /// Add at the end, edit an existing index, or remove an existing chart.
    pub fn edit_chart(
        &mut self,
        id: SheetId,
        index: usize,
        chart: Option<super::ChartSpec>,
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut staged = sheet.clone();
        let len = staged.presentation.charts.len();
        match chart {
            Some(chart) if index == len => staged
                .add_chart(chart)
                .map_err(|_| WorkbookEditError::Limit)?,
            Some(chart) if index < len => staged.presentation.charts[index] = chart,
            None if index < len => {
                staged.presentation.charts.remove(index);
            }
            _ => return Err(WorkbookEditError::Limit),
        }
        self.presentation_edit(id, staged.presentation)
    }
    /// Data is computed from the current workbook, never stored as a stale
    /// chart cache. Blank/text/error points remain gaps rather than fake zeros.
    pub fn chart_data(
        &self,
        id: SheetId,
        index: usize,
    ) -> Result<super::ChartData, WorkbookEditError> {
        let chart = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .charts()
            .nth(index)
            .ok_or(WorkbookEditError::Limit)?;
        let range = chart.range();
        let first = range.first();
        let last = range.last();
        let mut eval = Evaluation {
            trace: None,
            source: Source::Book(&self.data),
            spills: self.spill_state(),
            building: None,
            visited: None,
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work: MAX_WORK * 4,
            depth: 0,
        };
        let mut get = |row, col| -> Result<Value, WorkbookEditError> {
            let result = match eval.cell(CellRef {
                sheet: id,
                address: Address { row, col },
            }) {
                Ok(v) => Ok(v),
                Err(CellError::Limit) => Err(WorkbookEditError::Limit),
                Err(e) => Ok(Value::Error(e)),
            };
            eval.cache.clear();
            result
        };
        let number = |value: Value| {
            if let Value::Number(n) = value {
                Some(n)
            } else {
                None
            }
        };
        let mut labels = Vec::new();
        let mut x = Vec::new();
        let mut series = Vec::new();
        let mut bytes = 0;
        for col in first.col() + 1..=last.col() {
            let name = get(first.row(), col)?.to_string();
            bytes += name.len();
            series.push(super::ChartSeries {
                name,
                values: Vec::new(),
            });
        }
        for row in first.row() + 1..=last.row() {
            let value = get(row, first.col())?;
            let label = value.to_string();
            bytes += label.len();
            labels.push(label);
            x.push(number(value));
            for (i, col) in (first.col() + 1..=last.col()).enumerate() {
                series[i].values.push(number(get(row, col)?));
            }
            if bytes > MAX_BOOK_INPUT {
                return Err(WorkbookEditError::Limit);
            }
        }
        Ok(super::ChartData { labels, x, series })
    }

    pub fn resize_rows(
        &mut self,
        id: SheetId,
        first: u32,
        last: u32,
        height: Option<u16>,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .resize_rows(first, last, height)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn hide_axis(
        &mut self,
        id: SheetId,
        axis: super::Axis,
        first: u32,
        last: u32,
        hide: bool,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .hide_axis(axis, first, last, hide)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn set_axis_group(
        &mut self,
        id: SheetId,
        axis: super::Axis,
        first: u32,
        last: u32,
        collapsed: Option<bool>,
    ) -> Result<(), WorkbookEditError> {
        let mut after = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .presentation
            .clone();
        after
            .set_axis_group(axis, first, last, collapsed)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    pub fn resize_column(
        &mut self,
        id: SheetId,
        column: u32,
        width: u16,
    ) -> Result<(), WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let mut after = sheet.presentation.clone();
        after
            .set_width(column, width)
            .map_err(|_| WorkbookEditError::Limit)?;
        self.presentation_edit(id, after)
    }
    fn structure(&mut self, mut after: BookData) -> Result<(), WorkbookEditError> {
        // An auto-filter matching a table follows appended data rows, including
        // insertion before totals. Other ordinary worksheet filters stay put.
        for old in &self.data.tables {
            let Some(new) = after
                .tables
                .iter()
                .find(|t| t.name == old.name && t.sheet == old.sheet)
            else {
                continue;
            };
            if new.range.first() != old.range.first()
                || new.range.last().col() != old.range.last().col()
                || new.range.last().row() <= old.range.last().row()
            {
                continue;
            }
            let new_range = new.range;
            let Some(sheet) = after.sheet_mut(old.sheet) else {
                continue;
            };
            if let Some(filter) = sheet.filter().filter(|f| f.range() == old.range) {
                let rule = super::FilterRule::advanced(new_range, filter.clauses().to_vec())
                    .ok_or(WorkbookEditError::Limit)?;
                sheet
                    .set_filter(Some(rule))
                    .map_err(|_| WorkbookEditError::Limit)?;
            }
        }

        for old in &self.data.sheets {
            if old.sheet.protected()
                && after
                    .sheets
                    .iter()
                    .find(|s| s.id == old.id)
                    .is_none_or(|s| s.sheet != old.sheet || s.name != old.name)
            {
                return Err(WorkbookEditError::Protected);
            }
            if old.sheet.protected()
                && !self
                    .data
                    .tables
                    .iter()
                    .filter(|t| t.sheet == old.id)
                    .eq(after.tables.iter().filter(|t| t.sheet == old.id))
            {
                return Err(WorkbookEditError::Protected);
            }
        }
        if after.tables.iter().enumerate().any(|(i, t)| {
            t.extent().is_none_or(|r| {
                r.area() > MAX_BOOK_CELLS as u64
                    || after.tables[..i].iter().any(|other| {
                        other.sheet == t.sheet && other.extent().is_some_and(|o| o.intersects(r))
                    })
            })
        }) {
            return Err(WorkbookEditError::Limit);
        }
        if after.bytes() > MAX_BOOK_INPUT
            || after.count() > MAX_BOOK_CELLS
            || after.presentation_count() > super::MAX_PRESENTATION_ITEMS
            || self.data.weight() + after.weight() + 128 > MAX_HISTORY_BYTES
        {
            return Err(WorkbookEditError::Limit);
        }
        let before = std::mem::replace(&mut self.data, after.clone());
        self.cache.get_mut().clear();
        self.record(Change::Structure { before, after });
        Ok(())
    }
    pub fn add_sheet(&mut self, name: &str) -> Result<SheetId, WorkbookEditError> {
        Self::check_name(&self.data, name, None)?;
        if self.data.sheets.len() >= MAX_SHEETS {
            return Err(WorkbookEditError::Limit);
        }
        let mut next = self.data.clone();
        let id = next.next_id;
        next.next_id = id.checked_add(1).ok_or(WorkbookEditError::Limit)?;
        next.sheets.push(NamedSheet {
            id,
            name: name.into(),
            sheet: Sheet::default(),
        });
        self.structure(next)?;
        Ok(id)
    }
    pub fn rename_sheet(&mut self, id: SheetId, name: &str) -> Result<(), WorkbookEditError> {
        let original = self
            .data
            .sheets
            .iter()
            .find(|s| s.id == id)
            .ok_or(WorkbookEditError::MissingSheet)?;
        Self::check_name(&self.data, name, Some(id))?;
        if original.name == name {
            return Ok(());
        }
        let mut next = self.data.clone();
        let qualifier = format!("'{}'!", name.replace('\'', "''"));
        rewrite_book(&mut next, &original.name, &qualifier)?;
        next.sheets.iter_mut().find(|s| s.id == id).unwrap().name = name.into();
        self.structure(next)
    }
    pub fn delete_sheet(&mut self, id: SheetId) -> Result<(), WorkbookEditError> {
        if self.sheet(id).is_some_and(Sheet::protected) {
            return Err(WorkbookEditError::Protected);
        }
        let original = self
            .data
            .sheets
            .iter()
            .find(|s| s.id == id)
            .ok_or(WorkbookEditError::MissingSheet)?;
        if self.data.sheets.len() == 1 {
            return Err(WorkbookEditError::LastSheet);
        }
        let mut next = self.data.clone();
        next.sheets.retain(|s| s.id != id);
        next.names.retain(|n| n.sheet != id && n.scope != Some(id));
        next.tables.retain(|t| t.sheet != id);
        next.pivots
            .retain(|p| p.resolved(&self.data).is_ok_and(|p| p.sheet != id));
        rewrite_book(&mut next, &original.name, "#REF!")?;
        self.structure(next)
    }
    pub fn move_sheet(&mut self, id: SheetId, index: usize) -> Result<(), WorkbookEditError> {
        let old = self
            .data
            .sheets
            .iter()
            .position(|s| s.id == id)
            .ok_or(WorkbookEditError::MissingSheet)?;
        if index >= self.data.sheets.len() {
            return Err(WorkbookEditError::Limit);
        }
        if old == index {
            return Ok(());
        }
        let mut next = self.data.clone();
        let sheet = next.sheets.remove(old);
        next.sheets.insert(index, sheet);
        self.structure(next)
    }
    pub fn to_csv(&self, id: SheetId) -> Result<String, super::CsvError> {
        self.sheet(id)
            .ok_or(super::CsvError::Invalid)?
            .to_csv_from(Source::Book(&self.data), id)
    }
    pub fn replace_sheet(&mut self, id: SheetId, sheet: Sheet) -> Result<(), WorkbookEditError> {
        let mut next = self.data.clone();
        *next.sheet_mut(id).ok_or(WorkbookEditError::MissingSheet)? = sheet;
        self.structure(next)
    }
    pub fn history_cell(&self, redo: bool) -> Option<(SheetId, Address)> {
        match if redo {
            self.redo.last()
        } else {
            self.undo.back()
        } {
            Some(Change::Cell { cell, .. }) => Some((cell.sheet, cell.address)),
            _ => None,
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    fn apply_change(&mut self, change: &Change, redo: bool) {
        match change {
            Change::Cell {
                cell,
                before,
                after,
            } => {
                self.data
                    .sheet_mut(cell.sheet)
                    .expect("history sheet")
                    .set(cell.address, if redo { after } else { before })
                    .expect("validated history cell");
                self.invalidate_cell(*cell);
            }
            Change::Batch {
                sheet,
                edits,
                styles,
            } => {
                apply_batch(
                    self.data.sheet_mut(*sheet).expect("history sheet"),
                    edits,
                    redo,
                )
                .expect("validated history edits");
                apply_batch_styles(
                    self.data.sheet_mut(*sheet).expect("history sheet"),
                    styles,
                    redo,
                )
                .expect("validated history styles");
                for (address, _, _) in edits {
                    self.invalidate_cell(CellRef {
                        sheet: *sheet,
                        address: *address,
                    });
                }
            }
            Change::Presentation {
                sheet,
                before,
                after,
            } => {
                if self.data.has_arrays() {
                    self.cache.get_mut().clear();
                }
                self.data
                    .sheet_mut(*sheet)
                    .expect("history sheet")
                    .presentation = if redo {
                    (**after).clone()
                } else {
                    (**before).clone()
                };
            }
            Change::Structure { before, after } => {
                self.data = if redo { after.clone() } else { before.clone() };
                self.cache.get_mut().clear();
            }
        }
    }
    pub fn undo(&mut self) -> Result<(), WorkbookEditError> {
        let change = self.undo.pop_back().ok_or(WorkbookEditError::NoHistory)?;
        self.apply_change(&change, false);
        self.redo.push(change);
        Ok(())
    }
    pub fn redo(&mut self) -> Result<(), WorkbookEditError> {
        let change = self.redo.pop().ok_or(WorkbookEditError::NoHistory)?;
        self.apply_change(&change, true);
        self.undo.push_back(change);
        Ok(())
    }
}

fn replacement_edits(
    sheet: &Sheet,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> Result<Vec<(Address, String, String)>, WorkbookEditError> {
    if query.is_empty() || query.len() > super::MAX_INPUT || replacement.len() > super::MAX_INPUT {
        return Err(WorkbookEditError::Limit);
    }
    let needle = if case_sensitive {
        query.to_owned()
    } else {
        query.to_ascii_lowercase()
    };
    let mut edits = Vec::new();
    let mut total = 0;
    for (address, raw) in sheet.cells() {
        let folded = if case_sensitive {
            raw.to_owned()
        } else {
            raw.to_ascii_lowercase()
        };
        if !folded.contains(&needle) {
            continue;
        }
        let mut changed = String::new();
        let mut start = 0;
        for (i, _) in folded.match_indices(&needle) {
            if changed.len() + i - start + replacement.len() > super::MAX_INPUT {
                return Err(WorkbookEditError::Limit);
            }
            changed.push_str(&raw[start..i]);
            changed.push_str(replacement);
            start = i + needle.len();
        }
        changed.push_str(&raw[start..]);
        total += changed.len();
        if changed.len() > super::MAX_INPUT || total > MAX_BOOK_INPUT {
            return Err(WorkbookEditError::Limit);
        }
        if changed != raw {
            edits.push((address, raw.to_owned(), changed));
        }
    }
    Ok(edits)
}

fn apply_batch(
    sheet: &mut Sheet,
    edits: &[(Address, String, String)],
    forward: bool,
) -> Result<(), CellError> {
    // Clear all affected cells before filling them so valid final states can
    // exchange space even when the original sheet is at its byte/cell limit.
    for (address, _, _) in edits {
        sheet.set(*address, "")?;
    }
    for (address, before, after) in edits {
        sheet.set(*address, if forward { after } else { before })?;
    }
    Ok(())
}

fn apply_batch_styles(
    sheet: &mut Sheet,
    edits: &[(Address, super::CellStyle, super::CellStyle)],
    forward: bool,
) -> Result<(), CellError> {
    for (address, _, _) in edits {
        sheet.set_style(*address, super::CellStyle::default())?;
    }
    for (address, before, after) in edits {
        sheet.set_style(*address, if forward { *after } else { *before })?;
    }
    Ok(())
}

fn rewrite_book(
    data: &mut BookData,
    old: &str,
    replacement: &str,
) -> Result<(), WorkbookEditError> {
    for named in &mut data.sheets {
        let edits: Vec<_> = named
            .sheet
            .cells()
            .filter_map(|(address, input)| {
                if input.starts_with('=') {
                    let rewritten = rewrite_qualifier(input, old, replacement);
                    if rewritten != input {
                        return Some((address, rewritten));
                    }
                }
                None
            })
            .collect();
        for (address, input) in edits {
            named
                .sheet
                .set(address, &input)
                .map_err(|_| WorkbookEditError::Limit)?;
        }
    }
    Ok(())
}
fn rewrite_qualifier(formula: &str, old: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(formula.len());
    let mut rest = formula;
    while !rest.is_empty() {
        // Treat a previously deleted reference as a single marker rather than
        // a sheet named REF, so re-adding a name cannot resurrect it.
        if let Some(after) = rest.strip_prefix("#REF!") {
            out.push_str("#REF!");
            rest = after;
            continue;
        }
        if rest.starts_with('[') {
            let end = super::references::bracket_end(rest);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if rest.starts_with('"') {
            let end = super::references::quoted_end(rest, '"').unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let start = rest;
        let name = if let Some(quoted) = rest.strip_prefix('\'') {
            let mut name = String::new();
            let mut chars = quoted.char_indices().peekable();
            let mut end = None;
            while let Some((i, ch)) = chars.next() {
                if ch == '\'' {
                    if chars.peek().is_some_and(|(_, c)| *c == '\'') {
                        chars.next();
                        name.push('\'');
                    } else {
                        end = Some(i + 1);
                        break;
                    }
                } else {
                    name.push(ch);
                }
            }
            let Some(end) = end else {
                out.push_str(rest);
                break;
            };
            rest = &quoted[end..];
            name
        } else {
            let n = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if n == 0 {
                let ch = rest.chars().next().unwrap();
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
                continue;
            }
            let name = rest[..n].to_owned();
            rest = &rest[n..];
            name
        };
        if let Some(after) = rest.trim_start().strip_prefix('!') {
            if name.eq_ignore_ascii_case(old) {
                out.push_str(replacement);
            } else {
                out.push_str(&start[..start.len() - after.len()]);
            }
            rest = after;
        } else {
            out.push_str(&start[..start.len() - rest.len()]);
        }
    }
    out
}
impl std::fmt::Display for WorkbookEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Protected => "Worksheet protected against accidental edits; unprotect it first",
            Self::MissingSheet => "Worksheet not found",
            Self::InvalidName => "Invalid worksheet name",
            Self::DuplicateName => "Worksheet name already exists",
            Self::Limit => "Workbook limit exceeded",
            Self::LastSheet => "Cannot delete the last worksheet",
            Self::MergedCells => {
                "A merged range overlaps other merged cells or contains non-anchor data"
            }
            Self::PartialReference => "Move would split a referenced rectangle",
            Self::NoHistory => "No history for that action",
        })
    }
}
impl std::error::Error for WorkbookEditError {}

/// Analysis never mutates the source workbook until an explicit accept action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisError {
    Invalid,
    Rejected,
    NoSolution,
    Stale,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoalSeekRequest {
    pub input_sheet: SheetId,
    pub input: Address,
    pub formula_sheet: SheetId,
    pub formula: Address,
    pub target: f64,
}
#[derive(Debug, Clone)]
pub struct GoalSeekPreview {
    request: GoalSeekRequest,
    original: String,
    formula: String,
    value: f64,
    result: f64,
}
impl GoalSeekPreview {
    pub fn input_value(&self) -> f64 {
        self.value
    }
    pub fn result(&self) -> f64 {
        self.result
    }
}
#[derive(Debug, Clone, Copy)]
pub struct ScenarioEdit {
    pub sheet: SheetId,
    pub address: Address,
    pub value: f64,
}
impl Workbook {
    fn validate_analysis_input(
        &self,
        sheet: SheetId,
        address: Address,
    ) -> Result<f64, AnalysisError> {
        let s = self.sheet(sheet).ok_or(AnalysisError::Invalid)?;
        if s.protected() || self.spill_owner(sheet, address).is_some() {
            return Err(AnalysisError::Rejected);
        }
        let raw = s.input(address);
        raw.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or(AnalysisError::Invalid)
    }
    pub fn scenario_preview(
        &self,
        edits: &[ScenarioEdit],
        formula_sheet: SheetId,
        formula: Address,
    ) -> Result<Value, AnalysisError> {
        if edits.is_empty()
            || edits.len() > 8
            || !self.input(formula_sheet, formula).starts_with('=')
        {
            return Err(AnalysisError::Invalid);
        }
        let mut seen = BTreeSet::new();
        let mut staged = Self::with_data(self.data.clone());
        for edit in edits {
            self.validate_analysis_input(edit.sheet, edit.address)?;
            if !edit.value.is_finite() || !seen.insert((edit.sheet, edit.address)) {
                return Err(AnalysisError::Invalid);
            }
            staged
                .set(edit.sheet, edit.address, &edit.value.to_string())
                .map_err(|_| AnalysisError::Rejected)?;
        }
        Ok(staged.value(formula_sheet, formula))
    }
    pub fn goal_seek(&self, request: GoalSeekRequest) -> Result<GoalSeekPreview, AnalysisError> {
        let initial = self.validate_analysis_input(request.input_sheet, request.input)?;
        let formula = self.input(request.formula_sheet, request.formula);
        if !request.target.is_finite() || !formula.starts_with('=') {
            return Err(AnalysisError::Invalid);
        }
        let mut staged = Self::with_data(self.data.clone());
        let mut evaluate = |x: f64| -> Option<f64> {
            if !x.is_finite() {
                return None;
            }
            staged
                .set(request.input_sheet, request.input, &x.to_string())
                .ok()?;
            match staged.value(request.formula_sheet, request.formula) {
                Value::Number(n) if n.is_finite() => Some(n),
                _ => None,
            }
        };
        let target = request.target;
        let tolerance = 1e-10 * target.abs().max(1.);
        let finish = |value, result| GoalSeekPreview {
            request,
            original: self.input(request.input_sheet, request.input).into(),
            formula: formula.into(),
            value,
            result,
        };
        let initial_result = evaluate(initial).ok_or(AnalysisError::Invalid)?;
        if (initial_result - target).abs() <= tolerance {
            return Ok(finish(initial, initial_result));
        }
        let f0 = initial_result - target;
        // Secant estimates accelerate well-behaved formulas; a bounded search
        // in both directions establishes a bracket for nonlinear functions.
        let mut points = vec![(initial, f0)];
        let mut step = (initial.abs() * 0.01).max(1.);
        for _ in 0..26 {
            for sign in [1., -1.] {
                let x = initial + sign * step;
                let Some(result) = evaluate(x) else {
                    continue;
                };
                let f = result - target;
                if f.abs() <= tolerance {
                    return Ok(finish(x, result));
                }
                if let Some(&(other, other_f)) = points
                    .iter()
                    .rev()
                    .find(|(_, other_f)| other_f.signum() != f.signum())
                {
                    let (mut a, mut fa, mut b, mut fb) = (other, other_f, x, f);
                    for _ in 0..48 {
                        let midpoint = a / 2. + b / 2.;
                        let estimate = b - fb * (b - a) / (fb - fa);
                        let lo = a.min(b);
                        let hi = a.max(b);
                        let next = if estimate > lo
                            && estimate < hi
                            && (estimate - a).abs() > 1e-15
                            && (estimate - b).abs() > 1e-15
                        {
                            estimate
                        } else {
                            midpoint
                        };
                        let Some(actual) = evaluate(next) else {
                            break;
                        };
                        let residual = actual - target;
                        if residual.abs() <= tolerance {
                            return Ok(finish(next, actual));
                        }
                        if residual.signum() == fa.signum() {
                            a = next;
                            fa = residual;
                        } else {
                            b = next;
                            fb = residual;
                        }
                    }
                    return Err(AnalysisError::NoSolution);
                }
                // Try the estimated zero even when the first samples are
                // on one side: this makes linear goals exactly reproducible.
                let estimate = x - f * (x - initial) / (f - f0);
                if estimate.is_finite()
                    && let Some(actual) = evaluate(estimate)
                    && (actual - target).abs() <= tolerance
                {
                    return Ok(finish(estimate, actual));
                }
                points.push((x, f));
            }
            step *= 2.;
        }
        Err(AnalysisError::NoSolution)
    }
    pub fn accept_goal_seek(&mut self, preview: GoalSeekPreview) -> Result<(), AnalysisError> {
        let r = preview.request;
        if self.input(r.input_sheet, r.input) != preview.original
            || self.input(r.formula_sheet, r.formula) != preview.formula
        {
            return Err(AnalysisError::Stale);
        }
        let value = self.scenario_preview(
            &[ScenarioEdit {
                sheet: r.input_sheet,
                address: r.input,
                value: preview.value,
            }],
            r.formula_sheet,
            r.formula,
        )?;
        if !matches!(value,Value::Number(n) if (n-r.target).abs()<=1e-10*r.target.abs().max(1.)) {
            return Err(AnalysisError::Stale);
        }
        self.set(r.input_sheet, r.input, &preview.value.to_string())
            .map_err(|_| AnalysisError::Rejected)
    }
}

impl Workbook {
    /// Bounded set for interactive slicer choices, computed from source values
    /// independently of the current filter so selections can be restored.
    pub fn pivot_slicer_values(
        &self,
        spec: &super::PivotSpec,
        offset: u32,
    ) -> Result<Vec<String>, WorkbookEditError> {
        let spec = spec.resolved(&self.data)?;
        if offset > spec.range.last().col() - spec.range.first().col() {
            return Err(WorkbookEditError::PartialReference);
        }
        let mut eval = self.audit_evaluation(MAX_WORK);
        let mut values = BTreeSet::new();
        for row in spec.range.first().row() + 1..=spec.range.last().row() {
            let value = eval
                .cell(CellRef {
                    sheet: spec.sheet,
                    address: Address::new(row, spec.range.first().col() + offset).unwrap(),
                })
                .map_err(|_| WorkbookEditError::Limit)?
                .to_string();
            if value.len() > 128 {
                return Err(WorkbookEditError::Limit);
            }
            values.insert(value);
            if values.len() > 256 {
                return Err(WorkbookEditError::Limit);
            }
            eval.cache.clear();
        }
        Ok(values.into_iter().collect())
    }
}
