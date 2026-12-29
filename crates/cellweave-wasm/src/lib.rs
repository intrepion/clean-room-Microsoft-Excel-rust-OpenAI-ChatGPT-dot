//! Narrow, synchronous byte-buffer ABI. The host owns storage and rendering.
use cellweave_core::{Address, Sheet, SheetId, Workbook};
use cellweave_workbook::{MAX_WORKBOOK_BYTES, decode_workbook, encode_workbook};
use std::cell::RefCell;
const LIMIT: usize = MAX_WORKBOOK_BYTES;
struct State {
    book: Workbook,
    active: SheetId,
    input: Vec<u8>,
    output: Vec<u8>,
    goal_preview: Option<cellweave_core::GoalSeekPreview>,
}
impl Default for State {
    fn default() -> Self {
        let book = Workbook::default();
        let active = book.first_sheet();
        Self {
            book,
            active,
            input: Vec::new(),
            output: Vec::new(),
            goal_preview: None,
        }
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

#[unsafe(no_mangle)]
pub extern "C" fn cw_input(len: usize) -> *mut u8 {
    if len > LIMIT {
        return std::ptr::null_mut();
    }
    STATE.with_borrow_mut(|s| {
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_set(row: u32, col: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(a) = Address::new(row, col) else {
            return 0;
        };
        let Ok(input) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(s.book.set(s.active, a, input).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_get(row: u32, col: u32, raw: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output = Address::new(row, col).map_or_else(Vec::new, |a| {
            if raw == 1 {
                s.book.input(s.active, a).as_bytes().to_vec()
            } else if raw == 2 {
                s.book
                    .sheet(s.active)
                    .expect("active sheet")
                    .style(a)
                    .display(&s.book.value(s.active, a))
                    .into_bytes()
            } else {
                s.book.value(s.active, a).to_string().into_bytes()
            }
        });
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_output_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_clear() {
    STATE.with_borrow_mut(|s| {
        s.goal_preview = None;
        s.book = Workbook::default();
        s.active = s.book.first_sheet();
    });
}
fn delimiter(code: u32, text: &str) -> Option<char> {
    if code == 0 {
        Some(cellweave_core::detect_delimiter(text))
    } else {
        char::from_u32(code)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_csv_import() -> u32 {
    cw_delimited_import(',' as u32, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_delimited_import(code: u32, text_only: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(text) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Some(delimiter) = delimiter(code, text) else {
            return 0;
        };
        let Ok(sheet) = Sheet::from_delimited(text, delimiter, text_only != 0) else {
            return 0;
        };
        u32::from(s.book.replace_sheet(s.active, sheet).is_ok())
    })
}
/// Little-endian delimiter, row count, then each row's field count and length-prefixed UTF-8 fields.
#[unsafe(no_mangle)]
pub extern "C" fn cw_delimited_preview(code: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(text) = std::str::from_utf8(&s.input) else {
            return std::ptr::null();
        };
        let Some(delimiter) = delimiter(code, text) else {
            return std::ptr::null();
        };
        let Ok(rows) = cellweave_core::delimited_preview(text, delimiter) else {
            return std::ptr::null();
        };
        s.output
            .extend_from_slice(&(delimiter as u32).to_le_bytes());
        s.output
            .extend_from_slice(&(rows.len() as u32).to_le_bytes());
        for row in rows {
            s.output
                .extend_from_slice(&(row.len() as u32).to_le_bytes());
            for field in row {
                s.output
                    .extend_from_slice(&(field.len() as u32).to_le_bytes());
                s.output.extend_from_slice(field.as_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_csv_export() -> *const u8 {
    STATE.with_borrow_mut(|s| match s.book.to_csv(s.active) {
        Ok(csv) => {
            s.output = csv.into_bytes();
            s.output.as_ptr()
        }
        Err(_) => {
            s.output.clear();
            std::ptr::null()
        }
    })
}
/// Return a sparse, UTF-8 length-delimited record stream (row, col, byte length, bytes).
#[unsafe(no_mangle)]
pub extern "C" fn cw_snapshot() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for (address, input) in s.book.sheet(s.active).expect("active sheet").cells() {
            let name = address.to_string();
            let header = format!("{} {}\n", name, input.len());
            s.output.extend_from_slice(header.as_bytes());
            s.output.extend_from_slice(input.as_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_count() -> u32 {
    STATE.with_borrow(|s| s.book.sheets().count() as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_id(index: u32) -> u32 {
    STATE.with_borrow(|s| {
        s.book
            .sheets()
            .nth(index as usize)
            .map_or(0, |(id, _, _)| id)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_active() -> u32 {
    STATE.with_borrow(|s| s.active)
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_name(id: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output = s
            .book
            .sheets()
            .find(|(key, _, _)| *key == id)
            .map_or_else(Vec::new, |(_, name, _)| name.as_bytes().to_vec());
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_select(id: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.sheet(id).is_none() {
            return 0;
        }
        s.active = id;
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_add() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Ok(id) = s.book.add_sheet(name) else {
            return 0;
        };
        s.active = id;
        id
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_rename() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(s.book.rename_sheet(s.active, name).is_ok())
    })
}
fn refresh_active(s: &mut State) {
    if s.book.sheet(s.active).is_none() {
        s.active = s.book.first_sheet();
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_delete() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.delete_sheet(s.active).is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_sheet_move(index: u32) -> u32 {
    STATE.with_borrow_mut(|s| u32::from(s.book.move_sheet(s.active, index as usize).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_undo() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.undo().is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_redo() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.redo().is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_can_undo() -> u32 {
    STATE.with_borrow(|s| u32::from(s.book.can_undo()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_can_redo() -> u32 {
    STATE.with_borrow(|s| u32::from(s.book.can_redo()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_book_import() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(book) = std::str::from_utf8(&s.input)
            .ok()
            .and_then(|text| decode_workbook(text).ok())
        else {
            return 0;
        };
        s.active = book.first_sheet();
        s.goal_preview = None;
        s.book = book;
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_book_export() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(raw) = encode_workbook(&s.book) else {
            return std::ptr::null();
        };
        s.output = raw.into_bytes();
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input(data: &str) {
        cw_input(data.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(data.as_bytes()));
    }
    fn output() -> String {
        STATE.with_borrow(|s| String::from_utf8(s.output.clone()).unwrap())
    }
    #[test]
    fn host_cycle() {
        cw_clear();
        input("4");
        assert_eq!(cw_set(0, 0), 1);
        input("=A1*3");
        assert_eq!(cw_set(0, 1), 1);
        cw_get(0, 1, 0);
        assert_eq!(output(), "12");
        cw_get(0, 1, 1);
        assert_eq!(output(), "=A1*3");
        cw_snapshot();
        assert_eq!(output(), "A1 1\n4B1 5\n=A1*3");
        assert_eq!(cw_output_len(), output().len());
        assert!(cw_input(LIMIT + 1).is_null());
        assert_eq!(cw_set(u32::MAX, 0), 0);
        cw_clear();
        cw_get(0, 0, 0);
        assert_eq!(output(), "");
    }
    #[test]
    fn invalid_buffers_and_sparse_csv_are_rejected() {
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 255);
        assert_eq!(cw_set(0, 0), 0);
        assert_eq!(cw_csv_import(), 0);
        input("far");
        assert_eq!(cw_set(1048575, 16383), 1);
        assert!(cw_csv_export().is_null());
        cw_get(u32::MAX, 0, 0);
        assert_eq!(cw_output_len(), 0);
    }
    #[test]
    fn csv_roundtrip() {
        input("one,2\r\ntwo,=B1*2\r\n");
        assert_eq!(cw_csv_import(), 1);
        assert!(!cw_csv_export().is_null());
        assert_eq!(output(), "one,2\r\ntwo,4\r\n");
        input("\"bad");
        assert_eq!(cw_csv_import(), 0);
        cw_get(1, 1, 0);
        assert_eq!(output(), "4");
    }
}

#[cfg(test)]
mod workbook_tests {
    use super::*;
    fn input(text: &str) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text.as_bytes()));
    }
    fn out() -> String {
        STATE.with_borrow(|s| String::from_utf8(s.output.clone()).unwrap())
    }
    #[test]
    fn worksheet_abi_and_atomic_import() {
        cw_clear();
        let first = cw_sheet_active();
        assert_eq!(cw_sheet_count(), 1);
        assert_eq!(cw_sheet_id(0), first);
        assert_eq!(cw_sheet_id(99), 0);
        assert_eq!(cw_sheet_select(99), 0);
        assert_eq!(cw_sheet_delete(), 0);
        assert_eq!(cw_undo(), 0);
        assert_eq!(cw_redo(), 0);
        assert_eq!(cw_can_undo(), 0);
        assert_eq!(cw_can_redo(), 0);
        input("Data");
        let id = cw_sheet_add();
        assert_ne!(id, 0);
        assert_eq!(cw_sheet_active(), id);
        assert_eq!(cw_sheet_count(), 2);
        assert_eq!(cw_sheet_add(), 0);
        cw_sheet_name(id);
        assert_eq!(out(), "Data");
        cw_sheet_name(99);
        assert!(out().is_empty());
        input("4");
        assert_eq!(cw_set(0, 0), 1);
        assert_eq!(cw_sheet_select(first), 1);
        input("=Data!A1*3");
        assert_eq!(cw_set(0, 0), 1);
        cw_get(0, 0, 0);
        assert_eq!(out(), "12");
        assert_eq!(cw_sheet_select(id), 1);
        input("New data");
        assert_eq!(cw_sheet_rename(), 1);
        assert_eq!(cw_sheet_move(0), 1);
        assert_eq!(cw_sheet_move(99), 0);
        cw_sheet_select(first);
        cw_get(0, 0, 1);
        assert_eq!(out(), "='New data'!A1*3");
        assert_ne!(cw_book_export(), std::ptr::null());
        let saved = out();
        input("bad");
        assert_eq!(cw_book_import(), 0);
        cw_get(0, 0, 0);
        assert_eq!(out(), "12");
        input(&saved);
        assert_eq!(cw_book_import(), 1);
        assert_eq!(cw_sheet_active(), id);
        assert_eq!(cw_sheet_delete(), 1);
        assert_eq!(cw_sheet_active(), first);
        cw_get(0, 0, 0);
        assert_eq!(out(), "#REF!");
        assert_eq!(cw_can_undo(), 1);
        assert_eq!(cw_undo(), 1);
        assert_eq!(cw_can_redo(), 1);
        cw_get(0, 0, 0);
        assert_eq!(out(), "12");
        assert_eq!(cw_redo(), 1);
        cw_get(0, 0, 0);
        assert_eq!(out(), "#REF!");
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 255);
        assert_eq!(cw_sheet_add(), 0);
        assert_eq!(cw_sheet_rename(), 0);
        input(" ");
        assert_eq!(cw_sheet_rename(), 0);
    }
}

#[cfg(test)]
mod save_limit_test {
    use super::*;
    #[test]
    fn oversized_encoded_workbook_is_not_exported() {
        let mut sheet = Sheet::default();
        for row in 0..64 {
            sheet
                .set(Address::new(row, 0).unwrap(), &"\0".repeat(16384))
                .unwrap();
        }
        STATE.with_borrow_mut(|s| {
            s.book =
                Workbook::from_sheets(vec![(1, "A".into(), sheet.clone()), (2, "B".into(), sheet)])
                    .unwrap();
            s.active = 1;
        });
        assert!(cw_book_export().is_null());
        assert_eq!(cw_output_len(), 0);
    }
}

/// Decode a bounded series of little-endian (row, column, UTF-8 length, bytes)
/// records. The entire input must be valid before the workbook is changed.
fn decode_edits(mut data: &[u8]) -> Option<Vec<(Address, String)>> {
    let mut edits = Vec::new();
    while !data.is_empty() {
        if edits.len() >= cellweave_core::MAX_BOOK_CELLS {
            return None;
        }
        let (header, tail) = data.split_at_checked(12)?;
        let row = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let col = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let len = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        let (text, remaining) = tail.split_at_checked(len)?;
        let address = Address::new(row, col)?;
        edits.push((address, std::str::from_utf8(text).ok()?.to_owned()));
        data = remaining;
    }
    Some(edits)
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_set_many() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(edits) = decode_edits(&s.input) else {
            return 0;
        };
        u32::from(s.book.set_many(s.active, &edits).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_copy_range(r1: u32, c1: u32, r2: u32, c2: u32, r: u32, c: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let (Some(first), Some(last), Some(target)) = (
            Address::new(r1, c1),
            Address::new(r2, c2),
            Address::new(r, c),
        ) else {
            return 0;
        };
        u32::from(
            s.book
                .copy_range(s.active, first, last, s.active, target)
                .is_ok(),
        )
    })
}
#[cfg(test)]
mod range_tests {
    use super::*;
    fn input(records: &[(u32, u32, &[u8])]) {
        let mut bytes = Vec::new();
        for &(r, c, text) in records {
            for n in [r, c, text.len() as u32] {
                bytes.extend_from_slice(&n.to_le_bytes());
            }
            bytes.extend_from_slice(text);
        }
        cw_input(bytes.len());
        STATE.with_borrow_mut(|s| s.input = bytes);
    }
    fn get(r: u32, c: u32, raw: u32) -> String {
        cw_get(r, c, raw);
        STATE.with_borrow(|s| String::from_utf8(s.output.clone()).unwrap())
    }
    #[test]
    fn range_transactions_and_corrupt_buffers() {
        cw_clear();
        input(&[(0, 0, b"3"), (0, 1, b"=A1+$A$1")]);
        assert_eq!(cw_set_many(), 1);
        assert_eq!(get(0, 1, 0), "6");
        assert_eq!(cw_copy_range(0, 0, 0, 1, 1, 0), 1);
        assert_eq!(get(1, 1, 1), "=A2+$A$1");
        assert_eq!(get(1, 1, 0), "6");
        assert_eq!(cw_undo(), 1);
        assert_eq!(get(1, 1, 1), "");
        assert_eq!(cw_redo(), 1);
        for records in [
            vec![(0, 0, b"99".as_slice()), (0, 1, b"\xff".as_slice())],
            vec![(0, 0, b"99"), (u32::MAX, 0, b"bad")],
        ] {
            input(&records);
            assert_eq!(cw_set_many(), 0);
            assert_eq!(get(0, 0, 1), "3");
        }
        input(&[(0, 0, b"long")]);
        STATE.with_borrow_mut(|s| {
            s.input.pop();
        });
        assert_eq!(cw_set_many(), 0);
        cw_input(11);
        assert_eq!(cw_set_many(), 0);
        assert!(decode_edits(&vec![0; 12 * (cellweave_core::MAX_BOOK_CELLS + 1)]).is_none());
        input(&[]);
        assert_eq!(cw_set_many(), 1);
        input(&[(0, 0, &vec![b'x'; 16385])]);
        assert_eq!(cw_set_many(), 0);
        assert_eq!(cw_copy_range(0, 0, u32::MAX, 0, 0, 0), 0);
        assert_eq!(cw_copy_range(0, 0, 1, 1, 1048575, 16383), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_translate(rows: i32, cols: i32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        let Ok(text) = std::str::from_utf8(&s.input) else {
            s.output.clear();
            return std::ptr::null();
        };
        s.output = cellweave_core::translate_formula(text, rows, cols).into_bytes();
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod translation_abi {
    use super::*;
    #[test]
    fn translation_wasm_buffer() {
        let data = b"=A1+$A$1";
        cw_input(data.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(data));
        assert!(!cw_translate(1, 2).is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, b"=C2+$A$1"));
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 255);
        assert!(cw_translate(0, 0).is_null());
        assert_eq!(cw_output_len(), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_edit_axis(axis: u32, index: u32, insert: u32) -> u32 {
    let axis = match axis {
        0 => cellweave_core::Axis::Row,
        1 => cellweave_core::Axis::Column,
        _ => return 0,
    };
    if insert > 1 {
        return 0;
    }
    STATE.with_borrow_mut(|s| {
        u32::from(s.book.edit_axis(s.active, axis, index, insert == 1).is_ok())
    })
}
#[cfg(test)]
mod axis_abi {
    use super::*;
    #[test]
    fn structural_edit_handles_bounds() {
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = b'9');
        assert_eq!(cw_set(0, 0), 1);
        assert_eq!(cw_edit_axis(1, 0, 1), 1);
        assert_eq!(cw_edit_axis(0, 0, 1), 1);
        cw_get(1, 1, 1);
        STATE.with_borrow(|s| assert_eq!(s.output, b"9"));
        assert_eq!(cw_edit_axis(0, 1, 0), 1);
        cw_get(1, 1, 1);
        STATE.with_borrow(|s| assert!(s.output.is_empty()));
        assert_eq!(cw_undo(), 1);
        assert_eq!(cw_edit_axis(2, 0, 1), 0);
        assert_eq!(cw_edit_axis(1, 0, 2), 0);
        assert_eq!(cw_edit_axis(0, u32::MAX, 0), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_style(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(address) = Address::new(row, col) else {
            return std::ptr::null();
        };
        let style = s.book.sheet(s.active).expect("active sheet").style(address);
        for word in style.words() {
            s.output.extend_from_slice(&word.to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_format_range(
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
    field: u32,
    value: u32,
) -> u32 {
    let (Some(first), Some(last)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        u32::from(
            s.book
                .format_range(s.active, first, last, field as usize, value)
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_column_widths() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for (col, width) in s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .column_widths()
        {
            s.output.extend_from_slice(&col.to_le_bytes());
            s.output.extend_from_slice(&u32::from(width).to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_resize_column(column: u32, width: u32) -> u32 {
    let Ok(width) = u16::try_from(width) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| u32::from(s.book.resize_column(s.active, column, width).is_ok()))
}
#[cfg(test)]
mod presentation_abi {
    use super::*;
    #[test]
    fn persistent_styles_and_widths() {
        cw_clear();
        cw_input(2);
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(b"12"));
        assert_eq!(cw_set(0, 0), 1);
        assert_eq!(cw_format_range(0, 0, 0, 1, 6, 2), 1);
        assert_eq!(cw_format_range(0, 0, 0, 1, 8, 1), 1);
        assert_eq!(cw_format_range(0, 0, 0, 1, 8, 3), 0);
        assert_eq!(cw_format_range(0, 0, u32::MAX, 0, 0, 0), 0);
        cw_get(0, 0, 2);
        STATE.with_borrow(|s| assert_eq!(s.output, b"$12.00"));
        cw_get(0, 0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"12"));
        cw_style(0, 1);
        STATE.with_borrow(|s| {
            assert_eq!(s.output.len(), 28);
            assert_eq!(s.output[0], 1);
            assert_eq!(s.output[24], 2);
        });
        assert!(cw_style(u32::MAX, 0).is_null());
        assert_eq!(cw_resize_column(0, 220), 1);
        assert_eq!(cw_resize_column(0, u32::MAX), 0);
        assert_eq!(cw_resize_column(16384, 200), 0);
        cw_column_widths();
        STATE.with_borrow(|s| assert_eq!(s.output, [0, 0, 0, 0, 220, 0, 0, 0]));
        cw_book_export();
        let saved = STATE.with_borrow(|s| s.output.clone());
        cw_clear();
        cw_input(saved.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(&saved));
        assert_eq!(cw_book_import(), 1);
        cw_get(0, 0, 2);
        STATE.with_borrow(|s| assert_eq!(s.output, b"$12.00"));
        cw_column_widths();
        STATE.with_borrow(|s| assert_eq!(s.output, [0, 0, 0, 0, 220, 0, 0, 0]));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_row_heights() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for (row, height) in s.book.sheet(s.active).expect("active sheet").row_heights() {
            s.output.extend_from_slice(&row.to_le_bytes());
            s.output.extend_from_slice(&u32::from(height).to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod row_geometry_abi {
    use super::*;
    #[test]
    fn sparse_wrapping_heights() {
        cw_clear();
        assert_eq!(cw_format_range(0, 0, 0, 0, 8, 8), 1);
        assert_eq!(cw_format_range(0, 1, 0, 1, 2, 32), 1);
        assert_eq!(cw_format_range(1, 0, 1, 0, 2, 24), 1);
        assert_eq!(cw_format_range(1, 0, 1, 0, 8, 8), 1);
        assert_eq!(cw_format_range(1, 1, 1, 1, 8, 8), 1);
        cw_row_heights();
        STATE.with_borrow(|s| {
            assert_eq!(s.output, [0, 0, 0, 0, 62, 0, 0, 0, 1, 0, 0, 0, 92, 0, 0, 0])
        });
    }
}

/// Styled edit records: row, column, UTF-8 length, seven style words, bytes.
/// The full record stream is validated before a single atomic transaction.
#[unsafe(no_mangle)]
pub extern "C" fn cw_set_many_styled() -> u32 {
    STATE.with_borrow_mut(|s| {
        let mut data = s.input.as_slice();
        let (mut edits, mut styles) = (Vec::new(), Vec::new());
        while !data.is_empty() {
            if edits.len() >= cellweave_core::MAX_BOOK_CELLS {
                return 0;
            }
            let Some((header, tail)) = data.split_at_checked(40) else {
                return 0;
            };
            let mut words = [0; 10];
            for (word, bytes) in words.iter_mut().zip(header.as_chunks::<4>().0) {
                *word = u32::from_le_bytes(*bytes);
            }
            let Some(address) = Address::new(words[0], words[1]) else {
                return 0;
            };
            let Some(style) = cellweave_core::CellStyle::from_words(words[3..].try_into().unwrap())
            else {
                return 0;
            };
            let Some((text, rest)) = tail.split_at_checked(words[2] as usize) else {
                return 0;
            };
            let Ok(text) = std::str::from_utf8(text) else {
                return 0;
            };
            edits.push((address, text.to_owned()));
            styles.push((address, style));
            data = rest;
        }
        u32::from(s.book.set_many_styled(s.active, &edits, &styles).is_ok())
    })
}
#[cfg(test)]
mod styled_batch_abi {
    use super::*;
    #[test]
    fn styled_batches_reject_truncation_invalid_style_and_addresses() {
        cw_clear();
        let mut words = [0, 0, 1, 1, 0, 14, 0, 0xffffff, 0, 0];
        let set = |words: [u32; 10], text: &[u8]| {
            let bytes: Vec<_> = words
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .chain(text.iter().copied())
                .collect();
            cw_input(bytes.len());
            STATE.with_borrow_mut(|s| s.input = bytes);
            cw_set_many_styled()
        };
        assert_eq!(set(words, b"8"), 1);
        words[0] = u32::MAX;
        assert_eq!(set(words, b"9"), 0);
        words[0] = 0;
        words[5] = 99;
        assert_eq!(set(words, b"9"), 0);
        words[5] = 14;
        assert_eq!(set(words, b""), 0);
        assert_eq!(set(words, b"\xff"), 0);
        cw_input(39);
        assert_eq!(cw_set_many_styled(), 0);
        cw_input(0);
        assert_eq!(cw_set_many_styled(), 1);
        STATE.with_borrow_mut(|s| {
            s.input = vec![0; 40 * (cellweave_core::MAX_BOOK_CELLS + 1)];
            for header in s.input.as_chunks_mut::<40>().0 {
                header[20] = 14;
            }
        });
        assert_eq!(cw_set_many_styled(), 0);
        cw_get(0, 0, 1);
        STATE.with_borrow(|s| assert_eq!(s.output, b"8"));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_display_style(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(address) = Address::new(row, col) else {
            return std::ptr::null();
        };
        for word in s.book.display_style(s.active, address).words() {
            s.output.extend_from_slice(&word.to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_condition(
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
    comparison: u32,
    threshold: f64,
    background: u32,
) -> u32 {
    let (Some(first), Some(last), Ok(op)) = (
        Address::new(r1, c1),
        Address::new(r2, c2),
        u8::try_from(comparison),
    ) else {
        return 0;
    };
    let Some(rule) = cellweave_core::ConditionalRule::new(first, last, op, threshold, background)
    else {
        return 0;
    };
    STATE.with_borrow_mut(|s| u32::from(s.book.conditional_rule(s.active, rule).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_conditions_clear(r1: u32, c1: u32, r2: u32, c2: u32) -> u32 {
    let (Some(first), Some(last)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| u32::from(s.book.clear_conditions(s.active, first, last).is_ok()))
}
#[cfg(test)]
mod condition_abi {
    use super::*;
    #[test]
    fn conditional_style_uses_calculated_number() {
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = b'5');
        assert_eq!(cw_set(0, 0), 1);
        assert_eq!(cw_condition(0, 0, 0, 0, 0, 4., 0x112233), 1);
        assert_eq!(cw_condition(0, 0, 0, 0, 256, 4., 0), 0);
        assert_eq!(cw_condition(0, 0, 0, 0, 0, f64::NAN, 0), 0);
        assert_eq!(cw_condition(0, 0, u32::MAX, 0, 0, 4., 0), 0);
        cw_display_style(0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output[16..20], [0x33, 0x22, 0x11, 0]));
        assert!(cw_display_style(u32::MAX, 0).is_null());
        assert_eq!(cw_conditions_clear(0, 0, u32::MAX, 0), 0);
        assert_eq!(cw_conditions_clear(0, 0, 0, 0), 1);
        cw_display_style(0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output[16..20], [0, 0, 0, 1]));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_merges() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for range in s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .merged_ranges()
        {
            for n in [
                range.first().row(),
                range.first().col(),
                range.last().row(),
                range.last().col(),
            ] {
                s.output.extend_from_slice(&n.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_merge(r1: u32, c1: u32, r2: u32, c2: u32, merge: u32) -> u32 {
    let (Some(first), Some(last)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
        return 0;
    };
    let range = cellweave_core::CellRange::new(first, last);
    STATE.with_borrow_mut(|s| match merge {
        0 => u32::from(s.book.unmerge(s.active, range).is_ok()),
        1 => u32::from(s.book.merge(s.active, range).is_ok()),
        _ => 0,
    })
}
/// Transfer from an explicitly identified sheet into the active sheet.
/// 1=success, 2=disjoint reference would be required, 3=merge conflict, 0=other rejection.
#[unsafe(no_mangle)]
pub extern "C" fn cw_transfer(
    from: u32,
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
    r: u32,
    c: u32,
    cut: u32,
) -> u32 {
    let (Some(first), Some(last), Some(target)) = (
        Address::new(r1, c1),
        Address::new(r2, c2),
        Address::new(r, c),
    ) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        let result = match cut {
            0 => s.book.copy_range(from, first, last, s.active, target),
            1 => s.book.move_range(
                from,
                cellweave_core::CellRange::new(first, last),
                s.active,
                target,
            ),
            _ => return 0,
        };
        match result {
            Ok(()) => 1,
            Err(cellweave_core::WorkbookEditError::PartialReference) => 2,
            Err(cellweave_core::WorkbookEditError::MergedCells) => 3,
            Err(_) => 0,
        }
    })
}
#[cfg(test)]
mod merge_transfer_abi {
    use super::*;
    #[test]
    fn merges_and_moves_are_bounded_and_report_conflicts() {
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = b'8');
        assert_eq!(cw_set(0, 0), 1);
        assert_eq!(cw_merge(0, 0, 1, 1, 1), 1);
        assert_eq!(cw_merge(0, 0, 1, 1, 2), 0);
        assert_eq!(cw_merge(0, 0, u32::MAX, 1, 1), 0);
        cw_merges();
        STATE.with_borrow(|s| {
            assert_eq!(s.output, [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0])
        });
        let id = cw_sheet_active();
        assert_eq!(cw_transfer(id, 0, 0, 1, 0, 3, 0, 1), 3);
        assert_eq!(cw_transfer(id, 0, 0, 1, 1, 3, 0, 2), 0);
        assert_eq!(cw_transfer(id, 0, 0, u32::MAX, 1, 3, 0, 1), 0);
        assert_eq!(cw_transfer(999, 0, 0, 1, 1, 3, 0, 1), 0);
        assert_eq!(cw_transfer(id, 0, 0, 1, 1, 3, 0, 0), 1);
        assert_eq!(cw_transfer(id, 0, 0, 1, 1, 6, 0, 1), 1);
        cw_get(6, 0, 1);
        STATE.with_borrow(|s| assert_eq!(s.output, b"8"));
        assert_eq!(cw_merge(6, 0, 6, 0, 0), 1);
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = b'4');
        assert_eq!(cw_set(0, 0), 1);
        let formula = b"=SUM(A1:A2)";
        cw_input(formula.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(formula));
        assert_eq!(cw_set(0, 2), 1);
        assert_eq!(cw_transfer(cw_sheet_active(), 0, 0, 0, 0, 3, 0, 1), 2);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_sort(r1: u32, c1: u32, r2: u32, c2: u32, key: u32, descending: u32) -> u32 {
    let (Some(first), Some(last)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
        return 0;
    };
    if descending > 1 {
        return 0;
    }
    STATE.with_borrow_mut(|s| {
        u32::from(
            s.book
                .sort_rows(
                    s.active,
                    cellweave_core::CellRange::new(first, last),
                    key,
                    descending == 1,
                )
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_find(row: u32, col: u32, case_sensitive: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let (Some(a), Ok(query)) = (Address::new(row, col), std::str::from_utf8(&s.input)) else {
            return std::ptr::null();
        };
        let Ok(found) = s.book.find_next(s.active, query, a, case_sensitive != 0) else {
            return std::ptr::null();
        };
        if let Some(a) = found {
            s.output = a.to_string().into_bytes();
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_replace(case_sensitive: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some((query, replacement)) = std::str::from_utf8(&s.input)
            .ok()
            .and_then(|text| text.split_once('\0'))
        else {
            return u32::MAX;
        };
        s.book
            .replace_all(s.active, query, replacement, case_sensitive != 0)
            .map_or(u32::MAX, |n| n as u32)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_find_workbook(row: u32, col: u32, case_sensitive: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let (Some(a), Ok(query)) = (Address::new(row, col), std::str::from_utf8(&s.input)) else {
            return std::ptr::null();
        };
        let Ok(found) = s
            .book
            .find_next_workbook(s.active, query, a, case_sensitive != 0)
        else {
            return std::ptr::null();
        };
        if let Some((sheet, address)) = found {
            s.output = format!("{sheet}\t{address}").into_bytes();
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_replace_workbook(case_sensitive: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some((query, replacement)) = std::str::from_utf8(&s.input)
            .ok()
            .and_then(|text| text.split_once('\0'))
        else {
            return u32::MAX;
        };
        s.book
            .replace_all_workbook(query, replacement, case_sensitive != 0)
            .map_or(u32::MAX, |n| n as u32)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_validation(r1: u32, c1: u32, r2: u32, c2: u32, add: u32) -> u32 {
    let (Some(first), Some(last)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
        return 0;
    };
    let range = cellweave_core::CellRange::new(first, last);
    STATE.with_borrow_mut(|s| {
        if add == 0 {
            return u32::from(s.book.clear_validation(s.active, range).is_ok());
        }
        let Ok(text) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Some(rule) = cellweave_core::ValidationRule::new(
            range,
            text.split('\n').map(str::to_owned).collect(),
        ) else {
            return 0;
        };
        u32::from(s.book.add_validation(s.active, rule).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_validation_choices(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(address) = Address::new(row, col) else {
            return std::ptr::null();
        };
        if let Some(rule) = s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .validation(address)
        {
            s.output = rule.choices().join("\n").into_bytes();
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_filter(r1: u32, c1: u32, r2: u32, c2: u32, key: u32, add: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        if add == 0 {
            return u32::from(s.book.filter(s.active, None).is_ok());
        }
        let (Some(first), Some(last), Ok(query)) = (
            Address::new(r1, c1),
            Address::new(r2, c2),
            std::str::from_utf8(&s.input),
        ) else {
            return 0;
        };
        let Some(rule) = cellweave_core::FilterRule::new(
            cellweave_core::CellRange::new(first, last),
            key,
            query.to_owned(),
        ) else {
            return 0;
        };
        u32::from(s.book.filter(s.active, Some(rule)).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_hidden_rows() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(rows) = s.book.hidden_rows(s.active) else {
            return std::ptr::null();
        };
        for row in rows {
            s.output.extend_from_slice(&row.to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_freeze(rows: u32, cols: u32) -> u32 {
    STATE.with_borrow_mut(|s| u32::from(s.book.freeze(s.active, rows, cols).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_frozen() -> u32 {
    STATE.with_borrow(|s| {
        let (r, c) = s.book.sheet(s.active).expect("active sheet").frozen();
        r << 16 | c
    })
}
#[cfg(test)]
mod data_tools_abi {
    use super::*;
    fn input(text: &[u8]) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    fn out() -> Vec<u8> {
        STATE.with_borrow(|s| s.output.clone())
    }
    #[test]
    fn workbook_find_replace_abi() {
        cw_clear();
        input(b"Cat");
        assert_eq!(cw_set(0, 0), 1);
        input(b"Other");
        let other = cw_sheet_add();
        assert_ne!(other, 0);
        assert_eq!(cw_sheet_active(), other);
        input(b"cat");
        assert_eq!(cw_set(1, 0), 1);
        input(b"cat");
        assert!(!cw_find_workbook(0, 0, 0).is_null());
        assert_eq!(out(), format!("{other}\tA2").as_bytes());
        input(b"CAT");
        assert!(!cw_find_workbook(0, 0, 1).is_null());
        assert!(out().is_empty());
        assert!(cw_find_workbook(u32::MAX, 0, 0).is_null());
        input(b"");
        assert!(cw_find_workbook(0, 0, 0).is_null());
        assert_eq!(cw_replace_workbook(0), u32::MAX);
        input(b"\0x");
        assert_eq!(cw_replace_workbook(1), u32::MAX);
        input(b"cat\0dog");
        assert_eq!(cw_replace_workbook(0), 2);
        cw_get(1, 0, 0);
        assert_eq!(out(), b"dog");
        assert_eq!(cw_undo(), 1);
        cw_get(1, 0, 0);
        assert_eq!(out(), b"cat");
    }
    #[test]
    fn table_tools_and_bad_inputs() {
        cw_clear();
        input(b"Name,Group\nZed,No\nAna,Yes\n");
        assert_eq!(cw_csv_import(), 1);
        assert_eq!(cw_sort(1, 0, 2, 1, 0, 0), 1);
        cw_get(1, 0, 0);
        assert_eq!(out(), b"Ana");
        assert_eq!(cw_sort(1, 0, 2, 1, 0, 2), 0);
        assert_eq!(cw_sort(1, 0, u32::MAX, 1, 0, 0), 0);
        input(b"ana");
        assert!(!cw_find(0, 0, 0).is_null());
        assert_eq!(out(), b"A2");
        assert!(!cw_find(0, 0, 1).is_null());
        assert!(out().is_empty());
        assert!(cw_find(u32::MAX, 0, 0).is_null());
        input(b"");
        assert!(cw_find(0, 0, 0).is_null());
        input(b"\xff");
        assert!(cw_find(0, 0, 0).is_null());
        assert_eq!(cw_replace(0), u32::MAX);
        input(b"Ana\0Ann");
        assert_eq!(cw_replace(1), 1);
        input(b"Yes\nNo");
        assert_eq!(cw_validation(1, 1, 2, 1, 1), 1);
        cw_validation_choices(1, 1);
        assert_eq!(out(), b"Yes\nNo");
        cw_validation_choices(0, 0);
        assert!(out().is_empty());
        assert!(cw_validation_choices(u32::MAX, 0).is_null());
        assert_eq!(cw_validation(1, 1, u32::MAX, 1, 1), 0);
        input(b"\xff");
        assert_eq!(cw_validation(1, 1, 2, 1, 1), 0);
        input(b"");
        assert_eq!(cw_validation(1, 1, 2, 1, 1), 0);
        assert_eq!(cw_validation(1, 1, 2, 1, 0), 1);
        input(b"Yes");
        assert_eq!(cw_filter(0, 0, 2, 1, 1, 1), 1);
        cw_hidden_rows();
        assert_eq!(out(), [2, 0, 0, 0]);
        assert_eq!(cw_filter(0, 0, 2, 1, 9, 1), 0);
        assert_eq!(cw_filter(0, 0, u32::MAX, 1, 1, 1), 0);
        input(b"\xff");
        assert_eq!(cw_filter(0, 0, 2, 1, 1, 1), 0);
        assert_eq!(cw_filter(0, 0, 0, 0, 0, 0), 1);
        cw_hidden_rows();
        assert!(out().is_empty());
        assert_eq!(cw_freeze(2, 1), 1);
        assert_eq!(cw_frozen(), (2 << 16) | 1);
        assert_eq!(cw_freeze(17, 1), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_filter_active() -> u32 {
    STATE.with_borrow(|s| {
        u32::from(
            s.book
                .sheet(s.active)
                .expect("active sheet")
                .filter()
                .is_some(),
        )
    })
}
#[cfg(test)]
mod filter_active_abi {
    use super::*;
    #[test]
    fn filter_active_independent_of_matches() {
        cw_clear();
        assert_eq!(cw_filter_active(), 0);
        cw_input(0);
        assert_eq!(cw_filter(0, 0, 1, 0, 0, 1), 1);
        assert_eq!(cw_filter_active(), 1);
        cw_hidden_rows();
        assert_eq!(cw_output_len(), 0);
        assert_eq!(cw_filter(0, 0, 0, 0, 0, 0), 1);
        assert_eq!(cw_filter_active(), 0);
    }
}

#[cfg(test)]
mod filter_budget_abi {
    use super::*;
    #[test]
    fn later_expensive_formula_pauses_filter_instead_of_returning_wrong_rows() {
        cw_clear();
        cw_input(0);
        assert_eq!(cw_filter(0, 0, 1, 0, 0, 1), 1);
        let f = b"=SUM(A1:XFD1048576)";
        cw_input(f.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(f));
        assert_eq!(cw_set(1, 0), 1);
        assert!(cw_hidden_rows().is_null());
        assert_eq!(cw_output_len(), 0);
        assert_eq!(cw_filter(0, 0, 1, 0, 0, 1), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_chart_count() -> u32 {
    STATE.with_borrow(|s| {
        s.book
            .sheet(s.active)
            .expect("active sheet")
            .charts()
            .count() as u32
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_chart_edit(index: u32, r1: u32, c1: u32, r2: u32, c2: u32, kind: u32) -> u32 {
    let (Some(first), Some(last), Ok(kind)) = (
        Address::new(r1, c1),
        Address::new(r2, c2),
        u8::try_from(kind),
    ) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        let Ok(title) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Some(chart) = cellweave_core::ChartSpec::new(
            cellweave_core::CellRange::new(first, last),
            kind,
            title.to_owned(),
        ) else {
            return 0;
        };
        u32::from(
            s.book
                .edit_chart(s.active, index as usize, Some(chart))
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_chart_remove(index: u32) -> u32 {
    STATE.with_borrow_mut(|s| u32::from(s.book.edit_chart(s.active, index as usize, None).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_chart_snapshot(index: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(snapshot) = cellweave_workbook::chart_snapshot(&s.book, s.active, index as usize)
        else {
            return std::ptr::null();
        };
        s.output = snapshot.into_bytes();
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod chart_snapshot_abi {
    use super::*;
    #[test]
    fn chart_crud_and_invalid_requests() {
        cw_clear();
        assert_eq!(cw_chart_count(), 0);
        assert!(cw_chart_snapshot(0).is_null());
        assert_eq!(cw_chart_remove(0), 0);
        cw_input(6);
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(b"Report"));
        assert_eq!(cw_chart_edit(0, 0, 0, 1, 1, 0), 1);
        assert_eq!(cw_chart_count(), 1);
        assert_eq!(cw_chart_edit(2, 0, 0, 1, 1, 0), 0);
        assert_eq!(cw_chart_edit(0, 0, 0, u32::MAX, 1, 0), 0);
        assert_eq!(cw_chart_edit(0, 0, 0, 1, 1, 256), 0);
        assert_eq!(cw_chart_edit(0, 0, 0, 1, 1, 12), 0);
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 0xff);
        assert_eq!(cw_chart_edit(0, 0, 0, 1, 1, 0), 0);
        assert!(!cw_chart_snapshot(0).is_null());
        STATE.with_borrow(|s| assert!(std::str::from_utf8(&s.output).unwrap().contains("Report")));
        assert_eq!(cw_chart_remove(0), 1);
        assert_eq!(cw_chart_count(), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_xlsx_import() -> u32 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        match cellweave_xlsx::decode_xlsx(&s.input) {
            Ok(book) => {
                s.active = book.first_sheet();
                s.goal_preview = None;
                s.book = book;
                1
            }
            Err(error) => {
                s.output = error.to_string().into_bytes();
                0
            }
        }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_xlsx_export() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        match cellweave_xlsx::encode_xlsx(&s.book) {
            Ok(bytes) => {
                s.output = bytes;
                s.output.as_ptr()
            }
            Err(error) => {
                s.output = error.to_string().into_bytes();
                std::ptr::null()
            }
        }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_xlsx_error() -> *const u8 {
    STATE.with_borrow(|s| s.output.as_ptr())
}
#[cfg(test)]
mod xlsx_abi {
    use super::*;
    #[test]
    fn xlsx_import_is_atomic_export_is_binary() {
        cw_clear();
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = b'7');
        assert_eq!(cw_set(0, 0), 1);
        assert!(!cw_xlsx_export().is_null());
        let bytes = STATE.with_borrow(|s| s.output.clone());
        assert_eq!(&bytes[..2], b"PK");
        cw_clear();
        cw_input(bytes.len());
        STATE.with_borrow_mut(|s| s.input = bytes);
        assert_eq!(cw_xlsx_import(), 1);
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 0);
        assert_eq!(cw_xlsx_import(), 0);
        assert!(!cw_xlsx_error().is_null());
        cw_get(0, 0, 1);
        STATE.with_borrow(|s| assert_eq!(s.output, b"7"));
        cw_format_range(0, 0, 0, 0, 8, 1);
        assert!(!cw_xlsx_export().is_null());
        let styled = STATE.with_borrow(|s| s.output.clone());
        cw_input(styled.len());
        STATE.with_borrow_mut(|s| s.input = styled);
        assert_eq!(cw_xlsx_import(), 1);
        cw_input(3);
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(b"A:B"));
        assert_eq!(cw_sheet_rename(), 1);
        assert!(cw_xlsx_export().is_null());
        STATE.with_borrow(|s| {
            assert!(
                std::str::from_utf8(&s.output)
                    .unwrap()
                    .contains("unsupported")
            )
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_define_name(r1: u32, c1: u32, r2: u32, c2: u32, scope: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let (Some(a), Some(b)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
            return 0;
        };
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(
            s.book
                .define_name(
                    name,
                    (scope != 0).then_some(scope),
                    s.active,
                    cellweave_core::CellRange::new(a, b),
                )
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_remove_name(scope: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(
            s.book
                .remove_name(name, (scope != 0).then_some(scope))
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_names() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for name in s.book.named_ranges() {
            let record = format!(
                "{}\t{}\t{}\t{}\t{}\n",
                name.name,
                name.scope.unwrap_or(0),
                name.sheet,
                name.range.first(),
                name.range.last()
            );
            s.output.extend_from_slice(record.as_bytes());
        }
        s.output.as_ptr()
    })
}

#[cfg(test)]
mod name_tests {
    use super::*;
    fn input(data: &[u8]) {
        cw_input(data.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(data));
    }
    #[test]
    fn name_host_buffers_and_validation() {
        cw_clear();
        input(b"4");
        assert_eq!(cw_set(0, 0), 1);
        input(b"Revenue");
        assert_eq!(cw_define_name(0, 0, 0, 0, 0), 1);
        assert_eq!(cw_define_name(0, 0, 0, 0, 1), 1);
        assert_eq!(cw_define_name(0, 0, 0, 0, 999), 0);
        assert_eq!(cw_define_name(u32::MAX, 0, 0, 0, 0), 0);
        assert_eq!(cw_define_name(0, 0, 0, u32::MAX, 0), 0);
        cw_names();
        STATE.with_borrow(|s| {
            assert_eq!(s.output, b"Revenue\t0\t1\tA1\tA1\nRevenue\t1\t1\tA1\tA1\n")
        });
        input(b"=Revenue*2");
        assert_eq!(cw_set(0, 1), 1);
        cw_get(0, 1, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"8"));
        input(b"Revenue");
        assert_eq!(cw_remove_name(1), 1);
        assert_eq!(cw_remove_name(1), 0);
        assert_eq!(cw_remove_name(0), 1);
        cw_names();
        assert_eq!(cw_output_len(), 0);
        input(&[255]);
        assert_eq!(cw_define_name(0, 0, 0, 0, 0), 0);
        assert_eq!(cw_remove_name(0), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_define_table(r1: u32, c1: u32, r2: u32, c2: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let (Some(a), Some(b)) = (Address::new(r1, c1), Address::new(r2, c2)) else {
            return 0;
        };
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(
            s.book
                .define_table(name, s.active, cellweave_core::CellRange::new(a, b))
                .is_ok(),
        )
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_table_edit(mode: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let result = match mode {
            0 => s.book.remove_table(name),
            1 => s.book.table_totals(name, true),
            2 => s.book.table_totals(name, false),
            3 => s.book.table_add_row(name),
            _ => return 0,
        };
        u32::from(result.is_ok())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_tables() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for t in s.book.tables() {
            let record = format!(
                "{}\t{}\t{}\t{}\t{}\n",
                t.name,
                t.sheet,
                t.range.first(),
                t.range.last(),
                u8::from(t.totals)
            );
            s.output.extend_from_slice(record.as_bytes());
        }
        s.output.as_ptr()
    })
}

#[cfg(test)]
mod table_abi_tests {
    use super::*;
    fn input(text: &[u8]) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    #[test]
    fn tables_through_abi() {
        cw_clear();
        input(b"Amount");
        assert_eq!(cw_set(0, 0), 1);
        input(b"8");
        assert_eq!(cw_set(1, 0), 1);
        input(b"Orders");
        assert_eq!(cw_define_table(0, 0, 1, 0), 1);
        assert_eq!(cw_define_table(0, 0, 1, 0), 0);
        assert_eq!(cw_define_table(u32::MAX, 0, 1, 0), 0);
        assert_eq!(cw_define_table(0, 0, 1, u32::MAX), 0);
        cw_tables();
        STATE.with_borrow_mut(|s| assert_eq!(s.output, b"Orders\t1\tA1\tA2\t0\n"));
        assert_eq!(cw_table_edit(1), 1);
        cw_tables();
        STATE.with_borrow_mut(|s| assert_eq!(s.output, b"Orders\t1\tA1\tA2\t1\n"));
        assert_eq!(cw_table_edit(3), 1);
        assert_eq!(cw_table_edit(2), 1);
        assert_eq!(cw_table_edit(0), 1);
        assert_eq!(cw_table_edit(0), 0);
        assert_eq!(cw_table_edit(4), 0);
        input(&[255]);
        assert_eq!(cw_define_table(0, 0, 1, 0), 0);
        assert_eq!(cw_table_edit(1), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_pivot_define() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(json) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Ok(pivot) = cellweave_workbook::decode_pivot(json) else {
            return 0;
        };
        u32::from(s.book.define_pivot(pivot).is_ok())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_pivots() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output = cellweave_workbook::pivot_list(&s.book).into_bytes();
        s.output.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_pivot_snapshot() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return std::ptr::null();
        };
        let Ok(json) = cellweave_workbook::pivot_snapshot(&s.book, name) else {
            return std::ptr::null();
        };
        s.output = json.into_bytes();
        s.output.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_pivot_action(mode: u32, row: u32, col: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(name) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let result = match mode {
            0 => s.book.remove_pivot(name),
            1 => {
                let Some(target) = Address::new(row, col) else {
                    return 0;
                };
                s.book.materialize_pivot(name, s.active, target)
            }
            _ => return 0,
        };
        u32::from(result.is_ok())
    })
}

#[cfg(test)]
mod pivot_abi_tests {
    use super::*;
    fn input(text: &[u8]) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    #[test]
    fn pivot_host_roundtrip() {
        cw_clear();
        input(b"Region");
        cw_set(0, 0);
        input(b"Amount");
        cw_set(0, 1);
        input(b"East");
        cw_set(1, 0);
        input(b"6");
        cw_set(1, 1);
        input(br#"{"name":"Pivot","sheet":1,"first":"A1","last":"B2","row_group":0,"column_group":null,"value":1,"aggregate":0,"filter":null,"table":null}"#);
        assert_eq!(cw_pivot_define(), 1);
        assert!(!cw_pivots().is_null());
        input(b"Pivot");
        assert!(!cw_pivot_snapshot().is_null());
        STATE.with_borrow(|s| {
            assert!(
                std::str::from_utf8(&s.output)
                    .unwrap()
                    .contains("\"grand_total\":6.0")
            )
        });
        assert_eq!(cw_pivot_action(1, 0, 4), 1);
        assert_eq!(cw_pivot_action(1, 0, 4), 0);
        assert_eq!(cw_pivot_action(1, u32::MAX, 0), 0);
        assert_eq!(cw_pivot_action(2, 0, 0), 0);
        assert_eq!(cw_pivot_action(0, 0, 0), 1);
        assert!(cw_pivot_snapshot().is_null());
        assert_eq!(cw_pivot_action(0, 0, 0), 0);
        input(b"bad");
        assert_eq!(cw_pivot_define(), 0);
        input(&[255]);
        assert_eq!(cw_pivot_define(), 0);
        assert_eq!(cw_pivot_action(0, 0, 0), 0);
        assert!(cw_pivot_snapshot().is_null());
    }
}

/// Packed derived spill ranges, [row, column, rows, columns] little endian.
#[unsafe(no_mangle)]
pub extern "C" fn cw_spill_shapes() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for (address, rows, cols) in s.book.spill_shapes(s.active) {
            for v in [address.row(), address.col(), rows, cols] {
                s.output.extend_from_slice(&v.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod spill_abi_tests {
    use super::*;
    fn input(text: &str) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text.as_bytes()));
    }
    #[test]
    fn spill_shapes_are_derived_and_persist_only_anchor() {
        cw_clear();
        input("=SEQUENCE(2,3)");
        assert_eq!(cw_set(1, 2), 1);
        cw_spill_shapes();
        STATE.with_borrow(|s| {
            assert_eq!(
                s.output
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c))
                    .collect::<Vec<_>>(),
                vec![1, 2, 2, 3]
            )
        });
        cw_get(2, 4, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"6"));
        cw_get(2, 4, 1);
        STATE.with_borrow(|s| assert!(s.output.is_empty()));
        input("literal");
        assert_eq!(cw_set(2, 4), 0);
        cw_book_export();
        let serialized = STATE.with_borrow(|s| String::from_utf8(s.output.clone()).unwrap());
        assert!(!serialized.contains("E3"));
        cw_clear();
        cw_spill_shapes();
        STATE.with_borrow(|s| assert!(s.output.is_empty()));
        input(&serialized);
        assert_eq!(cw_book_import(), 1);
        cw_get(2, 4, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"6"));
    }
}

/// 0 sort (column:descending comma list), 1 duplicate removal (column list),
/// 2 split text (one Unicode delimiter), 3 advanced filter (NUL triples).
/// Returns count/width or 1 on success and u32::MAX on failure.
#[unsafe(no_mangle)]
pub extern "C" fn cw_data_tool(r1: u32, c1: u32, r2: u32, c2: u32, kind: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        fn apply(s: &mut State, r1: u32, c1: u32, r2: u32, c2: u32, kind: u32) -> Option<u32> {
            let range =
                cellweave_core::CellRange::new(Address::new(r1, c1)?, Address::new(r2, c2)?);
            let text = std::str::from_utf8(&s.input).ok()?;
            if text.len() > 131_072 {
                return None;
            }
            match kind {
                0 => {
                    let keys = text
                        .split(',')
                        .map(|k| {
                            let (col, dir) = k.split_once(':')?;
                            Some((
                                col.parse::<u32>().ok()?,
                                match dir {
                                    "0" => false,
                                    "1" => true,
                                    _ => return None,
                                },
                            ))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    s.book.sort_rows_by(s.active, range, &keys).ok()?;
                    Some(1)
                }
                1 => {
                    let keys = text
                        .split(',')
                        .map(str::parse::<u32>)
                        .collect::<Result<Vec<_>, _>>()
                        .ok()?;
                    Some(s.book.remove_duplicates(s.active, range, &keys).ok()? as u32)
                }
                2 => {
                    let mut chars = text.chars();
                    let ch = chars.next()?;
                    if chars.next().is_some() {
                        return None;
                    }
                    Some(s.book.text_to_columns(s.active, range, ch).ok()? as u32)
                }
                3 => {
                    let parts: Vec<_> = text.split('\0').collect();
                    if !parts.len().is_multiple_of(3) {
                        return None;
                    }
                    let clauses = parts
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| Some((c[0].parse().ok()?, c[1].parse().ok()?, c[2].to_owned())))
                        .collect::<Option<Vec<_>>>()?;
                    let rule = cellweave_core::FilterRule::advanced(range, clauses)?;
                    s.book.filter(s.active, Some(rule)).ok()?;
                    Some(1)
                }
                _ => None,
            }
        }
        apply(s, r1, c1, r2, c2, kind).unwrap_or(u32::MAX)
    })
}
#[cfg(test)]
mod data_tool_abi {
    use super::*;
    fn input(text: &[u8]) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    fn set(row: u32, col: u32, text: &str) {
        input(text.as_bytes());
        assert_eq!(cw_set(row, col), 1);
    }
    #[test]
    fn data_tools_and_invalid_requests() {
        cw_clear();
        set(0, 0, "Buyer");
        set(0, 1, "Units");
        set(1, 0, "East");
        set(1, 1, "4");
        set(2, 0, "West");
        set(2, 1, "10");
        set(3, 0, "West");
        set(3, 1, "10");
        input(b"0:1,1:0");
        assert_eq!(cw_data_tool(1, 0, 3, 1, 0), 1);
        cw_get(1, 0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"West"));
        input(b"0,1");
        assert_eq!(cw_data_tool(1, 0, 3, 1, 1), 1);
        input(b"0\x000\x00West\x001\x002\x009");
        assert_eq!(cw_data_tool(0, 0, 3, 1, 3), 1);
        set(0, 3, "a,b");
        input(b",");
        assert_eq!(cw_data_tool(0, 3, 0, 3, 2), 2);
        for (mode, raw) in [
            (0, &b"1"[..]),
            (0, b"q:0"),
            (0, b"1:3"),
            (1, b"x"),
            (2, b""),
            (2, b"ab"),
            (2, b"\xff"),
            (3, b"1\x001"),
            (3, b"x\x000\x00z"),
            (3, b"0\x009\x00bad"),
            (4, b""),
        ] {
            input(raw);
            assert_eq!(cw_data_tool(0, 0, 3, 1, mode), u32::MAX);
        }
        input(b"0");
        assert_eq!(cw_data_tool(u32::MAX, 0, 3, 1, 1), u32::MAX);
        assert_eq!(cw_data_tool(0, 0, u32::MAX, 1, 1), u32::MAX);
        input(&vec![b'a'; 131073]);
        assert_eq!(cw_data_tool(0, 0, 3, 1, 1), u32::MAX);
        input(b"9:0");
        assert_eq!(cw_data_tool(0, 0, 3, 1, 0), u32::MAX);
        input(b"9");
        assert_eq!(cw_data_tool(0, 0, 3, 1, 1), u32::MAX);
        input(b",");
        assert_eq!(cw_data_tool(0, 0, 3, 1, 2), u32::MAX);
        input(b"0\x00x\x00foo");
        assert_eq!(cw_data_tool(0, 0, 3, 1, 3), u32::MAX);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_formula_refs(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let (Some(origin), Ok(formula)) = (Address::new(row, col), std::str::from_utf8(&s.input))
        else {
            return std::ptr::null();
        };
        let Ok(refs) = s.book.formula_references(s.active, origin, formula) else {
            return std::ptr::null();
        };
        for r in refs {
            for n in [
                r.start as u32,
                r.end as u32,
                r.sheet,
                r.range.first().row(),
                r.range.first().col(),
                r.range.last().row(),
                r.range.last().col(),
            ] {
                s.output.extend_from_slice(&n.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_dependents(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(origin) = Address::new(row, col) else {
            return std::ptr::null();
        };
        let Ok(refs) = s.book.formula_dependents(s.active, origin) else {
            return std::ptr::null();
        };
        for (sheet, a) in refs {
            for n in [sheet, a.row(), a.col()] {
                s.output.extend_from_slice(&n.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_formula_steps(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(origin) = Address::new(row, col) else {
            return std::ptr::null();
        };
        let Ok(trace) = s.book.evaluate_formula_steps(s.active, origin) else {
            return std::ptr::null();
        };
        s.output
            .extend_from_slice(&(trace.steps.len() as u32).to_le_bytes());
        s.output
            .extend_from_slice(&u32::from(trace.truncated).to_le_bytes());
        for text in std::iter::once(trace.result).chain(
            trace
                .steps
                .into_iter()
                .flat_map(|step| [step.expression, step.value]),
        ) {
            s.output
                .extend_from_slice(&(text.len() as u32).to_le_bytes());
            s.output.extend_from_slice(text.as_bytes());
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod audit_abi {
    use super::*;
    fn input(raw: &[u8]) {
        cw_input(raw.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(raw));
    }
    #[test]
    fn committed_formula_step_wire() {
        cw_clear();
        assert!(cw_formula_steps(u32::MAX, 0).is_null());
        assert!(cw_formula_steps(0, 0).is_null());
        input(b"=2+3*4");
        assert_eq!(cw_set(0, 0), 1);
        assert!(!cw_formula_steps(0, 0).is_null());
        let bytes = STATE.with_borrow(|s| s.output.clone());
        assert_eq!(&bytes[4..8], &0u32.to_le_bytes());
        assert_eq!(&bytes[8..12], &2u32.to_le_bytes());
        assert_eq!(&bytes[12..14], b"14");
        assert!(bytes.windows(3).any(|w| w == b"3*4"));
    }
    #[test]
    fn lexical_references_and_dependents_wire_records() {
        cw_clear();
        input(b"=A1:B2");
        assert!(!cw_formula_refs(0, 2).is_null());
        assert_eq!(cw_output_len(), 28);
        assert_eq!(cw_set(0, 2), 1);
        assert!(!cw_dependents(0, 0).is_null());
        assert_eq!(cw_output_len(), 12);
        assert!(!cw_dependents(9, 9).is_null());
        assert_eq!(cw_output_len(), 0);
        assert!(cw_dependents(u32::MAX, 0).is_null());
        assert!(cw_formula_refs(0, u32::MAX).is_null());
        input(b"\xff");
        assert!(cw_formula_refs(0, 0).is_null());
        input(&vec![b'a'; 16385]);
        assert!(cw_formula_refs(0, 0).is_null());
        cw_clear();
        for r in 0..257 {
            input(b"=A1");
            assert_eq!(cw_set(r, 1), 1);
        }
        assert!(cw_dependents(0, 0).is_null());
    }
}

fn print_label_hex(text: &str) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for b in text.as_bytes() {
        write!(output, "{b:02x}").expect("string write");
    }
    output
}
fn print_label_decode(hex: &str) -> Option<String> {
    let (pairs, trailing) = hex.as_bytes().as_chunks::<2>();
    if !trailing.is_empty() {
        return None;
    }
    let raw = pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(raw).ok()
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_print_settings() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        let p = s
            .book
            .sheet(s.active)
            .expect("active")
            .print_settings()
            .cloned()
            .unwrap_or_default();
        let area = p
            .area
            .map_or_else(String::new, |r| format!("{}:{}", r.first(), r.last()));
        let list = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        s.output = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            p.paper,
            u8::from(p.landscape),
            u8::from(p.gridlines),
            p.margins.map(|m| m.to_string()).join(","),
            area,
            list(&p.row_breaks),
            list(&p.column_breaks),
            p.scale,
            print_label_hex(&p.header),
            print_label_hex(&p.footer),
            u8::from(p.page_numbers),
            u8::from(p.fit_width),
            p.repeat_rows
                .map_or_else(String::new, |(first, last)| format!("{first}:{last}"))
        )
        .into_bytes();
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_print_configure(mode: u32) -> u32 {
    fn parse(raw: &[u8]) -> Option<cellweave_core::PrintSettings> {
        let text = std::str::from_utf8(raw).ok()?;
        if text.len() > 4096 {
            return None;
        }
        let fields: Vec<_> = text.split('|').collect();
        let fit_width = fields.get(11).copied().unwrap_or("0");
        if fields.len() > 13 {
            return None;
        }
        let (
            paper,
            landscape,
            gridlines,
            margins,
            area,
            rows,
            cols,
            scale,
            header,
            footer,
            page_numbers,
        ) = match &fields[..fields.len().min(11)] {
            [paper, landscape, gridlines, margins, area, rows, cols] => (
                *paper, *landscape, *gridlines, *margins, *area, *rows, *cols, 100, "", "", "0",
            ),
            [
                paper,
                landscape,
                gridlines,
                margins,
                area,
                rows,
                cols,
                scale,
            ] => (
                *paper,
                *landscape,
                *gridlines,
                *margins,
                *area,
                *rows,
                *cols,
                scale.parse().ok()?,
                "",
                "",
                "0",
            ),
            [
                paper,
                landscape,
                gridlines,
                margins,
                area,
                rows,
                cols,
                scale,
                header,
                footer,
                numbers,
            ] => (
                *paper,
                *landscape,
                *gridlines,
                *margins,
                *area,
                *rows,
                *cols,
                scale.parse().ok()?,
                *header,
                *footer,
                *numbers,
            ),
            _ => return None,
        };
        let repeat_rows = match fields.get(12).copied().unwrap_or("") {
            "" => None,
            value => {
                let (first, last) = value.split_once(':')?;
                Some((first.parse::<u32>().ok()?, last.parse::<u32>().ok()?))
            }
        };
        let flag = |s: &str| match s {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let area = if area.is_empty() {
            None
        } else {
            let (a, b) = area.split_once(':')?;
            Some(cellweave_core::CellRange::new(
                Address::parse(a)?,
                Address::parse(b)?,
            ))
        };
        let breaks = |s: &str| {
            if s.is_empty() {
                Some(Vec::new())
            } else {
                s.split(',')
                    .map(|v| v.parse::<u32>().ok())
                    .collect::<Option<Vec<_>>>()
            }
        };
        Some(cellweave_core::PrintSettings {
            paper: paper.parse().ok()?,
            landscape: flag(landscape)?,
            gridlines: flag(gridlines)?,
            margins: margins
                .split(',')
                .map(|v| v.parse::<u16>().ok())
                .collect::<Option<Vec<_>>>()?
                .try_into()
                .ok()?,
            area,
            row_breaks: breaks(rows)?,
            column_breaks: breaks(cols)?,
            scale,
            header: print_label_decode(header)?,
            footer: print_label_decode(footer)?,
            page_numbers: flag(page_numbers)?,
            fit_width: flag(fit_width)?,
            repeat_rows,
        })
    }
    STATE.with_borrow_mut(|s| {
        let settings = match mode {
            0 => None,
            1 => {
                let Some(p) = parse(&s.input) else {
                    return 0;
                };
                Some(p)
            }
            _ => return 0,
        };
        u32::from(s.book.set_print_settings(s.active, settings).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_print_plan() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(plan) = s.book.print_plan(s.active, None) else {
            return std::ptr::null();
        };
        for r in std::iter::once(plan.area).chain(plan.pages) {
            for n in [
                r.first().row(),
                r.first().col(),
                r.last().row(),
                r.last().col(),
            ] {
                s.output.extend_from_slice(&n.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_print_effective_scale() -> u32 {
    STATE.with_borrow(|s| {
        s.book
            .print_plan(s.active, None)
            .map_or(0, |p| u32::from(p.scale))
    })
}
#[cfg(test)]
mod print_abi {
    use super::*;
    fn input(raw: &[u8]) {
        cw_input(raw.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(raw));
    }
    #[test]
    fn print_layout_wire_and_bounds() {
        cw_clear();
        assert!(!cw_print_settings().is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, b"0|0|1|500,500,500,500||||100|||0|0|"));
        input(b"1|1|0|100,200,300,400|A1:C40|20|1");
        assert_eq!(cw_print_configure(1), 1);
        assert!(!cw_print_plan().is_null());
        assert_eq!(cw_output_len(), 80);
        assert!(!cw_print_settings().is_null());
        STATE
            .with_borrow(|s| assert_eq!(s.output, b"1|1|0|100,200,300,400|A1:C40|20|1|100|||0|0|"));
        input(b"0|0|1|500,500,500,500||||50");
        assert_eq!(cw_print_configure(1), 1);
        assert!(!cw_print_settings().is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, b"0|0|1|500,500,500,500||||50|||0|0|"));
        input(b"0|0|1|500,500,500,500||||50|e99baa7c|6162|1|0|");
        assert_eq!(cw_print_configure(1), 1);
        assert!(!cw_print_settings().is_null());
        STATE.with_borrow(|s| {
            assert_eq!(s.output, b"0|0|1|500,500,500,500||||50|e99baa7c|6162|1|0|")
        });
        input(b"0|0|1|500,500,500,500|A1:J20|||100|||0|1");
        assert_eq!(cw_print_configure(1), 1);
        assert!((10..100).contains(&cw_print_effective_scale()));
        input(b"0|0|1|500,500,500,500|A1:J20|||100|||0|1|0:1");
        assert_eq!(cw_print_configure(1), 1);
        assert!(!cw_print_settings().is_null());
        STATE
            .with_borrow(|s| assert_eq!(s.output, b"0|0|1|500,500,500,500|A1:J20|||100|||0|1|0:1"));
        for raw in [
            &b"bad"[..],
            b"0|0|1|500,500,500,500||||50|||0|0||extra",
            b"0|0|1|500,500,500,500|A1:J20|||100|||0|1|0:no",
            b"0|0|1|500,500,500,500|A1:J20|||100|||0|1|no:1",
            b"0|0|1|500,500,500,500||||50|||0|9",
            b"0|0|1|500,500,500,500||||50|||0|0|extra",
            b"0|0|1|500,500,500,500||||50|a||0",
            b"0|0|1|500,500,500,500||||50|zz||0",
            b"0|0|1|500,500,500,500||||50|ff||0",
            b"0|0|1|500,500,500,500||||50|||2",
            b"0|0|1|500,500,500,500||||9",
            b"0|0|1|500,500,500,500||||bad",
            b"0|2|0|500,500,500,500|||",
            b"0|0|2|500,500,500,500|||",
            b"x|0|1|500,500,500,500|||",
            b"3|0|1|500,500,500,500|||",
            b"0|0|1|x,500,500,500|||",
            b"0|0|1|500,500|||",
            b"0|0|1|500,500,500,500|A0:B2||",
            b"0|0|1|500,500,500,500|A1:B0||",
            b"0|0|1|500,500,500,500|A1||",
            b"0|0|1|500,500,500,500||a|",
            b"0|0|1|500,500,500,500|||a",
            b"\xff",
        ] {
            input(raw);
            assert_eq!(cw_print_configure(1), 0);
        }
        assert_eq!(cw_print_configure(2), 0);
        input(&vec![b'a'; 4097]);
        assert_eq!(cw_print_configure(1), 0);
        input(b"0|0|1|500,500,500,500|A1:XFD1048576||");
        assert_eq!(cw_print_configure(1), 1);
        assert!(cw_print_plan().is_null());
        assert_eq!(cw_print_effective_scale(), 0);
        assert_eq!(cw_print_configure(0), 1);
        assert!(!cw_print_plan().is_null());
    }
}

fn selection_ranges(input: &[u8]) -> Option<Vec<cellweave_core::CellRange>> {
    let (records, rest) = input.as_chunks::<16>();
    if !rest.is_empty() || records.len() > 16 {
        return None;
    }
    let mut ranges = Vec::new();
    for record in records {
        let mut words = [0; 4];
        for (v, bytes) in words.iter_mut().zip(record.as_chunks::<4>().0) {
            *v = u32::from_le_bytes(*bytes);
        }
        let [r1, c1, r2, c2] = words;
        ranges.push(cellweave_core::CellRange::new(
            Address::new(r1, c1)?,
            Address::new(r2, c2)?,
        ));
    }
    Some(ranges)
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_format_ranges(field: u32, value: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(ranges) = selection_ranges(&s.input) else {
            return 0;
        };
        u32::from(
            s.book
                .format_ranges(s.active, &ranges, field as usize, value)
                .is_ok(),
        )
    })
}
/// Returns four integer counts and four optional floating-point values, tab-separated.
/// Null means malformed or excessive selection; empty optional fields mean unavailable.
#[unsafe(no_mangle)]
pub extern "C" fn cw_selection_summary() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        let Some(summary) = selection_ranges(&s.input)
            .and_then(|ranges| s.book.selection_summary(s.active, &ranges))
        else {
            s.output.clear();
            return std::ptr::null();
        };
        let number = |v: Option<f64>| v.map(|n| n.to_string()).unwrap_or_default();
        s.output = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            summary.cells,
            summary.nonblank,
            summary.numeric,
            summary.errors,
            number(summary.sum),
            number(summary.average),
            number(summary.min),
            number(summary.max)
        )
        .into_bytes();
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_styles_only() -> u32 {
    STATE.with_borrow_mut(|s| {
        let (records, rest) = s.input.as_chunks::<36>();
        if !rest.is_empty() || records.len() > cellweave_core::MAX_PRESENTATION_ITEMS {
            return 0;
        }
        let mut styles = Vec::new();
        for record in records {
            let mut words = [0u32; 9];
            for (v, bytes) in words.iter_mut().zip(record.as_chunks::<4>().0) {
                *v = u32::from_le_bytes(*bytes);
            }
            let Some(address) = Address::new(words[0], words[1]) else {
                return 0;
            };
            let Some(style) = cellweave_core::CellStyle::from_words(words[2..].try_into().unwrap())
            else {
                return 0;
            };
            styles.push((address, style));
        }
        u32::from(s.book.set_many_styled(s.active, &[], &styles).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_value_kind(row: u32, col: u32) -> u32 {
    STATE.with_borrow(|s| {
        let Some(a) = Address::new(row, col) else {
            return u32::MAX;
        };
        match s.book.value(s.active, a) {
            cellweave_core::Value::Blank => 0,
            cellweave_core::Value::Number(_) => 1,
            cellweave_core::Value::Text(_) => 2,
            cellweave_core::Value::Bool(_) => 3,
            _ => 4,
        }
    })
}

#[cfg(test)]
mod multi_abi {
    use super::*;
    fn input(raw: &[u8]) {
        cw_input(raw.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(raw));
    }
    fn words(raw: &[u32]) {
        input(&raw.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
    }
    #[test]
    fn selection_summary_wire() {
        cw_clear();
        for (i, raw) in ["3", "=2*3", "'003", "=1/0"].into_iter().enumerate() {
            input(raw.as_bytes());
            assert_eq!(cw_set(0, i as u32), 1);
        }
        words(&[0, 0, 0, 2, 0, 1, 0, 4]);
        assert!(!cw_selection_summary().is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, b"5\t4\t2\t1\t9\t4.5\t3\t6"));
        words(&[0, 2, 0, 4]);
        assert!(!cw_selection_summary().is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, b"3\t2\t0\t1\t\t\t\t"));
        words(&[0, 0, 1, u32::MAX]);
        assert!(cw_selection_summary().is_null());
        assert_eq!(cw_output_len(), 0);
        words(&[0, 0, 4096, 0]);
        assert!(cw_selection_summary().is_null());
        input(&[0; 15]);
        assert!(cw_selection_summary().is_null());
        input(&[]);
        assert!(cw_selection_summary().is_null());
    }
    #[test]
    fn disjoint_format_and_value_kinds() {
        cw_clear();
        for (i, raw) in ["3", "'003", "TRUE", "=1/0", ""].into_iter().enumerate() {
            input(raw.as_bytes());
            assert_eq!(cw_set(0, i as u32), 1);
        }
        for (i, kind) in [1, 2, 3, 4, 0].into_iter().enumerate() {
            assert_eq!(cw_value_kind(0, i as u32), kind);
        }
        assert_eq!(cw_value_kind(u32::MAX, 0), u32::MAX);
        words(&[0, 0, 0, 0, 0, 2, 0, 2]);
        assert_eq!(cw_format_ranges(8, 1), 1);
        assert_eq!(cw_undo(), 1);
        words(&[0, 0, 0, 0]);
        assert_eq!(cw_format_ranges(8, 3), 0);
        words(&[u32::MAX, 0, 0, 0]);
        assert_eq!(cw_format_ranges(8, 1), 0);
        input(&[0; 15]);
        assert_eq!(cw_format_ranges(8, 1), 0);
        input(&[0; 16 * 17]);
        assert_eq!(cw_format_ranges(8, 1), 0);
        words(&[0, 0, 2, 0, 14, 0, 0xffffff, 0, 0]);
        assert_eq!(cw_styles_only(), 1);
        cw_get(0, 0, 1);
        STATE.with_borrow(|s| assert_eq!(s.output, b"3"));
        words(&[0, 0, 2, 0, 100, 0, 0xffffff, 0, 0]);
        assert_eq!(cw_styles_only(), 0);
        words(&[u32::MAX, 0, 0, 0, 14, 0, 0xffffff, 0, 0]);
        assert_eq!(cw_styles_only(), 0);
        input(&[0; 35]);
        assert_eq!(cw_styles_only(), 0);
        input(&vec![0; 36 * (cellweave_core::MAX_PRESENTATION_ITEMS + 1)]);
        assert_eq!(cw_styles_only(), 0);
    }
}

fn layout_axis(axis: u32) -> Option<cellweave_core::Axis> {
    match axis {
        0 => Some(cellweave_core::Axis::Row),
        1 => Some(cellweave_core::Axis::Column),
        _ => None,
    }
}

/// Axis 0 rows/1 columns. Action 0 row height (0 auto), 1 manual hide (0/1),
/// 2 group (0 remove, 1 expand, 2 collapse).
#[unsafe(no_mangle)]
pub extern "C" fn cw_axis_edit(axis: u32, first: u32, last: u32, action: u32, value: u32) -> u32 {
    let Some(axis) = layout_axis(axis) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        let result = match action {
            0 if axis == cellweave_core::Axis::Row => {
                let Ok(height) = u16::try_from(value) else {
                    return 0;
                };
                s.book
                    .resize_rows(s.active, first, last, (height != 0).then_some(height))
            }
            1 if value <= 1 => s.book.hide_axis(s.active, axis, first, last, value == 1),
            2 if value <= 2 => s.book.set_axis_group(
                s.active,
                axis,
                first,
                last,
                (value != 0).then_some(value == 2),
            ),
            _ => return 0,
        };
        u32::from(result.is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_axis_hidden(axis: u32) -> *const u8 {
    let Some(axis) = layout_axis(axis) else {
        return std::ptr::null();
    };
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for i in s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .hidden_axes(axis)
        {
            s.output.extend_from_slice(&i.to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_axis_groups(axis: u32) -> *const u8 {
    let Some(axis) = layout_axis(axis) else {
        return std::ptr::null();
    };
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for group in s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .axis_groups(axis)
        {
            for field in [group.first, group.last, u32::from(group.collapsed)] {
                s.output.extend_from_slice(&field.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod axis_layout_abi {
    use super::*;
    #[test]
    fn layout_records_and_undo() {
        cw_clear();
        assert_eq!(cw_axis_edit(2, 0, 0, 0, 20), 0);
        assert_eq!(cw_axis_edit(1, 0, 0, 0, 20), 0);
        assert_eq!(cw_axis_edit(0, 0, 0, 0, u32::MAX), 0);
        assert_eq!(cw_axis_edit(0, 0, 0, 1, 2), 0);
        assert_eq!(cw_axis_edit(0, 0, 0, 2, 3), 0);
        assert_eq!(cw_axis_edit(0, 0, 0, 3, 0), 0);
        assert_eq!(cw_axis_edit(0, 1, 1, 0, 60), 1);
        cw_row_heights();
        STATE.with_borrow(|s| assert_eq!(s.output, [1, 0, 0, 0, 60, 0, 0, 0]));
        assert_eq!(cw_axis_edit(0, 1, 1, 0, 0), 1);
        cw_row_heights();
        assert_eq!(cw_output_len(), 0);
        assert_eq!(cw_axis_edit(1, 2, 3, 1, 1), 1);
        cw_axis_hidden(1);
        STATE.with_borrow(|s| assert_eq!(s.output, [2, 0, 0, 0, 3, 0, 0, 0]));
        assert!(cw_axis_hidden(2).is_null());
        assert_eq!(cw_axis_edit(1, 2, 3, 1, 0), 1);
        assert_eq!(cw_axis_edit(0, 3, 4, 2, 2), 1);
        cw_axis_groups(0);
        STATE.with_borrow(|s| assert_eq!(s.output, [3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0]));
        assert!(cw_axis_groups(2).is_null());
        assert_eq!(cw_axis_edit(0, 3, 4, 2, 1), 1);
        cw_axis_hidden(0);
        assert_eq!(cw_output_len(), 0);
        assert_eq!(cw_axis_edit(0, 3, 4, 2, 0), 1);
        cw_axis_groups(0);
        assert_eq!(cw_output_len(), 0);
        assert_eq!(cw_axis_edit(0, 0, 0, 2, 2), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_numeric_validation(
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
    kind: u32,
    min: f64,
    max: f64,
) -> u32 {
    let (Some(a), Some(b), Ok(kind)) = (
        Address::new(r1, c1),
        Address::new(r2, c2),
        u8::try_from(kind),
    ) else {
        return 0;
    };
    let Some(rule) = cellweave_core::ValidationRule::numeric(
        cellweave_core::CellRange::new(a, b),
        kind,
        min,
        max,
    ) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| u32::from(s.book.add_validation(s.active, rule).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_numeric_bounds(row: u32, col: u32) -> *const u8 {
    let Some(address) = Address::new(row, col) else {
        return std::ptr::null();
    };
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        if let Some((kind, min, max)) = s
            .book
            .sheet(s.active)
            .expect("active sheet")
            .validation(address)
            .and_then(|r| r.numeric_bounds())
        {
            s.output = format!("{kind}\t{min}\t{max}").into_bytes();
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod numeric_validation_abi {
    use super::*;
    #[test]
    fn bounds_and_validation() {
        cw_clear();
        assert!(cw_numeric_bounds(u32::MAX, 0).is_null());
        cw_numeric_bounds(0, 0);
        assert_eq!(cw_output_len(), 0);
        for args in [
            (u32::MAX, 0, 0, 0, 0, 1., 2.),
            (0, 0, u32::MAX, 0, 0, 1., 2.),
            (0, 0, 0, 0, u32::MAX, 1., 2.),
            (0, 0, 0, 0, 0, 2., 1.),
        ] {
            assert_eq!(
                cw_numeric_validation(args.0, args.1, args.2, args.3, args.4, args.5, args.6),
                0
            );
        }
        assert_eq!(cw_numeric_validation(0, 0, 1, 0, 1, 0.5, 2.5), 1);
        cw_numeric_bounds(0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"1\t0.5\t2.5"));
        cw_validation_choices(0, 0);
        assert_eq!(cw_output_len(), 0);
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(b"3"));
        assert_eq!(cw_set(0, 0), 0);
        assert_eq!(cw_validation(0, 0, 1, 0, 0), 1);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_rich_condition(
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
    kind: u32,
    min: f64,
    max: f64,
    low: u32,
    high: u32,
) -> u32 {
    let (Some(a), Some(b), Ok(kind)) = (
        Address::new(r1, c1),
        Address::new(r2, c2),
        u8::try_from(kind),
    ) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        let Ok(text) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Some(rule) = cellweave_core::RichCondition::new(
            cellweave_core::CellRange::new(a, b),
            kind,
            text.to_owned(),
            min,
            max,
            low,
            high,
        ) else {
            return 0;
        };
        u32::from(s.book.rich_condition(s.active, rule).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_data_bar(row: u32, col: u32) -> *const u8 {
    let Some(address) = Address::new(row, col) else {
        return std::ptr::null();
    };
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        if let Some((color, amount)) = s.book.data_bar(s.active, address) {
            s.output.extend(color.to_le_bytes());
            s.output.extend(u32::from(amount).to_le_bytes());
        }
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod rich_conditions_abi {
    use super::*;
    #[test]
    fn rich_condition_and_bar_buffers() {
        cw_clear();
        assert!(cw_data_bar(u32::MAX, 0).is_null());
        cw_data_bar(0, 0);
        assert_eq!(cw_output_len(), 0);
        cw_input(1);
        STATE.with_borrow_mut(|s| s.input[0] = 255);
        assert_eq!(cw_rich_condition(0, 0, 0, 0, 0, 0., 1., 0, 0), 0);
        cw_input(0);
        assert_eq!(cw_rich_condition(u32::MAX, 0, 0, 0, 3, 0., 100., 0, 0), 0);
        assert_eq!(cw_rich_condition(0, 0, u32::MAX, 0, 3, 0., 100., 0, 0), 0);
        assert_eq!(cw_rich_condition(0, 0, 0, 0, u32::MAX, 0., 100., 0, 0), 0);
        assert_eq!(cw_rich_condition(0, 0, 0, 0, 3, 100., 0., 0, 0), 0);
        assert_eq!(cw_rich_condition(0, 0, 1, 0, 3, 0., 100., 0, 0x112233), 1);
        cw_input(2);
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(b"50"));
        assert_eq!(cw_set(0, 0), 1);
        cw_data_bar(0, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, [0x33, 0x22, 0x11, 0, 244, 1, 0, 0]));
    }
}

/// Named table operations: 0/1 sort ascending/descending, 2 filter, 3 clear.
#[unsafe(no_mangle)]
pub extern "C" fn cw_table_workflow(mode: u32, key: u32, operator: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(input) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Some((name, query)) = input.split_once('\0') else {
            return 0;
        };
        let result = match mode {
            0 | 1 => s.book.sort_table(name, key, mode == 1),
            2 => {
                let Ok(op) = u8::try_from(operator) else {
                    return 0;
                };
                s.book.filter_table(name, Some((key, op, query.to_owned())))
            }
            3 => s.book.filter_table(name, None),
            _ => return 0,
        };
        u32::from(result.is_ok())
    })
}
#[cfg(test)]
mod table_workflow_abi {
    use super::*;
    fn input(v: &[u8]) {
        cw_input(v.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(v));
    }
    #[test]
    fn named_table_workflow() {
        cw_clear();
        input(&[255]);
        assert_eq!(cw_table_workflow(0, 0, 0), 0);
        input(b"Orders");
        assert_eq!(cw_table_workflow(0, 0, 0), 0);
        input(b"Region");
        cw_set(0, 0);
        input(b"Amount");
        cw_set(0, 1);
        input(b"West");
        cw_set(1, 0);
        input(b"30");
        cw_set(1, 1);
        input(b"East");
        cw_set(2, 0);
        input(b"10");
        cw_set(2, 1);
        input(b"Orders");
        assert_eq!(cw_define_table(0, 0, 2, 1), 1);
        input(b"Orders\0");
        assert_eq!(cw_table_workflow(4, 0, 0), 0);
        assert_eq!(cw_table_workflow(0, 1, 0), 1);
        assert_eq!(cw_table_workflow(1, 1, 0), 1);
        input(b"Orders\0West");
        assert_eq!(cw_table_workflow(2, 0, u32::MAX), 0);
        assert_eq!(cw_table_workflow(2, 0, 0), 1);
        cw_hidden_rows();
        assert_eq!(cw_output_len(), 4);
        input(b"Orders\0");
        assert_eq!(cw_table_workflow(3, 0, 0), 1);
        cw_hidden_rows();
        assert_eq!(cw_output_len(), 0);
    }
}

#[cfg(test)]
mod delimited_abi_tests {
    use super::*;
    fn input(text: &[u8]) {
        cw_input(text.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    #[test]
    fn preview_and_import_are_bounded_and_atomic() {
        cw_clear();
        input(b"Name;Amount\nWest;001\nEast;=1+2");
        assert!(!cw_delimited_preview(0).is_null());
        STATE.with_borrow(|s| {
            assert_eq!(s.output[0], b';');
            assert_eq!(s.output[4], 3);
        });
        assert_eq!(cw_delimited_import(0, 1), 1);
        cw_get(2, 1, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"=1+2"));
        assert_eq!(cw_delimited_import(u32::MAX, 0), 0);
        assert!(cw_delimited_preview(u32::MAX).is_null());
        assert_eq!(cw_delimited_import(':' as u32, 0), 0);
        assert!(cw_delimited_preview(':' as u32).is_null());
        input(b"\xff");
        assert_eq!(cw_delimited_import(0, 0), 0);
        assert!(cw_delimited_preview(0).is_null());
        cw_get(2, 1, 0);
        STATE.with_borrow(|s| assert_eq!(s.output, b"=1+2"));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_annotation(row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(address) = Address::new(row, col) else {
            return std::ptr::null();
        };
        if let Some(note) = s
            .book
            .sheet(s.active)
            .and_then(|sheet| sheet.annotation(address))
        {
            s.output.extend_from_slice(note.note().as_bytes());
            s.output.push(0);
            s.output.extend_from_slice(note.link().as_bytes());
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_annotate(row: u32, col: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let (Some(a), Ok(raw)) = (Address::new(row, col), std::str::from_utf8(&s.input)) else {
            return 0;
        };
        let Some((note, link)) = raw.split_once('\0') else {
            return 0;
        };
        let Some(value) = cellweave_core::CellAnnotation::new(note, link) else {
            return 0;
        };
        u32::from(s.book.annotate(s.active, a, value).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_annotations() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        for (address, note) in s
            .book
            .sheet(s.active)
            .expect("active worksheet")
            .annotations()
        {
            for n in [
                address.row(),
                address.col(),
                u32::from(!note.note().is_empty()) | (u32::from(!note.link().is_empty()) * 2),
            ] {
                s.output.extend_from_slice(&n.to_le_bytes());
            }
        }
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_protected() -> u32 {
    STATE.with_borrow(|s| u32::from(s.book.sheet(s.active).expect("active sheet").protected()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_protect(value: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        if value > 1 {
            return 0;
        }
        u32::from(s.book.protect_sheet(s.active, value == 1).is_ok())
    })
}

#[cfg(test)]
mod annotation_abi {
    use super::*;
    fn input(raw: &[u8]) {
        cw_input(raw.len());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(raw));
    }
    fn out() -> Vec<u8> {
        STATE.with_borrow(|s| s.output.clone())
    }
    #[test]
    fn notes_links_and_protection() {
        cw_clear();
        assert!(cw_annotation(u32::MAX, 0).is_null());
        assert!(!cw_annotation(0, 0).is_null());
        assert!(out().is_empty());
        input(b"note\0#B2");
        assert_eq!(cw_annotate(1, 1), 1);
        cw_annotation(1, 1);
        assert_eq!(out(), b"note\0#B2");
        cw_annotations();
        assert_eq!(out(), [1, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0]);
        assert_eq!(cw_protected(), 0);
        assert_eq!(cw_protect(2), 0);
        assert_eq!(cw_protect(1), 1);
        assert_eq!(cw_protected(), 1);
        assert_eq!(cw_annotate(0, 0), 0);
        assert_eq!(cw_set(0, 0), 0);
        assert_eq!(cw_protect(0), 1);
        input(b"\0");
        assert_eq!(cw_annotate(1, 1), 1);
        cw_annotations();
        assert!(out().is_empty());
        input(b"malformed");
        assert_eq!(cw_annotate(0, 0), 0);
        input(b"x\0javascript:bad");
        assert_eq!(cw_annotate(0, 0), 0);
        input(b"x\0");
        assert_eq!(cw_annotate(u32::MAX, 0), 0);
        input(b"\xff");
        assert_eq!(cw_annotate(0, 0), 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_goal_seek_preview(
    input_sheet: u32,
    input_row: u32,
    input_col: u32,
    formula_sheet: u32,
    formula_row: u32,
    formula_col: u32,
    target: f64,
) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.goal_preview = None;
        s.output.clear();
        let (Some(input), Some(formula)) = (
            Address::new(input_row, input_col),
            Address::new(formula_row, formula_col),
        ) else {
            return std::ptr::null();
        };
        let Ok(preview) = s.book.goal_seek(cellweave_core::GoalSeekRequest {
            input_sheet,
            input,
            formula_sheet,
            formula,
            target,
        }) else {
            return std::ptr::null();
        };
        s.output
            .extend_from_slice(&preview.input_value().to_le_bytes());
        s.output.extend_from_slice(&preview.result().to_le_bytes());
        s.goal_preview = Some(preview);
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_goal_seek_accept() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(preview) = s.goal_preview.take() else {
            return 0;
        };
        u32::from(s.book.accept_goal_seek(preview).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_goal_seek_cancel() {
    STATE.with_borrow_mut(|s| s.goal_preview = None);
}
/// Each 20-byte record is sheet ID, row, column, and IEEE-754 value.
#[unsafe(no_mangle)]
pub extern "C" fn cw_scenario_preview(sheet: u32, row: u32, col: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(formula) = Address::new(row, col) else {
            return std::ptr::null();
        };
        if s.input.is_empty() || s.input.len() > 160 || !s.input.len().is_multiple_of(20) {
            return std::ptr::null();
        }
        let mut edits = Vec::new();
        for record in s.input.as_chunks::<20>().0 {
            let u = |start| u32::from_le_bytes(record[start..start + 4].try_into().unwrap());
            let Some(address) = Address::new(u(4), u(8)) else {
                return std::ptr::null();
            };
            edits.push(cellweave_core::ScenarioEdit {
                sheet: u(0),
                address,
                value: f64::from_le_bytes(record[12..20].try_into().unwrap()),
            });
        }
        let Ok(result) = s.book.scenario_preview(&edits, sheet, formula) else {
            return std::ptr::null();
        };
        s.output.extend_from_slice(result.to_string().as_bytes());
        s.output.as_ptr()
    })
}
#[cfg(test)]
mod analysis_abi {
    use super::*;
    #[test]
    fn goal_preview_and_scenario_do_not_mutate_until_accept() {
        cw_clear();
        STATE.with_borrow_mut(|s| {
            s.book.set(1, Address::new(0, 0).unwrap(), "7").unwrap();
            s.book
                .set(1, Address::new(0, 1).unwrap(), "=A1*12")
                .unwrap();
        });
        assert!(!cw_goal_seek_preview(1, 0, 0, 1, 0, 1, 120.).is_null());
        STATE.with_borrow(|s| assert_eq!(s.book.input(1, Address::new(0, 0).unwrap()), "7"));
        cw_goal_seek_cancel();
        assert_eq!(cw_goal_seek_accept(), 0);
        assert!(cw_goal_seek_preview(1, u32::MAX, 0, 1, 0, 1, 120.).is_null());
        assert!(!cw_goal_seek_preview(1, 0, 0, 1, 0, 1, 120.).is_null());
        assert_eq!(cw_goal_seek_accept(), 1);
        assert_eq!(cw_undo(), 1);
        STATE.with_borrow_mut(|s| {
            s.input.clear();
            for n in [1u32, 0, 0] {
                s.input.extend_from_slice(&n.to_le_bytes());
            }
            s.input.extend_from_slice(&20f64.to_le_bytes());
        });
        assert!(!cw_scenario_preview(1, 0, 1).is_null());
        STATE.with_borrow(|s| {
            assert_eq!(s.output, b"240");
            assert_eq!(s.book.input(1, Address::new(0, 0).unwrap()), "7");
        });
        assert!(cw_scenario_preview(1, u32::MAX, 0).is_null());
        STATE.with_borrow_mut(|s| s.input.clear());
        assert!(cw_scenario_preview(1, 0, 1).is_null());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cw_pivot_slicer_values(offset: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(json) = std::str::from_utf8(&s.input) else {
            return std::ptr::null();
        };
        let Ok(values) = cellweave_workbook::pivot_slicer_list(&s.book, json, offset) else {
            return std::ptr::null();
        };
        s.output = values.into_bytes();
        s.output.as_ptr()
    })
}

#[cfg(test)]
mod analysis_wire_edges {
    use super::*;
    #[test]
    fn rejects_invalid_wire_and_lists_source_values() {
        cw_clear();
        assert!(cw_goal_seek_preview(1, 0, 0, 1, 0, 1, 100.).is_null());
        STATE.with_borrow_mut(|s| {
            for (r, c, v) in [
                (0, 0, "Group"),
                (0, 1, "Amount"),
                (1, 0, "East"),
                (1, 1, "10"),
                (2, 0, "West"),
                (2, 1, "20"),
            ] {
                s.book.set(1, Address::new(r, c).unwrap(), v).unwrap();
            }
        });
        STATE.with_borrow_mut(|s| s.input = vec![0; 180]);
        assert!(cw_scenario_preview(1, 0, 1).is_null());
        STATE.with_borrow_mut(|s| s.input = vec![0; 19]);
        assert!(cw_scenario_preview(1, 0, 1).is_null());
        STATE.with_borrow_mut(|s| {
            s.input = vec![0; 20];
            s.input[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        });
        assert!(cw_scenario_preview(1, 0, 1).is_null());
        STATE.with_borrow_mut(|s| s.input = vec![0; 20]);
        assert!(cw_scenario_preview(1, 0, 1).is_null());
        STATE.with_borrow_mut(|s| s.input = vec![0xff]);
        assert!(cw_pivot_slicer_values(0).is_null());
        STATE.with_borrow_mut(|s| s.input = b"{}".to_vec());
        assert!(cw_pivot_slicer_values(0).is_null());
        STATE.with_borrow_mut(|s|s.input=br#"{"name":"Report","sheet":1,"first":"A1","last":"B3","row_group":0,"column_group":null,"value":1,"aggregate":0,"filter":null,"table":null}"#.to_vec());
        assert!(!cw_pivot_slicer_values(0).is_null());
        STATE.with_borrow(|s| assert_eq!(s.output, br#"["East","West"]"#));
        assert!(cw_pivot_slicer_values(2).is_null());
    }
}
