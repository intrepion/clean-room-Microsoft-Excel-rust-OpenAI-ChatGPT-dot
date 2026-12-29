//! Sparse, deterministic worksheet calculation. No host APIs or dependencies.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
mod presentation;
mod references;
mod workbook;
pub use presentation::{
    CellStyle, ConditionalRule, DEFAULT_BACKGROUND, DEFAULT_COLUMN_WIDTH, MAX_COLUMN_WIDTH,
    MAX_PRESENTATION_ITEMS, MIN_COLUMN_WIDTH,
};
pub use references::{Axis, CellRange, translate_formula};
use workbook::BookData;
pub use workbook::{
    MAX_BOOK_CELLS, MAX_BOOK_INPUT, MAX_SHEETS, SheetId, Workbook, WorkbookEditError,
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
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => Ok(()),
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => f.write_str(s),
            Self::Bool(b) => f.write_str(if *b { "TRUE" } else { "FALSE" }),
            Self::Error(e) => write!(f, "{e}"),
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

#[derive(Clone, Default)]
pub struct Sheet {
    cells: BTreeMap<Address, String>,
    bytes: usize,
    presentation: presentation::Presentation,
}
impl Sheet {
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
        if input.is_empty() {
            self.cells.remove(&address);
        } else {
            self.cells.insert(address, input.into());
        }
        Ok(())
    }
    pub fn value(&self, address: Address) -> Value {
        let mut ctx = Evaluation {
            source: Source::Sheet(self),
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
    fn input(self, cell: CellRef) -> &'s str {
        match self {
            Self::Sheet(sheet) => sheet.input(cell.address),
            Self::Book(book) => book
                .sheet(cell.sheet)
                .map_or("", |sheet| sheet.input(cell.address)),
        }
    }
    fn resolve(self, name: &str) -> Option<SheetId> {
        match self {
            Self::Sheet(_) => None,
            Self::Book(book) => book.find(name),
        }
    }
}
struct Evaluation<'s> {
    source: Source<'s>,
    visited: Option<BTreeSet<CellRef>>,
    active: BTreeSet<CellRef>,
    cache: BTreeMap<CellRef, Value>,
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
                ctx: self,
            };
            match p.expr() {
                Ok(v) if p.remainder.trim().is_empty() => Ok(Value::Number(v)),
                Ok(_) => Err(CellError::Parse),
                Err(e) => Err(e),
            }
        } else if input.is_empty() {
            Ok(Value::Blank)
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
        self.active.remove(&a);
        let value = result?;
        self.cache.insert(a, value.clone());
        Ok(value)
    }
}
struct Parser<'a, 's, 'e> {
    remainder: &'a str,
    sheet: SheetId,
    ctx: &'e mut Evaluation<'s>,
}
impl Parser<'_, '_, '_> {
    fn take(&mut self, c: char) -> bool {
        self.remainder = self.remainder.trim_start();
        if let Some(rest) = self.remainder.strip_prefix(c) {
            self.remainder = rest;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<f64, CellError> {
        let mut v = self.term()?;
        loop {
            if self.take('+') {
                v = finite(v + self.term()?)?;
            } else if self.take('-') {
                v = finite(v - self.term()?)?;
            } else {
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<f64, CellError> {
        let mut v = self.atom()?;
        loop {
            if self.take('*') {
                v = finite(v * self.atom()?)?;
            } else if self.take('/') {
                let rhs = self.atom()?;
                if rhs == 0. {
                    return Err(CellError::DivZero);
                }
                v = finite(v / rhs)?;
            } else {
                return Ok(v);
            }
        }
    }
    fn atom(&mut self) -> Result<f64, CellError> {
        self.ctx.charge(1)?;
        if self.ctx.depth >= MAX_DEPTH {
            return Err(CellError::Limit);
        }
        self.ctx.depth += 1;
        let result = self.atom_inner();
        self.ctx.depth -= 1;
        result
    }
    fn ident(&mut self) -> &str {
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
    fn atom_inner(&mut self) -> Result<f64, CellError> {
        if self.take('+') {
            return self.atom();
        }
        if self.take('-') {
            return finite(-self.atom()?);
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
        if self.remainder.starts_with('\'')
            || self
                .remainder
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_' || *b == b'$')
        {
            let original = self.remainder;
            if !self.remainder.starts_with('\'') {
                let name = self.ident().to_owned();
                if self.take('(') {
                    return self.aggregate(&name);
                }
            }
            self.remainder = original;
            let reference = self.reference(self.sheet)?.ok_or(CellError::Ref)?;
            return self.ctx.cell(reference)?.number();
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
        finite(num.parse().map_err(|_| CellError::Parse)?)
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
    fn aggregate(&mut self, name: &str) -> Result<f64, CellError> {
        let name = name.to_ascii_uppercase();
        if !matches!(name.as_str(), "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT") {
            return Err(CellError::Name);
        }
        let mut aggregate = Aggregate::default();
        if !self.take(')') {
            loop {
                let original = self.remainder;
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
                        aggregate.add(self.expr()?)?;
                    }
                } else {
                    self.remainder = original;
                    aggregate.add(self.expr()?)?;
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

impl Sheet {
    /// A bounded CSV import. Calculations never invoke external commands or network services.
    pub fn from_csv(input: &str) -> Result<Self, CsvError> {
        if input.len() > 4 * 1024 * 1024 {
            return Err(CsvError::Limit);
        }
        let mut sheet = Self::default();
        let mut chars = input
            .strip_prefix('\u{feff}')
            .unwrap_or(input)
            .chars()
            .peekable();
        let (mut row, mut col) = (0_u32, 0_u32);
        let mut field = String::new();
        let (mut quoted, mut closed) = (false, false);
        let mut fields = 0;
        let mut flush =
            |sheet: &mut Self, row: u32, col: u32, field: &mut String| -> Result<(), CsvError> {
                fields += 1;
                if fields > MAX_WORK {
                    return Err(CsvError::Limit);
                }
                sheet
                    .set(Address::new(row, col).ok_or(CsvError::Limit)?, field)
                    .map_err(|_| CsvError::Limit)?;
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
                    ',' => {
                        flush(&mut sheet, row, col, &mut field)?;
                        col = col.checked_add(1).ok_or(CsvError::Limit)?;
                        closed = false;
                    }
                    '\r' | '\n' => {
                        if ch == '\r' && chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        flush(&mut sheet, row, col, &mut field)?;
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
            flush(&mut sheet, row, col, &mut field)?;
        }
        Ok(sheet)
    }
    /// Values-only CSV; the project save format is the lossless formula-preserving format.
    pub fn to_csv(&self) -> Result<String, CsvError> {
        self.to_csv_from(Source::Sheet(self), 0)
    }
    fn to_csv_from(&self, source: Source<'_>, sheet: SheetId) -> Result<String, CsvError> {
        let Some(last_row) = self.cells.keys().map(|a| a.row).max() else {
            return Ok(String::new());
        };
        let last_col = self.cells.keys().map(|a| a.col).max().unwrap_or(0);
        if u64::from(last_row + 1) * u64::from(last_col + 1) > MAX_WORK as u64 {
            return Err(CsvError::Limit);
        }
        let mut output = String::new();
        let mut ctx = Evaluation {
            source,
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
