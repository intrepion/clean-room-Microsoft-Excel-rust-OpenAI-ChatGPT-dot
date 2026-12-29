use cellweave_core::{Address, Axis, AxisGroup, CellError, Sheet, Value, Workbook};
fn a(x: &str) -> Address {
    Address::parse(x).unwrap()
}
#[test]
fn manual_sizes_and_visibility_are_atomic_and_do_not_change_values() {
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("B2"), "40").unwrap();
    book.set(id, a("C1"), "=SUM(B1:B3)").unwrap();
    book.resize_rows(id, 1, 3, Some(56)).unwrap();
    assert_eq!(book.sheet(id).unwrap().row_heights().get(&2), Some(&56));
    book.hide_axis(id, Axis::Row, 1, 2, true).unwrap();
    book.hide_axis(id, Axis::Column, 1, 1, true).unwrap();
    assert_eq!(book.sheet(id).unwrap().hidden_axes(Axis::Row), vec![1, 2]);
    assert_eq!(book.sheet(id).unwrap().hidden_axes(Axis::Column), vec![1]);
    assert_eq!(book.value(id, a("C1")), Value::Number(40.));
    book.undo().unwrap();
    assert!(book.sheet(id).unwrap().hidden_axes(Axis::Column).is_empty());
    book.redo().unwrap();
    assert_eq!(book.sheet(id).unwrap().hidden_axes(Axis::Column), vec![1]);
    book.resize_rows(id, 2, 2, None).unwrap();
    assert!(!book.sheet(id).unwrap().row_heights().contains_key(&2));
    assert!(book.resize_rows(id, 0, 0, Some(1)).is_err());
    assert!(book.resize_rows(id, 4, 3, Some(40)).is_err());
}
#[test]
fn collapsed_groups_preserve_manual_hides_and_follow_structure() {
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.hide_axis(id, Axis::Row, 3, 3, true).unwrap();
    book.set_axis_group(id, Axis::Row, 2, 5, Some(true))
        .unwrap();
    assert_eq!(
        book.sheet(id).unwrap().hidden_axes(Axis::Row),
        vec![2, 3, 4, 5]
    );
    assert!(
        book.set_axis_group(id, Axis::Row, 4, 7, Some(true))
            .is_err()
    );
    book.set_axis_group(id, Axis::Row, 2, 5, Some(false))
        .unwrap();
    assert_eq!(book.sheet(id).unwrap().hidden_axes(Axis::Row), vec![3]);
    book.edit_axis(id, Axis::Row, 4, true).unwrap();
    assert_eq!(
        book.sheet(id)
            .unwrap()
            .axis_groups(Axis::Row)
            .collect::<Vec<_>>(),
        vec![AxisGroup {
            first: 2,
            last: 6,
            collapsed: false
        }]
    );
    book.edit_axis(id, Axis::Row, 1, false).unwrap();
    assert_eq!(book.sheet(id).unwrap().hidden_axes(Axis::Row), vec![2]);
    book.set_axis_group(id, Axis::Row, 1, 5, None).unwrap();
    assert!(
        book.sheet(id)
            .unwrap()
            .axis_groups(Axis::Row)
            .next()
            .is_none()
    );
    book.undo().unwrap();
    assert_eq!(book.sheet(id).unwrap().axis_groups(Axis::Row).count(), 1);
}
#[test]
fn limits_protect_metadata_and_keep_old_values() {
    let mut sheet = Sheet::default();
    assert_eq!(
        sheet.set_hidden_axes(Axis::Column, 16384, 16384, true),
        Err(CellError::Value)
    );
    assert_eq!(
        sheet.set_hidden_axes(Axis::Row, 0, 1048575, true),
        Err(CellError::Limit)
    );
    assert_eq!(
        sheet.set_axis_group(Axis::Column, 0, 0, Some(true)),
        Err(CellError::Value)
    );
    assert_eq!(sheet.set_row_heights(0, 0, Some(17)), Err(CellError::Value));
    assert!(sheet.hidden_axes(Axis::Row).is_empty());
}

#[test]
fn at_least_one_column_must_stay_visible() {
    let mut s = Sheet::default();
    assert_eq!(
        s.set_hidden_axes(Axis::Column, 0, 16383, true),
        Err(CellError::Value)
    );
    s.set_hidden_axes(Axis::Column, 0, 16380, true).unwrap();
    assert_eq!(
        s.set_axis_group(Axis::Column, 16381, 16383, Some(true)),
        Err(CellError::Value)
    );
    s.set_axis_group(Axis::Column, 16381, 16383, Some(false))
        .unwrap();
    s.set_hidden_axes(Axis::Column, 16381, 16382, true).unwrap();
    assert_eq!(
        s.set_hidden_axes(Axis::Column, 16383, 16383, true),
        Err(CellError::Value)
    );
    assert_eq!(s.hidden_axes(Axis::Column).len(), 16383);
}
