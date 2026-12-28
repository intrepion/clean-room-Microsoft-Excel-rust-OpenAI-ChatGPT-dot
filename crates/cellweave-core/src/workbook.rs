//! Multi-sheet state, bounded edit history, and dependency-indexed calculation.
use super::{Address, CellError, CellRef, Evaluation, MAX_WORK, Sheet, Source, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub type SheetId = u32;
pub const MAX_SHEETS: usize = 32;
pub const MAX_BOOK_INPUT: usize = 4 * 1024 * 1024;
pub const MAX_BOOK_CELLS: usize = 100_000;
const MAX_HISTORY: usize = 128;
const MAX_HISTORY_BYTES: usize = 12 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 4096;
const MAX_CACHE_EDGES: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkbookEditError {
    MissingSheet,
    InvalidName,
    DuplicateName,
    Limit,
    LastSheet,
    NoHistory,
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
}
impl BookData {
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
    fn bytes(&self) -> usize {
        self.sheets.iter().map(|s| s.sheet.bytes).sum()
    }
    fn count(&self) -> usize {
        self.sheets.iter().map(|s| s.sheet.len()).sum()
    }
    fn weight(&self) -> usize {
        self.bytes()
            + self
                .sheets
                .iter()
                .map(|s| s.sheet.len() * 64 + s.name.len())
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
    Structure {
        before: BookData,
        after: BookData,
    },
}
impl Change {
    fn weight(&self) -> usize {
        match self {
            Self::Cell { before, after, .. } => 64 + before.len() + after.len(),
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
}
impl CalculationCache {
    fn clear(&mut self) {
        self.values.clear();
        self.reverse.clear();
        self.edges = 0;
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
            self.clear();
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
        if sheets.is_empty() || sheets.len() > MAX_SHEETS {
            return Err(WorkbookEditError::Limit);
        }
        let mut data = BookData {
            sheets: Vec::new(),
            next_id: 1,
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
        if data.bytes() > MAX_BOOK_INPUT || data.count() > MAX_BOOK_CELLS {
            return Err(WorkbookEditError::Limit);
        }
        Ok(Self::with_data(data))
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
    pub fn value(&self, id: SheetId, address: Address) -> Value {
        if self.sheet(id).is_none() {
            return Value::Error(CellError::Ref);
        }
        let cell = CellRef { sheet: id, address };
        let mut cache = self.cache.borrow_mut();
        if let Some((value, _)) = cache.values.get(&cell) {
            return value.clone();
        }
        let mut eval = Evaluation {
            source: Source::Book(&self.data),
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
        let before = self
            .sheet(id)
            .ok_or(WorkbookEditError::MissingSheet)?
            .input(address)
            .to_owned();
        if before == input {
            return Ok(());
        }
        if self.data.bytes() - before.len() + input.len() > MAX_BOOK_INPUT
            || (before.is_empty() && !input.is_empty() && self.data.count() >= MAX_BOOK_CELLS)
        {
            return Err(WorkbookEditError::Limit);
        }
        self.data
            .sheet_mut(id)
            .unwrap()
            .set(address, input)
            .map_err(|_| WorkbookEditError::Limit)?;
        let cell = CellRef { sheet: id, address };
        self.cache.get_mut().invalidate(cell);
        self.record(Change::Cell {
            cell,
            before,
            after: input.into(),
        });
        Ok(())
    }
    fn structure(&mut self, after: BookData) -> Result<(), WorkbookEditError> {
        if after.bytes() > MAX_BOOK_INPUT
            || after.count() > MAX_BOOK_CELLS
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
                self.cache.get_mut().invalidate(*cell);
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
            Self::MissingSheet => "Worksheet not found",
            Self::InvalidName => "Invalid worksheet name",
            Self::DuplicateName => "Worksheet name already exists",
            Self::Limit => "Workbook limit exceeded",
            Self::LastSheet => "Cannot delete the last worksheet",
            Self::NoHistory => "No history for that action",
        })
    }
}
impl std::error::Error for WorkbookEditError {}
