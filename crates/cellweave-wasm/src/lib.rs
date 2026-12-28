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
        s.book = Workbook::default();
        s.active = s.book.first_sheet();
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_csv_import() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(csv) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        let Ok(sheet) = Sheet::from_csv(csv) else {
            return 0;
        };
        u32::from(s.book.replace_sheet(s.active, sheet).is_ok())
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
