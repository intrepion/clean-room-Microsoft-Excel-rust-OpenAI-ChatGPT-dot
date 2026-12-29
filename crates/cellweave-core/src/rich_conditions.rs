//! Bounded conditional text, duplicate, color scale and data-bar rules.
use super::{Address, CellRange, CellStyle, SheetId, Value, Workbook};
pub const MAX_RICH_CONDITIONS: usize = 64;
pub const MAX_DUPLICATE_CELLS: u64 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichCondition {
    range: CellRange,
    kind: u8,
    text: String,
    min_bits: u64,
    max_bits: u64,
    low: u32,
    high: u32,
}
impl RichCondition {
    /// Kind 0 contains text, 1 duplicate, 2 two-color scale, 3 data bar.
    pub fn new(
        range: CellRange,
        kind: u8,
        text: String,
        min: f64,
        max: f64,
        low: u32,
        high: u32,
    ) -> Option<Self> {
        if kind > 3
            || low > 0xffffff
            || high > 0xffffff
            || text.len() > 128
            || (kind == 0 && text.is_empty())
            || (kind != 0 && !text.is_empty())
            || (kind == 1 && range.area() > MAX_DUPLICATE_CELLS)
            || (kind >= 2
                && (!min.is_finite() || !max.is_finite() || min >= max || !(max - min).is_finite()))
        {
            return None;
        }
        let (min, max) = if kind >= 2 { (min, max) } else { (0., 1.) };
        Some(Self {
            range,
            kind,
            text,
            min_bits: min.to_bits(),
            max_bits: max.to_bits(),
            low: if kind == 2 { low } else { 0 },
            high,
        })
    }
    pub fn range(&self) -> CellRange {
        self.range
    }
    pub fn parts(&self) -> (u8, &str, f64, f64, u32, u32) {
        (
            self.kind,
            &self.text,
            f64::from_bits(self.min_bits),
            f64::from_bits(self.max_bits),
            self.low,
            self.high,
        )
    }
    pub(super) fn with_range(&self, range: CellRange) -> Option<Self> {
        let (kind, text, min, max, low, high) = self.parts();
        Self::new(range, kind, text.into(), min, max, low, high)
    }
    pub(super) fn weight(&self) -> usize {
        96 + self.text.len()
    }
    fn fraction(&self, value: f64) -> f64 {
        let min = f64::from_bits(self.min_bits);
        let max = f64::from_bits(self.max_bits);
        ((value.clamp(min, max) - min) / (max - min)).clamp(0., 1.)
    }
    fn fill(&self, book: &Workbook, id: SheetId, address: Address, value: &Value) -> Option<u32> {
        match self.kind {
            0 => match value {
                Value::Text(text)
                    if text
                        .to_ascii_lowercase()
                        .contains(&self.text.to_ascii_lowercase()) =>
                {
                    Some(self.high)
                }
                _ => None,
            },
            1 => {
                if matches!(value, Value::Blank | Value::Error(_) | Value::Array(_))
                    || matches!(value,Value::Text(s) if s.is_empty())
                {
                    return None;
                }
                for row in self.range.first().row()..=self.range.last().row() {
                    for col in self.range.first().col()..=self.range.last().col() {
                        let other = Address::new(row, col).expect("valid bounded condition");
                        if other == address {
                            continue;
                        }
                        let candidate = book.value(id, other);
                        let equal = match (value, &candidate) {
                            (Value::Text(a), Value::Text(b)) => a.eq_ignore_ascii_case(b),
                            _ => candidate == *value,
                        };
                        if equal {
                            return Some(self.high);
                        }
                    }
                }
                None
            }
            2 => {
                let Value::Number(n) = value else {
                    return None;
                };
                let ratio = self.fraction(*n);
                let component = |shift: u32| {
                    let a = ((self.low >> shift) & 255) as f64;
                    let b = ((self.high >> shift) & 255) as f64;
                    ((a + (b - a) * ratio).round() as u32) << shift
                };
                Some(component(16) | component(8) | component(0))
            }
            _ => None,
        }
    }
}
impl Workbook {
    pub(super) fn rich_display_style(
        &self,
        id: SheetId,
        address: Address,
        base: CellStyle,
    ) -> CellStyle {
        let Some(sheet) = self.sheet(id) else {
            return base;
        };
        let mut rules = sheet
            .rich_conditions()
            .rev()
            .filter(|r| r.range.contains(address))
            .peekable();
        if rules.peek().is_none() {
            return base;
        }
        let value = self.value(id, address);
        rules
            .find_map(|r| r.fill(self, id, address, &value))
            .map_or(base, |color| {
                base.with_field(4, color).expect("validated color")
            })
    }
    /// Color and bar extent in permille. Purely visual, not part of cell data.
    pub fn data_bar(&self, id: SheetId, address: Address) -> Option<(u32, u16)> {
        let sheet = self.sheet(id)?;
        let rule = sheet
            .rich_conditions()
            .rev()
            .find(|r| r.kind == 3 && r.range.contains(address))?;
        let Value::Number(n) = self.value(id, address) else {
            return None;
        };
        Some((rule.high, (rule.fraction(n) * 1000.).round() as u16))
    }
}
