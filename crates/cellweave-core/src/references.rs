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
fn quoted_end(input: &str, quote: char) -> Option<usize> {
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
