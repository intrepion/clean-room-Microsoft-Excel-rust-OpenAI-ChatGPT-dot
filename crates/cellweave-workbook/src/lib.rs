//! Portable v1 workbook interchange, compatible with the initial web release.
use cellweave_core::{Address, Sheet};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt};

pub const MAX_WORKBOOK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum WorkbookError {
    Limit,
    Format,
    Version,
    Address,
    Duplicate,
}
impl fmt::Display for WorkbookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "Workbook exceeds size or cell limits",
            Self::Format => "Invalid workbook JSON",
            Self::Version => "Unsupported workbook version",
            Self::Address => "Invalid cell address",
            Self::Duplicate => "Duplicate cell address",
        })
    }
}
impl std::error::Error for WorkbookError {}

#[derive(Deserialize)]
struct Input {
    version: u32,
    cells: Vec<(String, String)>,
}
#[derive(Serialize)]
struct Output<'a> {
    version: u32,
    title: &'static str,
    cells: Vec<(String, &'a str)>,
}

/// Parse a complete independent sheet before replacing any current document.
pub fn decode(json: &str) -> Result<Sheet, WorkbookError> {
    if json.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    let source: Input = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    if source.version != 1 {
        return Err(WorkbookError::Version);
    }
    if source.cells.len() > 100_000 {
        return Err(WorkbookError::Limit);
    }
    let mut sheet = Sheet::default();
    let mut seen = BTreeSet::new();
    for (key, value) in source.cells {
        let letters = key.bytes().take_while(u8::is_ascii_alphabetic).count();
        if !(1..=3).contains(&letters) || !(1..=7).contains(&(key.len() - letters)) {
            return Err(WorkbookError::Address);
        }
        let address = Address::parse(&key).ok_or(WorkbookError::Address)?;
        if !seen.insert(address) {
            return Err(WorkbookError::Duplicate);
        }
        sheet
            .set(address, &value)
            .map_err(|_| WorkbookError::Limit)?;
    }
    Ok(sheet)
}

pub fn encode(sheet: &Sheet) -> Result<String, WorkbookError> {
    let out = serde_json::to_string(&Output {
        version: 1,
        title: "Workbook",
        cells: sheet.cells().map(|(a, v)| (a.to_string(), v)).collect(),
    })
    .map_err(|_| WorkbookError::Format)?;
    if out.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shipped_web_fixture_preserves_inputs() {
        let mut sheet = decode(include_str!("../../../fixtures/v1-workbook.json")).unwrap();
        let a = Address::parse("C1").unwrap();
        assert_eq!(sheet.input(a), "=B1*2");
        assert_eq!(sheet.value(a).to_string(), "12");
        sheet.set(Address::parse("B1").unwrap(), "7").unwrap();
        let reopened = decode(&encode(&sheet).unwrap()).unwrap();
        assert_eq!(reopened.value(a).to_string(), "14");
        assert_eq!(
            reopened.input(Address::parse("XFD1048576").unwrap()),
            "遠い\ncell"
        );
    }
    #[test]
    fn malformed_documents() {
        for (json, expected) in [
            ("{}", WorkbookError::Format),
            (
                r#"{"version":1,"cells":[["A00000001","x"]]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":1,"cells":[["AAAA1","x"]]}"#,
                WorkbookError::Address,
            ),
            (r#"{"version":2,"cells":[]}"#, WorkbookError::Version),
            (
                r#"{"version":1,"cells":[["A0","x"]]}"#,
                WorkbookError::Address,
            ),
            (
                r#"{"version":1,"cells":[["A1","x"],["a01","y"]]}"#,
                WorkbookError::Duplicate,
            ),
        ] {
            assert_eq!(decode(json).err(), Some(expected));
        }
        assert_eq!(
            decode(&" ".repeat(MAX_WORKBOOK_BYTES + 1)).err(),
            Some(WorkbookError::Limit)
        );
        let oversized = format!(
            r#"{{"version":1,"cells":[["A1","{}"]]}}"#,
            "x".repeat(16_385)
        );
        assert_eq!(decode(&oversized).err(), Some(WorkbookError::Limit));
        assert_eq!(
            decode(&encode(&Sheet::default()).unwrap()).unwrap().len(),
            0
        );
    }
}
