//! Sparse, deterministic worksheet calculation. No host APIs or dependencies.
use std::collections::{BTreeMap, BTreeSet};
use std::{fmt, rc::Rc};
mod advanced_formulas;
mod arrays;
mod axis_layout;
pub use axis_layout::{AxisGroup, MAX_ROW_HEIGHT, MIN_ROW_HEIGHT};
mod finance;
pub use arrays::{ArrayValue, MAX_ARRAY_CELLS};
mod pivot;
mod presentation;
mod printing;
mod professional_formulas;
mod text_search;
pub use pivot::{MAX_PIVOT_COLUMNS, MAX_PIVOT_ROWS, MAX_PIVOTS, PivotData, PivotLayout, PivotSpec};
pub use printing::{MAX_PRINT_BREAKS, MAX_PRINT_CELLS, MAX_PRINT_PAGES, PrintPlan, PrintSettings};
mod references;
mod rich_conditions;
mod selection;
pub use rich_conditions::{MAX_DUPLICATE_CELLS, MAX_RICH_CONDITIONS, RichCondition};
pub use selection::{MAX_SUMMARY_CELLS, SelectionSummary};
mod workbook;
pub use presentation::{
    CellAnnotation, CellStyle, ChartData, ChartScale, ChartSeries, ChartSpec, ConditionalRule,
    DEFAULT_BACKGROUND, DEFAULT_COLUMN_WIDTH, FilterRule, MAX_COLUMN_WIDTH, MAX_PRESENTATION_ITEMS,
    MIN_COLUMN_WIDTH, StackedChart, ValidationRule,
};
pub use references::{Axis, CellRange, FormulaReference, translate_formula};
use workbook::BookData;
pub use workbook::{
    AnalysisError, GoalSeekPreview, GoalSeekRequest, MAX_BOOK_CELLS, MAX_BOOK_INPUT, MAX_NAMES,
    MAX_SHEETS, MAX_TABLES, NamedRange, ScenarioEdit, SheetId, TableSpec, Workbook,
    WorkbookEditError,
};

pub const ROWS: u32 = 1_048_576;
pub const COLS: u32 = 16_384;
const MAX_INPUT: usize = 16_384;
const MAX_SHEET_BYTES: usize = 1024 * 1024;
const MAX_CELLS: usize = 100_000;
const MAX_DEPTH: usize = 64;
const MAX_WORK: usize = 100_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Address {
    row: u32,
    col: u32,
}
impl Address {
    pub fn new(row: u32, col: u32) -> Option<Self> {
        (row < ROWS && col < COLS).then_some(Self { row, col })
    }
    pub fn row(self) -> u32 {
        self.row
    }
    pub fn col(self) -> u32 {
        self.col
    }
    pub fn parse(s: &str) -> Option<Self> {
        let mut col = 0_u32;
        let mut split = 0;
        for b in s.bytes().take_while(u8::is_ascii_alphabetic) {
            col = col
                .checked_mul(26)?
                .checked_add(u32::from(b.to_ascii_uppercase() - b'A' + 1))?;
            split += 1;
        }
        let suffix = s.get(split..)?;
        if split == 0 || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::new(
            suffix.parse::<u32>().ok()?.checked_sub(1)?,
            col.checked_sub(1)?,
        )
    }
}
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut col = self.col + 1;
        let mut chars = Vec::new();
        while col > 0 {
            col -= 1;
            chars.push((b'A' + (col % 26) as u8) as char);
            col /= 26;
        }
        for c in chars.into_iter().rev() {
            write!(f, "{c}")?;
        }
        write!(f, "{}", self.row + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellError {
    DivZero,
    Ref,
    Name,
    Parse,
    Cycle,
    Value,
    Limit,
    Num,
    NotAvailable,
    Spill,
    Calc,
}
impl fmt::Display for CellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DivZero => "#DIV/0!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Parse => "#PARSE!",
            Self::Cycle => "#CYCLE!",
            Self::Value => "#VALUE!",
            Self::Limit => "#LIMIT!",
            Self::Num => "#NUM!",
            Self::NotAvailable => "#N/A",
            Self::Spill => "#SPILL!",
            Self::Calc => "#CALC!",
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CellError),
    Array(Rc<ArrayValue>),
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => Ok(()),
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => f.write_str(s),
            Self::Bool(b) => f.write_str(if *b { "TRUE" } else { "FALSE" }),
            Self::Error(e) => write!(f, "{e}"),
            Self::Array(a) => write!(f, "{}", a.values()[0]),
        }
    }
}
impl Value {
    fn number(self) -> Result<f64, CellError> {
        match self {
            Self::Blank => Ok(0.),
            Self::Number(n) => Ok(n),
            Self::Bool(b) => Ok(if b { 1. } else { 0. }),
            Self::Text(_) => Err(CellError::Value),
            Self::Error(e) => Err(e),
            Self::Array(a) if a.values().len() == 1 => a.values()[0].clone().number(),
            Self::Array(_) => Err(CellError::Value),
        }
    }
}
fn finite(n: f64) -> Result<f64, CellError> {
    if n.is_finite() {
        Ok(n)
    } else {
        Err(CellError::Num)
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Sheet {
    cells: BTreeMap<Address, String>,
    array_candidates: BTreeSet<Address>,
    named_let_candidates: BTreeSet<Address>,
    bytes: usize,
    presentation: presentation::Presentation,
}
impl Sheet {
    pub fn annotation(&self, address: Address) -> Option<&CellAnnotation> {
        self.presentation.annotations.get(&address)
    }
    pub fn annotations(&self) -> impl Iterator<Item = (Address, &CellAnnotation)> + '_ {
        self.presentation.annotations.iter().map(|(&a, n)| (a, n))
    }
    pub fn annotate(&mut self, address: Address, value: CellAnnotation) -> Result<(), CellError> {
        self.presentation.annotate(address, value)
    }
    pub fn protected(&self) -> bool {
        self.presentation.protected
    }
    /// Low-level loader primitive. Interactive edits use Workbook::protect_sheet.
    pub fn set_protected(&mut self, value: bool) {
        self.presentation.protected = value;
    }
    pub fn style(&self, address: Address) -> CellStyle {
        self.presentation
            .styles
            .get(&address)
            .copied()
            .unwrap_or_default()
    }
    pub fn styles(&self) -> impl Iterator<Item = (Address, CellStyle)> + '_ {
        self.presentation.styles.iter().map(|(&a, &s)| (a, s))
    }
    pub fn set_style(&mut self, address: Address, style: CellStyle) -> Result<(), CellError> {
        self.presentation.set_style(address, style)
    }
    pub fn column_width(&self, column: u32) -> u16 {
        self.presentation
            .widths
            .get(&column)
            .copied()
            .unwrap_or(DEFAULT_COLUMN_WIDTH)
    }
    pub fn column_widths(&self) -> impl Iterator<Item = (u32, u16)> + '_ {
        self.presentation.widths.iter().map(|(&c, &w)| (c, w))
    }
    pub fn set_column_width(&mut self, column: u32, width: u16) -> Result<(), CellError> {
        self.presentation.set_width(column, width)
    }
    pub fn explicit_row_heights(&self) -> impl Iterator<Item = (u32, u16)> + '_ {
        self.presentation
            .axis_layout
            .heights
            .iter()
            .map(|(&r, &h)| (r, h))
    }
    pub fn set_row_heights(
        &mut self,
        first: u32,
        last: u32,
        height: Option<u16>,
    ) -> Result<(), CellError> {
        self.presentation.resize_rows(first, last, height)
    }
    pub fn manual_hidden_axes(&self, axis: Axis) -> impl Iterator<Item = u32> + '_ {
        self.presentation.axis_layout.manual_hidden(axis)
    }
    pub fn hidden_axes(&self, axis: Axis) -> Vec<u32> {
        self.presentation.axis_layout.hidden(axis)
    }
    pub fn set_hidden_axes(
        &mut self,
        axis: Axis,
        first: u32,
        last: u32,
        hide: bool,
    ) -> Result<(), CellError> {
        self.presentation.hide_axis(axis, first, last, hide)
    }
    pub fn axis_groups(&self, axis: Axis) -> impl Iterator<Item = AxisGroup> + '_ {
        self.presentation.axis_layout.groups(axis)
    }
    pub fn set_axis_group(
        &mut self,
        axis: Axis,
        first: u32,
        last: u32,
        collapsed: Option<bool>,
    ) -> Result<(), CellError> {
        self.presentation
            .set_axis_group(axis, first, last, collapsed)
    }
    pub fn print_settings(&self) -> Option<&PrintSettings> {
        self.presentation.print.as_ref()
    }
    pub fn set_print_settings(&mut self, settings: Option<PrintSettings>) -> Result<(), CellError> {
        self.presentation.set_print(settings)
    }
    pub fn charts(&self) -> impl Iterator<Item = &ChartSpec> {
        self.presentation.charts.iter()
    }
    pub fn remove_chart(&mut self, index: usize) -> Result<(), CellError> {
        if index >= self.presentation.charts.len() {
            return Err(CellError::Value);
        }
        self.presentation.charts.remove(index);
        Ok(())
    }
    pub fn add_chart(&mut self, chart: ChartSpec) -> Result<(), CellError> {
        if self.presentation.charts.len() >= 32 || self.presentation.len() >= MAX_PRESENTATION_ITEMS
        {
            return Err(CellError::Limit);
        }
        self.presentation.charts.push(chart);
        Ok(())
    }
    pub fn validations(&self) -> impl Iterator<Item = &ValidationRule> {
        self.presentation.validations.iter()
    }
    pub fn validation(&self, address: Address) -> Option<&ValidationRule> {
        self.validations()
            .find(|rule| rule.range().contains(address))
    }
    pub fn add_validation(&mut self, rule: ValidationRule) -> Result<(), CellError> {
        if self
            .cells()
            .any(|(address, input)| rule.range().contains(address) && !rule.allows(input))
        {
            return Err(CellError::Value);
        }
        self.presentation.add_validation(rule)
    }
    pub fn filter(&self) -> Option<&FilterRule> {
        self.presentation.filter.as_ref()
    }
    pub fn set_filter(&mut self, filter: Option<FilterRule>) -> Result<(), CellError> {
        self.presentation.set_filter(filter)
    }
    pub fn frozen(&self) -> (u32, u32) {
        self.presentation.frozen
    }
    pub fn set_frozen(&mut self, rows: u32, cols: u32) -> Result<(), CellError> {
        self.presentation.set_frozen(rows, cols)
    }
    pub fn merged_ranges(&self) -> impl Iterator<Item = CellRange> + '_ {
        self.presentation.merges.iter().copied()
    }
    pub fn merged_range(&self, address: Address) -> Option<CellRange> {
        self.merged_ranges().find(|r| r.contains(address))
    }
    pub fn add_merged_range(&mut self, range: CellRange) -> Result<(), CellError> {
        if self
            .cells
            .keys()
            .any(|&a| a != range.first() && range.contains(a))
        {
            return Err(CellError::Value);
        }
        self.presentation.add_merge(range)
    }
    pub fn conditional_rules(&self) -> impl Iterator<Item = ConditionalRule> + '_ {
        self.presentation.conditions.iter().copied()
    }
    pub fn add_conditional_rule(&mut self, rule: ConditionalRule) -> Result<(), CellError> {
        self.presentation.add_condition(rule)
    }
    pub fn rich_conditions(&self) -> impl DoubleEndedIterator<Item = &RichCondition> + '_ {
        self.presentation.rich_conditions.iter()
    }
    pub fn add_rich_condition(&mut self, rule: RichCondition) -> Result<(), CellError> {
        self.presentation.add_rich_condition(rule)
    }
    pub fn row_heights(&self) -> BTreeMap<u32, u16> {
        self.presentation.row_heights()
    }
    pub fn has_presentation(&self) -> bool {
        self.presentation.len() != 0
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    pub fn input(&self, address: Address) -> &str {
        self.cells.get(&address).map_or("", String::as_str)
    }
    pub fn set(&mut self, address: Address, input: &str) -> Result<(), CellError> {
        if self
            .validation(address)
            .is_some_and(|rule| !rule.allows(input))
        {
            return Err(CellError::Value);
        }

        if !input.is_empty()
            && self
                .merged_range(address)
                .is_some_and(|r| address != r.first())
        {
            return Err(CellError::Value);
        }
        let old = self.input(address).len();
        let bytes = self.bytes - old + input.len();
        if input.len() > MAX_INPUT
            || bytes > MAX_SHEET_BYTES
            || (old == 0 && !input.is_empty() && self.cells.len() >= MAX_CELLS)
        {
            return Err(CellError::Limit);
        }
        self.bytes = bytes;
        let (direct, named) = arrays::array_hints(input);
        if direct {
            self.array_candidates.insert(address);
        } else {
            self.array_candidates.remove(&address);
        }
        if named {
            self.named_let_candidates.insert(address);
        } else {
            self.named_let_candidates.remove(&address);
        }
        if input.is_empty() {
            self.cells.remove(&address);
        } else {
            self.cells.insert(address, input.into());
        }
        Ok(())
    }
    pub fn value(&self, address: Address) -> Value {
        let mut ctx = Evaluation {
            trace: None,
            source: Source::Sheet(self),
            spills: arrays::build(Source::Sheet(self)),
            building: None,
            visited: None,
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work: MAX_WORK,
            depth: 0,
        };
        ctx.cell(CellRef { sheet: 0, address })
            .unwrap_or_else(Value::Error)
    }
    pub fn cells(&self) -> impl Iterator<Item = (Address, &str)> {
        self.cells
            .iter()
            .map(|(address, input)| (*address, input.as_str()))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CellRef {
    sheet: SheetId,
    address: Address,
}
#[derive(Clone, Copy)]
enum Source<'s> {
    Sheet(&'s Sheet),
    Book(&'s BookData),
}
impl<'s> Source<'s> {
    fn sheet(self, id: SheetId) -> Option<&'s Sheet> {
        match self {
            Self::Sheet(s) => Some(s),
            Self::Book(book) => book.sheet(id),
        }
    }
    fn has_arrays(self) -> bool {
        match self {
            Self::Sheet(s) => !s.array_candidates.is_empty(),
            Self::Book(book) => book.has_arrays(),
        }
    }
    fn array_candidates(self, sheet: SheetId) -> impl Iterator<Item = Address> + 's {
        self.sheet(sheet).into_iter().flat_map(move |s| {
            s.array_candidates
                .iter()
                .copied()
                .chain(s.named_let_candidates.iter().copied().filter(
                move |a| matches!(self,Self::Book(book) if book.named_array_candidate(sheet,*a)),
            ))
        })
    }
    fn all_array_candidates(self) -> std::vec::IntoIter<CellRef> {
        match self {
            Self::Sheet(s) => s
                .array_candidates
                .iter()
                .map(|a| CellRef {
                    sheet: 0,
                    address: *a,
                })
                .collect::<Vec<_>>()
                .into_iter(),
            Self::Book(book) => book.array_cells().into_iter(),
        }
    }
    fn is_array_candidate(self, a: CellRef) -> bool {
        self.sheet(a.sheet)
            .is_some_and(|s| s.array_candidates.contains(&a.address))
            || matches!(self,Self::Book(book) if book.named_array_candidate(a.sheet,a.address))
    }
    fn spill_blocked(self, id: SheetId, range: CellRange) -> bool {
        self.sheet(id)
            .is_some_and(|s| s.merged_ranges().any(|r| r.intersects(range)))
            || matches!(self,Self::Book(book) if book.table_intersects(id,range))
    }
    fn input(self, cell: CellRef) -> &'s str {
        match self {
            Self::Sheet(sheet) => sheet.input(cell.address),
            Self::Book(book) => book
                .sheet(cell.sheet)
                .map_or("", |sheet| sheet.input(cell.address)),
        }
    }
    fn table(self, name: &str) -> Option<(SheetId, CellRange, bool)> {
        match self {
            Self::Sheet(_) => None,
            Self::Book(book) => book.table(name),
        }
    }
    fn named_range(self, scope: SheetId, name: &str) -> Option<(SheetId, CellRange)> {
        match self {
            Self::Sheet(_) => None,
            Self::Book(book) => book.named_range(scope, name),
        }
    }
    fn resolve(self, name: &str) -> Option<SheetId> {
        match self {
            Self::Sheet(_) => None,
            Self::Book(book) => book.find(name),
        }
    }
}
/// Bounded read-only explanation of the actual evaluator, not a second parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaStep {
    pub expression: String,
    pub value: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaTrace {
    pub steps: Vec<FormulaStep>,
    pub result: String,
    pub truncated: bool,
}
struct TraceRecorder {
    target: CellRef,
    steps: Vec<FormulaStep>,
    truncated: bool,
}
impl TraceRecorder {
    fn record(&mut self, expression: &str, value: &Value) {
        if self.steps.len() >= 128 {
            self.truncated = true;
            return;
        }
        fn bounded(text: &str) -> String {
            if text.len() <= 256 {
                return text.to_owned();
            }
            let mut end = 256;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        }
        let step = FormulaStep {
            expression: bounded(expression.trim()),
            value: bounded(&value.to_string()),
        };
        if self.steps.last() != Some(&step) {
            self.steps.push(step);
        }
    }
}
struct Evaluation<'s> {
    trace: Option<TraceRecorder>,
    source: Source<'s>,
    visited: Option<BTreeSet<CellRef>>,
    active: BTreeSet<CellRef>,
    cache: BTreeMap<CellRef, Value>,
    spills: Option<Rc<arrays::SpillState>>,
    building: Option<arrays::SpillState>,
    work: usize,
    depth: usize,
}
impl Evaluation<'_> {
    fn charge(&mut self, n: usize) -> Result<(), CellError> {
        self.work = self.work.checked_sub(n).ok_or(CellError::Limit)?;
        Ok(())
    }
    fn cell(&mut self, a: CellRef) -> Result<Value, CellError> {
        self.charge(1)?;
        if let Some(visited) = &mut self.visited {
            visited.insert(a);
        }
        if let Some(v) = self.spill_state().and_then(|s| s.value(a)) {
            return v;
        }
        if let Some(v) = self.cache.get(&a) {
            return Ok(v.clone());
        }
        if self.active.len() >= MAX_DEPTH {
            return Err(CellError::Limit);
        }
        if !self.active.insert(a) {
            return Err(CellError::Cycle);
        }
        let input = self.source.input(a);
        let result = if let Some(formula) = input.strip_prefix('=') {
            let mut p = Parser {
                remainder: formula,
                sheet: a.sheet,
                origin: a.address,
                locals: None,
                array_mode: false,
                ctx: self,
            };
            match p.expr() {
                Ok(v) if p.remainder.trim().is_empty() => Ok(if matches!(v, Value::Blank) {
                    Value::Number(0.)
                } else {
                    v
                }),
                Ok(_) => Err(CellError::Parse),
                Err(e) => Err(e),
            }
        } else if let Some(literal) = input.strip_prefix('\'') {
            Ok(Value::Text(literal.to_owned()))
        } else if input.is_empty() {
            self.resolve_blank(a).map(|v| v.unwrap_or(Value::Blank))
        } else if input.eq_ignore_ascii_case("true") {
            Ok(Value::Bool(true))
        } else if input.eq_ignore_ascii_case("false") {
            Ok(Value::Bool(false))
        } else if let Ok(n) = input.parse::<f64>() {
            if n.is_finite() {
                Ok(Value::Number(n))
            } else {
                Ok(Value::Text(input.into()))
            }
        } else {
            Ok(Value::Text(input.into()))
        };
        let result = result.and_then(|v| match v {
            Value::Array(m) => self.place_array(a, m),
            v => Ok(v),
        });
        self.completed_candidate(a, &result);
        self.active.remove(&a);
        let value = result?;
        self.cache.insert(a, value.clone());
        Ok(value)
    }
}
fn super_date_serial(year: f64, month: f64, day: f64) -> Result<Value, CellError> {
    presentation::date_serial(
        year.trunc() as i64,
        month.trunc() as i64,
        day.trunc() as i64,
    )
    .map(Value::Number)
    .ok_or(CellError::Num)
}
fn text_count(value: Value) -> Result<usize, CellError> {
    let n = value.number()?;
    if n < 0. {
        return Err(CellError::Value);
    }
    Ok(n.min(MAX_INPUT as f64).trunc() as usize)
}
struct Criteria {
    op: &'static str,
    value: Value,
}
impl From<Value> for Criteria {
    fn from(value: Value) -> Self {
        if let Value::Text(text) = &value {
            for op in ["<>", "<=", ">=", "=", "<", ">"] {
                if let Some(rest) = text.strip_prefix(op) {
                    let value = rest
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .map_or_else(|| Value::Text(rest.to_owned()), Value::Number);
                    return Self { op, value };
                }
            }
            if let Ok(n) = text.parse::<f64>()
                && n.is_finite()
            {
                return Self {
                    op: "=",
                    value: Value::Number(n),
                };
            }
        }
        Self { op: "=", value }
    }
}
impl Criteria {
    fn matches(&self, value: &Value) -> bool {
        let order = compare_values(value, &self.value);
        match self.op {
            "<>" => order.is_ne(),
            "<=" => order.is_le(),
            ">=" => order.is_ge(),
            "<" => order.is_lt(),
            ">" => order.is_gt(),
            _ => order.is_eq(),
        }
    }
}
fn compare_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Value::Text(a), Value::Text(b)) => a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()),
        (Value::Blank, Value::Text(b)) => "".cmp(b.as_str()),
        (Value::Text(a), Value::Blank) => a.as_str().cmp(""),
        (Value::Text(_), _) => Ordering::Greater,
        (_, Value::Text(_)) => Ordering::Less,
        _ => a
            .clone()
            .number()
            .unwrap_or(0.)
            .partial_cmp(&b.clone().number().unwrap_or(0.))
            .unwrap_or(Ordering::Equal),
    }
}
struct Parser<'a, 's, 'e> {
    remainder: &'a str,
    sheet: SheetId,
    origin: Address,
    locals: Option<Rc<BTreeMap<String, Value>>>,
    array_mode: bool,
    ctx: &'e mut Evaluation<'s>,
}
impl<'a> Parser<'a, '_, '_> {
    fn trace_step(&mut self, start: &str, value: &Value) {
        if let Some(trace) = self.ctx.trace.as_mut()
            && trace.target
                == (CellRef {
                    sheet: self.sheet,
                    address: self.origin,
                })
        {
            trace.record(&start[..start.len() - self.remainder.len()], value);
        }
    }
    fn take(&mut self, c: char) -> bool {
        self.remainder = self.remainder.trim_start();
        if let Some(rest) = self.remainder.strip_prefix(c) {
            self.remainder = rest;
            true
        } else {
            false
        }
    }
    fn operator(&mut self, token: &str) -> bool {
        self.remainder = self.remainder.trim_start();
        if let Some(rest) = self.remainder.strip_prefix(token) {
            self.remainder = rest;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<Value, CellError> {
        let start = self.remainder;
        let mut v = self.concat()?;
        loop {
            let op = ["<>", "<=", ">=", "=", "<", ">"]
                .into_iter()
                .find(|token| self.operator(token));
            let Some(op) = op else {
                return Ok(v);
            };
            let rhs = self.concat()?;
            v = arrays::map_binary(
                v,
                rhs,
                |a, b| {
                    if let Value::Error(e) = a {
                        return Err(e);
                    }
                    if let Value::Error(e) = b {
                        return Err(e);
                    }
                    let ordering = compare_values(&a, &b);
                    Ok(Value::Bool(match op {
                        "<>" => ordering.is_ne(),
                        "=" => ordering.is_eq(),
                        "<=" => ordering.is_le(),
                        ">=" => ordering.is_ge(),
                        "<" => ordering.is_lt(),
                        _ => ordering.is_gt(),
                    }))
                },
                self.ctx,
            )?;
            self.trace_step(start, &v);
        }
    }
    fn concat(&mut self) -> Result<Value, CellError> {
        let start = self.remainder;
        let mut v = self.sum()?;
        while self.take('&') {
            let rhs = self.sum()?;
            v = arrays::map_binary(
                v,
                rhs,
                |a, b| {
                    if let Value::Error(e) = a {
                        return Err(e);
                    }
                    if let Value::Error(e) = b {
                        return Err(e);
                    }
                    let mut text = a.to_string();
                    let rhs = b.to_string();
                    if text.len() + rhs.len() > MAX_INPUT {
                        return Err(CellError::Limit);
                    }
                    text.push_str(&rhs);
                    Ok(Value::Text(text))
                },
                self.ctx,
            )?;
            self.trace_step(start, &v);
        }
        Ok(v)
    }
    fn sum(&mut self) -> Result<Value, CellError> {
        let start = self.remainder;
        let mut v = self.term()?;
        loop {
            if self.take('+') {
                let rhs = self.term()?;
                v = arrays::map_binary(
                    v,
                    rhs,
                    |a, b| Ok(Value::Number(finite(a.number()? + b.number()?)?)),
                    self.ctx,
                )?;
                self.trace_step(start, &v);
            } else if self.take('-') {
                let rhs = self.term()?;
                v = arrays::map_binary(
                    v,
                    rhs,
                    |a, b| Ok(Value::Number(finite(a.number()? - b.number()?)?)),
                    self.ctx,
                )?;
                self.trace_step(start, &v);
            } else {
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<Value, CellError> {
        let start = self.remainder;
        let mut v = self.atom()?;
        loop {
            if self.take('*') {
                let rhs = self.atom()?;
                v = arrays::map_binary(
                    v,
                    rhs,
                    |a, b| Ok(Value::Number(finite(a.number()? * b.number()?)?)),
                    self.ctx,
                )?;
                self.trace_step(start, &v);
            } else if self.take('/') {
                let rhs = self.atom()?;
                v = arrays::map_binary(
                    v,
                    rhs,
                    |a, b| {
                        let rhs = b.number()?;
                        if rhs == 0. {
                            return Err(CellError::DivZero);
                        }
                        Ok(Value::Number(finite(a.number()? / rhs)?))
                    },
                    self.ctx,
                )?;
                self.trace_step(start, &v);
            } else {
                return Ok(v);
            }
        }
    }
    fn atom(&mut self) -> Result<Value, CellError> {
        self.ctx.charge(1)?;
        if self.ctx.depth >= MAX_DEPTH {
            return Err(CellError::Limit);
        }
        self.ctx.depth += 1;
        let start = self.remainder;
        let result = self.atom_inner();
        self.ctx.depth -= 1;
        if let Ok(value) = &result {
            self.trace_step(start, value);
        }
        result
    }
    fn ident(&mut self) -> &'a str {
        self.remainder = self.remainder.trim_start();
        let count = self
            .remainder
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let (name, rest) = self.remainder.split_at(count);
        self.remainder = rest;
        name
    }
    fn atom_inner(&mut self) -> Result<Value, CellError> {
        if self.take('+') {
            let v = self.atom()?;
            return arrays::map_binary(
                v,
                Value::Number(0.),
                |a, _| a.number().map(Value::Number),
                self.ctx,
            );
        }
        if self.take('-') {
            let v = self.atom()?;
            return arrays::map_binary(
                v,
                Value::Number(0.),
                |a, _| finite(-a.number()?).map(Value::Number),
                self.ctx,
            );
        }
        if self.take('(') {
            let v = self.expr()?;
            return if self.take(')') {
                Ok(v)
            } else {
                Err(CellError::Parse)
            };
        }
        self.remainder = self.remainder.trim_start();
        if self.remainder.starts_with("#REF!") {
            return Err(CellError::Ref);
        }
        if self.remainder.starts_with('"') {
            return self.string_literal().map(Value::Text);
        }
        if self.remainder.starts_with('\'')
            || self
                .remainder
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_' || *b == b'$')
        {
            if let Some((sheet, range)) = self.structured_prefix()? {
                if range.area() != 1 {
                    if self.array_mode {
                        return self.read_matrix(sheet, range);
                    }
                    return Err(CellError::Value);
                }
                return self.ctx.cell(CellRef {
                    sheet,
                    address: range.first(),
                });
            }
            let original = self.remainder;
            if !self.remainder.starts_with('\'') {
                let mut name = self.ident().to_owned();
                // Recognize a supported dotted function name only before
                // its opening parenthesis; do not broaden worksheet addresses.
                if let Some(tail) = self.remainder.strip_prefix('.') {
                    let count = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
                    let candidate = format!("{name}.{}", &tail[..count]);
                    if tail[count..].trim_start().starts_with('(')
                        && professional_formulas::supports(&candidate.to_ascii_uppercase())
                    {
                        name = candidate;
                        self.remainder = &tail[count..];
                    }
                }
                if self.take('(') {
                    return self.function(&name);
                }
                if !self.remainder.starts_with('!') {
                    if name.eq_ignore_ascii_case("TRUE") {
                        return Ok(Value::Bool(true));
                    }
                    if name.eq_ignore_ascii_case("FALSE") {
                        return Ok(Value::Bool(false));
                    }
                    if let Some(value) = self
                        .locals
                        .as_ref()
                        .and_then(|locals| locals.get(&name.to_ascii_uppercase()))
                    {
                        return Ok(value.clone());
                    }
                    if let Some((sheet, range)) = self.ctx.source.named_range(self.sheet, &name) {
                        if range.area() != 1 {
                            if self.array_mode {
                                return self.read_matrix(sheet, range);
                            }
                            return Err(CellError::Value);
                        }
                        return self.ctx.cell(CellRef {
                            sheet,
                            address: range.first(),
                        });
                    }
                }
            }
            self.remainder = original;
            let reference = self.reference(self.sheet)?.ok_or(CellError::Ref)?;
            if self.take('#') {
                return self.ctx.spill_array(reference);
            }
            if self.array_mode && self.take(':') {
                let end = self.reference(reference.sheet)?.ok_or(CellError::Ref)?;
                if end.sheet != reference.sheet {
                    return Err(CellError::Ref);
                }
                return self.read_matrix(
                    reference.sheet,
                    CellRange::new(reference.address, end.address),
                );
            }
            return self.ctx.cell(reference);
        }
        let count = self
            .remainder
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        if count == 0 {
            return Err(CellError::Parse);
        }
        let (num, rest) = self.remainder.split_at(count);
        self.remainder = rest;
        finite(num.parse().map_err(|_| CellError::Parse)?).map(Value::Number)
    }
    // A qualified reference can use a bare identifier or a quoted sheet name.
    // Two consecutive apostrophes encode a literal apostrophe in a quoted name.
    fn reference(&mut self, default: SheetId) -> Result<Option<CellRef>, CellError> {
        self.remainder = self.remainder.trim_start();
        let original = self.remainder;
        let (name, quoted) = if let Some(rest) = self.remainder.strip_prefix('\'') {
            let mut name = String::new();
            let mut chars = rest.char_indices().peekable();
            let end = loop {
                let (i, ch) = chars.next().ok_or(CellError::Parse)?;
                if ch == '\'' {
                    if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                        chars.next();
                        name.push('\'');
                    } else {
                        break i + 1;
                    }
                } else {
                    name.push(ch);
                }
            };
            self.remainder = &rest[end..];
            (name, true)
        } else {
            (self.ident().to_owned(), false)
        };
        if self.take('!') {
            let sheet = self.ctx.source.resolve(&name).ok_or(CellError::Ref)?;
            let address = self.address().ok_or(CellError::Ref)?;
            return Ok(Some(CellRef { sheet, address }));
        }
        if quoted {
            return Err(CellError::Parse);
        }
        self.remainder = original;
        Ok(self.address().map(|address| CellRef {
            sheet: default,
            address,
        }))
    }
    fn address(&mut self) -> Option<Address> {
        self.remainder = self.remainder.trim_start();
        let count = self
            .remainder
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'$' || *b == b'_')
            .count();
        let (token, rest) = self.remainder.split_at(count);
        self.remainder = rest;
        Some(references::parse(token)?.address)
    }
    fn string_literal(&mut self) -> Result<String, CellError> {
        let rest = &self.remainder[1..];
        let mut result = String::new();
        let mut chars = rest.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if ch == '"' {
                if chars.peek().is_some_and(|(_, c)| *c == '"') {
                    chars.next();
                    result.push('"');
                } else {
                    self.remainder = &rest[i + 1..];
                    return Ok(result);
                }
            } else {
                result.push(ch);
            }
        }
        Err(CellError::Parse)
    }
    // Split function arguments without evaluating them. Quotes and nested
    // parentheses are honored, so IF only visits dependencies in its chosen arm.
    fn arguments(&mut self) -> Result<Vec<&'a str>, CellError> {
        self.arguments_with_omissions(false)
    }
    fn arguments_with_omissions(&mut self, allow_empty: bool) -> Result<Vec<&'a str>, CellError> {
        let source = self.remainder;
        self.ctx.charge(source.len())?;
        let mut depth = 0_usize;
        let mut brackets = 0_usize;
        let mut quote = None;
        let mut start = 0;
        let mut args = Vec::new();
        let mut chars = source.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if let Some(q) = quote {
                if ch == q {
                    if chars.peek().is_some_and(|(_, next)| *next == q) {
                        chars.next();
                    } else {
                        quote = None;
                    }
                }
                continue;
            }
            if ch == '[' {
                brackets += 1;
                if brackets > MAX_DEPTH {
                    return Err(CellError::Limit);
                }
                continue;
            }
            if brackets > 0 {
                if ch == ']' {
                    brackets -= 1;
                }
                continue;
            }
            match ch {
                '"' | '\'' => quote = Some(ch),
                '(' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(CellError::Limit);
                    }
                }
                ')' if depth == 0 => {
                    let last = source[start..i].trim();
                    if !last.is_empty() || !args.is_empty() {
                        if (!allow_empty && last.is_empty()) || args.len() >= 256 {
                            return Err(CellError::Parse);
                        }
                        args.push(last);
                    }
                    self.remainder = &source[i + 1..];
                    return Ok(args);
                }
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    let arg = source[start..i].trim();
                    if (!allow_empty && arg.is_empty()) || args.len() >= 256 {
                        return Err(CellError::Parse);
                    }
                    args.push(arg);
                    start = i + 1;
                }
                _ => {}
            }
        }
        Err(CellError::Parse)
    }
    fn evaluate_arg(&mut self, arg: &str) -> Result<Value, CellError> {
        let mut parser = Parser {
            remainder: arg,
            sheet: self.sheet,
            origin: self.origin,
            locals: self.locals.clone(),
            array_mode: self.array_mode,
            ctx: self.ctx,
        };
        let value = parser.expr()?;
        if parser.remainder.trim().is_empty() {
            Ok(value)
        } else {
            Err(CellError::Parse)
        }
    }
    fn function(&mut self, name: &str) -> Result<Value, CellError> {
        let name = name.to_ascii_uppercase();
        // Spreadsheet interchange may spell Boolean literals as zero-argument functions.
        if matches!(name.as_str(), "TRUE" | "FALSE") {
            if !self.arguments()?.is_empty() {
                return Err(CellError::Parse);
            }
            return Ok(Value::Bool(name == "TRUE"));
        }
        if matches!(name.as_str(), "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT") {
            return self.aggregate(&name).map(Value::Number);
        }
        if name == "ANCHORARRAY" {
            let args = self.arguments()?;
            if args.len() != 1 {
                return Err(CellError::Parse);
            }
            let (sheet, range) = self.reference_range(args[0])?;
            if range.area() != 1 {
                return Err(CellError::Ref);
            }
            return self.ctx.spill_array(CellRef {
                sheet,
                address: range.first(),
            });
        }
        if matches!(
            name.as_str(),
            "FILTER" | "SORT" | "UNIQUE" | "SEQUENCE" | "TAKE" | "DROP" | "SORTBY"
        ) {
            let args =
                self.arguments_with_omissions(matches!(name.as_str(), "TAKE" | "DROP" | "SORTBY"))?;
            return self.array_function(&name, &args);
        }
        if name == "IF" {
            // Keep argument slices borrowed from the formula, not from the
            // mutable parser. Evaluation of the chosen branch shares its budget.
            let args = self.arguments()?;
            if !(2..=3).contains(&args.len()) {
                return Err(CellError::Parse);
            }
            if self.evaluate_arg(args[0])?.number()? != 0. {
                return self.evaluate_arg(args[1]);
            }
            return if let Some(other) = args.get(2) {
                self.evaluate_arg(other)
            } else {
                Ok(Value::Bool(false))
            };
        }
        if matches!(name.as_str(), "DATE" | "YEAR" | "MONTH" | "DAY" | "DAYS") {
            let args = self.arguments()?;
            return self.date_function(&name, &args);
        }
        if matches!(
            name.as_str(),
            "SUMIF"
                | "COUNTIF"
                | "AVERAGEIF"
                | "XLOOKUP"
                | "SUMIFS"
                | "COUNTIFS"
                | "AVERAGEIFS"
                | "MINIFS"
                | "MAXIFS"
                | "INDEX"
                | "MATCH"
                | "XMATCH"
                | "LET"
                | "LEN"
                | "UPPER"
                | "LOWER"
                | "TRIM"
                | "LEFT"
                | "RIGHT"
                | "MID"
                | "CONCAT"
        ) {
            let args = self.arguments()?;
            return match name.as_str() {
                "SUMIF" | "COUNTIF" | "AVERAGEIF" => self.criteria_function(&name, &args),
                "XLOOKUP" => self.xlookup(&args),
                "SUMIFS" | "COUNTIFS" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" => {
                    self.multi_criteria(&name, &args)
                }
                "INDEX" => self.index(&args),
                "MATCH" => self.match_position(&args),
                "XMATCH" => self.xmatch(&args),
                "LET" => self.let_formula(&args),
                _ => self.text_function(&name, &args),
            };
        }
        if professional_formulas::supports(&name) {
            let args = self.arguments()?;
            return self.professional(&name, &args);
        }
        Err(CellError::Name)
    }
    fn structured_prefix(&mut self) -> Result<Option<(SheetId, CellRange)>, CellError> {
        if !matches!(self.ctx.source, Source::Book(book) if book.has_names()) {
            return Ok(None);
        }
        let original = self.remainder;
        let name = self.ident();
        if !self.remainder.starts_with('[') {
            self.remainder = original;
            return Ok(None);
        }
        let (sheet, table, totals) = self.ctx.source.table(name).ok_or(CellError::Ref)?;
        let end = references::bracket_end(self.remainder);
        let field = self
            .remainder
            .get(1..end.saturating_sub(1))
            .ok_or(CellError::Parse)?;
        if !self.remainder[..end].ends_with(']') {
            return Err(CellError::Parse);
        }
        self.remainder = &self.remainder[end..];
        let (header, mode) = if let Some(h) = field.strip_prefix('@') {
            (
                h.strip_prefix('[')
                    .and_then(|h| h.strip_suffix(']'))
                    .unwrap_or(h),
                1,
            )
        } else if let Some((section, h)) = field.strip_prefix('[').and_then(|s| s.split_once("],["))
        {
            let h = h.strip_suffix(']').ok_or(CellError::Parse)?;
            let mode = match section.to_ascii_uppercase().as_str() {
                "#THIS ROW" => 1,
                "#TOTALS" => 2,
                "#HEADERS" => 3,
                "#DATA" => 0,
                "#ALL" => 4,
                _ => return Err(CellError::Ref),
            };
            (h, mode)
        } else {
            (field, 0)
        };
        if mode == 1
            && (sheet != self.sheet
                || !table.contains(self.origin)
                || self.origin.row == table.first().row)
        {
            return Err(CellError::Value);
        }
        let mut found = None;
        for col in table.first().col..=table.last().col {
            let address = Address {
                row: table.first().row,
                col,
            };
            let value = self.ctx.cell(CellRef { sheet, address })?;
            if value.to_string().eq_ignore_ascii_case(header) && found.replace(col).is_some() {
                return Err(CellError::Ref);
            }
        }
        let col = found.ok_or(CellError::Ref)?;
        let (first, last) = if mode == 1 {
            (self.origin.row, self.origin.row)
        } else if mode == 2 {
            if !totals {
                return Err(CellError::Ref);
            }
            (table.last().row + 1, table.last().row + 1)
        } else if mode == 3 {
            (table.first().row, table.first().row)
        } else if mode == 4 {
            (table.first().row, table.last().row + u32::from(totals))
        } else {
            (table.first().row + 1, table.last().row)
        };
        Ok(Some((
            sheet,
            CellRange::new(Address { row: first, col }, Address { row: last, col }),
        )))
    }
    fn named_prefix(&mut self) -> Result<Option<(SheetId, CellRange)>, CellError> {
        if let Some(table) = self.structured_prefix()? {
            return Ok(Some(table));
        }

        if !matches!(self.ctx.source, Source::Book(book) if book.has_names()) {
            return Ok(None);
        }
        let original = self.remainder;
        let name = self.ident();
        if !self
            .locals
            .as_ref()
            .is_some_and(|locals| locals.contains_key(&name.to_ascii_uppercase()))
            && let Some(named) = self.ctx.source.named_range(self.sheet, name)
        {
            return Ok(Some(named));
        }
        self.remainder = original;
        Ok(None)
    }
    fn reference_range(&mut self, arg: &str) -> Result<(SheetId, CellRange), CellError> {
        let mut parser = Parser {
            remainder: arg,
            sheet: self.sheet,
            origin: self.origin,
            locals: self.locals.clone(),
            array_mode: self.array_mode,
            ctx: self.ctx,
        };
        if let Some((sheet, range)) = parser.named_prefix()? {
            if !parser.remainder.trim().is_empty() {
                return Err(CellError::Ref);
            }
            if range.area() > MAX_WORK as u64 {
                return Err(CellError::Limit);
            }
            parser.ctx.charge(range.area() as usize)?;
            return Ok((sheet, range));
        }
        let first = parser.reference(parser.sheet)?.ok_or(CellError::Ref)?;
        let last = if parser.take(':') {
            parser.reference(first.sheet)?.ok_or(CellError::Ref)?
        } else {
            first
        };
        if first.sheet != last.sheet || !parser.remainder.trim().is_empty() {
            return Err(CellError::Ref);
        }
        let range = CellRange::new(first.address, last.address);
        if range.area() > MAX_WORK as u64 {
            return Err(CellError::Limit);
        }
        parser.ctx.charge(range.area() as usize)?;
        Ok((first.sheet, range))
    }
    fn criteria_function(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let mut aggregate = advanced_formulas::ConditionalAggregate::new(name);
        if args.len() < 2 || args.len() > if aggregate.needs_value() { 3 } else { 2 } {
            return Err(CellError::Parse);
        }
        let (source, range) = self.reference_range(args[0])?;
        let criteria = Criteria::from(self.evaluate_arg(args[1])?);
        let (target, values) = if aggregate.needs_value() && args.len() == 3 {
            self.reference_range(args[2])?
        } else {
            (source, range)
        };
        let (rows, cols) = (
            range.last().row - range.first().row + 1,
            range.last().col - range.first().col + 1,
        );
        if values.last().row - values.first().row + 1 != rows
            || values.last().col - values.first().col + 1 != cols
        {
            return Err(CellError::Value);
        }
        for r in 0..rows {
            for c in 0..cols {
                let address = Address {
                    row: range.first().row + r,
                    col: range.first().col + c,
                };
                let value = self.ctx.cell(CellRef {
                    sheet: source,
                    address,
                })?;
                if !criteria.matches(&value) {
                    continue;
                }
                let value = if aggregate.needs_value() {
                    let address = Address {
                        row: values.first().row + r,
                        col: values.first().col + c,
                    };
                    self.ctx.cell(CellRef {
                        sheet: target,
                        address,
                    })?
                } else {
                    Value::Blank
                };
                aggregate.matched(value)?;
            }
        }
        aggregate.finish()
    }
    fn xlookup(&mut self, args: &[&str]) -> Result<Value, CellError> {
        if !(3..=4).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let needle = self.evaluate_arg(args[0])?;
        let (source, range) = self.reference_range(args[1])?;
        let (target, values) = self.reference_range(args[2])?;
        let rows = range.last().row - range.first().row + 1;
        let cols = range.last().col - range.first().col + 1;
        if (rows > 1 && cols > 1)
            || values.last().row - values.first().row + 1 != rows
            || values.last().col - values.first().col + 1 != cols
        {
            return Err(CellError::Value);
        }
        for r in 0..rows {
            for c in 0..cols {
                let address = Address {
                    row: range.first().row + r,
                    col: range.first().col + c,
                };
                let value = self.ctx.cell(CellRef {
                    sheet: source,
                    address,
                })?;
                if compare_values(&needle, &value).is_eq() {
                    let address = Address {
                        row: values.first().row + r,
                        col: values.first().col + c,
                    };
                    return self.ctx.cell(CellRef {
                        sheet: target,
                        address,
                    });
                }
            }
        }
        if let Some(other) = args.get(3) {
            self.evaluate_arg(other)
        } else {
            Err(CellError::NotAvailable)
        }
    }
    fn date_function(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let count = match name {
            "DATE" => 3,
            "DAYS" => 2,
            _ => 1,
        };
        if args.len() != count {
            return Err(CellError::Parse);
        }
        let first = self.evaluate_arg(args[0])?.number()?;
        if name == "DATE" {
            let month = self.evaluate_arg(args[1])?.number()?;
            let day = self.evaluate_arg(args[2])?.number()?;
            return super_date_serial(first, month, day);
        }
        let (year, month, day) = presentation::date_parts(first).ok_or(CellError::Num)?;
        let number = match name {
            "YEAR" => year as f64,
            "MONTH" => month as f64,
            "DAY" => day as f64,
            _ => {
                let other = self.evaluate_arg(args[1])?.number()?;
                presentation::date_parts(other).ok_or(CellError::Num)?;
                first.floor() - other.floor()
            }
        };
        Ok(Value::Number(number))
    }
    fn text_function(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let valid = match name {
            "LEFT" | "RIGHT" => (1..=2).contains(&args.len()),
            "MID" => args.len() == 3,
            "CONCAT" => !args.is_empty(),
            _ => args.len() == 1,
        };
        if !valid {
            return Err(CellError::Parse);
        }
        let text = self.evaluate_arg(args[0])?.to_string();
        let result = match name {
            "LEN" => return Ok(Value::Number(text.chars().count() as f64)),
            "UPPER" => text.to_uppercase(),
            "LOWER" => text.to_lowercase(),
            "TRIM" => text.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
            "LEFT" | "RIGHT" => {
                let n = if args.len() == 2 {
                    text_count(self.evaluate_arg(args[1])?)?
                } else {
                    1
                };
                if name == "LEFT" {
                    text.chars().take(n).collect()
                } else {
                    text.chars()
                        .skip(text.chars().count().saturating_sub(n))
                        .collect()
                }
            }
            "MID" => {
                let start = text_count(self.evaluate_arg(args[1])?)?
                    .checked_sub(1)
                    .ok_or(CellError::Value)?;
                let n = text_count(self.evaluate_arg(args[2])?)?;
                text.chars().skip(start).take(n).collect()
            }
            _ => {
                let mut result = text;
                for arg in &args[1..] {
                    let next = self.evaluate_arg(arg)?.to_string();
                    if result.len() + next.len() > MAX_INPUT {
                        return Err(CellError::Limit);
                    }
                    result.push_str(&next);
                }
                result
            }
        };
        if result.len() > MAX_INPUT {
            Err(CellError::Limit)
        } else {
            Ok(Value::Text(result))
        }
    }
    fn aggregate(&mut self, name: &str) -> Result<f64, CellError> {
        let name = name.to_ascii_uppercase();
        if !matches!(name.as_str(), "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT") {
            return Err(CellError::Name);
        }
        let mut aggregate = Aggregate::default();
        if !self.take(')') {
            loop {
                let original = self.remainder;
                let named_range = self.named_prefix()?.filter(|_| {
                    matches!(
                        self.remainder.trim_start().as_bytes().first(),
                        Some(b',' | b')')
                    )
                });
                if let Some((sheet, range)) = named_range {
                    if range.area() > MAX_WORK as u64 {
                        return Err(CellError::Limit);
                    }
                    self.ctx.charge(range.area() as usize)?;
                    for row in range.first().row..=range.last().row {
                        for col in range.first().col..=range.last().col {
                            add_aggregate(
                                &mut aggregate,
                                self.ctx.cell(CellRef {
                                    sheet,
                                    address: Address { row, col },
                                })?,
                            )?;
                        }
                    }
                } else {
                    self.remainder = original;
                    if let Some(start) = self.reference(self.sheet)? {
                        if self.take(':') {
                            let end = self.reference(start.sheet)?.ok_or(CellError::Ref)?;
                            if start.sheet != end.sheet {
                                return Err(CellError::Ref);
                            }
                            let rows = start.address.row.abs_diff(end.address.row) + 1;
                            let cols = start.address.col.abs_diff(end.address.col) + 1;
                            let area = u64::from(rows) * u64::from(cols);
                            if area > MAX_WORK as u64 {
                                return Err(CellError::Limit);
                            }
                            self.ctx.charge(area as usize)?;
                            for row in start.address.row.min(end.address.row)
                                ..=start.address.row.max(end.address.row)
                            {
                                for col in start.address.col.min(end.address.col)
                                    ..=start.address.col.max(end.address.col)
                                {
                                    let value = self.ctx.cell(CellRef {
                                        sheet: start.sheet,
                                        address: Address { row, col },
                                    })?;
                                    add_aggregate(&mut aggregate, value)?;
                                }
                            }
                        } else if matches!(
                            self.remainder.trim_start().as_bytes().first(),
                            Some(b',' | b')')
                        ) {
                            add_aggregate(&mut aggregate, self.ctx.cell(start)?)?;
                        } else {
                            self.remainder = original;
                            add_expression(&mut aggregate, self.expr()?)?;
                        }
                    } else {
                        self.remainder = original;
                        add_expression(&mut aggregate, self.expr()?)?;
                    }
                }
                if self.take(')') {
                    break;
                }
                if !self.take(',') {
                    return Err(CellError::Parse);
                }
            }
        }
        match name.as_str() {
            "SUM" => Ok(aggregate.sum),
            "COUNT" => Ok(aggregate.count as f64),
            "AVERAGE" => {
                if aggregate.count == 0 {
                    Err(CellError::DivZero)
                } else {
                    Ok(aggregate.sum / aggregate.count as f64)
                }
            }
            "MIN" => Ok(aggregate.min.unwrap_or(0.)),
            "MAX" => Ok(aggregate.max.unwrap_or(0.)),
            _ => Err(CellError::Name),
        }
    }
}
#[derive(Default)]
struct Aggregate {
    sum: f64,
    count: usize,
    min: Option<f64>,
    max: Option<f64>,
}
impl Aggregate {
    fn add(&mut self, n: f64) -> Result<(), CellError> {
        self.sum = finite(self.sum + n)?;
        self.count += 1;
        self.min = Some(self.min.map_or(n, |x| x.min(n)));
        self.max = Some(self.max.map_or(n, |x| x.max(n)));
        Ok(())
    }
}
fn add_expression(aggregate: &mut Aggregate, value: Value) -> Result<(), CellError> {
    if let Value::Array(a) = value {
        for v in a.values() {
            add_aggregate(aggregate, v.clone())?;
        }
        Ok(())
    } else {
        aggregate.add(value.number()?)
    }
}
fn add_aggregate(aggregate: &mut Aggregate, value: Value) -> Result<(), CellError> {
    match value {
        Value::Number(n) => aggregate.add(n),
        Value::Error(e) => Err(e),
        _ => Ok(()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvError {
    Invalid,
    Limit,
}

/// A bounded parser shared by import, dialect detection and preview.
fn visit_delimited(
    input: &str,
    delimiter: char,
    mut visit: impl FnMut(Address, &str) -> Result<(), CsvError>,
) -> Result<(), CsvError> {
    if !matches!(delimiter, ',' | '\t' | ';' | '|') {
        return Err(CsvError::Invalid);
    }
    if input.len() > 4 * 1024 * 1024 {
        return Err(CsvError::Limit);
    }
    let mut chars = input
        .strip_prefix('\u{feff}')
        .unwrap_or(input)
        .chars()
        .peekable();
    let (mut row, mut col) = (0_u32, 0_u32);
    let mut field = String::new();
    let (mut quoted, mut closed) = (false, false);
    let mut fields = 0;
    let mut flush = |row: u32, col: u32, field: &mut String| -> Result<(), CsvError> {
        fields += 1;
        if fields > MAX_WORK {
            return Err(CsvError::Limit);
        }
        visit(Address::new(row, col).ok_or(CsvError::Limit)?, field)?;
        field.clear();
        Ok(())
    };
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
        } else {
            match ch {
                c if c == delimiter => {
                    flush(row, col, &mut field)?;
                    col = col.checked_add(1).ok_or(CsvError::Limit)?;
                    closed = false;
                }
                '\r' | '\n' => {
                    if ch == '\r' && chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    flush(row, col, &mut field)?;
                    row = row.checked_add(1).ok_or(CsvError::Limit)?;
                    col = 0;
                    closed = false;
                }
                '"' if field.is_empty() && !closed => quoted = true,
                '"' => return Err(CsvError::Invalid),
                _ if closed => return Err(CsvError::Invalid),
                _ => field.push(ch),
            }
        }
        if field.len() > MAX_INPUT {
            return Err(CsvError::Limit);
        }
    }
    if quoted {
        return Err(CsvError::Invalid);
    }
    if closed || !field.is_empty() || col > 0 {
        flush(row, col, &mut field)?;
    }
    Ok(())
}

/// Detect the most consistent multi-column dialect. Comma wins ties;
/// ambiguous/no-separator input falls back to comma.
pub fn detect_delimiter(input: &str) -> char {
    let mut best = (0, ',');
    for delimiter in [',', '\t', ';', '|'] {
        let (mut rows, mut width, mut last_row, mut current_width, mut consistent) =
            (0, 0, 0, 0, true);
        let result = visit_delimited(input, delimiter, |a, _| {
            if a.row() != last_row {
                if rows == 0 {
                    width = current_width;
                }
                consistent &= current_width == width;
                rows += 1;
                last_row = a.row();
            }
            current_width = a.col() + 1;
            Ok(())
        });
        if rows == 0 {
            width = current_width;
        }
        if result.is_ok() && consistent && current_width == width && width > 1 && width > best.0 {
            best = (width, delimiter);
        }
    }
    best.1
}

/// Return bounded clipboard/import records including explicitly blank cells.
pub fn delimited_records(input: &str, delimiter: char) -> Result<Vec<(Address, String)>, CsvError> {
    let mut records = Vec::new();
    visit_delimited(input, delimiter, |address, field| {
        records.push((address, field.to_owned()));
        Ok(())
    })?;
    Ok(records)
}

/// Raw preview of the first eight rows/columns, without executing formulas.
pub fn delimited_preview(input: &str, delimiter: char) -> Result<Vec<Vec<String>>, CsvError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    visit_delimited(input, delimiter, |a, field| {
        if a.row() < 8 && a.col() < 8 {
            rows.resize_with(a.row() as usize + 1, Vec::new);
            rows[a.row() as usize].push(field.to_owned());
        }
        Ok(())
    })?;
    Ok(rows)
}

impl Sheet {
    /// A bounded CSV import. Calculations never invoke external commands or network services.
    pub fn from_csv(input: &str) -> Result<Self, CsvError> {
        Self::from_delimited(input, ',', false)
    }
    /// Parse a chosen delimiter; text-only mode preserves formula-looking and numeric text literally.
    pub fn from_delimited(input: &str, delimiter: char, text_only: bool) -> Result<Self, CsvError> {
        let mut sheet = Self::default();
        visit_delimited(input, delimiter, |address, field| {
            if text_only && !field.is_empty() {
                sheet.set(address, &format!("'{field}"))
            } else {
                sheet.set(address, field)
            }
            .map_err(|_| CsvError::Limit)
        })?;
        Ok(sheet)
    }
    /// Values-only CSV; the project save format is the lossless formula-preserving format.
    pub fn to_csv(&self) -> Result<String, CsvError> {
        self.to_csv_from(Source::Sheet(self), 0)
    }
    fn to_csv_from(&self, source: Source<'_>, sheet: SheetId) -> Result<String, CsvError> {
        let spills = arrays::build(source);
        let last_spill_row = spills
            .as_ref()
            .and_then(|s| s.cells(sheet).map(|(a, _)| a.row).max());
        let Some(last_row) = self
            .cells
            .keys()
            .map(|a| a.row)
            .max()
            .into_iter()
            .chain(last_spill_row)
            .max()
        else {
            return Ok(String::new());
        };
        let last_col = self
            .cells
            .keys()
            .map(|a| a.col)
            .max()
            .into_iter()
            .chain(
                spills
                    .as_ref()
                    .and_then(|s| s.cells(sheet).map(|(a, _)| a.col).max()),
            )
            .max()
            .unwrap_or(0);
        if u64::from(last_row + 1) * u64::from(last_col + 1) > MAX_WORK as u64 {
            return Err(CsvError::Limit);
        }
        let mut output = String::new();
        let mut ctx = Evaluation {
            trace: None,
            source,
            spills,
            building: None,
            visited: None,
            active: BTreeSet::new(),
            cache: BTreeMap::new(),
            work: 2_000_000,
            depth: 0,
        };
        for row in 0..=last_row {
            for col in 0..=last_col {
                if col > 0 {
                    output.push(',');
                }
                let value = ctx
                    .cell(CellRef {
                        sheet,
                        address: Address { row, col },
                    })
                    .unwrap_or_else(Value::Error);
                let mut text = value.to_string();
                if matches!(&value, Value::Text(_))
                    && text
                        .trim_start()
                        .starts_with(['=', '+', '-', '@', '\t', '\r'])
                {
                    text.insert(0, '\'');
                }
                if text.contains([',', '"', '\r', '\n']) {
                    output.push('"');
                    output.push_str(&text.replace('"', "\"\""));
                    output.push('"');
                } else {
                    output.push_str(&text);
                }
                if output.len() > 4 * 1024 * 1024 {
                    return Err(CsvError::Limit);
                }
            }
            output.push_str("\r\n");
        }
        Ok(output)
    }
}
