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
        let address = Address::new(row, col)?.to_string();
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
