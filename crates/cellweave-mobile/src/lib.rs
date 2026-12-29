//! Synchronous main-thread mobile bridge. Input/output are copied by the host.
//! Calling from another thread creates a separate document.
use cellweave_core::{Address, Sheet, SheetId, Workbook};
use cellweave_workbook::{MAX_WORKBOOK_BYTES, decode_workbook, encode_workbook};
use std::cell::RefCell;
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
        u32::from(s.book.set(s.active, a, text).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_get(row: u32, col: u32, raw: u32) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output = Address::new(row, col).map_or_else(Vec::new, |a| {
            if raw == 1 {
                s.book.input(s.active, a).as_bytes().to_vec()
            } else if raw == 2 {
                s.book
                    .display_style(s.active, a)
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
pub extern "C" fn cwm_output_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_clear() {
    STATE.with_borrow_mut(|s| *s = State::default());
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_count() -> u32 {
    STATE.with_borrow(|s| s.book.sheets().count() as u32)
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_id(index: u32) -> u32 {
    STATE.with_borrow(|s| {
        s.book
            .sheets()
            .nth(index as usize)
            .map_or(0, |(id, _, _)| id)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_active() -> u32 {
    STATE.with_borrow(|s| s.active)
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_name(id: u32) -> *const u8 {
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
pub extern "C" fn cwm_sheet_select(id: u32) -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.sheet(id).is_none() {
            return 0;
        }
        s.active = id;
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_add() -> u32 {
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
pub extern "C" fn cwm_sheet_rename() -> u32 {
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
pub extern "C" fn cwm_sheet_delete() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.delete_sheet(s.active).is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_sheet_move(index: u32) -> u32 {
    STATE.with_borrow_mut(|s| u32::from(s.book.move_sheet(s.active, index as usize).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_undo() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.undo().is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_redo() -> u32 {
    STATE.with_borrow_mut(|s| {
        if s.book.redo().is_err() {
            return 0;
        }
        refresh_active(s);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_can_undo() -> u32 {
    STATE.with_borrow(|s| u32::from(s.book.can_undo()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_can_redo() -> u32 {
    STATE.with_borrow(|s| u32::from(s.book.can_redo()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_workbook_import() -> u32 {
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
pub extern "C" fn cwm_workbook_export() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(raw) = encode_workbook(&s.book) else {
            return std::ptr::null();
        };
        s.output = raw.into_bytes();
        s.output.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cwm_csv_import() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some(sheet) = std::str::from_utf8(&s.input)
            .ok()
            .and_then(|text| Sheet::from_csv(text).ok())
        else {
            return 0;
        };
        if s.book.sheet(s.active).expect("active sheet").protected() {
            return 0;
        }
        u32::from(s.book.replace_sheet(s.active, sheet).is_ok())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_csv_export() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(text) = s.book.to_csv(s.active) else {
            return std::ptr::null();
        };
        s.output = text.into_bytes();
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_xlsx_import() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Ok(book) = cellweave_xlsx::decode_xlsx(&s.input) else {
            return 0;
        };
        s.active = book.first_sheet();
        s.book = book;
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_xlsx_export() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        let Ok(bytes) = cellweave_xlsx::encode_xlsx(&s.book) else {
            return std::ptr::null();
        };
        s.output = bytes;
        s.output.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_format(row: u32, col: u32, field: u32, value: u32) -> u32 {
    let Some(a) = Address::new(row, col) else {
        return 0;
    };
    STATE.with_borrow_mut(|s| {
        u32::from(
            s.book
                .format_range(s.active, a, a, field as usize, value)
                .is_ok(),
        )
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_style(row: u32, col: u32, field: u32) -> u32 {
    STATE.with_borrow(|s| {
        Address::new(row, col).map_or(0, |a| {
            s.book
                .display_style(s.active, a)
                .words()
                .get(field as usize)
                .copied()
                .unwrap_or(0)
        })
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_chart_count() -> u32 {
    STATE.with_borrow(|s| {
        s.book
            .sheet(s.active)
            .expect("active sheet")
            .charts()
            .count() as u32
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_chart_edit(index: u32, r1: u32, c1: u32, r2: u32, c2: u32, kind: u32) -> u32 {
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
pub extern "C" fn cwm_chart_remove(index: u32) -> u32 {
    STATE.with_borrow_mut(|s| u32::from(s.book.edit_chart(s.active, index as usize, None).is_ok()))
}
#[unsafe(no_mangle)]
pub extern "C" fn cwm_chart_snapshot(index: u32) -> *const u8 {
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

#[cfg(test)]
mod multi_sheet_tests {
    use super::*;
    fn send(bytes: &[u8]) {
        assert!(!cwm_input(bytes.len()).is_null());
        STATE.with_borrow_mut(|s| s.input.copy_from_slice(bytes));
    }
    fn read() -> Vec<u8> {
        STATE.with_borrow(|s| s.output.clone())
    }
    fn value(r: u32, c: u32, mode: u32) -> String {
        cwm_get(r, c, mode);
        String::from_utf8(read()).unwrap()
    }
    #[test]
    fn shared_workbook_history_and_formats() {
        cwm_clear();
        assert_eq!(cwm_sheet_count(), 1);
        let first = cwm_sheet_active();
        assert_eq!(cwm_sheet_id(0), first);
        assert_eq!(cwm_sheet_id(99), 0);
        cwm_sheet_name(first);
        assert_eq!(read(), b"Sheet1");
        cwm_sheet_name(99);
        assert!(read().is_empty());
        assert_eq!(cwm_sheet_select(99), 0);
        assert_eq!(cwm_sheet_delete(), 0);
        assert_eq!(cwm_undo(), 0);
        assert_eq!(cwm_redo(), 0);
        assert_eq!(cwm_can_undo(), 0);
        send(b"8");
        assert_eq!(cwm_set(0, 0), 1);
        send(b"Data");
        let second = cwm_sheet_add();
        assert_ne!(second, 0);
        assert_eq!(cwm_sheet_active(), second);
        assert_eq!(cwm_sheet_count(), 2);
        assert_eq!(cwm_sheet_add(), 0);
        send(b"=Sheet1!A1*3");
        assert_eq!(cwm_set(0, 0), 1);
        assert_eq!(value(0, 0, 0), "24");
        assert_eq!(cwm_format(0, 0, 6, 2), 1);
        assert_eq!(value(0, 0, 2), "$24.00");
        assert_eq!(cwm_style(0, 0, 6), 2);
        assert_eq!(cwm_style(0, 0, 99), 0);
        assert_eq!(cwm_style(u32::MAX, 0, 6), 0);
        assert_eq!(cwm_format(u32::MAX, 0, 6, 2), 0);
        assert_eq!(cwm_format(0, 0, 99, 2), 0);
        assert_eq!(cwm_can_undo(), 1);
        assert_eq!(cwm_undo(), 1);
        assert_eq!(value(0, 0, 2), "24");
        assert_eq!(cwm_can_redo(), 1);
        assert_eq!(cwm_redo(), 1);
        assert_eq!(value(0, 0, 2), "$24.00");
        assert_eq!(cwm_sheet_move(9), 0);
        assert_eq!(cwm_sheet_move(0), 1);
        assert_eq!(cwm_sheet_id(0), second);
        send(b"Summary");
        assert_eq!(cwm_sheet_rename(), 1);
        send(b"Sheet1");
        assert_eq!(cwm_sheet_rename(), 0);
        send(&[255]);
        assert_eq!(cwm_sheet_rename(), 0);
        assert_eq!(cwm_sheet_add(), 0);
        assert_eq!(cwm_sheet_select(first), 1);
        assert_eq!(cwm_sheet_delete(), 1);
        assert_eq!(cwm_sheet_active(), second);
        assert_eq!(value(0, 0, 0), "#REF!");
        assert_eq!(cwm_undo(), 1);
        assert_eq!(value(0, 0, 0), "24");
        assert_eq!(cwm_redo(), 1);
        assert_eq!(cwm_undo(), 1);
        assert_eq!(cwm_sheet_select(first), 1);
        send(b"10");
        assert_eq!(cwm_csv_import(), 1);
        assert_eq!(cwm_sheet_count(), 2);
        assert_eq!(cwm_sheet_select(second), 1);
        assert_eq!(value(0, 0, 0), "30");
        assert!(!cwm_workbook_export().is_null());
        let json = read();
        cwm_clear();
        send(&json);
        assert_eq!(cwm_workbook_import(), 1);
        assert_eq!(cwm_sheet_count(), 2);
        assert_eq!(value(0, 0, 2), "$30.00");
        assert_eq!(cwm_can_undo(), 0);
        assert!(!cwm_xlsx_export().is_null());
        let xlsx = read();
        cwm_clear();
        send(&xlsx);
        assert_eq!(cwm_xlsx_import(), 1);
        assert_eq!(cwm_sheet_count(), 2);
        assert_eq!(value(0, 0, 2), "$30.00");
        send(b"not an xlsx");
        assert_eq!(cwm_xlsx_import(), 0);
        assert_eq!(value(0, 0, 2), "$30.00");
    }
    #[test]
    fn bounded_exports_and_protected_csv() {
        cwm_clear();
        STATE.with_borrow_mut(|s| s.book.protect_sheet(s.active, true).unwrap());
        send(b"9");
        assert_eq!(cwm_csv_import(), 0);
        assert_eq!(cwm_set(0, 0), 0);
        cwm_clear();
        send(b"Empty histogram");
        assert_eq!(cwm_chart_edit(0, 0, 0, 2, 1, 10), 1);
        assert!(cwm_xlsx_export().is_null());
        assert_eq!(cwm_output_len(), 0);
        cwm_clear();
        let escaped = "\u{1}".repeat(16_384);
        for sheet in 0..2 {
            if sheet == 1 {
                send(b"Second");
                assert_ne!(cwm_sheet_add(), 0);
            }
            send(escaped.as_bytes());
            for row in 0..64 {
                assert_eq!(cwm_set(row, 0), 1);
            }
        }
        assert!(cwm_workbook_export().is_null());
        assert_eq!(cwm_output_len(), 0);
    }
    #[test]
    fn charts_and_undo_active_sheet() {
        cwm_clear();
        assert_eq!(cwm_chart_count(), 0);
        assert!(cwm_chart_snapshot(0).is_null());
        send(b"Revenue");
        assert_eq!(cwm_chart_edit(0, 0, 0, 2, 1, 11), 1);
        assert_eq!(cwm_chart_count(), 1);
        assert!(!cwm_chart_snapshot(0).is_null());
        assert!(String::from_utf8(read()).unwrap().contains("Revenue"));
        assert_eq!(cwm_chart_edit(0, 0, 0, u32::MAX, 1, 0), 0);
        assert_eq!(cwm_chart_edit(0, 0, 0, 2, 1, 256), 0);
        assert_eq!(cwm_chart_edit(0, 0, 0, 2, 1, 12), 0);
        assert_eq!(cwm_chart_edit(99, 0, 0, 2, 1, 0), 0);
        send(&[255]);
        assert_eq!(cwm_chart_edit(0, 0, 0, 2, 1, 0), 0);
        assert_eq!(cwm_chart_remove(99), 0);
        assert_eq!(cwm_chart_remove(0), 1);
        assert_eq!(cwm_undo(), 1);
        assert!(!cwm_workbook_export().is_null());
        assert!(String::from_utf8(read()).unwrap().contains("\"version\":7"));
        let first = cwm_sheet_active();
        send(b"New");
        let second = cwm_sheet_add();
        assert_eq!(cwm_undo(), 1);
        assert_eq!(cwm_sheet_active(), first);
        assert_eq!(cwm_redo(), 1);
        assert_eq!(cwm_sheet_select(second), 1);
        assert_eq!(cwm_sheet_delete(), 1);
        assert_eq!(cwm_sheet_active(), first);
    }
}
