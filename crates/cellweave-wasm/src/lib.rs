//! Narrow, synchronous byte-buffer ABI. The host owns storage and rendering.
use cellweave_core::{Address, Sheet};
use std::cell::RefCell;
const LIMIT: usize = 4 * 1024 * 1024;
#[derive(Default)]
struct State {
    sheet: Sheet,
    input: Vec<u8>,
    output: Vec<u8>,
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
        u32::from(s.sheet.set(a, input).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_get(row: u32, col: u32, raw: u32) -> *const u8 {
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
pub extern "C" fn cw_output_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_clear() {
    STATE.with_borrow_mut(|s| s.sheet = Sheet::default());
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
        s.sheet = sheet;
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cw_csv_export() -> *const u8 {
    STATE.with_borrow_mut(|s| match s.sheet.to_csv() {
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
        for (address, input) in s.sheet.cells() {
            let name = address.to_string();
            let header = format!("{} {}\n", name, input.len());
            s.output.extend_from_slice(header.as_bytes());
            s.output.extend_from_slice(input.as_bytes());
        }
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
