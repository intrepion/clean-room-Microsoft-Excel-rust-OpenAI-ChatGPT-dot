//! Bounded, sparse worksheet presentation; calculation does not depend on style.
use super::{Address, COLS, CellError, CellRange, Value};
use std::collections::BTreeMap;
pub const DEFAULT_COLUMN_WIDTH: u16 = 128;
pub const MIN_COLUMN_WIDTH: u16 = 40;
pub const MAX_COLUMN_WIDTH: u16 = 800;
pub const MAX_PRESENTATION_ITEMS: usize = 32_768;
pub const DEFAULT_BACKGROUND: u32 = 0x1000000;

/// Portable style fields: flags, font, size, foreground, background, alignment,
/// number format. Colors are RGB; background uses a sentinel for transparent.
/// Flags: bold=1, italic=2, underline=4, wrap=8, border=16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellStyle([u32; 7]);
impl Default for CellStyle {
    fn default() -> Self {
        Self([0, 0, 14, 0x26352e, DEFAULT_BACKGROUND, 0, 0])
    }
}
impl CellStyle {
    pub fn from_words(words: [u32; 7]) -> Option<Self> {
        (words[0] <= 31
            && words[1] <= 2
            && (8..=32).contains(&words[2])
            && words[3] <= 0xffffff
            && words[4] <= DEFAULT_BACKGROUND
            && words[5] <= 3
            && words[6] <= 4)
            .then_some(Self(words))
    }
    pub fn words(self) -> [u32; 7] {
        self.0
    }
    pub fn with_field(mut self, field: usize, value: u32) -> Option<Self> {
        *self.0.get_mut(field)? = value;
        Self::from_words(self.0)
    }
    pub fn display(self, value: &Value) -> String {
        let Value::Number(number) = value else {
            return value.to_string();
        };
        match self.0[6] {
            1 => format!("{number:.2}"),
            2 => format!("${number:.2}"),
            3 => format!("{:.2}%", number * 100.),
            4 => date_label(*number).unwrap_or_else(|| value.to_string()),
            _ => value.to_string(),
        }
    }
}

/// Excel-compatible 1900 date serial display (including serial 60).
/// Use integer math and a bounded, timezone-independent Gregorian conversion.
fn date_label(serial: f64) -> Option<String> {
    let (y, m, d) = date_parts(serial)?;
    Some(format!("{y:04}-{m:02}-{d:02}"))
}
pub(super) fn date_parts(serial: f64) -> Option<(i64, i64, i64)> {
    if !serial.is_finite() || !(1.0..=2_958_465.999_999).contains(&serial) {
        return None;
    }
    let day = serial.floor() as i64;
    if day == 60 {
        return Some((1900, 2, 29));
    }
    // Convert to days since Unix epoch then to proleptic Gregorian civil date.
    let z = day - 25_569 + if day < 60 { 1 } else { 0 } + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    Some((y + i64::from(m <= 2), m, d))
}

/// Excel's 1900 date system, with month/day overflow normalized.
pub(super) fn date_serial(mut year: i64, month: i64, day: i64) -> Option<f64> {
    if !(0..=9999).contains(&year)
        || !(-120000..=120000).contains(&month)
        || !(-3000000..=3000000).contains(&day)
    {
        return None;
    }
    if year < 1900 {
        year += 1900;
    }
    let month0 = month - 1;
    year += month0.div_euclid(12);
    let m = month0.rem_euclid(12) + 1;
    let y = year - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let unix_days = era * 146097 + doe - 719468;
    let first = unix_days + 25569 - i64::from(unix_days < -25508);
    let serial = first + day - 1;
    date_parts(serial as f64).map(|_| serial as f64)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Presentation {
    pub styles: BTreeMap<Address, CellStyle>,
    pub widths: BTreeMap<u32, u16>,
    pub conditions: Vec<ConditionalRule>,
    pub merges: Vec<CellRange>,
}
impl Presentation {
    pub fn len(&self) -> usize {
        self.styles.len() + self.widths.len() + self.conditions.len() + self.merges.len()
    }
    pub fn weight(&self) -> usize {
        self.styles.len() * 96
            + self.widths.len() * 32
            + self.conditions.len() * 64
            + self.merges.len() * 32
    }
    pub fn set_style(&mut self, address: Address, style: CellStyle) -> Result<(), CellError> {
        if style == CellStyle::default() {
            self.styles.remove(&address);
            return Ok(());
        }
        if !self.styles.contains_key(&address) && self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        self.styles.insert(address, style);
        Ok(())
    }
    pub fn set_width(&mut self, column: u32, width: u16) -> Result<(), CellError> {
        if column >= COLS || !(MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH).contains(&width) {
            return Err(CellError::Value);
        }
        if width == DEFAULT_COLUMN_WIDTH {
            self.widths.remove(&column);
            return Ok(());
        }
        if !self.widths.contains_key(&column) && self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        self.widths.insert(column, width);
        Ok(())
    }
    pub fn shifted(&self, edit: &super::references::AxisEdit) -> Result<Self, CellError> {
        let mut next = Self::default();
        for (&address, &style) in &self.styles {
            if let Some(a) = edit.move_address(address) {
                next.set_style(a, style)?;
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        for (&column, &width) in &self.widths {
            if edit.axis == super::Axis::Row {
                next.set_width(column, width)?;
                continue;
            }
            if let Some(a) = edit.move_address(Address {
                row: 0,
                col: column,
            }) {
                next.set_width(a.col, width)?;
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        for rule in &self.conditions {
            if let (Some(first), Some(last)) = (
                edit.endpoint(rule.first, rule.last),
                edit.endpoint(rule.last, rule.first),
            ) {
                next.add_condition(ConditionalRule {
                    first,
                    last,
                    ..*rule
                })?;
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        for &range in &self.merges {
            if let Some(shifted) = range.shifted(edit) {
                if shifted.area() > 1 {
                    next.add_merge(shifted)?;
                }
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        Ok(next)
    }
    pub fn add_merge(&mut self, range: CellRange) -> Result<(), CellError> {
        if range.area() < 2
            || range.area() > MAX_PRESENTATION_ITEMS as u64
            || self.merges.iter().any(|r| r.intersects(range))
        {
            return Err(CellError::Value);
        }
        if self.merges.len() >= 256 || self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        self.merges.push(range);
        Ok(())
    }
    pub fn add_condition(&mut self, rule: ConditionalRule) -> Result<(), CellError> {
        if self.conditions.len() >= 256 || self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        self.conditions.push(rule);
        Ok(())
    }
}

/// Row geometry derived from sparse styles. A wrapped row has room for at least
/// three lines; large fonts fit without expanding the entire virtual grid.
pub const DEFAULT_ROW_HEIGHT: u16 = 28;
impl Presentation {
    pub fn row_heights(&self) -> BTreeMap<u32, u16> {
        let mut heights = BTreeMap::new();
        for (&address, &style) in &self.styles {
            let words = style.words();
            let size = words[2] as u16;
            let height = if words[0] & 8 != 0 {
                3 * (size + 4) + 8
            } else {
                size + 12
            };
            if height > DEFAULT_ROW_HEIGHT {
                heights
                    .entry(address.row)
                    .and_modify(|old: &mut u16| *old = (*old).max(height))
                    .or_insert(height);
            }
        }
        heights
    }
}

/// Numeric conditional fill rule. Rules apply in insertion order, last match wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConditionalRule {
    first: Address,
    last: Address,
    comparison: u8,
    threshold_bits: u64,
    background: u32,
}
impl ConditionalRule {
    pub fn new(
        a: Address,
        b: Address,
        comparison: u8,
        threshold: f64,
        background: u32,
    ) -> Option<Self> {
        if comparison > 5 || !threshold.is_finite() || background > 0xffffff {
            return None;
        }
        Some(Self {
            first: Address {
                row: a.row.min(b.row),
                col: a.col.min(b.col),
            },
            last: Address {
                row: a.row.max(b.row),
                col: a.col.max(b.col),
            },
            comparison,
            threshold_bits: threshold.to_bits(),
            background,
        })
    }
    pub fn parts(self) -> (Address, Address, u8, f64, u32) {
        (
            self.first,
            self.last,
            self.comparison,
            f64::from_bits(self.threshold_bits),
            self.background,
        )
    }
    pub fn contains(self, a: Address) -> bool {
        a.row >= self.first.row
            && a.row <= self.last.row
            && a.col >= self.first.col
            && a.col <= self.last.col
    }
    pub(super) fn intersects(self, a: Address, b: Address) -> bool {
        self.first.row <= a.row.max(b.row)
            && self.last.row >= a.row.min(b.row)
            && self.first.col <= a.col.max(b.col)
            && self.last.col >= a.col.min(b.col)
    }
    pub(super) fn matches(self, value: f64) -> bool {
        let threshold = f64::from_bits(self.threshold_bits);
        match self.comparison {
            0 => value > threshold,
            1 => value < threshold,
            2 => value == threshold,
            3 => value != threshold,
            4 => value >= threshold,
            _ => value <= threshold,
        }
    }
    pub(super) fn fill(self, style: CellStyle) -> CellStyle {
        style
            .with_field(4, self.background)
            .expect("validated conditional color")
    }
}
