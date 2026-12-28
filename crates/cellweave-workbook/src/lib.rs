//! Portable workbook interchange (v1 single sheet, v2 named worksheets).
use cellweave_core::{Address, Sheet, SheetId, Workbook};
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
    Sheet,
}
impl fmt::Display for WorkbookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "Workbook exceeds size or cell limits",
            Self::Format => "Invalid workbook JSON",
            Self::Version => "Unsupported workbook version",
            Self::Address => "Invalid cell address",
            Self::Duplicate => "Duplicate cell address",
            Self::Sheet => "Invalid worksheet metadata",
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
    decode_cells(source.cells)
}
fn decode_cells(cells: Vec<(String, String)>) -> Result<Sheet, WorkbookError> {
    if cells.len() > 100_000 {
        return Err(WorkbookError::Limit);
    }
    let mut sheet = Sheet::default();
    let mut seen = BTreeSet::new();
    for (key, value) in cells {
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V2Input {
    version: u32,
    #[serde(default)]
    title: Option<String>,
    sheets: Vec<V2SheetInput>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V2SheetInput {
    id: SheetId,
    name: String,
    cells: Vec<(String, String)>,
}
#[derive(Serialize)]
struct V2Output<'a> {
    version: u32,
    title: &'static str,
    sheets: Vec<V2SheetOutput<'a>>,
}
#[derive(Serialize)]
struct V2SheetOutput<'a> {
    id: SheetId,
    name: &'a str,
    cells: Vec<(String, &'a str)>,
}
#[derive(Deserialize)]
struct Version {
    version: u32,
}
/// Parse fully before a host replaces its active workbook. Never silently discard
/// worksheets when opening a newer document in a legacy single-sheet client.
pub fn decode_workbook(json: &str) -> Result<Workbook, WorkbookError> {
    if json.len() > MAX_WORKBOOK_BYTES {
        return Err(WorkbookError::Limit);
    }
    let header: Version = serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
    match header.version {
        1 => decode(json).map(Workbook::from_sheet),
        2 => {
            let document: V2Input =
                serde_json::from_str(json).map_err(|_| WorkbookError::Format)?;
            debug_assert_eq!(document.version, 2);
            let _ = document.title;
            if document.sheets.is_empty() || document.sheets.len() > cellweave_core::MAX_SHEETS {
                return Err(WorkbookError::Limit);
            }
            let sheets = document
                .sheets
                .into_iter()
                .map(|s| Ok((s.id, s.name, decode_cells(s.cells)?)))
                .collect::<Result<Vec<_>, WorkbookError>>()?;
            Workbook::from_sheets(sheets).map_err(|e| match e {
                cellweave_core::WorkbookEditError::Limit => WorkbookError::Limit,
                _ => WorkbookError::Sheet,
            })
        }
        _ => Err(WorkbookError::Version),
    }
}
pub fn encode_workbook(book: &Workbook) -> Result<String, WorkbookError> {
    let out = serde_json::to_string(&V2Output {
        version: 2,
        title: "Workbook",
        sheets: book
            .sheets()
            .map(|(id, name, sheet)| V2SheetOutput {
                id,
                name,
                cells: sheet.cells().map(|(a, v)| (a.to_string(), v)).collect(),
            })
            .collect(),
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

#[cfg(test)]
mod v2_tests {
    use super::*;
    #[test]
    fn migration_and_roundtrip() {
        let mut book = decode_workbook(include_str!("../../../fixtures/v1-workbook.json")).unwrap();
        let first = book.first_sheet();
        let data = book.add_sheet("Sales data").unwrap();
        let a = Address::parse("A1").unwrap();
        book.set(data, a, "7").unwrap();
        book.set(first, a, "='Sales data'!A1*3").unwrap();
        let raw = encode_workbook(&book).unwrap();
        assert!(decode(&raw).is_err());
        let copy = decode_workbook(&raw).unwrap();
        assert_eq!(copy.value(first, a).to_string(), "21");
        assert_eq!(copy.input(first, a), "='Sales data'!A1*3");
        assert_eq!(
            copy.sheets().map(|(id, n, _)| (id, n)).collect::<Vec<_>>(),
            vec![(first, "Sheet1"), (data, "Sales data")]
        );
        assert!(!copy.can_undo());
        assert_eq!(encode_workbook(&copy).unwrap(), raw);
    }
    #[test]
    fn reject_corrupt_v2() {
        for raw in [
            r#"{"version":2,"sheets":[]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[]},{"id":1,"name":"B","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[]},{"id":2,"name":"a","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"","cells":[]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[["A1","1"],["a01","2"]]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[["A0","1"]]}]}"#,
            r#"{"version":2,"sheets":[{"id":1,"name":"A","cells":[],"unknown":1}]}"#,
            r#"{"version":3,"sheets":[]}"#,
            "{}",
        ] {
            assert!(decode_workbook(raw).is_err(), "{raw}");
        }
        assert!(decode_workbook(&" ".repeat(MAX_WORKBOOK_BYTES + 1)).is_err());
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;
    #[test]
    fn expanded_json_and_sheet_count_limits() {
        let mut sheet = Sheet::default();
        for row in 0..64 {
            sheet
                .set(Address::new(row, 0).unwrap(), &"\0".repeat(16384))
                .unwrap();
        }
        let book =
            Workbook::from_sheets(vec![(1, "A".into(), sheet.clone()), (2, "B".into(), sheet)])
                .unwrap();
        assert_eq!(encode_workbook(&book), Err(WorkbookError::Limit));
        let raw = format!(
            "{{\"version\":2,\"sheets\":[{}]}}",
            (0..33)
                .map(|i| format!("{{\"id\":{},\"name\":\"S{}\",\"cells\":[]}}", i + 1, i))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(decode_workbook(&raw).err(), Some(WorkbookError::Limit));
        let raw = format!(
            "{{\"version\":1,\"cells\":[{}]}}",
            vec!["[\"A1\",\"x\"]"; 100001].join(",")
        );
        assert_eq!(decode(&raw).err(), Some(WorkbookError::Limit));
    }
}
