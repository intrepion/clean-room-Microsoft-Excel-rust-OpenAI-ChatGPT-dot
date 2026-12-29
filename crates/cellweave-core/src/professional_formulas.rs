//! Everyday analytical functions. Evaluation uses the same bounded cell
//! dependency reads and deterministic numeric semantics as the rest of the engine.
use super::{ArrayValue, CellError, Parser, Value, finite};

pub(super) fn supports(name: &str) -> bool {
    matches!(
        name,
        "ABS"
            | "INT"
            | "ROUND"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "MOD"
            | "POWER"
            | "SQRT"
            | "MEDIAN"
            | "STDEV"
            | "STDEVP"
            | "STDEV.S"
            | "STDEV.P"
            | "VAR"
            | "VARP"
            | "VAR.S"
            | "VAR.P"
            | "COUNTA"
            | "COUNTBLANK"
            | "SUMPRODUCT"
            | "AND"
            | "OR"
            | "NOT"
            | "IFERROR"
            | "IFNA"
            | "NA"
            | "SUBSTITUTE"
            | "FIND"
            | "SEARCH"
            | "TEXTJOIN"
            | "EDATE"
            | "EOMONTH"
            | "WEEKDAY"
            | "PMT"
            | "PV"
            | "FV"
            | "NPV"
            | "VLOOKUP"
            | "HLOOKUP"
    )
}

fn round(number: f64, places: f64, mode: &str) -> Result<f64, CellError> {
    let places = places.trunc();
    if number == 0. || places > 308. {
        return Ok(number);
    }
    if places < -308. {
        return if mode == "ROUNDUP" {
            Err(CellError::Num)
        } else {
            Ok(0.)
        };
    }
    let factor = 10_f64.powi(places as i32);
    let scaled = number * factor;
    // An overflow while scaling to a finer precision means the precision
    // already exceeds that of the original representable number.
    if !scaled.is_finite() {
        return Ok(number);
    }
    let rounded = match mode {
        "ROUNDUP" => scaled.abs().ceil().copysign(scaled),
        "ROUNDDOWN" => scaled.trunc(),
        _ => scaled.round(),
    };
    finite(rounded / factor)
}

impl Parser<'_, '_, '_> {
    pub(super) fn professional(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        match name {
            "IFERROR" | "IFNA" => {
                if args.len() != 2 {
                    return Err(CellError::Parse);
                }
                match self.evaluate_arg(args[0]) {
                    Err(CellError::Limit) => Err(CellError::Limit),
                    Err(CellError::Cycle) => Err(CellError::Cycle),
                    Err(e) if name == "IFERROR" || e == CellError::NotAvailable => {
                        self.evaluate_arg(args[1])
                    }
                    result => result,
                }
            }
            "NA" => {
                if args.is_empty() {
                    Err(CellError::NotAvailable)
                } else {
                    Err(CellError::Parse)
                }
            }
            "SUBSTITUTE" | "FIND" | "SEARCH" | "TEXTJOIN" => self.text_extra(name, args),
            "EDATE" | "EOMONTH" | "WEEKDAY" => self.calendar_extra(name, args),
            "PMT" | "PV" | "FV" | "NPV" => self.financial(name, args),
            "VLOOKUP" | "HLOOKUP" => self.lookup_table(name, args),
            "AND" | "OR" => self.logical_group(name, args),
            "SUMPRODUCT" => self.sumproduct(args),
            "MEDIAN" | "STDEV" | "STDEVP" | "STDEV.S" | "STDEV.P" | "VAR" | "VARP" | "VAR.S"
            | "VAR.P" | "COUNTA" | "COUNTBLANK" => self.statistics(name, args),
            _ => {
                let unary = matches!(name, "ABS" | "INT" | "SQRT" | "NOT");
                if args.len() != if unary { 1 } else { 2 } {
                    return Err(CellError::Parse);
                }
                let a = self.evaluate_arg(args[0])?.number()?;
                if name == "NOT" {
                    return Ok(Value::Bool(a == 0.));
                }
                let result = if unary {
                    match name {
                        "ABS" => a.abs(),
                        "INT" => a.floor(),
                        _ => a.sqrt(),
                    }
                } else {
                    let b = self.evaluate_arg(args[1])?.number()?;
                    match name {
                        "MOD" => {
                            if b == 0. {
                                return Err(CellError::DivZero);
                            }
                            let remainder = a % b;
                            if remainder != 0.
                                && remainder.is_sign_negative() != b.is_sign_negative()
                            {
                                remainder + b
                            } else {
                                remainder
                            }
                        }
                        "POWER" => {
                            if a == 0. && b < 0. {
                                return Err(CellError::DivZero);
                            }
                            a.powf(b)
                        }
                        _ => round(a, b, name)?,
                    }
                };
                finite(result).map(Value::Number)
            }
        }
    }
    fn logical_group(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let and = name == "AND";
        let mut result = and;
        let mut found = false;
        if args.is_empty() {
            return Err(CellError::Parse);
        }
        for arg in args {
            let matrix = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
            self.ctx.charge(matrix.values().len())?;
            for value in matrix.values() {
                match value {
                    Value::Number(_) | Value::Bool(_) => {
                        let v = value.clone().number()? != 0.;
                        found = true;
                        result = if and { result && v } else { result || v };
                    }
                    Value::Error(e) => return Err(*e),
                    _ => {}
                }
            }
        }
        found.then_some(Value::Bool(result)).ok_or(CellError::Value)
    }

    fn sumproduct(&mut self, args: &[&str]) -> Result<Value, CellError> {
        let mut args = args.iter();
        let first = args.next().ok_or(CellError::Parse)?;
        let first = ArrayValue::from_value(self.evaluate_array_arg(first)?);
        let cols = first.cols();
        let rows = first.rows();
        let product = |value: &Value| match value {
            Value::Error(e) => Err(*e),
            Value::Number(n) => Ok(*n),
            _ => Ok(0.),
        };
        let mut totals = first
            .values()
            .iter()
            .map(product)
            .collect::<Result<Vec<_>, _>>()?;
        self.ctx.charge(totals.len())?;
        for arg in args {
            let matrix = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
            if matrix.rows() != rows || matrix.cols() != cols {
                return Err(CellError::Value);
            }
            self.ctx.charge(totals.len())?;
            for (total, value) in totals.iter_mut().zip(matrix.values()) {
                *total = finite(*total * product(value)?)?;
            }
        }
        totals
            .into_iter()
            .try_fold(0., |total, n| finite(total + n))
            .map(Value::Number)
    }

    fn statistics(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        if args.is_empty() || (name == "COUNTBLANK" && args.len() != 1) {
            return Err(CellError::Parse);
        }
        let mut numbers = Vec::new();
        let mut count = 0;
        for arg in args {
            // COUNTA counts evaluated ordinary errors. Cycle and resource limits
            // remain errors rather than hiding a broken dependency.
            let value = match self.evaluate_array_arg(arg) {
                Err(e)
                    if matches!(name, "COUNTA" | "COUNTBLANK")
                        && !matches!(e, CellError::Limit | CellError::Cycle) =>
                {
                    Value::Error(e)
                }
                result => result?,
            };
            let matrix = ArrayValue::from_value(value);
            self.ctx.charge(matrix.values().len())?;
            for value in matrix.values() {
                match (name, value) {
                    (_, Value::Error(e @ (CellError::Limit | CellError::Cycle))) => return Err(*e),
                    ("COUNTA", Value::Blank) => {}
                    ("COUNTA", _) => count += 1,
                    ("COUNTBLANK", Value::Blank) => count += 1,
                    ("COUNTBLANK", Value::Text(v)) if v.is_empty() => count += 1,
                    ("COUNTBLANK", _) => {}
                    (_, Value::Error(e)) => return Err(*e),
                    (_, Value::Number(n)) => numbers.push(*n),
                    _ => {}
                }
            }
        }
        if matches!(name, "COUNTA" | "COUNTBLANK") {
            return Ok(Value::Number(count as f64));
        }
        if name == "MEDIAN" {
            if numbers.is_empty() {
                return Err(CellError::Num);
            }
            self.ctx.charge(numbers.len() * 14)?;
            numbers.sort_by(f64::total_cmp);
            let middle = numbers.len() / 2;
            return Ok(Value::Number(if numbers.len().is_multiple_of(2) {
                numbers[middle - 1] / 2. + numbers[middle] / 2.
            } else {
                numbers[middle]
            }));
        }
        let sample = matches!(name, "VAR" | "VAR.S" | "STDEV" | "STDEV.S");
        if numbers.len() <= usize::from(sample) {
            return Err(CellError::DivZero);
        }
        // Welford's centered recurrence avoids catastrophic cancellation.
        let mut mean = 0.;
        let mut m2 = 0.;
        for (i, number) in numbers.iter().enumerate() {
            let delta = finite(number - mean)?;
            mean = finite(mean + delta / (i + 1) as f64)?;
            m2 = finite(m2 + delta * (number - mean))?;
        }
        let variance = m2.max(0.) / (numbers.len() - usize::from(sample)) as f64;
        Ok(Value::Number(if name.starts_with("STDEV") {
            variance.sqrt()
        } else {
            variance
        }))
    }
}
