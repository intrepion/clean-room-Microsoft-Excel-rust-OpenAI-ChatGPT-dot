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

impl Parser<'_, '_, '_> {
    /// Evaluate discounted flows in log-rate space. Scaling by the largest
    /// exponent avoids overflow for the root search without changing its sign.
    fn discounted(
        &mut self,
        flows: &[(f64, f64)],
        log_rate: f64,
    ) -> Result<(f64, f64, f64), CellError> {
        self.ctx.charge(flows.len())?;
        let scale = flows.iter().map(|(t, _)| -t * log_rate).fold(0., f64::max);
        let (mut sum, mut derivative, mut magnitude) = (0., 0., 0.);
        for &(t, value) in flows {
            let term = value * (-t * log_rate - scale).exp();
            sum = finite(sum + term)?;
            derivative = finite(derivative - t * term)?;
            magnitude = finite(magnitude + term.abs())?;
        }
        Ok((sum, derivative, magnitude))
    }

    pub(super) fn return_formula(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        let (values_arg, dates_arg, guess_arg) = match (name, args) {
            ("IRR", [values]) => (*values, None, None),
            ("IRR", [values, guess]) => (*values, None, Some(*guess)),
            ("XIRR", [values, dates]) => (*values, Some(*dates), None),
            ("XIRR", [values, dates, guess]) => (*values, Some(*dates), Some(*guess)),
            ("XNPV", [rate, values, dates]) => (*values, Some(*dates), Some(*rate)),
            _ => return Err(CellError::Parse),
        };
        let rate = match guess_arg {
            Some(a) => self.evaluate_arg(a)?.number()?,
            None => 0.1,
        };
        if rate <= -1. {
            return Err(CellError::Num);
        }
        let values = ArrayValue::from_value(self.evaluate_array_arg(values_arg)?);
        let dates = if let Some(arg) = dates_arg {
            let d = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
            if d.values().len() != values.values().len() {
                return Err(CellError::Num);
            }
            Some(d)
        } else {
            None
        };
        self.ctx.charge(values.values().len())?;
        let mut flows = Vec::new();
        let mut start = None;
        for (i, value) in values.values().iter().enumerate() {
            let value = match value {
                Value::Number(v) => *v,
                Value::Error(e) => return Err(*e),
                _ if dates.is_none() => continue,
                _ => return Err(CellError::Value),
            };
            let time = if let Some(dates) = &dates {
                let date = dates.values()[i].clone().number()?.trunc();
                presentation::date_parts(date).ok_or(CellError::Num)?;
                let first = *start.get_or_insert(date);
                if date < first {
                    return Err(CellError::Num);
                }
                (date - first) / 365.
            } else {
                flows.len() as f64
            };
            flows.push((time, value));
        }
        if !flows.iter().any(|(_, v)| *v < 0.) || !flows.iter().any(|(_, v)| *v > 0.) {
            return Err(CellError::Num);
        }
        if name == "XNPV" {
            let mut total = 0.;
            for (time, value) in flows {
                total = finite(total + value * (-time * rate.ln_1p()).exp())?;
            }
            return Ok(Value::Number(total));
        }
        // Normalize cash flows and bound the work for all guesses and inputs.
        let scale = flows.iter().map(|(_, v)| v.abs()).fold(0., f64::max);
        for (_, v) in &mut flows {
            *v /= scale;
        }
        let mut x = rate.ln_1p().clamp(-36., 36.);
        for _ in 0..48 {
            let (f, d, magnitude) = self.discounted(&flows, x)?;
            if magnitude > 0. && f.abs() <= 1e-13 * magnitude {
                return finite(x.exp_m1()).map(Value::Number);
            }
            if d == 0. {
                break;
            }
            let next = x - f / d;
            if !(-36. ..=36.).contains(&next) || (next - x).abs() < 1e-15 {
                break;
            }
            x = next;
        }
        // A bounded sign-change scan followed by bisection handles a poor
        // guess without silently returning a non-root. Multiple roots are
        // possible; the Newton search is preferred near the supplied guess.
        let mut lo = -36.;
        let mut left = self.discounted(&flows, lo)?.0;
        for i in 1..=72 {
            let hi = -36. + f64::from(i);
            let right = self.discounted(&flows, hi)?.0;
            if left.signum() != right.signum() || right == 0. {
                let (mut a, mut b) = (lo, hi);
                for _ in 0..64 {
                    let mid = (a + b) / 2.;
                    let (f, _, magnitude) = self.discounted(&flows, mid)?;
                    if magnitude > 0. && f.abs() <= 1e-13 * magnitude {
                        return finite(mid.exp_m1()).map(Value::Number);
                    }
                    if f.signum() == left.signum() {
                        a = mid;
                    } else {
                        b = mid;
                    }
                }
                return Err(CellError::Num);
            }
            lo = hi;
            left = right;
        }
        Err(CellError::Num)
    }
}
