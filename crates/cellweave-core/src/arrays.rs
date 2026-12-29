//! Bounded dynamic arrays and deterministic, ephemeral spill evaluation.
use super::{
    Address, CellError, CellRange, CellRef, Evaluation, MAX_WORK, Parser, SheetId, Source, Value,
    compare_values, finite,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
pub const MAX_ARRAY_CELLS: usize = 8192;
const MAX_ANCHORS: usize = 256;
const MAX_SPILL_CELLS: usize = 100_000;
const MAX_SPILL_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct ArrayValue {
    rows: u32,
    cols: u32,
    values: Vec<Value>,
}
impl ArrayValue {
    pub fn rows(&self) -> u32 {
        self.rows
    }
    pub fn cols(&self) -> u32 {
        self.cols
    }
    pub fn values(&self) -> &[Value] {
        &self.values
    }
    pub(super) fn new(rows: u32, cols: u32, values: Vec<Value>) -> Result<Self, CellError> {
        let size = area(rows, cols)?;
        if values.len() != size || values.iter().any(|v| matches!(v, Value::Array(_))) {
            return Err(CellError::Value);
        }
        if values.iter().map(weight).sum::<usize>() > MAX_SPILL_BYTES {
            return Err(CellError::Limit);
        }
        Ok(Self { rows, cols, values })
    }
    fn scalar(value: Value) -> Self {
        Self {
            rows: 1,
            cols: 1,
            values: vec![value],
        }
    }
    pub(super) fn from_value(value: Value) -> Rc<Self> {
        match value {
            Value::Array(a) => a,
            v => Rc::new(Self::scalar(v)),
        }
    }
    fn value(&self, r: u32, c: u32) -> &Value {
        &self.values[(r * self.cols + c) as usize]
    }
    fn into_value(self) -> Value {
        Value::Array(Rc::new(self))
    }
}
fn area(rows: u32, cols: u32) -> Result<usize, CellError> {
    let n = u64::from(rows) * u64::from(cols);
    if n == 0 {
        return Err(CellError::Calc);
    }
    if n > MAX_ARRAY_CELLS as u64 {
        return Err(CellError::Limit);
    }
    Ok(n as usize)
}
fn weight(v: &Value) -> usize {
    match v {
        Value::Text(s) => s.len() + 32,
        _ => 32,
    }
}
fn dim(v: Value) -> Result<u32, CellError> {
    let n = v.number()?;
    if n < 1. || n.fract() != 0. || n > u32::MAX as f64 {
        return Err(CellError::Value);
    }
    Ok(n as u32)
}
pub(super) fn array_hints(input: &str) -> (bool, bool) {
    let Some(mut formula) = input.strip_prefix('=') else {
        return (false, false);
    };
    let mut let_binding = false;
    let mut range_syntax = false;
    while !formula.is_empty() {
        let first = formula.as_bytes()[0];
        if first == b'"' || first == b'\'' {
            formula = &formula
                [super::references::quoted_end(formula, first as char).unwrap_or(formula.len())..];
            continue;
        }
        if first == b'[' {
            range_syntax = true;
            formula = &formula[super::references::bracket_end(formula)..];
            continue;
        }
        if first == b':' {
            range_syntax = true;
        }
        let n = formula
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
            .count();
        if n == 0 {
            formula = &formula[formula.chars().next().unwrap().len_utf8()..];
            continue;
        }
        let (token, rest) = formula.split_at(n);
        if rest.trim_start().starts_with('(') {
            if [
                "FILTER",
                "SORT",
                "UNIQUE",
                "SEQUENCE",
                "ANCHORARRAY",
                "TAKE",
                "DROP",
                "SORTBY",
            ]
            .iter()
            .any(|name| token.eq_ignore_ascii_case(name))
            {
                return (true, false);
            }
            let_binding |= token.eq_ignore_ascii_case("LET");
        }
        if rest.trim_start().starts_with('#')
            && token.as_bytes().last().is_some_and(u8::is_ascii_digit)
        {
            return (true, false);
        }
        formula = rest;
    }
    (let_binding && range_syntax, let_binding && !range_syntax)
}
#[cfg(test)]
fn possible_array(input: &str) -> bool {
    array_hints(input).0
}
/// Only LET formulas indexed as potentially dependent on workbook names need
/// this check. Skip string literals, sheet qualifiers and function identifiers.
pub(super) fn let_uses_range(mut input: &str, book: &super::BookData, scope: SheetId) -> bool {
    while !input.is_empty() {
        let ch = input.chars().next().expect("nonempty");
        if matches!(ch, '"' | '\'') {
            input = &input[super::references::quoted_end(input, ch).unwrap_or(input.len())..];
            continue;
        }
        let count = input
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if count == 0 {
            input = &input[ch.len_utf8()..];
            continue;
        }
        let (token, rest) = input.split_at(count);
        if !rest.trim_start().starts_with(['(', '!'])
            && book
                .named_range(scope, token)
                .is_some_and(|(_, range)| range.area() > 1)
        {
            return true;
        }
        input = rest;
    }
    false
}
fn push_bounded(values: &mut Vec<Value>, value: Value, bytes: &mut usize) -> Result<(), CellError> {
    *bytes = bytes.saturating_add(weight(&value));
    if *bytes > MAX_SPILL_BYTES {
        return Err(CellError::Limit);
    }
    values.push(value);
    Ok(())
}
/// Apply scalar operations elementwise, supporting singleton row/column broadcasting.
pub(super) fn map_binary(
    a: Value,
    b: Value,
    op: impl Fn(Value, Value) -> Result<Value, CellError>,
    ctx: &mut Evaluation<'_>,
) -> Result<Value, CellError> {
    if !matches!((&a, &b), (Value::Array(_), _) | (_, Value::Array(_))) {
        return op(a, b);
    }
    let a = ArrayValue::from_value(a);
    let b = ArrayValue::from_value(b);
    let rows = a.rows.max(b.rows);
    let cols = a.cols.max(b.cols);
    if (a.rows != 1 && a.rows != rows)
        || (b.rows != 1 && b.rows != rows)
        || (a.cols != 1 && a.cols != cols)
        || (b.cols != 1 && b.cols != cols)
    {
        return Err(CellError::Value);
    }
    let size = area(rows, cols)?;
    ctx.charge(size)?;
    let mut values = Vec::with_capacity(size);
    let mut bytes = 0;
    for r in 0..rows {
        for c in 0..cols {
            let value = op(
                a.value(r % a.rows, c % a.cols).clone(),
                b.value(r % b.rows, c % b.cols).clone(),
            )
            .unwrap_or_else(Value::Error);
            push_bounded(&mut values, value, &mut bytes)?;
        }
    }
    Ok(ArrayValue::new(rows, cols, values)?.into_value())
}
impl Parser<'_, '_, '_> {
    pub(super) fn evaluate_array_arg(&mut self, arg: &str) -> Result<Value, CellError> {
        let mut p = Parser {
            remainder: arg,
            sheet: self.sheet,
            origin: self.origin,
            locals: self.locals.clone(),
            array_mode: true,
            ctx: self.ctx,
        };
        let v = p.expr()?;
        if !p.remainder.trim().is_empty() {
            return Err(CellError::Parse);
        }
        Ok(v)
    }
    pub(super) fn read_matrix(
        &mut self,
        sheet: SheetId,
        range: CellRange,
    ) -> Result<Value, CellError> {
        let rows = range.last().row() - range.first().row() + 1;
        let cols = range.last().col() - range.first().col() + 1;
        let size = area(rows, cols)?;
        self.ctx.charge(size)?;
        let mut values = Vec::with_capacity(size);
        let mut bytes = 0;
        for row in range.first().row()..=range.last().row() {
            for col in range.first().col()..=range.last().col() {
                let value = self
                    .ctx
                    .cell(CellRef {
                        sheet,
                        address: Address::new(row, col).unwrap(),
                    })
                    .unwrap_or_else(Value::Error);
                push_bounded(&mut values, value, &mut bytes)?;
            }
        }
        Ok(ArrayValue::new(rows, cols, values)?.into_value())
    }
    pub(super) fn array_function(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        match name {
            "SEQUENCE" => {
                if !(1..=4).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let rows = dim(self.evaluate_arg(args[0])?)?;
                let cols = if let Some(arg) = args.get(1) {
                    dim(self.evaluate_arg(arg)?)?
                } else {
                    1
                };
                let start = if let Some(arg) = args.get(2) {
                    self.evaluate_arg(arg)?.number()?
                } else {
                    1.
                };
                let step = if let Some(arg) = args.get(3) {
                    self.evaluate_arg(arg)?.number()?
                } else {
                    1.
                };
                let size = area(rows, cols)?;
                self.ctx.charge(size)?;
                let values = (0..size)
                    .map(|i| {
                        finite(start + step * i as f64)
                            .map(Value::Number)
                            .unwrap_or_else(Value::Error)
                    })
                    .collect();
                Ok(ArrayValue::new(rows, cols, values)?.into_value())
            }
            "FILTER" => {
                if !(2..=3).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let source = ArrayValue::from_value(self.evaluate_array_arg(args[0])?);
                let include = ArrayValue::from_value(self.evaluate_array_arg(args[1])?);
                let by_row = include.rows == source.rows && include.cols == 1;
                let by_col = include.cols == source.cols && include.rows == 1;
                if !by_row && !by_col {
                    return Err(CellError::Value);
                }
                let mut indexes = Vec::new();
                for (i, v) in include.values.iter().enumerate() {
                    if v.clone().number()? != 0. {
                        indexes.push(i as u32);
                    }
                }
                if indexes.is_empty() {
                    return if let Some(arg) = args.get(2) {
                        self.evaluate_array_arg(arg)
                    } else {
                        Err(CellError::Calc)
                    };
                }
                self.ctx.charge(source.values.len())?;
                select_axis(&source, &indexes, !by_row).map(ArrayValue::into_value)
            }
            "TAKE" | "DROP" => {
                if !(2..=3).contains(&args.len()) || args[1..].iter().all(|a| a.trim().is_empty()) {
                    return Err(CellError::Parse);
                }
                let source = ArrayValue::from_value(self.evaluate_array_arg(args[0])?);
                let mut bounds = [(0, source.rows), (0, source.cols)];
                for (axis, arg) in args[1..].iter().enumerate() {
                    if arg.trim().is_empty() {
                        continue;
                    }
                    let count = self.evaluate_arg(arg)?.number()?.trunc();
                    if count == 0. {
                        return Err(CellError::Calc);
                    }
                    let n = bounds[axis].1;
                    let count_abs = (count.abs().min(f64::from(n))) as u32;
                    bounds[axis] = match (name, count.is_sign_negative()) {
                        ("TAKE", false) => (0, count_abs),
                        ("TAKE", true) => (n - count_abs, n),
                        (_, false) => (count_abs, n),
                        (_, true) => (0, n - count_abs),
                    };
                }
                let [(r0, r1), (c0, c1)] = bounds;
                let size = area(r1 - r0, c1 - c0)?;
                self.ctx.charge(size)?;
                let mut values = Vec::with_capacity(size);
                for r in r0..r1 {
                    for c in c0..c1 {
                        values.push(source.value(r, c).clone());
                    }
                }
                Ok(ArrayValue::new(r1 - r0, c1 - c0, values)?.into_value())
            }
            "SORTBY" => {
                if !(2..=33).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let source = ArrayValue::from_value(self.evaluate_array_arg(args[0])?);
                let mut keys = Vec::new();
                let mut orientation = None;
                for pair in args[1..].chunks(2) {
                    let values = ArrayValue::from_value(self.evaluate_array_arg(pair[0])?);
                    let by_row = values.rows == source.rows && values.cols == 1;
                    let by_col = values.rows == 1 && values.cols == source.cols;
                    let horizontal = orientation.unwrap_or(!by_row && by_col);
                    if if horizontal { !by_col } else { !by_row } {
                        return Err(CellError::Value);
                    }
                    orientation = Some(horizontal);
                    let order = match pair.get(1) {
                        Some(a) if !a.trim().is_empty() => self.evaluate_arg(a)?.number()?,
                        _ => 1.,
                    };
                    if !matches!(order, 1. | -1.) {
                        return Err(CellError::Value);
                    }
                    for value in &values.values {
                        if let Value::Error(e) = value {
                            return Err(*e);
                        }
                    }
                    keys.push((values, order));
                }
                let horizontal = orientation.unwrap_or(false);
                let n = if horizontal { source.cols } else { source.rows };
                self.ctx
                    .charge(source.values.len() + n as usize * 14 * keys.len())?;
                let mut indexes: Vec<u32> = (0..n).collect();
                indexes.sort_by(|a, b| {
                    for (key, order) in &keys {
                        let cmp =
                            compare_values(&key.values[*a as usize], &key.values[*b as usize]);
                        if !cmp.is_eq() {
                            return if *order < 0. { cmp.reverse() } else { cmp };
                        }
                    }
                    std::cmp::Ordering::Equal
                });
                select_axis(&source, &indexes, horizontal).map(ArrayValue::into_value)
            }
            "SORT" => {
                if !(1..=4).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let source = ArrayValue::from_value(self.evaluate_array_arg(args[0])?);
                let index = if let Some(arg) = args.get(1) {
                    dim(self.evaluate_arg(arg)?)? - 1
                } else {
                    0
                };
                let order = if let Some(arg) = args.get(2) {
                    self.evaluate_arg(arg)?.number()?
                } else {
                    1.
                };
                if !matches!(order, 1. | -1.) {
                    return Err(CellError::Value);
                }
                let by_col = if let Some(arg) = args.get(3) {
                    self.evaluate_arg(arg)?.number()? != 0.
                } else {
                    false
                };
                let bound = if by_col { source.rows } else { source.cols };
                if index >= bound {
                    return Err(CellError::Value);
                }
                let n = if by_col { source.cols } else { source.rows };
                self.ctx.charge(source.values.len() + n as usize * 14)?;
                let mut indexes: Vec<u32> = (0..n).collect();
                indexes.sort_by(|a, b| {
                    let (x, y) = if by_col {
                        (source.value(index, *a), source.value(index, *b))
                    } else {
                        (source.value(*a, index), source.value(*b, index))
                    };
                    let cmp = compare_values(x, y);
                    if order < 0. { cmp.reverse() } else { cmp }
                });
                select_axis(&source, &indexes, by_col).map(ArrayValue::into_value)
            }
            "UNIQUE" => {
                if !(1..=3).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let source = ArrayValue::from_value(self.evaluate_array_arg(args[0])?);
                let by_col = if let Some(arg) = args.get(1) {
                    self.evaluate_arg(arg)?.number()? != 0.
                } else {
                    false
                };
                let once = if let Some(arg) = args.get(2) {
                    self.evaluate_arg(arg)?.number()? != 0.
                } else {
                    false
                };
                self.ctx.charge(source.values.len() * 2)?;
                let n = if by_col { source.cols } else { source.rows };
                let m = if by_col { source.rows } else { source.cols };
                let mut counts = BTreeMap::<Vec<(u8, String)>, (u32, u32)>::new();
                for i in 0..n {
                    let key = (0..m)
                        .map(|j| {
                            key(if by_col {
                                source.value(j, i)
                            } else {
                                source.value(i, j)
                            })
                        })
                        .collect::<Vec<_>>();
                    counts.entry(key).and_modify(|e| e.1 += 1).or_insert((i, 1));
                }
                let mut indexes: Vec<_> = counts
                    .into_values()
                    .filter(|(_, n)| !once || *n == 1)
                    .map(|(i, _)| i)
                    .collect();
                indexes.sort_unstable();
                select_axis(&source, &indexes, by_col).map(ArrayValue::into_value)
            }
            _ => Err(CellError::Name),
        }
    }
}
fn key(v: &Value) -> (u8, String) {
    match v {
        Value::Blank => (0, String::new()),
        Value::Number(n) => (1, if *n == 0. { "0".into() } else { n.to_string() }),
        Value::Text(s) => (2, s.to_ascii_lowercase()),
        Value::Bool(b) => (3, b.to_string()),
        Value::Error(e) => (4, e.to_string()),
        Value::Array(_) => unreachable!("flat matrix"),
    }
}
fn select_axis(
    source: &ArrayValue,
    indices: &[u32],
    by_col: bool,
) -> Result<ArrayValue, CellError> {
    let (rows, cols) = if by_col {
        (source.rows, indices.len() as u32)
    } else {
        (indices.len() as u32, source.cols)
    };
    let size = area(rows, cols)?;
    let mut values = Vec::with_capacity(size);
    for r in 0..rows {
        for c in 0..cols {
            values.push(
                if by_col {
                    source.value(r, indices[c as usize])
                } else {
                    source.value(indices[r as usize], c)
                }
                .clone(),
            );
        }
    }
    ArrayValue::new(rows, cols, values)
}

#[derive(Default)]
pub(super) struct SpillState {
    anchors: BTreeMap<CellRef, Rc<ArrayValue>>,
    children: BTreeMap<CellRef, (CellRef, Value)>,
    errors: BTreeMap<CellRef, CellError>,
    done: BTreeSet<CellRef>,
    blank_reads: BTreeMap<CellRef, BTreeSet<CellRef>>,
    bytes: usize,
}
impl SpillState {
    pub(super) fn value(&self, a: CellRef) -> Option<Result<Value, CellError>> {
        if let Some(e) = self.errors.get(&a) {
            return Some(Err(*e));
        }
        if let Some(m) = self.anchors.get(&a) {
            return Some(scalar_result(&m.values[0]));
        }
        self.children.get(&a).map(|(_, v)| scalar_result(v))
    }
    pub(super) fn owner(&self, a: CellRef) -> Option<CellRef> {
        self.children.get(&a).map(|(owner, _)| *owner)
    }
    pub(super) fn shapes(&self, id: SheetId) -> impl Iterator<Item = (Address, u32, u32)> + '_ {
        self.anchors
            .iter()
            .filter(move |(a, _)| a.sheet == id)
            .map(|(a, m)| (a.address, m.rows, m.cols))
    }
    pub(super) fn matrix(&self, a: CellRef) -> Option<Rc<ArrayValue>> {
        self.anchors.get(&a).cloned()
    }
    pub(super) fn cells(&self, sheet: SheetId) -> impl Iterator<Item = (Address, &Value)> {
        self.children
            .iter()
            .filter(move |(a, _)| a.sheet == sheet)
            .map(|(a, (_, v))| (a.address, v))
    }
}
fn scalar_result(v: &Value) -> Result<Value, CellError> {
    if let Value::Error(e) = v {
        Err(*e)
    } else {
        Ok(v.clone())
    }
}
fn potential(anchor: CellRef, a: CellRef) -> bool {
    anchor.sheet == a.sheet
        && anchor.address.row() <= a.address.row()
        && anchor.address.col() <= a.address.col()
        && u64::from(a.address.row() - anchor.address.row() + 1)
            * u64::from(a.address.col() - anchor.address.col() + 1)
            <= MAX_ARRAY_CELLS as u64
}
impl Evaluation<'_> {
    pub(super) fn spill_array(&mut self, a: CellRef) -> Result<Value, CellError> {
        let result = self.cell(a);
        if let Some(matrix) = self.spill_state().and_then(|s| s.matrix(a)) {
            return Ok(Value::Array(matrix));
        }
        result?;
        Err(CellError::Ref)
    }
    pub(super) fn spill_state(&self) -> Option<&SpillState> {
        self.building.as_ref().or(self.spills.as_deref())
    }
    pub(super) fn resolve_blank(&mut self, a: CellRef) -> Result<Option<Value>, CellError> {
        if self.building.is_none() {
            return Ok(None);
        }
        let candidates: Vec<_> = self
            .source
            .array_candidates(a.sheet)
            .filter(|address| {
                potential(
                    CellRef {
                        sheet: a.sheet,
                        address: *address,
                    },
                    a,
                )
            })
            .collect();
        self.charge(candidates.len())?;
        for address in candidates {
            let anchor = CellRef {
                sheet: a.sheet,
                address,
            };
            if self.active.contains(&anchor) {
                self.charge(1)?;
                self.building
                    .as_mut()
                    .unwrap()
                    .blank_reads
                    .entry(anchor)
                    .or_default()
                    .insert(a);
                continue;
            }
            if !self.building.as_ref().unwrap().done.contains(&anchor) {
                let _ = self.cell(anchor);
            }
        }
        match self.spill_state().and_then(|s| s.value(a)) {
            Some(v) => v.map(Some),
            None => Ok(None),
        }
    }
    pub(super) fn place_array(
        &mut self,
        a: CellRef,
        m: Rc<ArrayValue>,
    ) -> Result<Value, CellError> {
        if self.building.is_none() {
            return self
                .spills
                .as_ref()
                .and_then(|s| s.value(a))
                .unwrap_or(Err(CellError::Calc));
        }
        self.charge(m.values.len())?;
        let state = self.building.as_mut().unwrap();
        let bytes = m.values.iter().map(weight).sum::<usize>();
        if state.children.len() + m.values.len() > MAX_SPILL_CELLS
            || state.bytes + bytes > MAX_SPILL_BYTES
        {
            return Err(CellError::Limit);
        }
        let last = Address::new(a.address.row() + m.rows - 1, a.address.col() + m.cols - 1)
            .ok_or(CellError::Spill)?;
        let range = CellRange::new(a.address, last);
        if self.source.spill_blocked(a.sheet, range) {
            return Err(CellError::Spill);
        }
        for row in a.address.row()..=last.row() {
            for col in a.address.col()..=last.col() {
                let cell = CellRef {
                    sheet: a.sheet,
                    address: Address::new(row, col).unwrap(),
                };
                if cell == a {
                    continue;
                }
                if state
                    .blank_reads
                    .get(&a)
                    .is_some_and(|reads| reads.contains(&cell))
                {
                    return Err(CellError::Cycle);
                }
                if !self.source.input(cell).is_empty() || state.children.contains_key(&cell) {
                    return Err(CellError::Spill);
                }
            }
        }
        for row in 0..m.rows {
            for col in 0..m.cols {
                let cell = CellRef {
                    sheet: a.sheet,
                    address: Address::new(a.address.row() + row, a.address.col() + col).unwrap(),
                };
                if cell != a {
                    state.children.insert(cell, (a, m.value(row, col).clone()));
                }
            }
        }
        state.bytes += bytes;
        state.anchors.insert(a, m.clone());
        scalar_result(&m.values[0])
    }
    pub(super) fn completed_candidate(&mut self, a: CellRef, result: &Result<Value, CellError>) {
        if let Some(state) = self.building.as_mut()
            && self.source.is_array_candidate(a)
        {
            state.done.insert(a);
            state.blank_reads.remove(&a);
            if let Err(e) = result {
                state.errors.insert(a, *e);
            }
        }
    }
}
pub(super) fn build(source: Source<'_>) -> Option<Rc<SpillState>> {
    if !source.has_arrays() {
        return None;
    }
    let mut eval = Evaluation {
        trace: None,
        source,
        visited: None,
        active: BTreeSet::new(),
        cache: BTreeMap::new(),
        work: MAX_WORK * 10,
        depth: 0,
        spills: None,
        building: Some(SpillState::default()),
    };
    let anchors: Vec<_> = source.all_array_candidates().collect();
    if anchors.len() > MAX_ANCHORS {
        let mut state = SpillState::default();
        for a in anchors {
            state.errors.insert(a, CellError::Limit);
        }
        return Some(Rc::new(state));
    }
    for a in anchors {
        if !eval.building.as_ref().unwrap().done.contains(&a)
            && let Err(e) = eval.cell(a)
        {
            eval.building.as_mut().unwrap().errors.entry(a).or_insert(e);
        }
    }
    Some(Rc::new(eval.building.take().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Sheet, Workbook, WorkbookEditError};
    fn a(s: &str) -> Address {
        Address::parse(s).unwrap()
    }
    #[test]
    fn array_argument_errors_and_broadcasting() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        for (formula, error) in [
            ("=SEQUENCE()", CellError::Parse),
            ("=SEQUENCE(2,2,1,1,9)", CellError::Parse),
            ("=SEQUENCE(1.5)", CellError::Value),
            ("=SEQUENCE(4294967296)", CellError::Value),
            ("=FILTER(SEQUENCE(3))", CellError::Parse),
            ("=FILTER(SEQUENCE(3),SEQUENCE(2))", CellError::Value),
            ("=SORT()", CellError::Parse),
            ("=SORT(SEQUENCE(3),2)", CellError::Value),
            ("=SORT(SEQUENCE(3),1,2)", CellError::Value),
            ("=UNIQUE()", CellError::Parse),
            ("=UNIQUE(SEQUENCE(3,1,2,0),FALSE,TRUE)", CellError::Calc),
            ("=SEQUENCE(2,2)+SEQUENCE(3,2)", CellError::Value),
            ("=ANCHORARRAY()", CellError::Parse),
            ("=ANCHORARRAY(A1:A2)", CellError::Ref),
        ] {
            w.set(id, a("Z1"), formula).unwrap();
            assert_eq!(w.value(id, a("Z1")), Value::Error(error), "{formula}");
        }
        w.set(id, a("A1"), "=SEQUENCE(2,1)+SEQUENCE(1,2)").unwrap();
        assert_eq!(w.value(id, a("B2")), Value::Number(4.));
        w.set(id, a("D1"), "=-SEQUENCE(2)").unwrap();
        assert_eq!(w.value(id, a("D2")), Value::Number(-2.));
        w.set(id, a("F1"), "=SEQUENCE(2)&\"x\"").unwrap();
        assert_eq!(w.value(id, a("F2")), Value::Text("2x".into()));
        w.set(id, a("H1"), "=SEQUENCE(2)/(SEQUENCE(2)-2)").unwrap();
        assert_eq!(w.value(id, a("H2")), Value::Error(CellError::DivZero));
        w.set(id, a("J1"), "=SEQUENCE(2,1,1e309)").unwrap();
        assert_eq!(w.value(id, a("J1")), Value::Error(CellError::Parse));
    }
    #[test]
    fn bounded_arrays_supported_csv_and_collision_order() {
        let mut sheet = Sheet::default();
        sheet.set(a("A1"), "=SEQUENCE(2,2)").unwrap();
        assert_eq!(sheet.value(a("B2")), Value::Number(4.));
        assert_eq!(sheet.to_csv().unwrap(), "1,2\r\n3,4\r\n");
        let mut w = Workbook::default();
        let id = w.first_sheet();
        w.set(id, a("B1"), "=SEQUENCE(3)").unwrap();
        w.set(id, a("A2"), "=SEQUENCE(1,3)").unwrap();
        assert_eq!(w.value(id, a("A2")), Value::Error(CellError::Spill));
        assert_eq!(w.value(id, a("B2")), Value::Number(2.));
        w.set(id, a("B1"), "").unwrap();
        assert_eq!(w.value(id, a("C2")), Value::Number(3.));
        w.merge(id, CellRange::new(a("D1"), a("D2"))).unwrap();
        w.set(id, a("D1"), "=SEQUENCE(2)").unwrap();
        assert_eq!(w.value(id, a("D1")), Value::Error(CellError::Spill));
        assert_eq!(
            w.set_many(id, &[(a("C2"), "new".into())]),
            Err(WorkbookEditError::PartialReference)
        );
        w.set(id, a("E1"), "=SEQUENCE(2,2)").unwrap();
        assert_eq!(
            w.move_range(id, CellRange::new(a("F2"), a("F2")), id, a("H1")),
            Err(WorkbookEditError::PartialReference)
        );
        w.move_range(id, CellRange::new(a("E1"), a("F2")), id, a("H1"))
            .unwrap();
        assert_eq!(w.value(id, a("I2")), Value::Number(4.));
        assert_eq!(w.value(id, a("F2")), Value::Blank);
    }
    #[test]
    fn unique_typed_keys_and_matrix_limits() {
        assert_eq!(key(&Value::Blank), (0, "".into()));
        assert_eq!(key(&Value::Number(-0.)), (1, "0".into()));
        assert_eq!(key(&Value::Bool(true)), (3, "true".into()));
        assert_eq!(key(&Value::Error(CellError::Ref)), (4, "#REF!".into()));
        assert!(ArrayValue::new(2, 2, vec![Value::Blank]).is_err());
        assert!(ArrayValue::new(0, 3, vec![]).is_err());
        assert!(ArrayValue::new(8192, 1, vec![Value::Text("x".repeat(1024)); 8192]).is_err());
        assert!(ArrayValue::new(8193, 1, vec![]).is_err());
        assert!(!possible_array("SEQUENCE(2)"));
        assert!(possible_array("=A1#"));
        assert!(!possible_array("=A1+1"));
        assert!(possible_array("=sort(A1:A2)"));
    }
}

#[cfg(test)]
mod additional_array_edges {
    use super::*;
    use crate::{Sheet, Workbook};
    fn a(s: &str) -> Address {
        Address::parse(s).unwrap()
    }
    #[test]
    fn array_comparison_concat_and_shape_errors_propagate() {
        let mut sheet = Sheet::default();
        let formulas = [
            ("=SEQUENCE(3,2)+SEQUENCE(2,2)", CellError::Value),
            ("=SEQUENCE(2,2)+SEQUENCE(2,3)", CellError::Value),
            ("=SEQUENCE(2,3)+SEQUENCE(2,2)", CellError::Value),
            ("=SORT(1 2)", CellError::Parse),
            ("=FILTER(A2:Sheet2!A3,TRUE)", CellError::Ref),
        ];
        for (formula, error) in formulas {
            sheet.set(a("Z1"), formula).unwrap();
            assert_eq!(sheet.value(a("Z1")), Value::Error(error), "{formula}");
        }
        sheet.set(a("A1"), "=SORT(SEQUENCE(3))").unwrap();
        assert_eq!(sheet.value(a("A3")), Value::Number(3.));
        sheet
            .set(a("C1"), "=UNIQUE(SEQUENCE(2,3,5,0),TRUE)")
            .unwrap();
        assert_eq!(sheet.value(a("C2")), Value::Number(5.));
        assert_eq!(sheet.value(a("D1")), Value::Blank);
        for (f, expected) in [
            ("=(SEQUENCE(2)/0)>0", CellError::DivZero),
            ("=0<(SEQUENCE(2)/0)", CellError::DivZero),
            ("=(SEQUENCE(2)/0)&\"x\"", CellError::DivZero),
            ("=\"x\"&(SEQUENCE(2)/0)", CellError::DivZero),
        ] {
            sheet.set(a("F1"), f).unwrap();
            assert_eq!(sheet.value(a("F1")), Value::Error(expected), "{f}");
        }
        sheet.set(a("H1"), &"x".repeat(9000)).unwrap();
        sheet.set(a("H2"), &"y".repeat(9000)).unwrap();
        sheet.set(a("J1"), "=H1&H2").unwrap();
        assert_eq!(sheet.value(a("J1")), Value::Error(CellError::Limit));
        sheet.set(a("J1"), "=CONCAT(H1,H2)").unwrap();
        assert_eq!(sheet.value(a("J1")), Value::Error(CellError::Limit));
        sheet.set(a("J1"), "=SEQUENCE(600)&H1").unwrap();
        assert_eq!(sheet.value(a("J1")), Value::Error(CellError::Limit));
        let child = ArrayValue::new(1, 1, vec![Value::Number(1.)])
            .unwrap()
            .into_value();
        assert_eq!(ArrayValue::new(1, 1, vec![child]), Err(CellError::Value));
        assert!(!possible_array("=LET(x,unknown#,x)"));
    }
    #[test]
    fn global_spill_limits_are_independent_of_sheet_cell_storage() {
        let mut sheet = Sheet::default();
        for c in 0..13 {
            sheet
                .set(Address::new(0, c).unwrap(), "=SEQUENCE(8192)")
                .unwrap();
        }
        assert_eq!(sheet.value(a("A8192")), Value::Number(8192.));
        assert_eq!(sheet.value(a("M1")), Value::Error(CellError::Limit));
        let mut sheet = Sheet::default();
        sheet.set(a("A1"), &"x".repeat(9000)).unwrap();
        sheet.set(a("A2"), "=SEQUENCE(1,300)&A1").unwrap();
        sheet.set(a("A3"), "=SEQUENCE(1,300)&A1").unwrap();
        assert!(matches!(sheet.value(a("A2")), Value::Text(_)));
        assert_eq!(sheet.value(a("A3")), Value::Error(CellError::Limit));
        let mut sheet = Sheet::default();
        for c in 0..257 {
            sheet
                .set(Address::new(0, c).unwrap(), "=SEQUENCE(1)")
                .unwrap();
        }
        assert_eq!(sheet.value(a("A1")), Value::Error(CellError::Limit));
        sheet.set(Address::new(0, 256).unwrap(), "").unwrap();
        assert_eq!(sheet.value(a("A1")), Value::Number(1.));
    }
    #[test]
    fn named_and_table_array_sources_and_collision_policy() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let other = w.add_sheet("Other").unwrap();
        w.set(id, a("A1"), "Amount").unwrap();
        w.set(id, a("A2"), "3").unwrap();
        w.set(id, a("A3"), "8").unwrap();
        w.define_name("Revenue", None, id, CellRange::new(a("A2"), a("A3")))
            .unwrap();
        w.define_table("Sales", id, CellRange::new(a("A1"), a("A3")))
            .unwrap();
        w.set(other, a("A1"), "=SORT(Revenue)").unwrap();
        assert_eq!(w.value(other, a("A2")), Value::Number(8.));
        w.set(other, a("C1"), "=FILTER(Revenue,Revenue>3)").unwrap();
        assert_eq!(w.value(other, a("C1")), Value::Number(8.));
        w.set(id, a("A2"), "=SEQUENCE(2)").unwrap();
        assert_eq!(w.value(id, a("A2")), Value::Error(CellError::Spill));
        w.set(other, a("D1"), "=FILTER(Sheet1!B1:Other!B2,TRUE)")
            .unwrap();
        assert_eq!(w.value(other, a("D1")), Value::Error(CellError::Ref));
    }
}
