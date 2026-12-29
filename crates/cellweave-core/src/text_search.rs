//! Text manipulation with Unicode character positions and bounded output/work.
use super::{ArrayValue, CellError, MAX_INPUT, Parser, Value};

fn append(out: &mut String, text: &str) -> Result<(), CellError> {
    if out.len() + text.len() > MAX_INPUT {
        return Err(CellError::Limit);
    }
    out.push_str(text);
    Ok(())
}
#[derive(Clone, Copy, Debug)]
enum Pattern {
    Literal(char),
    Any,
    Star,
}
fn pattern(text: &str, wildcards: bool) -> Vec<Pattern> {
    let mut result = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        result.push(match c {
            '?' if wildcards => Pattern::Any,
            '*' if wildcards => Pattern::Star,
            '~' if wildcards && chars.peek().is_some_and(|c| matches!(c, '?' | '*' | '~')) => {
                Pattern::Literal(chars.next().expect("peeked"))
            }
            c => Pattern::Literal(c),
        });
    }
    result
}

impl Parser<'_, '_, '_> {
    pub(super) fn text_extra(&mut self, name: &str, args: &[&str]) -> Result<Value, CellError> {
        match name {
            "SUBSTITUTE" => {
                if !(3..=4).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let input = self.evaluate_arg(args[0])?.to_string();
                let old = self.evaluate_arg(args[1])?.to_string();
                let replacement = self.evaluate_arg(args[2])?.to_string();
                let occurrence = match args.get(3) {
                    Some(arg) => {
                        let n = self.evaluate_arg(arg)?.number()?.trunc();
                        if n < 1. {
                            return Err(CellError::Value);
                        }
                        Some(n as usize)
                    }
                    None => None,
                };
                self.ctx.charge(input.len())?;
                if old.is_empty() {
                    return Ok(Value::Text(input));
                }
                let mut result = String::new();
                let mut cursor = 0;
                for (i, (offset, matched)) in input.match_indices(&old).enumerate() {
                    append(&mut result, &input[cursor..offset])?;
                    append(
                        &mut result,
                        if occurrence.is_none_or(|n| n == i + 1) {
                            &replacement
                        } else {
                            matched
                        },
                    )?;
                    cursor = offset + matched.len();
                }
                append(&mut result, &input[cursor..])?;
                Ok(Value::Text(result))
            }
            "TEXTJOIN" => {
                if args.len() < 3 {
                    return Err(CellError::Parse);
                }
                let separator = self.evaluate_arg(args[0])?.to_string();
                let ignore_empty = self.evaluate_arg(args[1])?.number()? != 0.;
                let mut result = String::new();
                let mut first = true;
                for arg in &args[2..] {
                    let matrix = ArrayValue::from_value(self.evaluate_array_arg(arg)?);
                    self.ctx.charge(matrix.values().len())?;
                    for value in matrix.values() {
                        if let Value::Error(e) = value {
                            return Err(*e);
                        }
                        let text = value.to_string();
                        if ignore_empty && text.is_empty() {
                            continue;
                        }
                        if !first {
                            append(&mut result, &separator)?;
                        }
                        first = false;
                        append(&mut result, &text)?;
                    }
                }
                Ok(Value::Text(result))
            }
            _ => {
                if !(2..=3).contains(&args.len()) {
                    return Err(CellError::Parse);
                }
                let needle = self.evaluate_arg(args[0])?.to_string();
                let haystack: Vec<char> = self.evaluate_arg(args[1])?.to_string().chars().collect();
                let offset = if let Some(arg) = args.get(2) {
                    self.evaluate_arg(arg)?.number()?.trunc()
                } else {
                    1.
                };
                if offset < 1. || offset > (haystack.len() + 1) as f64 {
                    return Err(CellError::Value);
                }
                let wildcards = name == "SEARCH";
                let pattern = pattern(&needle, wildcards);
                self.ctx.charge(haystack.len() + pattern.len())?;
                for i in (offset as usize - 1)..=haystack.len() {
                    if self.pattern_matches(&pattern, &haystack[i..], wildcards, false)? {
                        return Ok(Value::Number((i + 1) as f64));
                    }
                }
                Err(CellError::Value)
            }
        }
    }
    pub(super) fn wildcard_match(&mut self, query: &str, text: &str) -> Result<bool, CellError> {
        let pattern = pattern(query, true);
        let text: Vec<char> = text.chars().collect();
        self.pattern_matches(&pattern, &text, true, true)
    }
    fn pattern_matches(
        &mut self,
        pattern: &[Pattern],
        text: &[char],
        fold: bool,
        full: bool,
    ) -> Result<bool, CellError> {
        let (mut p, mut i) = (0, 0);
        let mut star = None;
        while p < pattern.len() || (full && i < text.len()) {
            self.ctx.charge(1)?;
            match pattern.get(p).copied() {
                Some(Pattern::Star) => {
                    star = Some((p, i));
                    p += 1;
                }
                Some(Pattern::Any) if i < text.len() => {
                    p += 1;
                    i += 1;
                }
                Some(Pattern::Literal(c))
                    if text.get(i).is_some_and(|&v| {
                        if fold {
                            c.to_lowercase().eq(v.to_lowercase())
                        } else {
                            c == v
                        }
                    }) =>
                {
                    p += 1;
                    i += 1;
                }
                _ => {
                    if let Some((s, consumed)) = star.filter(|&(_, consumed)| consumed < text.len())
                    {
                        i = consumed + 1;
                        star = Some((s, i));
                        p = s + 1;
                    } else {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}
