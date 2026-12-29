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
            && matches!(words[6], 0..=8 | 10..=16 | 20..=26 | 30..=36 | 40..=46))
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
            5 if *number == 0. => "$ —".into(),
            5 if *number < 0. => format!("(${})", grouped(number.abs(), 2)),
            5 => format!("${}", grouped(*number, 2)),
            6 => scientific(*number),
            7 | 8 => time_label(*number, self.0[6] == 8).unwrap_or_else(|| value.to_string()),
            10..=16 => format!(
                "{number:.precision$}",
                precision = (self.0[6] - 10) as usize
            ),
            20..=26 => grouped(*number, (self.0[6] - 20) as usize),
            30..=36 => format!(
                "{:.precision$}%",
                number * 100.,
                precision = (self.0[6] - 30) as usize
            ),
            40..=46 => format!(
                "${number:.precision$}",
                precision = (self.0[6] - 40) as usize
            ),
            _ => value.to_string(),
        }
    }
}

// Group the already-rounded ASCII integer component. Formatting cannot
// alter the underlying numeric value or its evaluation.
fn grouped(number: f64, precision: usize) -> String {
    let raw = format!("{number:.precision$}");
    let (sign, rest) = raw
        .strip_prefix('-')
        .map_or(("", raw.as_str()), |v| ("-", v));
    let (integer, fraction) = rest
        .split_once('.')
        .map_or((rest, None), |(a, b)| (a, Some(b)));
    let mut result = String::from(sign);
    for (index, c) in integer.chars().enumerate() {
        if index != 0 && (integer.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    if let Some(fraction) = fraction {
        result.push('.');
        result.push_str(fraction);
    }
    result
}
fn scientific(number: f64) -> String {
    let raw = format!("{number:.2E}");
    let Some((mantissa, exponent)) = raw.split_once('E') else {
        return raw;
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return raw;
    };
    format!("{mantissa}E{exponent:+03}")
}
fn time_label(serial: f64, elapsed: bool) -> Option<String> {
    if !serial.is_finite() || !(0. ..=2_958_465.).contains(&serial) {
        return None;
    }
    let seconds = (if elapsed { serial } else { serial.fract() } * 86_400.).round() as u64;
    let seconds = if elapsed { seconds } else { seconds % 86_400 };
    Some(format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    ))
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

/// A plain-text cell note and an optional explicit navigation link. Links
/// never execute as formulas or initiate a request during calculation/import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellAnnotation {
    note: String,
    link: String,
}
impl CellAnnotation {
    pub fn new(note: &str, link: &str) -> Option<Self> {
        if note.len() > 1024
            || note
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || link.len() > 1024
        {
            return None;
        }
        if !link.is_empty() {
            if let Some(address) = link.strip_prefix('#') {
                Address::parse(address)?;
            } else {
                let rest = link
                    .strip_prefix("https://")
                    .or_else(|| link.strip_prefix("http://"))?;
                let authority = rest.split(['/', '?', '#']).next()?;
                if authority.is_empty()
                    || authority.contains('@')
                    || !authority
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
                    || link
                        .chars()
                        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
                {
                    return None;
                }
            }
        }
        Some(Self {
            note: note.into(),
            link: link.into(),
        })
    }
    pub fn note(&self) -> &str {
        &self.note
    }
    pub fn link(&self) -> &str {
        &self.link
    }
    pub(super) fn weight(&self) -> usize {
        64 + self.note.len() + self.link.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Presentation {
    pub annotations: BTreeMap<Address, CellAnnotation>,
    pub protected: bool,
    pub styles: BTreeMap<Address, CellStyle>,
    pub widths: BTreeMap<u32, u16>,
    pub axis_layout: super::axis_layout::AxisLayout,
    pub conditions: Vec<ConditionalRule>,
    pub rich_conditions: Vec<super::RichCondition>,
    pub merges: Vec<CellRange>,
    pub validations: Vec<ValidationRule>,
    pub filter: Option<FilterRule>,
    pub frozen: (u32, u32),
    pub charts: Vec<ChartSpec>,
    pub print: Option<super::PrintSettings>,
}
impl Presentation {
    pub fn len(&self) -> usize {
        self.styles.len()
            + self.annotations.len()
            + usize::from(self.protected)
            + self.widths.len()
            + self.axis_layout.len()
            + self.conditions.len()
            + self.rich_conditions.len()
            + self.merges.len()
            + self.validations.len()
            + usize::from(self.filter.is_some())
            + usize::from(self.frozen != (0, 0))
            + self.charts.len()
            + usize::from(self.print.is_some())
    }
    pub fn weight(&self) -> usize {
        self.styles.len() * 96
            + self
                .annotations
                .values()
                .map(CellAnnotation::weight)
                .sum::<usize>()
            + usize::from(self.protected) * 32
            + self.widths.len() * 32
            + self.axis_layout.len() * 32
            + self.conditions.len() * 64
            + self
                .rich_conditions
                .iter()
                .map(super::RichCondition::weight)
                .sum::<usize>()
            + self.merges.len() * 32
            + self
                .validations
                .iter()
                .map(ValidationRule::weight)
                .sum::<usize>()
            + self.filter.as_ref().map_or(0, |f| {
                64 + f
                    .clauses
                    .iter()
                    .map(|(_, _, q)| 32 + q.len())
                    .sum::<usize>()
            })
            + 32
            + self.print.as_ref().map_or(0, |p| {
                128 + (p.row_breaks.len() + p.column_breaks.len()) * 4
            })
            + self
                .charts
                .iter()
                .map(|c| 64 + c.title.len())
                .sum::<usize>()
    }
    pub fn annotate(&mut self, address: Address, value: CellAnnotation) -> Result<(), CellError> {
        if value == CellAnnotation::default() {
            self.annotations.remove(&address);
            return Ok(());
        }
        let old = self
            .annotations
            .get(&address)
            .map_or(0, CellAnnotation::weight);
        if (old == 0 && (self.len() >= MAX_PRESENTATION_ITEMS || self.annotations.len() >= 1024))
            || self
                .annotations
                .values()
                .map(CellAnnotation::weight)
                .sum::<usize>()
                - old
                + value.weight()
                > 128 * 1024
        {
            return Err(CellError::Limit);
        }
        self.annotations.insert(address, value);
        Ok(())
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
    pub fn resize_rows(
        &mut self,
        first: u32,
        last: u32,
        height: Option<u16>,
    ) -> Result<(), CellError> {
        self.axis_layout.resize(
            first,
            last,
            height,
            MAX_PRESENTATION_ITEMS.saturating_sub(self.len()),
        )
    }
    pub fn hide_axis(
        &mut self,
        axis: super::Axis,
        first: u32,
        last: u32,
        hide: bool,
    ) -> Result<(), CellError> {
        self.axis_layout.hide(
            axis,
            first,
            last,
            hide,
            MAX_PRESENTATION_ITEMS.saturating_sub(self.len()),
        )
    }
    pub fn set_axis_group(
        &mut self,
        axis: super::Axis,
        first: u32,
        last: u32,
        collapsed: Option<bool>,
    ) -> Result<(), CellError> {
        self.axis_layout.group(
            axis,
            first,
            last,
            collapsed,
            MAX_PRESENTATION_ITEMS.saturating_sub(self.len()),
        )
    }
    pub fn shifted(&self, edit: &super::references::AxisEdit) -> Result<Self, CellError> {
        let mut next = Self {
            protected: self.protected,
            ..Self::default()
        };
        for (&address, value) in &self.annotations {
            if let Some(a) = edit.move_address(address) {
                next.annotate(a, value.clone())?;
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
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
        for rule in &self.rich_conditions {
            if let Some(range) = rule.range().shifted(edit) {
                next.add_rich_condition(rule.with_range(range).ok_or(CellError::Limit)?)?;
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
        for rule in &self.validations {
            if let Some(range) = rule.range.shifted(edit) {
                next.add_validation(rule.with_range(range))?;
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        if let Some(filter) = &self.filter {
            if let Some(range) = filter.range.shifted(edit) {
                let clauses = filter
                    .clauses
                    .iter()
                    .filter_map(|(column, op, query)| {
                        let key =
                            Address::new(filter.range.first().row(), *column).expect("valid key");
                        let column = if edit.axis == super::Axis::Column {
                            edit.move_address(key)?.col()
                        } else {
                            *column
                        };
                        Some((column, *op, query.clone()))
                    })
                    .collect();
                next.filter = FilterRule::advanced(range, clauses);
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        let mut frozen = self.frozen;
        let count = match edit.axis {
            super::Axis::Row => &mut frozen.0,
            super::Axis::Column => &mut frozen.1,
        };
        if edit.index < *count {
            if edit.insert {
                *count += 1;
            } else {
                *count -= 1;
            }
        }
        for chart in &self.charts {
            if let Some(range) = chart.range.shifted(edit) {
                if let Some(chart) = ChartSpec::new(range, chart.kind, chart.title.clone()) {
                    next.charts.push(chart);
                } else if edit.insert {
                    return Err(CellError::Limit);
                }
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        next.set_frozen(frozen.0, frozen.1)?;
        next.print = self.print.as_ref().map(|p| p.shifted(edit)).transpose()?;
        next.axis_layout = self.axis_layout.shifted(edit)?;
        if next.len() > MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        Ok(next)
    }
    pub fn set_print(&mut self, settings: Option<super::PrintSettings>) -> Result<(), CellError> {
        if let Some(p) = &settings {
            p.validate()?;
            if self.print.is_none() && self.len() >= MAX_PRESENTATION_ITEMS {
                return Err(CellError::Limit);
            }
        }
        self.print = settings;
        Ok(())
    }
    pub fn set_frozen(&mut self, rows: u32, cols: u32) -> Result<(), CellError> {
        if rows > 16 || cols > 8 || self.merges.iter().any(|r| crosses_freeze(*r, rows, cols)) {
            return Err(CellError::Value);
        }
        self.frozen = (rows, cols);
        Ok(())
    }
    pub fn add_validation(&mut self, rule: ValidationRule) -> Result<(), CellError> {
        if self.validations.len() >= 256 || self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        if self
            .validations
            .iter()
            .any(|other| other.range.intersects(rule.range))
        {
            return Err(CellError::Value);
        }
        self.validations.push(rule);
        Ok(())
    }
    pub fn set_filter(&mut self, filter: Option<FilterRule>) -> Result<(), CellError> {
        if let Some(rule) = &filter
            && self.merges.iter().any(|r| rows_intersect(*r, rule.range))
        {
            return Err(CellError::Value);
        }
        self.filter = filter;
        Ok(())
    }
    pub fn add_merge(&mut self, range: CellRange) -> Result<(), CellError> {
        if range.area() < 2
            || range.area() > MAX_PRESENTATION_ITEMS as u64
            || self.merges.iter().any(|r| r.intersects(range))
            || crosses_freeze(range, self.frozen.0, self.frozen.1)
            || self
                .filter
                .as_ref()
                .is_some_and(|f| rows_intersect(range, f.range))
        {
            return Err(CellError::Value);
        }
        if self.merges.len() >= 256 || self.len() >= MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        self.merges.push(range);
        Ok(())
    }
    pub fn add_rich_condition(&mut self, rule: super::RichCondition) -> Result<(), CellError> {
        if self.rich_conditions.len() >= super::MAX_RICH_CONDITIONS
            || self.len() >= MAX_PRESENTATION_ITEMS
        {
            return Err(CellError::Limit);
        }
        self.rich_conditions.push(rule);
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
        heights.extend(self.axis_layout.heights.iter().map(|(&r, &h)| (r, h)));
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

fn crosses_freeze(range: CellRange, rows: u32, cols: u32) -> bool {
    (range.first().row() < rows && range.last().row() >= rows)
        || (range.first().col() < cols && range.last().col() >= cols)
}
fn rows_intersect(a: CellRange, b: CellRange) -> bool {
    a.first().row() <= b.last().row() && a.last().row() >= b.first().row()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationRule {
    range: CellRange,
    choices: Vec<String>,
    numeric: Option<(u8, u64, u64)>,
}
impl ValidationRule {
    pub fn new(range: CellRange, choices: Vec<String>) -> Option<Self> {
        if choices.is_empty()
            || choices.len() > 32
            || choices.iter().any(|c| {
                c.is_empty()
                    || c.len() > 128
                    || c.starts_with('=')
                    || c.contains(['\r', '\n'])
                    || c.contains('\0')
            })
        {
            return None;
        }
        let unique: std::collections::BTreeSet<_> = choices.iter().collect();
        if unique.len() != choices.len() {
            return None;
        }
        Some(Self {
            range,
            choices,
            numeric: None,
        })
    }
    /// Kind 0 whole, 1 decimal, 2 integer 1900-system date serial.
    pub fn numeric(range: CellRange, kind: u8, min: f64, max: f64) -> Option<Self> {
        if kind > 2
            || !min.is_finite()
            || !max.is_finite()
            || min > max
            || (kind != 1 && (min.fract() != 0. || max.fract() != 0.))
            || (kind == 2 && (date_parts(min).is_none() || date_parts(max).is_none()))
        {
            return None;
        }
        Some(Self {
            range,
            choices: Vec::new(),
            numeric: Some((kind, min.to_bits(), max.to_bits())),
        })
    }
    pub fn numeric_bounds(&self) -> Option<(u8, f64, f64)> {
        self.numeric
            .map(|(kind, min, max)| (kind, f64::from_bits(min), f64::from_bits(max)))
    }
    pub(super) fn with_range(&self, range: CellRange) -> Self {
        Self {
            range,
            choices: self.choices.clone(),
            numeric: self.numeric,
        }
    }
    pub fn range(&self) -> CellRange {
        self.range
    }
    pub fn choices(&self) -> &[String] {
        &self.choices
    }
    pub fn allows(&self, input: &str) -> bool {
        if input.is_empty() {
            return true;
        }
        if let Some((kind, min, max)) = self.numeric_bounds() {
            return input.parse::<f64>().ok().is_some_and(|n| {
                n.is_finite() && n >= min && n <= max && (kind == 1 || n.fract() == 0.)
            });
        }
        self.choices.iter().any(|c| c == input)
    }
    fn weight(&self) -> usize {
        64 + self.choices.iter().map(|c| 32 + c.len()).sum::<usize>()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterRule {
    range: CellRange,
    clauses: Vec<(u32, u8, String)>,
}
impl FilterRule {
    pub fn new(range: CellRange, column: u32, query: String) -> Option<Self> {
        Self::advanced(range, vec![(column, 0, query)])
    }
    /// AND across up to eight distinct columns. Operators: exact display-match
    /// (0), numeric >, >=, <, <= and != (1 through 5).
    pub fn advanced(range: CellRange, clauses: Vec<(u32, u8, String)>) -> Option<Self> {
        if range.first().row() == range.last().row()
            || range.last().row() - range.first().row() > 10000
            || clauses.is_empty()
            || clauses.len() > 8
            || clauses.iter().any(|(column, op, query)| {
                *column < range.first().col()
                    || *column > range.last().col()
                    || query.len() > super::MAX_INPUT
                    || *op > 5
                    || (*op != 0 && query.parse::<f64>().ok().is_none_or(|n| !n.is_finite()))
            })
            || clauses
                .iter()
                .map(|c| c.0)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != clauses.len()
        {
            return None;
        }
        Some(Self { range, clauses })
    }
    pub fn range(&self) -> CellRange {
        self.range
    }
    pub fn column(&self) -> u32 {
        self.clauses[0].0
    }
    pub fn query(&self) -> &str {
        &self.clauses[0].2
    }
    pub fn clauses(&self) -> &[(u32, u8, String)] {
        &self.clauses
    }
    pub(super) fn matches(&self, values: &[Value]) -> bool {
        self.clauses.iter().zip(values).all(|((_, op, query), v)| {
            if *op == 0 {
                return v.to_string().eq_ignore_ascii_case(query);
            }
            let Value::Number(n) = v else {
                return false;
            };
            let threshold = query.parse::<f64>().expect("validated");
            match op {
                1 => *n > threshold,
                2 => *n >= threshold,
                3 => *n < threshold,
                4 => *n <= threshold,
                _ => *n != threshold,
            }
        })
    }
}

/// Chart type codes: column, bar, line, pie, scatter, area. The selected table has
/// a header row, category/x column, and one or more numeric series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartSpec {
    range: CellRange,
    kind: u8,
    title: String,
}
impl ChartSpec {
    pub fn new(range: CellRange, kind: u8, title: String) -> Option<Self> {
        if kind > 11
            || (matches!(kind, 6..=8) && range.last().col() - range.first().col() < 2)
            || (matches!(kind, 5 | 10 | 11) && range.last().col() - range.first().col() != 1)
            || title.len() > 128
            || title.contains('\0')
            || range.first().row() == range.last().row()
            || range.first().col() == range.last().col()
            || range.area() > 2048
            || range.last().col() - range.first().col() > 16
        {
            return None;
        }
        Some(Self { range, kind, title })
    }
    pub fn range(&self) -> CellRange {
        self.range
    }
    pub fn kind(&self) -> u8 {
        self.kind
    }
    pub fn title(&self) -> &str {
        &self.title
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartData {
    pub labels: Vec<String>,
    pub x: Vec<Option<f64>>,
    pub series: Vec<ChartSeries>,
}

/// Normalized stacked segment endpoints, in original series/category order.
/// Positive and negative values accumulate independently from zero.
#[derive(Clone, Debug, PartialEq)]
pub struct StackedChart {
    pub unit: f64,
    pub min: f64,
    pub max: f64,
    pub segments: Vec<Vec<Option<(f64, f64)>>>,
}
impl ChartData {
    pub fn stacked(&self) -> Option<StackedChart> {
        let count = self.labels.len();
        if count == 0
            || self.series.is_empty()
            || self.series.len() > 16
            || count.checked_mul(self.series.len())? > 2048
            || self.series.iter().any(|s| s.values.len() != count)
            || self
                .series
                .iter()
                .flat_map(|s| s.values.iter().flatten())
                .any(|n| !n.is_finite())
        {
            return None;
        }
        let magnitude = self
            .series
            .iter()
            .flat_map(|s| s.values.iter().flatten())
            .fold(0_f64, |m, v| m.max(v.abs()));
        let unit = if magnitude == 0. { 1. } else { magnitude };
        let mut positive = vec![0_f64; count];
        let mut negative = vec![0_f64; count];
        let mut min = 0_f64;
        let mut max = 0_f64;
        let mut segments = Vec::with_capacity(self.series.len());
        for series in &self.series {
            let mut row = Vec::with_capacity(count);
            for (i, value) in series.values.iter().enumerate() {
                let Some(value) = value else {
                    row.push(None);
                    continue;
                };
                let scaled = value / unit;
                let cursor = if scaled >= 0. {
                    &mut positive[i]
                } else {
                    &mut negative[i]
                };
                let start = *cursor;
                *cursor += scaled;
                min = min.min(*cursor);
                max = max.max(*cursor);
                row.push(Some((start, *cursor)));
            }
            segments.push(row);
        }
        if min == max {
            max = 1.;
        }
        Some(StackedChart {
            unit,
            min,
            max,
            segments,
        })
    }
}

/// Scaled domains avoid overflowing with very large finite source values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartScale {
    pub unit: f64,
    pub min: f64,
    pub max: f64,
}
impl ChartScale {
    pub fn from_values(values: impl Iterator<Item = f64> + Clone) -> Option<Self> {
        let unit = values
            .clone()
            .try_fold(1_f64, |main, v| v.is_finite().then(|| main.max(v.abs())))?;
        let (mut min, mut max) = (0_f64, 0_f64);
        let mut seen = false;
        for v in values {
            min = min.min(v / unit);
            max = max.max(v / unit);
            seen = true;
        }
        if !seen {
            return None;
        }
        if min == max {
            max = 1.;
        }
        Some(Self { unit, min, max })
    }
    pub fn at(self, value: f64) -> f64 {
        (value / self.unit - self.min) / (self.max - self.min)
    }
}
impl ChartData {
    pub fn combo_scales(&self) -> Option<(ChartScale, ChartScale)> {
        if self.series.len() < 2 {
            return None;
        }
        let first = self.series.first()?.values.iter().flatten().copied();
        let secondary = self.series[1..]
            .iter()
            .flat_map(|s| s.values.iter().flatten())
            .copied();
        Some((
            ChartScale::from_values(first)?,
            ChartScale::from_values(secondary)?,
        ))
    }
    pub fn linear_trend(&self, index: usize) -> Option<[f64; 2]> {
        let values = &self.series.get(index)?.values;
        let n = values.len();
        if !(2..=2048).contains(&n) {
            return None;
        }
        let unit = values
            .iter()
            .flatten()
            .try_fold(1_f64, |m, v| v.is_finite().then(|| m.max(v.abs())))?;
        let points = values
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.map(|v| (i as f64 / (n - 1) as f64, v / unit)));
        let (mut count, mut sx, mut sy) = (0usize, 0., 0.);
        for (x, y) in points.clone() {
            count += 1;
            sx += x;
            sy += y;
        }
        if count < 2 {
            return None;
        }
        let mx = sx / count as f64;
        let my = sy / count as f64;
        let (mut cov, mut variance) = (0., 0.);
        for (x, y) in points {
            cov += (x - mx) * (y - my);
            variance += (x - mx) * (x - mx);
        }
        if variance == 0. {
            return None;
        }
        let slope = cov / variance;
        let start = (my - slope * mx) * unit;
        let end = (my + slope * (1. - mx)) * unit;
        (start.is_finite() && end.is_finite()).then_some([start, end])
    }
    /// Square-root bucket count, capped at 16. Gaps and text are ignored;
    /// the final bucket includes the maximum. Constant data uses one bucket.
    pub fn histogram(&self) -> Option<Self> {
        let source = self.series.first()?;
        let values = source.values.iter().flatten().copied().collect::<Vec<_>>();
        if values.is_empty() || values.len() > 2048 || values.iter().any(|x| !x.is_finite()) {
            return None;
        }
        let unit = values.iter().fold(1_f64, |m, v| m.max(v.abs()));
        let min = values.iter().fold(f64::INFINITY, |m, v| m.min(v / unit));
        let max = values
            .iter()
            .fold(f64::NEG_INFINITY, |m, v| m.max(v / unit));
        let bins = if min == max {
            1
        } else {
            (values.len() as f64).sqrt().ceil().clamp(1., 16.) as usize
        };
        let mut counts = vec![0_f64; bins];
        for v in values {
            let i = if bins == 1 {
                0
            } else {
                (((v / unit - min) / (max - min) * bins as f64).floor() as usize).min(bins - 1)
            };
            counts[i] += 1.;
        }
        let label = |i: usize| {
            let a = (min + (max - min) * (i as f64 / bins as f64)) * unit;
            let b = (min + (max - min) * ((i + 1) as f64 / bins as f64)) * unit;
            if min == max {
                format!("{a:.5e}")
            } else {
                format!("{a:.5e} – {b:.5e}")
            }
        };
        Some(Self {
            labels: (0..bins).map(label).collect(),
            x: vec![None; bins],
            series: vec![ChartSeries {
                name: "Frequency".into(),
                values: counts.into_iter().map(Some).collect(),
            }],
        })
    }
}
