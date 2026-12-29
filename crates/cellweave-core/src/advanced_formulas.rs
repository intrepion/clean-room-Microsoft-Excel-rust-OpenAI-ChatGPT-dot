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

impl Parser<'_, '_, '_> {
    pub(super) fn multi_criteria(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let sum = name == "SUMIFS";
        let start = usize::from(sum);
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
        let mut total = 0.;
        for row in 0..rows {
            'cell: for col in 0..cols {
                for (sheet, criterion_range, criterion) in &conditions {
                    let v = self.ctx.cell(offset(*sheet, *criterion_range, row, col))?;
                    if !criterion.matches(&v) {
                        continue 'cell;
                    }
                }
                if sum {
                    if let Value::Number(n) = self.ctx.cell(offset(target, range, row, col))? {
                        total = finite(total + n)?;
                    }
                } else {
                    total += 1.;
                }
            }
        }
        Ok(Value::Number(total))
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
