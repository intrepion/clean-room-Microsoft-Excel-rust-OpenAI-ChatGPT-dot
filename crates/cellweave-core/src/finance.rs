//! Deterministic 1900-system calendar and time-value-of-money calculations.
use super::{ArrayValue, CellError, Parser, Value, finite, presentation};

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year == 1900 || (year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
impl Parser<'_, '_, '_> {
    pub(super) fn calendar_extra(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let weekday = name == "WEEKDAY";
        if !(if weekday { 1..=2 } else { 2..=2 }).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let serial = self.evaluate_arg(args[0])?.number()?;
        let (year, month, day) = presentation::date_parts(serial).ok_or(CellError::Num)?;
        let parameter = match args.get(1) {
            Some(arg) => self.evaluate_arg(arg)?.number()?.trunc(),
            None => 1.,
        };
        if weekday {
            let sunday = (serial.floor() as i64 - 1).rem_euclid(7);
            // Sunday=0 for Excel's serial weekday (incl. legacy pre-March 1900).
            let value = match parameter {
                1. | 17. => sunday + 1,
                2. | 11. => (sunday + 6).rem_euclid(7) + 1,
                3. => (sunday + 6).rem_euclid(7),
                12. ..=16. => (sunday + 17 - parameter as i64).rem_euclid(7) + 1,
                _ => return Err(CellError::Num),
            };
            return Ok(Value::Number(value as f64));
        }
        if !(-120000. ..=120000.).contains(&parameter) {
            return Err(CellError::Num);
        }
        let months = year * 12 + month - 1 + parameter as i64;
        let year = months.div_euclid(12);
        let month = months.rem_euclid(12) + 1;
        if !(1900..=9999).contains(&year) {
            return Err(CellError::Num);
        }
        let last = days_in_month(year, month);
        let day = if name == "EOMONTH" {
            last
        } else {
            day.min(last)
        };
        presentation::date_serial(year, month, day)
            .map(Value::Number)
            .ok_or(CellError::Num)
    }

    /// Weekdays follow the existing 1900-system serial convention. Holiday
    /// dates are a bounded set; walks charge the formula's work budget.
    pub(super) fn working_days(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        if !(2..=3).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        fn serial(value: f64) -> Result<i64, CellError> {
            presentation::date_parts(value).ok_or(CellError::Num)?;
            Ok(value.floor() as i64)
        }
        let first = serial(self.evaluate_arg(args[0])?.number()?)?;
        let second = self.evaluate_arg(args[1])?.number()?;
        let mut holidays = std::collections::BTreeSet::new();
        if let Some(arg) = args.get(2) {
            let dates = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
            self.ctx.charge(dates.values().len())?;
            for value in dates.values() {
                match value {
                    Value::Number(n) => {
                        holidays.insert(serial(*n)?);
                    }
                    Value::Blank => {}
                    Value::Text(text) if text.is_empty() => {}
                    Value::Error(e) => return Err(*e),
                    _ => return Err(CellError::Value),
                }
            }
        }
        let working =
            |day: i64| (1..=5).contains(&(day - 1).rem_euclid(7)) && !holidays.contains(&day);
        if name == "NETWORKDAYS" {
            let last = serial(second)?;
            let (from, to) = (first.min(last), first.max(last));
            self.ctx.charge((to - from + 1) as usize)?;
            let days = (from..=to).filter(|&day| working(day)).count() as f64;
            return Ok(Value::Number(if first <= last { days } else { -days }));
        }
        let days = second.trunc();
        if !(-2_958_465. ..=2_958_465.).contains(&days) {
            return Err(CellError::Num);
        }
        let mut day = first;
        let mut remaining = days.abs() as usize;
        let direction = if days < 0. { -1 } else { 1 };
        while remaining > 0 {
            self.ctx.charge(1)?;
            day += direction;
            if !(1..=2_958_465).contains(&day) {
                return Err(CellError::Num);
            }
            if working(day) {
                remaining -= 1;
            }
        }
        Ok(Value::Number(day as f64))
    }

    pub(super) fn financial(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        if name == "NPV" {
            if args.len() < 2 {
                return Err(CellError::Parse);
            }
        } else if !(3..=5).contains(&args.len()) {
            return Err(CellError::Parse);
        }
        let rate = self.evaluate_arg(args[0])?.number()?;
        if rate <= -1. {
            return Err(CellError::Num);
        }
        if name == "NPV" {
            let mut period = 0.;
            let mut total = 0.;
            for arg in &args[1..] {
                let matrix = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
                self.ctx.charge(matrix.values().len())?;
                for v in matrix.values() {
                    match v {
                        Value::Number(n) => {
                            period += 1.;
                            total = finite(total + n * (-period * rate.ln_1p()).exp())?;
                        }
                        Value::Error(e) => return Err(*e),
                        _ => {}
                    }
                }
            }
            return Ok(Value::Number(total));
        }
        let periods = self.evaluate_arg(args[1])?.number()?;
        if periods < 0. {
            return Err(CellError::Num);
        }
        let amount = self.evaluate_arg(args[2])?.number()?;
        let other = if let Some(arg) = args.get(3) {
            self.evaluate_arg(arg)?.number()?
        } else {
            0.
        };
        let due = if let Some(arg) = args.get(4) {
            self.evaluate_arg(arg)?.number()?
        } else {
            0.
        };
        if !matches!(due, 0. | 1.) {
            return Err(CellError::Value);
        }
        // Stable at very small rates, where pow(1+r,n)-1 loses precision.
        let change = finite((periods * rate.ln_1p()).exp_m1())?;
        let growth = change + 1.;
        let annuity = if rate == 0. {
            periods
        } else {
            finite(change / rate * (1. + rate * due))?
        };
        let result = match name {
            "PMT" => {
                if annuity == 0. {
                    return Err(CellError::DivZero);
                }
                -(amount * growth + other) / annuity
            }
            "PV" => {
                if growth == 0. {
                    return Err(CellError::Num);
                }
                -(other + amount * annuity) / growth
            }
            _ => -(other * growth + amount * annuity),
        };
        finite(result).map(Value::Number)
    }
}
