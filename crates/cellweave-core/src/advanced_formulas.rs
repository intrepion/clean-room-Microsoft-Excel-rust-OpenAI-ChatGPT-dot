//! Bounded, dependency-tracked multi-criteria aggregation and lookup.
use super::{
    Address, CellError, CellRange, CellRef, Criteria, Parser, SheetId, Value, compare_values,
    finite,
};

fn dimensions(range: CellRange) -> (u32, u32) {
    (
        range.last().row() - range.first().row() + 1,
        range.last().col() - range.first().col() + 1,
    )
}

fn offset(sheet: SheetId, range: CellRange, row: u32, col: u32) -> CellRef {
    CellRef {
        sheet,
        address: Address {
            row: range.first().row() + row,
            col: range.first().col() + col,
        },
    }
}

fn positive_index(value: Value) -> Result<u32, CellError> {
    let n = value.number()?;
    if n < 1. || n.fract() != 0. || n > u32::MAX as f64 {
        return Err(CellError::Value);
    }
    Ok(n as u32 - 1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AggregateKind {
    Sum,
    Count,
    Average,
    Min,
    Max,
}

/// Shared accumulation for single- and multi-criterion functions. Count
/// does not read a separate value cell; numeric aggregates ignore text and blanks.
pub(super) struct ConditionalAggregate {
    kind: AggregateKind,
    count: u32,
    total: f64,
}
impl ConditionalAggregate {
    pub(super) fn new(name: &str) -> Self {
        let kind = match name {
            "SUMIF" | "SUMIFS" => AggregateKind::Sum,
            "AVERAGEIF" | "AVERAGEIFS" => AggregateKind::Average,
            "MINIFS" => AggregateKind::Min,
            "MAXIFS" => AggregateKind::Max,
            _ => AggregateKind::Count,
        };
        Self {
            kind,
            count: 0,
            total: 0.,
        }
    }
    pub(super) fn needs_value(&self) -> bool {
        self.kind != AggregateKind::Count
    }
    pub(super) fn matched(&mut self, value: Value) -> Result<(), CellError> {
        if self.kind == AggregateKind::Count {
            self.count += 1;
            return Ok(());
        }
        let Value::Number(number) = value else {
            return Ok(());
        };
        self.count += 1;
        self.total = match self.kind {
            AggregateKind::Sum => finite(self.total + number)?,
            // Weighted update avoids overflowing merely because the sum would
            // exceed the finite number range.
            AggregateKind::Average => {
                let fraction = 1. / f64::from(self.count);
                finite(self.total * (1. - fraction) + number * fraction)?
            }
            AggregateKind::Min => {
                if self.count == 1 {
                    number
                } else {
                    self.total.min(number)
                }
            }
            AggregateKind::Max => {
                if self.count == 1 {
                    number
                } else {
                    self.total.max(number)
                }
            }
            AggregateKind::Count => unreachable!("count handled first"),
        };
        Ok(())
    }
    pub(super) fn finish(self) -> Result<Value, CellError> {
        if self.kind == AggregateKind::Average && self.count == 0 {
            return Err(CellError::DivZero);
        }
        Ok(Value::Number(if self.kind == AggregateKind::Count {
            f64::from(self.count)
        } else {
            self.total
        }))
    }
}

impl Parser<'_, '_, '_> {
    pub(super) fn multi_criteria(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let mut aggregate = ConditionalAggregate::new(name);
        let start = usize::from(aggregate.needs_value());
        let pairs = args
            .get(start..)
            .filter(|p| p.len() >= 2 && p.len().is_multiple_of(2))
            .ok_or(CellError::Parse)?;
        let (target, range) = self.reference_range(args[0])?;
        let (rows, cols) = dimensions(range);
        let mut conditions = Vec::with_capacity(pairs.len() / 2);
        for pair in pairs.as_chunks::<2>().0 {
            let (sheet, criterion_range) = self.reference_range(pair[0])?;
            if dimensions(criterion_range) != (rows, cols) {
                return Err(CellError::Value);
            }
            conditions.push((
                sheet,
                criterion_range,
                Criteria::from(self.evaluate_arg(pair[1])?),
            ));
        }
        for row in 0..rows {
            'cell: for col in 0..cols {
                for (sheet, criterion_range, criterion) in &conditions {
                    let v = self.ctx.cell(offset(*sheet, *criterion_range, row, col))?;
                    if !criterion.matches(&v) {
                        continue 'cell;
                    }
                }
                let value = if aggregate.needs_value() {
                    self.ctx.cell(offset(target, range, row, col))?
                } else {
                    Value::Blank
                };
                aggregate.matched(value)?;
            }
        }
        aggregate.finish()
    }

    pub(super) fn index(&mut self, args: &[&str]) -> Result<Value, CellError> {
        if !(2..=3).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let (sheet, range) = self.reference_range(args[0])?;
        let (rows, cols) = dimensions(range);
        let first = positive_index(self.evaluate_arg(args[1])?)?;
        let (row, col) = if let Some(arg) = args.get(2) {
            (first, positive_index(self.evaluate_arg(arg)?)?)
        } else if rows == 1 {
            (0, first)
        } else if cols == 1 {
            (first, 0)
        } else {
            return Err(CellError::Value);
        };
        if row >= rows || col >= cols {
            return Err(CellError::Ref);
        }
        self.ctx.cell(offset(sheet, range, row, col))
    }

    pub(super) fn match_position(&mut self, args: &[&str]) -> Result<Value, CellError> {
        if !(2..=3).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let needle = self.evaluate_arg(args[0])?;
        let (sheet, range) = self.reference_range(args[1])?;
        let (rows, cols) = dimensions(range);
        if rows > 1 && cols > 1 {
            return Err(CellError::Value);
        }
        let mode = if let Some(arg) = args.get(2) {
            let mode = self.evaluate_arg(arg)?.number()?;
            if !matches!(mode, -1. | 0. | 1.) {
                return Err(CellError::Value);
            }
            mode as i32
        } else {
            1
        };
        let mut best: Option<(u32, Value)> = None;
        for pos in 0..rows.max(cols) {
            let v = self
                .ctx
                .cell(offset(sheet, range, pos % rows, pos % cols))?;
            let order = compare_values(&v, &needle);
            if mode == 0 {
                if order.is_eq() {
                    return Ok(Value::Number(f64::from(pos + 1)));
                }
                continue;
            }
            if (mode == 1 && order.is_gt()) || (mode == -1 && order.is_lt()) {
                continue;
            }
            if best.as_ref().is_none_or(|(_, prior)| {
                let cmp = compare_values(&v, prior);
                if mode == 1 { cmp.is_ge() } else { cmp.is_le() }
            }) {
                best = Some((pos, v));
            }
        }
        best.map(|(pos, _)| Value::Number(f64::from(pos + 1)))
            .ok_or(CellError::NotAvailable)
    }
}

/// Excel-style case-insensitive lexical identifiers, excluding cell addresses
/// and built-in boolean literals and R1C1 row/column shorthand.
pub(super) fn valid_identifier(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && name.len() <= 128
        && Address::parse(name).is_none()
        && !matches!(
            name.to_ascii_uppercase().as_str(),
            "TRUE" | "FALSE" | "R" | "C"
        )
}

impl Parser<'_, '_, '_> {
    pub(super) fn let_formula(&mut self, args: &[&str]) -> Result<Value, CellError> {
        if args.len() < 3 || args.len().is_multiple_of(2) {
            return Err(CellError::Parse);
        }
        let saved = self.locals.clone();
        let (last, bindings) = args.split_last().expect("validated arguments");
        let result = (|| {
            for pair in bindings.as_chunks::<2>().0 {
                if !valid_identifier(pair[0]) {
                    return Err(CellError::Name);
                }
                let value = self.evaluate_array_arg(pair[1])?;
                if let Value::Text(text) = &value {
                    self.ctx.charge(text.len())?;
                }
                std::rc::Rc::make_mut(self.locals.get_or_insert_with(Default::default))
                    .insert(pair[0].to_ascii_uppercase(), value);
            }
            self.evaluate_arg(last)
        })();
        self.locals = saved;
        result
    }
}

impl Parser<'_, '_, '_> {
    pub(super) fn lookup_table(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        if !(3..=4).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let needle = self.evaluate_arg(args[0])?;
        let (sheet, range) = self.reference_range(args[1])?;
        let (rows, cols) = dimensions(range);
        let index = positive_index(self.evaluate_arg(args[2])?)?;
        let vertical = name == "VLOOKUP";
        if index >= if vertical { cols } else { rows } {
            return Err(CellError::Ref);
        }
        let approximate = if let Some(arg) = args.get(3) {
            self.evaluate_arg(arg)?.number()? != 0.
        } else {
            true
        };
        let mut best: Option<(u32, Value)> = None;
        for pos in 0..if vertical { rows } else { cols } {
            let key = self.ctx.cell(if vertical {
                offset(sheet, range, pos, 0)
            } else {
                offset(sheet, range, 0, pos)
            })?;
            let ordering = compare_values(&key, &needle);
            if approximate {
                if ordering.is_le()
                    && best
                        .as_ref()
                        .is_none_or(|(_, prior)| compare_values(&key, prior).is_ge())
                {
                    best = Some((pos, key));
                }
            } else if ordering.is_eq() {
                best = Some((pos, key));
                break;
            }
        }
        let (pos, _) = best.ok_or(CellError::NotAvailable)?;
        self.ctx.cell(if vertical {
            offset(sheet, range, pos, index)
        } else {
            offset(sheet, range, index, pos)
        })
    }
}

impl Parser<'_, '_, '_> {
    pub(super) fn xmatch(&mut self, args: &[&str]) -> Result<Value, CellError> {
        if !(2..=4).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let needle = self.evaluate_arg(args[0])?;
        let vector = super::ArrayValue::from_value(self.evaluate_array_arg(args[1])?);
        if vector.rows() > 1 && vector.cols() > 1 {
            return Err(CellError::Value);
        }
        let mode = match args.get(2) {
            Some(a) => self.evaluate_arg(a)?.number()?,
            None => 0.,
        };
        let search = match args.get(3) {
            Some(a) => self.evaluate_arg(a)?.number()?,
            None => 1.,
        };
        if !matches!(mode, -1. | 0. | 1. | 2.) || !matches!(search, -2. | -1. | 1. | 2.) {
            return Err(CellError::Value);
        }
        let values = vector.values();
        self.ctx.charge(values.len())?;
        for v in values {
            if let Value::Error(e) = v {
                return Err(*e);
            }
        }
        if search.abs() == 2. {
            if mode == 2. {
                return Err(CellError::Value);
            }
            // Validate monotonic order instead of returning a misleading result.
            let ascending = search > 0.;
            let cmp = |a: &Value, b: &Value| {
                let ordering = compare_values(a, b);
                if ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            };
            if values.windows(2).any(|w| cmp(&w[0], &w[1]).is_gt()) {
                return Err(CellError::Value);
            }
            let at = values.partition_point(|v| cmp(v, &needle).is_lt());
            if at < values.len() && compare_values(&values[at], &needle).is_eq() {
                return Ok(Value::Number((at + 1) as f64));
            }
            let next = if mode == 0. {
                None
            } else if (mode > 0.) == ascending {
                (at < values.len()).then_some(at)
            } else {
                at.checked_sub(1)
            };
            return next
                .map(|i| Value::Number((i + 1) as f64))
                .ok_or(CellError::NotAvailable);
        }
        let mut best: Option<usize> = None;
        for i in 0..values.len() {
            let pos = if search < 0. { values.len() - 1 - i } else { i };
            let v = &values[pos];
            if mode == 2. {
                if let (Value::Text(query), Value::Text(text)) = (&needle, v)
                    && self.wildcard_match(query, text)?
                {
                    return Ok(Value::Number((pos + 1) as f64));
                }
                continue;
            }
            let order = compare_values(v, &needle);
            if order.is_eq() {
                return Ok(Value::Number((pos + 1) as f64));
            }
            if ((mode < 0. && order.is_lt()) || (mode > 0. && order.is_gt()))
                && best.is_none_or(|b| {
                    let c = compare_values(v, &values[b]);
                    if mode < 0. { c.is_gt() } else { c.is_lt() }
                })
            {
                best = Some(pos);
            }
        }
        best.map(|i| Value::Number((i + 1) as f64))
            .ok_or(CellError::NotAvailable)
    }
}
