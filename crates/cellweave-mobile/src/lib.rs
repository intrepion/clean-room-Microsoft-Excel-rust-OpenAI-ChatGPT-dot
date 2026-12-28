//! Synchronous main-thread mobile bridge. Input/output are copied by the host.
//! Calling from another thread creates a separate document.
use cellweave_core::{Address, Sheet};
use cellweave_workbook::{MAX_WORKBOOK_BYTES, decode, encode};
use std::cell::RefCell;
#[derive(Default)]
struct State {
    sheet: Sheet,
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_input(len: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.input.clear();
        if len > MAX_WORKBOOK_BYTES {
            return std::ptr::null_mut();
        }
        s.input.resize(len, 0);
        s.input.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_set(row: u32, col: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(a) = Address::new(row, col) else {
            return 0;
        };
        let Ok(text) = std::str::from_utf8(&s.input) else {
            return 0;
        };
        u32::from(s.sheet.set(a, text).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_get(row: u32, col: u32, raw: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output = Address::new(row, col).map_or_else(Vec::new, |a| {
            if raw == 1 {
                s.sheet.input(a).as_bytes().to_vec()
            } else {
                s.sheet.value(a).to_string().into_bytes()
            }
        });
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_output_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_clear() {
    STATE.with_borrow_mut(|s| s.sheet = Sheet::default());
}
fn replace(parse: impl FnOnce(&str) -> Option<Sheet>) -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(sheet) = std::str::from_utf8(&s.input).ok().and_then(parse) else {
            return 0;
        };
        s.sheet = sheet;
        1
    })
}
fn export(render: impl FnOnce(&Sheet) -> Option<String>) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Some(text) = render(&s.sheet) else {
            return std::ptr::null();
        };
        s.output = text.into_bytes();
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_workbook_import() -> u32 {
    replace(|text| decode(text).ok())
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_workbook_export() -> *const u8 {
    export(|sheet| encode(sheet).ok())
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_csv_import() -> u32 {
    replace(|text| Sheet::from_csv(text).ok())
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_csv_export() -> *const u8 {
    export(|sheet| sheet.to_csv().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(text: &[u8]) {
        assert!(!cwm_input(text.len()).is_null());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(text));
    }
    fn output() -> String {
        STATE.with_borrow(|s| String::from_utf8(s.output.clone()).unwrap())
    }
    #[test]
    fn portable_and_transactional() {
        cwm_clear();
        input(br#"{"version":1,"cells":[["A1","4"],["B1","=A1*3"]]}"#);
        assert_eq!(cwm_workbook_import(), 1);
        cwm_get(0, 1, 0);
        assert_eq!(output(), "12");
        cwm_get(0, 1, 1);
        assert_eq!(output(), "=A1*3");
        input(b"bad");
        assert_eq!(cwm_workbook_import(), 0);
        input(b"7");
        assert_eq!(cwm_set(0, 0), 1);
        assert!(!cwm_workbook_export().is_null());
        let snapshot = output();
        assert_eq!(cwm_output_len(), snapshot.len());
        cwm_clear();
        input(snapshot.as_bytes());
        assert_eq!(cwm_workbook_import(), 1);
        cwm_get(0, 1, 0);
        assert_eq!(output(), "21");
        assert!(!cwm_csv_export().is_null());
        assert_eq!(output(), "7,21\r\n");
        input(b"2,=A1*4\r\n");
        assert_eq!(cwm_csv_import(), 1);
        cwm_get(0, 1, 0);
        assert_eq!(output(), "8");
        input(b"\"bad");
        assert_eq!(cwm_csv_import(), 0);
        cwm_get(0, 1, 0);
        assert_eq!(output(), "8");
    }
    #[test]
    fn invalid_input() {
        cwm_clear();
        input(&[255]);
        assert_eq!(cwm_set(0, 0), 0);
        assert_eq!(cwm_workbook_import(), 0);
        assert_eq!(cwm_set(u32::MAX, 0), 0);
        assert!(cwm_input(MAX_WORKBOOK_BYTES + 1).is_null());
        cwm_get(u32::MAX, 0, 0);
        assert_eq!(cwm_output_len(), 0);
        input(b"x");
        assert_eq!(cwm_set(1_048_575, 16_383), 1);
        assert!(cwm_csv_export().is_null());
        assert_eq!(cwm_output_len(), 0);
    }
}
