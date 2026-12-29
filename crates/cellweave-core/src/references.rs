//! Formula address syntax and relative-reference translation for copy/fill.
use super::Address;

pub(super) struct Reference {
    pub(super) address: Address,
    fixed_col: bool,
    fixed_row: bool,
}

pub(super) fn parse(token: &str) -> Option<Reference> {
    let fixed_col = token.starts_with('$');
    let token = token.strip_prefix('$').unwrap_or(token);
    let split = token.bytes().take_while(u8::is_ascii_alphabetic).count();
    if split == 0 {
        return None;
    }
    let (column, row) = token.split_at(split);
    let fixed_row = row.starts_with('$');
    let row = row.strip_prefix('$').unwrap_or(row);
    if row.is_empty() || !row.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let address = if fixed_col || fixed_row {
        Address::parse(&format!("{column}{row}"))?
    } else {
        Address::parse(token)?
    };
    Some(Reference {
        address,
        fixed_col,
        fixed_row,
    })
}

impl Reference {
    fn translated(&self, rows: i32, cols: i32) -> Option<String> {
        let row = self
            .address
            .row
            .checked_add_signed(if self.fixed_row { 0 } else { rows })?;
        let col = self
            .address
            .col
            .checked_add_signed(if self.fixed_col { 0 } else { cols })?;
        self.render_at(Address::new(row, col)?)
    }
    fn render_at(&self, address: Address) -> Option<String> {
        let address = address.to_string();
        let split = address.bytes().take_while(u8::is_ascii_alphabetic).count();
        Some(format!(
            "{}{}{}{}",
            if self.fixed_col { "$" } else { "" },
            &address[..split],
            if self.fixed_row { "$" } else { "" },
            &address[split..]
        ))
    }
}

/// Translate cell references by an offset, preserving anchors, sheet qualifiers,
/// literal strings, and function names. Out-of-bounds references become #REF!.
pub fn translate_formula(input: &str, rows: i32, cols: i32) -> String {
    if !input.starts_with('=') || (rows == 0 && cols == 0) {
        return input.to_owned();
    }
    let mut rest = input;
    let mut out = String::with_capacity(input.len());
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("#REF!") {
            out.push_str("#REF!");
            rest = after;
            continue;
        }
        let first = rest.chars().next().unwrap();
        if first == '[' {
            let end = bracket_end(rest);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if matches!(first, '\'' | '"') {
            // Quotes are doubled within sheet names and string literals.
            let mut chars = rest[first.len_utf8()..].char_indices().peekable();
            let mut end = rest.len();
            while let Some((i, c)) = chars.next() {
                if c == first {
                    if chars.peek().is_some_and(|(_, next)| *next == first) {
                        chars.next();
                    } else {
                        end = first.len_utf8() + i + c.len_utf8();
                        break;
                    }
                }
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let count = rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'$' | b'_'))
            .count();
        if count == 0 {
            out.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (token, after) = rest.split_at(count);
        if after.trim_start().starts_with(['!', '(']) {
            // Names that look like an address can still name sheets/functions.
            out.push_str(token);
        } else if let Some(reference) = parse(token) {
            out.push_str(
                &reference
                    .translated(rows, cols)
                    .unwrap_or_else(|| "#REF!".to_owned()),
            );
        } else {
            out.push_str(token);
        }
        rest = after;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjusts_only_unanchored_components() {
        assert_eq!(
            translate_formula("=$A$1+A$1+$A1+B2", 2, 3),
            "=$A$1+D$1+$A3+E4"
        );
        assert_eq!(
            translate_formula("=A1+$A1+A$1", -1, -1),
            "=#REF!+#REF!+#REF!"
        );
        assert_eq!(translate_formula("=XFD1048576", 1, 0), "=#REF!");
        assert_eq!(translate_formula("=XFD1048576", 0, 1), "=#REF!");
        assert_eq!(
            translate_formula("=SUM(A1:'Q1'!B2)+Q1!C3+LOG10(A2)", 1, 1),
            "=SUM(B2:'Q1'!C3)+Q1!D4+LOG10(B3)"
        );
        assert_eq!(
            translate_formula("=IF(A1,\"A1\" , 'O''Brien 2'!B2)", 1, 1),
            "=IF(B2,\"A1\" , 'O''Brien 2'!C3)"
        );
        assert_eq!(
            translate_formula("=IF(A1,\"a\"\"B2\",#REF!)", 1, 1),
            "=IF(B2,\"a\"\"B2\",#REF!)"
        );
        assert_eq!(translate_formula("=A1+\"unclosed", 1, 1), "=B2+\"unclosed");
        assert_eq!(translate_formula("=A1+1", 0, 0), "=A1+1");
        assert_eq!(translate_formula("hello A1", 1, 1), "hello A1");
        assert_eq!(
            translate_formula("=A$$1+#REF!+1.25", 1, 1),
            "=A$$1+#REF!+1.25"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

impl Axis {
    pub(super) fn limit(self) -> u32 {
        match self {
            Self::Row => super::ROWS,
            Self::Column => super::COLS,
        }
    }
    pub(super) fn index(self, a: Address) -> u32 {
        match self {
            Self::Row => a.row,
            Self::Column => a.col,
        }
    }
    pub(super) fn with_index(self, a: Address, index: u32) -> Option<Address> {
        match self {
            Self::Row => Address::new(index, a.col),
            Self::Column => Address::new(a.row, index),
        }
    }
}

/// Structural edits move absolute and relative references alike. Ranges shrink
/// when a deleted axis intersects an endpoint, and expand across insertions.
pub(super) struct AxisEdit {
    pub axis: Axis,
    pub index: u32,
    pub insert: bool,
}
impl AxisEdit {
    pub fn move_address(&self, a: Address) -> Option<Address> {
        let i = self.axis.index(a);
        if !self.insert && i == self.index {
            return None;
        }
        let next = if i < self.index {
            i
        } else if self.insert {
            i + 1
        } else {
            i - 1
        };
        self.axis.with_index(a, next)
    }
    pub(super) fn endpoint(&self, address: Address, opposite: Address) -> Option<Address> {
        if self.insert || self.axis.index(address) != self.index {
            return self.move_address(address);
        }
        let other = self.axis.index(opposite);
        if other == self.index {
            return None;
        }
        let index = if other > self.index {
            self.index
        } else {
            self.index - 1
        };
        self.axis.with_index(address, index)
    }
}
struct Span {
    name: Option<String>,
    reference: Reference,
    address_start: usize,
    end: usize,
}
fn word_len(input: &str) -> usize {
    input
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'$' | b'_'))
        .count()
}
pub(super) fn bracket_end(input: &str) -> usize {
    let mut depth = 0;
    for (i, c) in input.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    input.len()
}
pub(super) fn quoted_end(input: &str, quote: char) -> Option<usize> {
    let mut chars = input[1..].char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == quote {
            if chars.peek().is_some_and(|(_, next)| *next == quote) {
                chars.next();
            } else {
                return Some(i + 2);
            }
        }
    }
    None
}
fn span(input: &str) -> Option<Span> {
    let trimmed = input.trim_start();
    let n = if trimmed.starts_with('\'') {
        quoted_end(trimmed, '\'')?
    } else {
        word_len(trimmed)
    };
    if n == 0 {
        return None;
    }
    let token = &trimmed[..n];
    let remainder = trimmed[n..].trim_start();
    let (name, address) = if let Some(after) = remainder.strip_prefix('!') {
        let name = if token.starts_with('\'') {
            token[1..token.len() - 1].replace("''", "'")
        } else {
            token.to_owned()
        };
        (Some(name), after.trim_start())
    } else {
        if remainder.starts_with('(') {
            return None;
        }
        (None, trimmed)
    };
    let n = word_len(address);
    let reference = parse(&address[..n])?;
    let start = input.len() - address.len();
    Some(Span {
        name,
        reference,
        address_start: start,
        end: start + n,
    })
}
fn moved_text(input: &str, s: &Span, address: Address) -> String {
    if address == s.reference.address {
        return input[..s.end].to_owned();
    }
    format!(
        "{}{}",
        &input[..s.address_start],
        s.reference.render_at(address).expect("valid reference")
    )
}
fn effective_name<'a>(explicit: Option<&'a str>, default: &'a str) -> &'a str {
    explicit.unwrap_or(default)
}
pub(super) fn rewrite_axis(input: &str, local: &str, target: &str, edit: &AxisEdit) -> String {
    if !input.starts_with('=') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("#REF!") {
            out.push_str("#REF!");
            rest = after;
            continue;
        }
        let first = rest.chars().next().unwrap();
        if first == '[' {
            let end = bracket_end(rest);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        // Preserve string literals; qualified single quotes are parsed by span.
        if first == '"' {
            let end = quoted_end(rest, '"').unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if let Some(a) = span(rest) {
            let first_name = effective_name(a.name.as_deref(), local);
            let remainder = &rest[a.end..];
            if let Some(after) = remainder.trim_start().strip_prefix(':')
                && let Some(b) = span(after)
            {
                let end = rest.len() - after.len() + b.end;
                let second_name = effective_name(b.name.as_deref(), first_name);
                if first_name.eq_ignore_ascii_case(target)
                    && second_name.eq_ignore_ascii_case(target)
                {
                    match (
                        edit.endpoint(a.reference.address, b.reference.address),
                        edit.endpoint(b.reference.address, a.reference.address),
                    ) {
                        (Some(x), Some(y)) => {
                            out.push_str(&moved_text(rest, &a, x));
                            out.push_str(&rest[a.end..rest.len() - after.len()]);
                            out.push_str(&moved_text(after, &b, y));
                        }
                        _ => out.push_str("#REF!"),
                    }
                } else {
                    out.push_str(&rest[..end]);
                }
                rest = &rest[end..];
                continue;
            }
            if first_name.eq_ignore_ascii_case(target) {
                if let Some(addr) = edit.move_address(a.reference.address) {
                    out.push_str(&moved_text(rest, &a, addr));
                } else {
                    out.push_str("#REF!");
                }
            } else {
                out.push_str(&rest[..a.end]);
            }
            rest = remainder;
            continue;
        }
        let skip = if first == '\'' {
            quoted_end(rest, '\'').unwrap_or(rest.len())
        } else {
            word_len(rest).max(first.len_utf8())
        };
        out.push_str(&rest[..skip]);
        rest = &rest[skip..];
    }
    out
}

#[cfg(test)]
mod structural_tests {
    use super::*;
    #[test]
    fn structural_rewrites_preserve_unrelated_tokens_and_quotes() {
        let edit = AxisEdit {
            axis: Axis::Row,
            index: 0,
            insert: true,
        };
        assert_eq!(
            rewrite_axis(
                "=IF(A1,\"Sheet1!A1\", LOG10(A1))+SUM(Other!A1:A2)+SUM(Sheet1!A1:Other!A2)",
                "Sheet1",
                "Sheet1",
                &edit
            ),
            "=IF(A2,\"Sheet1!A1\", LOG10(A2))+SUM(Other!A1:A2)+SUM(Sheet1!A1:Other!A2)"
        );
        assert_eq!(
            rewrite_axis(
                "='O''Brien'!A1 + A1 + #REF! + SUM(A1:A0)",
                "Sheet1",
                "Sheet1",
                &edit
            ),
            "='O''Brien'!A1 + A2 + #REF! + SUM(A2:A0)"
        );
        assert_eq!(
            rewrite_axis("=A1+\"unclosed", "Sheet1", "Sheet1", &edit),
            "=A2+\"unclosed"
        );
        assert_eq!(
            rewrite_axis("=A1+'unclosed", "Sheet1", "Sheet1", &edit),
            "=A2+'unclosed"
        );
        assert_eq!(
            rewrite_axis("=A1+\"a\"\"B1\"", "Sheet1", "Sheet1", &edit),
            "=A2+\"a\"\"B1\""
        );
        assert_eq!(
            rewrite_axis("=SUM(A1048576:A1048576)", "Sheet1", "Sheet1", &edit),
            "=SUM(#REF!)"
        );
        assert_eq!(
            rewrite_axis("=SUM( A1 : A2 ) + A1", "Sheet1", "Sheet1", &edit),
            "=SUM( A2 : A3 ) + A2"
        );
    }
}

/// Normalized inclusive worksheet rectangle; never allocates its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRange {
    first: Address,
    last: Address,
}
impl CellRange {
    pub fn new(a: Address, b: Address) -> Self {
        Self {
            first: Address {
                row: a.row.min(b.row),
                col: a.col.min(b.col),
            },
            last: Address {
                row: a.row.max(b.row),
                col: a.col.max(b.col),
            },
        }
    }
    pub fn first(self) -> Address {
        self.first
    }
    pub fn last(self) -> Address {
        self.last
    }
    pub fn area(self) -> u64 {
        u64::from(self.last.row - self.first.row + 1)
            * u64::from(self.last.col - self.first.col + 1)
    }
    pub fn contains(self, a: Address) -> bool {
        a.row >= self.first.row
            && a.row <= self.last.row
            && a.col >= self.first.col
            && a.col <= self.last.col
    }
    pub fn contains_range(self, other: Self) -> bool {
        self.contains(other.first) && self.contains(other.last)
    }
    pub fn intersects(self, other: Self) -> bool {
        self.first.row <= other.last.row
            && self.last.row >= other.first.row
            && self.first.col <= other.last.col
            && self.last.col >= other.first.col
    }
    pub fn at(self, target: Address) -> Option<Self> {
        // Both axes are bounded by address validation; checked arithmetic isn't
        // needed for adding two indices below the worksheet limits.
        Some(Self::new(
            target,
            Address::new(
                target.row + self.last.row - self.first.row,
                target.col + self.last.col - self.first.col,
            )?,
        ))
    }
    pub(super) fn translate(self, a: Address, target: Address) -> Address {
        debug_assert!(self.contains(a));
        Address {
            row: target.row + a.row - self.first.row,
            col: target.col + a.col - self.first.col,
        }
    }
    pub(super) fn shifted(self, edit: &AxisEdit) -> Option<Self> {
        Some(Self::new(
            edit.endpoint(self.first, self.last)?,
            edit.endpoint(self.last, self.first)?,
        ))
    }
}

pub(super) struct MoveEdit<'a> {
    pub source: CellRange,
    pub source_name: &'a str,
    pub target: Address,
    pub target_name: &'a str,
}
impl MoveEdit<'_> {
    fn moved(&self, name: &str, address: Address) -> bool {
        name.eq_ignore_ascii_case(self.source_name) && self.source.contains(address)
    }
    fn destination<'a>(&'a self, name: &'a str, address: Address) -> (&'a str, Address) {
        if self.moved(name, address) {
            (
                self.target_name,
                self.source.translate(address, self.target),
            )
        } else {
            (name, address)
        }
    }
}
fn move_text(
    input: &str,
    span: &Span,
    old: &str,
    new: &str,
    address: Address,
    local: &str,
) -> String {
    // Reuse the supplied qualification and spelling where it remains valid;
    // otherwise a quoted sheet name is unambiguous even for spaces/apostrophes.
    let same = old.eq_ignore_ascii_case(new);
    if same && (span.name.is_some() || new.eq_ignore_ascii_case(local)) {
        return moved_text(input, span, address);
    }
    let leading = input.len() - input.trim_start().len();
    let qualifier = if new.eq_ignore_ascii_case(local) {
        String::new()
    } else {
        format!("'{}'!", new.replace('\'', "''"))
    };
    format!(
        "{}{}{}",
        &input[..leading],
        qualifier,
        span.reference
            .render_at(address)
            .expect("valid moved address")
    )
}

/// Retarget a moved block's external dependents and preserve its own
/// references to unmoved cells. Partially intersecting reference rectangles
/// would require disjoint union semantics; reject the transaction instead.
pub(super) fn rewrite_move(
    input: &str,
    old_local: &str,
    new_local: &str,
    edit: &MoveEdit<'_>,
) -> Result<String, super::WorkbookEditError> {
    if !input.starts_with('=') {
        return Ok(input.to_owned());
    }
    let mut rest = input;
    let mut out = String::with_capacity(input.len());
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("#REF!") {
            out.push_str("#REF!");
            rest = after;
            continue;
        }
        let first = rest.chars().next().unwrap();
        if first == '[' {
            let end = bracket_end(rest);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if first == '"' {
            let end = quoted_end(rest, '"').unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if let Some(a) = span(rest) {
            let name = effective_name(a.name.as_deref(), old_local);
            let remainder = &rest[a.end..];
            if let Some(after) = remainder.trim_start().strip_prefix(':')
                && let Some(b) = span(after)
            {
                let second = effective_name(b.name.as_deref(), name);
                let end = rest.len() - after.len() + b.end;
                if !name.eq_ignore_ascii_case(second) {
                    out.push_str(&rest[..end]);
                    rest = &rest[end..];
                    continue;
                }
                let rectangle = CellRange::new(a.reference.address, b.reference.address);
                if name.eq_ignore_ascii_case(edit.source_name)
                    && rectangle.intersects(edit.source)
                    && !edit.source.contains_range(rectangle)
                {
                    return Err(super::WorkbookEditError::PartialReference);
                }
                let (new_name, x) = edit.destination(name, a.reference.address);
                let (_, y) = edit.destination(second, b.reference.address);
                out.push_str(&move_text(rest, &a, name, new_name, x, new_local));
                out.push_str(&rest[a.end..rest.len() - after.len()]);
                // The second address inherits the first qualifier.
                out.push_str(&move_text(after, &b, second, new_name, y, new_name));
                rest = &rest[end..];
                continue;
            }
            let (new_name, address) = edit.destination(name, a.reference.address);
            out.push_str(&move_text(rest, &a, name, new_name, address, new_local));
            rest = remainder;
            continue;
        }
        let skip = if first == '\'' {
            quoted_end(rest, '\'').unwrap_or(rest.len())
        } else {
            word_len(rest).max(first.len_utf8())
        };
        out.push_str(&rest[..skip]);
        rest = &rest[skip..];
    }
    Ok(out)
}

#[cfg(test)]
mod move_tests {
    use super::*;
    #[test]
    fn moved_formula_scanner_preserves_text_invalid_refs_and_unrelated_ranges() {
        let a = |text| Address::parse(text).unwrap();
        let edit = MoveEdit {
            source: CellRange::new(a("C3"), a("D4")),
            source_name: "Origin",
            target: a("F1"),
            target_name: "Destination",
        };
        assert_eq!(
            rewrite_move("literal", "Origin", "Destination", &edit).unwrap(),
            "literal"
        );
        assert_eq!(
            rewrite_move(
                "=IF(C3,\"C3\",#REF!)+SUM(Origin!A1:B2)+SUM(Origin!A1:Other!B2)+SUM(C3:C0)",
                "Origin",
                "Origin",
                &edit
            )
            .unwrap(),
            "=IF('Destination'!F1,\"C3\",#REF!)+SUM(Origin!A1:B2)+SUM(Origin!A1:Other!B2)+SUM('Destination'!F1:C0)"
        );
        assert_eq!(
            rewrite_move(
                "=SUM( X1 : X2 )+C3+'Origin'!$D$4+Z1",
                "Origin",
                "Destination",
                &edit
            )
            .unwrap(),
            "=SUM( 'Origin'!X1 : X2 )+F1+$G$2+'Origin'!Z1"
        );
        assert_eq!(
            rewrite_move("=C3+\"unfinished", "Origin", "Origin", &edit).unwrap(),
            "='Destination'!F1+\"unfinished"
        );
        assert_eq!(
            rewrite_move("=C3+'unfinished", "Origin", "Origin", &edit).unwrap(),
            "='Destination'!F1+'unfinished"
        );
        assert_eq!(
            rewrite_move("=SUM(A3:C3)", "Origin", "Origin", &edit),
            Err(super::super::WorkbookEditError::PartialReference)
        );
        assert!(!CellRange::new(a("D1"), a("E2")).intersects(CellRange::new(a("A1"), a("B2"))));
    }
}

/// A lexical reference in an editor formula (UTF-8 byte span and target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaReference {
    pub start: usize,
    pub end: usize,
    pub sheet: super::SheetId,
    pub range: CellRange,
}

/// Collect bounded lexical references without expanding rectangles into cells.
pub(super) fn formula_references(
    eval: &mut super::Evaluation<'_>,
    scope: super::SheetId,
    origin: Address,
    input: &str,
) -> Result<Vec<FormulaReference>, super::CellError> {
    let mut result = Vec::new();
    let Some(mut rest) = input.strip_prefix('=') else {
        return Ok(result);
    };
    eval.charge(rest.len())?;
    while !rest.is_empty() {
        let stripped = rest.trim_start();
        if stripped.is_empty() {
            break;
        }
        rest = stripped;
        let start = input.len() - rest.len();
        let ch = rest.chars().next().expect("nonempty");
        if ch == '"' || ch == '[' || rest.starts_with("#REF!") {
            let n = if ch == '"' {
                quoted_end(rest, '"').unwrap_or(rest.len())
            } else if ch == '[' {
                bracket_end(rest)
            } else {
                5
            };
            rest = &rest[n..];
            continue;
        }
        let mut target = None;
        let mut n = 0;
        if let Some(a) = span(rest) {
            let sheet = a
                .name
                .as_deref()
                .map_or(Some(scope), |name| eval.source.resolve(name));
            n = a.end;
            let mut last = a.reference.address;
            let remainder = &rest[n..];
            let mut valid = true;
            if let Some(after) = remainder.trim_start().strip_prefix(':')
                && let Some(b) = span(after)
            {
                valid = b
                    .name
                    .as_deref()
                    .is_none_or(|name| eval.source.resolve(name) == sheet);
                n = rest.len() - after.len() + b.end;
                last = b.reference.address;
            }
            if valid {
                target = sheet.map(|s| (s, CellRange::new(a.reference.address, last)));
            }
            if rest[n..].starts_with('#') {
                n += 1;
            }
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let word = word_len(rest);
            // A function or unresolved sheet identifier is not a defined name.
            if !rest[word..].trim_start().starts_with(['(', '!']) {
                let mut parser = super::Parser {
                    remainder: rest,
                    sheet: scope,
                    origin,
                    locals: None,
                    array_mode: false,
                    ctx: eval,
                };
                match parser.named_prefix() {
                    Ok(Some(found)) => {
                        target = Some(found);
                        n = rest.len() - parser.remainder.len();
                    }
                    Err(super::CellError::Limit) => return Err(super::CellError::Limit),
                    _ => {}
                }
            }
        }
        if let Some((sheet, range)) = target {
            if result.len() >= 256 {
                return Err(super::CellError::Limit);
            }
            result.push(FormulaReference {
                start,
                end: start + n,
                sheet,
                range,
            });
        }
        if n == 0 {
            n = if ch == '\'' {
                quoted_end(rest, '\'').unwrap_or(rest.len())
            } else {
                word_len(rest).max(ch.len_utf8())
            };
        }
        rest = &rest[n..];
    }
    Ok(result)
}
