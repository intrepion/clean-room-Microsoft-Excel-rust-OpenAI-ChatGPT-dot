use cellweave_core::{Address, CellError, Value, Workbook};
fn a(s: &str) -> Address {
    Address::parse(s).unwrap()
}
#[test]
fn cross_sheet_and_incremental() {
    let mut w = Workbook::default();
    let first = w.first_sheet();
    let data = w.add_sheet("Sales 2026").unwrap();
    w.set(data, a("A1"), "4").unwrap();
    w.set(data, a("A2"), "5").unwrap();
    w.set(first, a("A1"), "=SUM('Sales 2026'!A1:A2)").unwrap();
    w.set(first, a("B1"), "=A1*2").unwrap();
    w.set(first, a("C1"), "=2+3").unwrap();
    assert_eq!(w.value(first, a("B1")), Value::Number(18.));
    assert_eq!(w.value(first, a("C1")), Value::Number(5.));
    let count = w.calculations();
    w.set(data, a("A2"), "7").unwrap();
    assert_eq!(w.value(first, a("C1")), Value::Number(5.));
    assert_eq!(w.calculations(), count);
    assert_eq!(w.value(first, a("B1")), Value::Number(22.));
    assert_eq!(w.calculations(), count + 1);
    w.undo().unwrap();
    assert_eq!(w.value(first, a("B1")), Value::Number(18.));
    w.redo().unwrap();
    assert_eq!(w.value(first, a("B1")), Value::Number(22.));
}
#[test]
fn cross_sheet_cycles_and_blank_dependencies() {
    let mut w = Workbook::default();
    let first = w.first_sheet();
    let other = w.add_sheet("Other").unwrap();
    w.set(first, a("A1"), "=Other!A1+1").unwrap();
    assert_eq!(w.value(first, a("A1")), Value::Number(1.));
    w.set(other, a("A1"), "=Sheet1!A1").unwrap();
    assert_eq!(w.value(first, a("A1")), Value::Error(CellError::Cycle));
    w.set(other, a("A1"), "8").unwrap();
    assert_eq!(w.value(first, a("A1")), Value::Number(9.));
}
#[test]
fn structural_edits_preserve_references_and_undo() {
    let mut w = Workbook::default();
    let root = w.first_sheet();
    let id = w.add_sheet("O'Brien").unwrap();
    w.set(id, a("A1"), "7").unwrap();
    w.set(
        root,
        a("A1"),
        "=SUM('O''Brien'!A1:'O''Brien'!A2, 'O''Brien'!A1)",
    )
    .unwrap();
    w.set(root, a("B1"), "O'Brien!A1").unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Number(14.));
    w.rename_sheet(id, "New data").unwrap();
    assert_eq!(
        w.input(root, a("A1")),
        "=SUM('New data'!A1:'New data'!A2, 'New data'!A1)"
    );
    assert_eq!(w.input(root, a("B1")), "O'Brien!A1");
    w.move_sheet(id, 0).unwrap();
    assert_eq!(w.first_sheet(), id);
    assert_eq!(w.value(root, a("A1")), Value::Number(14.));
    w.delete_sheet(id).unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Error(CellError::Ref));
    assert!(!w.input(root, a("A1")).contains("New data"));
    let replacement = w.add_sheet("New data").unwrap();
    w.set(replacement, a("A1"), "99").unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Error(CellError::Ref));
    w.undo().unwrap();
    w.undo().unwrap();
    w.undo().unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Number(14.));
    w.undo().unwrap();
    w.undo().unwrap();
    assert_eq!(
        w.input(root, a("A1")),
        "=SUM('O''Brien'!A1:'O''Brien'!A2, 'O''Brien'!A1)"
    );
    assert_eq!(w.first_sheet(), root);
    w.redo().unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Number(14.));
    w.set(root, a("C1"), "new edit").unwrap();
    assert!(!w.can_redo());
}
#[test]
fn bounds_and_export() {
    use cellweave_core::{MAX_SHEETS, Sheet, WorkbookEditError as E};
    let mut w = Workbook::default();
    let root = w.first_sheet();
    assert!(!w.can_undo() && !w.can_redo());
    assert_eq!(w.undo(), Err(E::NoHistory));
    assert_eq!(w.redo(), Err(E::NoHistory));
    assert_eq!(w.delete_sheet(root), Err(E::LastSheet));
    for name in ["", " space", "trailing ", "\n", "\t"] {
        assert_eq!(w.add_sheet(name), Err(E::InvalidName));
    }
    assert_eq!(w.add_sheet(&"x".repeat(129)), Err(E::InvalidName));
    assert_eq!(w.add_sheet("sheet1"), Err(E::DuplicateName));
    assert_eq!(w.set(0, a("A1"), "x"), Err(E::MissingSheet));
    assert_eq!(w.value(0, a("A1")), Value::Error(CellError::Ref));
    assert_eq!(w.rename_sheet(0, "Missing"), Err(E::MissingSheet));
    assert_eq!(w.delete_sheet(0), Err(E::MissingSheet));
    assert_eq!(w.move_sheet(0, 0), Err(E::MissingSheet));
    assert_eq!(w.move_sheet(root, 1), Err(E::Limit));
    w.move_sheet(root, 0).unwrap();
    w.rename_sheet(root, "Sheet1").unwrap();
    assert!(!w.can_undo());
    let id = w.add_sheet("Data").unwrap();
    assert_eq!(w.rename_sheet(id, "Sheet1"), Err(E::DuplicateName));
    w.replace_sheet(id, Sheet::from_csv("3,4").unwrap())
        .unwrap();
    w.set(root, a("A1"), "=SUM(Data!A1:B1)").unwrap();
    assert_eq!(w.to_csv(root).unwrap(), "7\r\n");
    assert_eq!(w.to_csv(0), Err(cellweave_core::CsvError::Invalid));
    assert_eq!(w.replace_sheet(0, Sheet::default()), Err(E::MissingSheet));
    assert_eq!(w.set(root, a("A1"), &"x".repeat(16385)), Err(E::Limit));
    for i in 2..MAX_SHEETS {
        w.add_sheet(&format!("S{i}")).unwrap();
    }
    assert_eq!(w.add_sheet("Too many"), Err(E::Limit));
    assert_eq!(w.input(root, a("A1")), "=SUM(Data!A1:B1)");
    assert!(Workbook::from_sheets(vec![]).is_err());
    assert!(Workbook::from_sheets(vec![(0, "bad".into(), Sheet::default())]).is_err());
    assert!(
        Workbook::from_sheets(vec![
            (1, "A".into(), Sheet::default()),
            (1, "B".into(), Sheet::default())
        ])
        .is_err()
    );
    assert!(Workbook::from_sheets(vec![(u32::MAX, "A".into(), Sheet::default())]).is_err());
    assert!(
        Workbook::from_sheets(vec![
            (1, "A".into(), Sheet::default()),
            (2, "a".into(), Sheet::default())
        ])
        .is_err()
    );
    let imported = Workbook::from_sheets(vec![(9, "Data".into(), Sheet::default())]).unwrap();
    assert_eq!(imported.first_sheet(), 9);
}
#[test]
fn invalid_qualifiers_recover_and_branching_history() {
    let mut w = Workbook::default();
    let root = w.first_sheet();
    for (formula, expected) in [
        ("=Absent!A1", "#REF!"),
        ("='broken!A1", "#PARSE!"),
        ("='Data'", "#PARSE!"),
        ("=SUM(Sheet1!A1:Data!A2)", "#REF!"),
        ("=SUM(Sheet1!A1:Sheet1!A2)", "#CYCLE!"),
    ] {
        w.set(root, a("A1"), formula).unwrap();
        assert_eq!(w.value(root, a("A1")).to_string(), expected);
    }
    w.set(root, a("A1"), "=Absent!A1").unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Error(CellError::Ref));
    let id = w.add_sheet("Absent").unwrap();
    w.set(id, a("A1"), "9").unwrap();
    assert_eq!(w.value(root, a("A1")), Value::Number(9.));
    for i in 0..140 {
        w.set(root, a("B1"), &i.to_string()).unwrap();
    }
    for _ in 0..128 {
        w.undo().unwrap();
    }
    assert!(!w.can_undo());
    for _ in 0..128 {
        w.redo().unwrap();
    }
    assert_eq!(w.input(root, a("B1")), "139");
}

#[test]
fn reference_rewrite_keeps_unrelated_and_invalid_formula_text() {
    let mut b = Workbook::default();
    let root = b.first_sheet();
    let s = b.add_sheet("Data").unwrap();
    let t = b.add_sheet("_Other").unwrap();
    b.set(t, a("A1"), "2").unwrap();
    b.set(s, a("A1"), "3").unwrap();
    b.set(root, a("A1"), "=Data!A1+_Other!A1").unwrap();
    b.set(root, a("A2"), "=SUM(Data!A1:_Other!A1)").unwrap();
    b.set(root, a("A3"), "=Data!A1+Data!A1").unwrap();
    b.set(root, a("A4"), "='unclosed").unwrap();
    b.set(root, a("A5"), "=1").unwrap();
    b.set(root, a("A6"), "=#REF!A1").unwrap();
    assert_eq!(b.value(root, a("A1")), Value::Number(5.));
    assert_eq!(b.value(root, a("A2")), Value::Error(CellError::Ref));
    assert_eq!(b.value(root, a("A3")), Value::Number(6.));
    b.set(s, a("A1"), "5").unwrap(); // two roots shared the same dependency
    assert_eq!(b.value(root, a("A1")), Value::Number(7.));
    assert_eq!(b.value(root, a("A3")), Value::Number(10.));
    let n = b.calculations();
    b.set(s, a("A1"), "5").unwrap();
    assert_eq!(b.value(root, a("A3")), Value::Number(10.));
    assert_eq!(b.calculations(), n);
    b.rename_sheet(s, "New").unwrap();
    assert_eq!(b.input(root, a("A1")), "='New'!A1+_Other!A1");
    assert_eq!(b.input(root, a("A4")), "='unclosed");
    assert_eq!(b.input(root, a("A5")), "=1");
    assert_eq!(b.input(root, a("A6")), "=#REF!A1");
    assert!(b.add_sheet("a\nb").is_err());
}
#[test]
fn bounds_on_whole_book_and_history() {
    use cellweave_core::{MAX_BOOK_CELLS, MAX_SHEETS, Sheet};
    let too_many = (1..=MAX_SHEETS + 1)
        .map(|id| (id as u32, format!("S{id}"), Sheet::default()))
        .collect();
    assert!(Workbook::from_sheets(too_many).is_err());
    let mut large = Sheet::default();
    let payload = "x".repeat(16384);
    for row in 0..64 {
        large.set(Address::new(row, 0).unwrap(), &payload).unwrap();
    }
    let sheets: Vec<_> = (1..=5)
        .map(|i| (i, format!("S{i}"), large.clone()))
        .collect();
    assert!(Workbook::from_sheets(sheets).is_err());
    let mut book = Workbook::from_sheets(
        (1..=4)
            .map(|i| (i, format!("S{i}"), large.clone()))
            .collect(),
    )
    .unwrap();
    let extra = book.add_sheet("Extra").unwrap();
    assert!(book.set(extra, a("A1"), "x").is_err());
    assert!(book.replace_sheet(extra, large.clone()).is_err());
    for i in 0..3 {
        book.rename_sheet(extra, &format!("Extra{i}")).unwrap();
    }
    assert!(book.can_undo());
    // 100k workbook cells are bounded independently from input bytes.
    let mut many = Sheet::default();
    for i in 0..MAX_BOOK_CELLS {
        many.set(Address::new(i as u32, 0).unwrap(), "x").unwrap();
    }
    assert!(many.set(a("B1"), "x").is_err());
    let mut b = Workbook::from_sheet(many);
    assert!(b.set(b.first_sheet(), a("B1"), "x").is_err());
    assert!(b.add_sheet("Large history").is_err()); // structural history exceeds its budget
    assert_eq!(b.sheets().count(), 1);
}
#[test]
fn cache_eviction_preserves_values() {
    let mut w = Workbook::default();
    let id = w.first_sheet();
    for row in 0..4100 {
        let a = Address::new(row, 0).unwrap();
        w.set(id, a, "=1+2").unwrap();
        assert_eq!(w.value(id, a), Value::Number(3.));
    }
    let count = w.calculations();
    assert_eq!(w.value(id, a("A1")), Value::Number(3.));
    assert_eq!(w.calculations(), count + 1);
    // A handful of large disjoint caches exceeds the edge budget without
    // exceeding the per-formula work budget (range cells are charged twice).
    let data = w.add_sheet("Data").unwrap();
    for r in 1..=6 {
        w.set(id, Address::new(r, 1).unwrap(), "=SUM(Data!A1:A40000)")
            .unwrap();
        assert_eq!(w.value(id, Address::new(r, 1).unwrap()), Value::Number(0.));
    }
    w.set(data, a("A1"), "5").unwrap();
    assert_eq!(w.value(id, a("B2")), Value::Number(5.));
}

#[test]
fn mixed_and_absolute_references_recalculate_across_sheets() {
    use cellweave_core::{Address, Value, Workbook};
    let mut book = Workbook::default();
    let first = book.first_sheet();
    let data = book.add_sheet("April sales").unwrap();
    let a1 = Address::parse("A1").unwrap();
    let a2 = Address::parse("A2").unwrap();
    let b1 = Address::parse("B1").unwrap();
    book.set(data, a1, "3").unwrap();
    book.set(data, a2, "5").unwrap();
    book.set(first, a1, "2").unwrap();
    book.set(first, b1, "=SUM('April sales'!$A$1:$A2)+A$1+$A1")
        .unwrap();
    assert_eq!(book.value(first, b1), Value::Number(12.));
    book.set(data, a2, "8").unwrap();
    assert_eq!(book.value(first, b1), Value::Number(15.));
    book.rename_sheet(data, "May").unwrap();
    assert_eq!(book.value(first, b1), Value::Number(15.));
    book.undo().unwrap();
    assert_eq!(book.value(first, b1), Value::Number(15.));
}

#[test]
fn malformed_absolute_references_remain_errors() {
    use cellweave_core::{Address, CellError, Value, Workbook};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let a1 = Address::parse("A1").unwrap();
    for formula in ["=$$A1", "=A$$1", "=$A0", "=$XFE1", "=A1$", "=$1", "=A$"] {
        book.set(id, a1, formula).unwrap();
        assert!(
            matches!(
                book.value(id, a1),
                Value::Error(CellError::Ref | CellError::Parse)
            ),
            "{formula}"
        );
    }
}

#[test]
fn range_edit_is_atomic_and_retains_unaffected_cached_roots() {
    use cellweave_core::{Address, Value, Workbook, WorkbookEditError};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let a = |name| Address::parse(name).unwrap();
    book.set(id, a("A1"), "1").unwrap();
    book.set(id, a("A2"), "2").unwrap();
    book.set(id, a("B1"), "=SUM(A1:A2)").unwrap();
    book.set(id, a("B2"), "=100").unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(3.));
    assert_eq!(book.value(id, a("B2")), Value::Number(100.));
    let before = book.calculations();
    book.set_many(id, &[(a("A1"), "4".into()), (a("A2"), "7".into())])
        .unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(11.));
    assert_eq!(book.value(id, a("B2")), Value::Number(100.));
    assert_eq!(book.calculations(), before + 1);
    assert_eq!(
        book.set_many(id, &[(a("A1"), "99".into()), (a("A2"), "x".repeat(16385))]),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(book.input(id, a("A1")), "4");
    assert_eq!(book.input(id, a("A2")), "7");
    book.undo().unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(3.));
    book.set_many(id, &[(a("A1"), "1".into())]).unwrap(); // no-op must preserve redo
    book.redo().unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(11.));
    assert_eq!(
        book.set_many(999, &[]),
        Err(WorkbookEditError::MissingSheet)
    );
    book.set_many(
        id,
        &[
            (a("A1"), "5".into()),
            (a("A1"), "6".into()),
            (a("A2"), "".into()),
        ],
    )
    .unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(6.));
    book.undo().unwrap();
    assert_eq!(book.value(id, a("B1")), Value::Number(11.));
}

#[test]
fn bounded_rectangle_copy_handles_overlap_mixed_anchors_and_sheet_transfer() {
    use cellweave_core::{Address, Workbook, WorkbookEditError};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let next = book.add_sheet("Next").unwrap();
    let a = |name| Address::parse(name).unwrap();
    book.set(id, a("A1"), "5").unwrap();
    book.set(id, a("A2"), "=A1+$A$1").unwrap();
    book.copy_range(id, a("A1"), a("A2"), id, a("A2")).unwrap();
    assert_eq!(book.input(id, a("A2")), "5");
    assert_eq!(book.input(id, a("A3")), "=A2+$A$1");
    book.undo().unwrap();
    assert_eq!(book.input(id, a("A2")), "=A1+$A$1");
    assert_eq!(book.input(id, a("A3")), "");
    book.copy_range(id, a("A2"), a("A1"), next, a("B2"))
        .unwrap();
    assert_eq!(book.input(next, a("B2")), "5");
    assert_eq!(book.input(next, a("B3")), "=B2+$A$1");
    assert_eq!(
        book.copy_range(id, a("A1"), a("A2"), next, a("XFD1048576")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.copy_range(id, a("A1"), a("XFD1048576"), next, a("A1")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.copy_range(999, a("A1"), a("A1"), next, a("A1")),
        Err(WorkbookEditError::MissingSheet)
    );
}

#[test]
fn axis_edits_move_cells_and_adjust_references_in_all_sheets() {
    use cellweave_core::{Address, Axis, Value, Workbook};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("Costs '24").unwrap();
    let a = |s| Address::parse(s).unwrap();
    book.set(id, a("A1"), "2").unwrap();
    book.set(id, a("A2"), "3").unwrap();
    book.set(id, a("A3"), "4").unwrap();
    book.set(id, a("C1"), "=SUM($A$1:A3)").unwrap();
    book.set(other, a("A1"), "=SUM(Sheet1!$A$1:A3)").unwrap();
    book.set(other, a("A2"), "=Sheet1!$A$2").unwrap();
    book.set(other, a("A3"), "=SUM(Sheet1!A3:A1)").unwrap();
    book.edit_axis(id, Axis::Row, 1, true).unwrap();
    assert_eq!(book.input(id, a("A2")), "");
    assert_eq!(book.input(id, a("A3")), "3");
    assert_eq!(book.input(id, a("C1")), "=SUM($A$1:A4)");
    assert_eq!(book.input(other, a("A2")), "=Sheet1!$A$3");
    assert_eq!(book.value(other, a("A1")), Value::Number(9.));
    book.edit_axis(id, Axis::Row, 2, false).unwrap();
    assert_eq!(book.input(other, a("A2")), "=#REF!");
    assert_eq!(book.value(other, a("A1")), Value::Number(6.));
    assert_eq!(book.value(other, a("A3")), Value::Number(6.));
    book.edit_axis(id, Axis::Column, 0, true).unwrap();
    assert_eq!(book.input(id, a("D1")), "=SUM($B$1:B3)");
    assert_eq!(book.input(other, a("A1")), "=SUM(Sheet1!$B$1:B3)");
    book.undo().unwrap();
    book.undo().unwrap();
    book.undo().unwrap();
    assert_eq!(book.input(id, a("A2")), "3");
    assert_eq!(book.input(other, a("A2")), "=Sheet1!$A$2");
    book.redo().unwrap();
    assert_eq!(book.value(other, a("A1")), Value::Number(9.));
}
#[test]
fn axis_edits_shrink_ranges_at_either_endpoint_and_reject_overflow() {
    use cellweave_core::{Address, Axis, CellError, Value, Workbook, WorkbookEditError};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("O'Brien").unwrap();
    let a = |s| Address::parse(s).unwrap();
    for (i, v) in ["1", "2", "3"].iter().enumerate() {
        book.set(other, Address::new(i as u32, 0).unwrap(), v)
            .unwrap();
    }
    book.set(id, a("A1"), "=SUM('O''Brien'!A1:A3)").unwrap();
    book.set(id, a("A2"), "=SUM('O''Brien'!A3:A1)").unwrap();
    book.set(id, a("A3"), "=SUM('O''Brien'!A1:A1)").unwrap();
    book.edit_axis(other, Axis::Row, 0, false).unwrap();
    assert_eq!(book.value(id, a("A1")), Value::Number(5.));
    assert_eq!(book.value(id, a("A2")), Value::Number(5.));
    assert_eq!(book.value(id, a("A3")), Value::Error(CellError::Ref));
    book.edit_axis(other, Axis::Row, 1, false).unwrap();
    assert_eq!(book.value(id, a("A1")), Value::Number(2.));
    assert_eq!(book.value(id, a("A2")), Value::Number(2.));
    book.set(other, a("XFD1048576"), "last").unwrap();
    assert_eq!(
        book.edit_axis(other, Axis::Column, 0, true),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.edit_axis(other, Axis::Row, 0, true),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(book.input(other, a("XFD1048576")), "last");
    assert_eq!(
        book.edit_axis(other, Axis::Column, 16384, false),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.edit_axis(999, Axis::Row, 0, false),
        Err(WorkbookEditError::MissingSheet)
    );
}

#[test]
fn style_and_geometry_are_sparse_undoable_and_follow_axes() {
    use cellweave_core::{
        Address, Axis, CellStyle, DEFAULT_COLUMN_WIDTH, Workbook, WorkbookEditError,
    };
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "5").unwrap();
    book.set(id, a("B1"), "=A1*2").unwrap();
    assert_eq!(book.value(id, a("B1")).to_string(), "10");
    let count = book.calculations();
    book.format_range(id, a("A1"), a("B2"), 8, 1).unwrap();
    book.format_range(id, a("B2"), a("A1"), 8, 8).unwrap();
    book.format_range(id, a("A1"), a("A1"), 9, 1).unwrap();
    assert_eq!(book.sheet(id).unwrap().style(a("A1")).words()[0], 8);
    assert_eq!(book.sheet(id).unwrap().style(a("B2")).words()[0], 9);
    assert_eq!(book.value(id, a("B1")).to_string(), "10");
    assert_eq!(book.calculations(), count);
    book.resize_column(id, 0, 256).unwrap();
    assert_eq!(book.sheet(id).unwrap().column_width(0), 256);
    assert_eq!(
        book.sheet(id).unwrap().column_width(1),
        DEFAULT_COLUMN_WIDTH
    );
    assert_eq!(
        book.sheet(id).unwrap().column_widths().collect::<Vec<_>>(),
        vec![(0, 256)]
    );
    assert_eq!(
        book.format_range(id, a("A1"), a("B2"), 8, 3),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.format_range(id, a("A1"), a("B2"), 2, 100),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.format_range(id, a("A1"), a("XFD1048576"), 8, 1),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.format_range(999, a("A1"), a("B2"), 0, 0),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        book.resize_column(999, 0, 100),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(book.resize_column(id, 0, 10), Err(WorkbookEditError::Limit));
    book.edit_axis(id, Axis::Column, 0, true).unwrap();
    assert_eq!(book.sheet(id).unwrap().style(a("C2")).words()[0], 9);
    assert_eq!(book.sheet(id).unwrap().column_width(1), 256);
    book.edit_axis(id, Axis::Row, 0, true).unwrap();
    assert_eq!(book.sheet(id).unwrap().style(a("C3")).words()[0], 9);
    book.undo().unwrap();
    book.undo().unwrap();
    assert_eq!(book.sheet(id).unwrap().style(a("B2")).words()[0], 9);
    book.format_range(id, a("A1"), a("B2"), 7, 0).unwrap();
    assert_eq!(book.sheet(id).unwrap().styles().count(), 0);
    book.resize_column(id, 0, DEFAULT_COLUMN_WIDTH).unwrap();
    assert!(!book.sheet(id).unwrap().has_presentation());
    book.undo().unwrap();
    book.undo().unwrap();
    assert_ne!(book.sheet(id).unwrap().style(a("B2")), CellStyle::default());
    book.redo().unwrap();
    book.redo().unwrap();
    assert!(!book.sheet(id).unwrap().has_presentation());
}

#[test]
fn style_numbers_dates_and_limits() {
    use cellweave_core::{
        Address, Axis, CellError, CellStyle, MAX_PRESENTATION_ITEMS, Sheet, Value, Workbook,
        WorkbookEditError,
    };
    let plain = CellStyle::default();
    assert_eq!(plain.display(&Value::Number(1.25)), "1.25");
    assert_eq!(
        plain
            .with_field(6, 1)
            .unwrap()
            .display(&Value::Number(1.25)),
        "1.25"
    );
    assert_eq!(
        plain.with_field(6, 2).unwrap().display(&Value::Number(1.2)),
        "$1.20"
    );
    assert_eq!(
        plain
            .with_field(6, 3)
            .unwrap()
            .display(&Value::Number(0.25)),
        "25.00%"
    );
    let date = plain.with_field(6, 4).unwrap();
    for (serial, label) in [
        (1.0, "1900-01-01"),
        (32.0, "1900-02-01"),
        (59.0, "1900-02-28"),
        (60.0, "1900-02-29"),
        (61.0, "1900-03-01"),
        (25569.0, "1970-01-01"),
        (2958465.0, "9999-12-31"),
        (0.0, "0"),
    ] {
        assert_eq!(date.display(&Value::Number(serial)), label);
    }
    assert_eq!(date.display(&Value::Text("25569".into())), "25569");
    assert_eq!(date.display(&Value::Error(CellError::Ref)), "#REF!");
    for (field, value) in [
        (0, 32),
        (1, 3),
        (2, 7),
        (2, 33),
        (3, 0x1000000),
        (4, 0x1000001),
        (5, 4),
        (6, 9),
        (7, 0),
    ] {
        assert!(plain.with_field(field, value).is_none());
    }
    let style = plain.with_field(0, 1).unwrap();
    let mut sheet = Sheet::default();
    for r in 0..MAX_PRESENTATION_ITEMS {
        sheet
            .set_style(Address::new(r as u32, 0).unwrap(), style)
            .unwrap();
    }
    assert!(
        sheet
            .set_style(
                Address::new(MAX_PRESENTATION_ITEMS as u32, 0).unwrap(),
                style
            )
            .is_err()
    );
    assert!(sheet.set_column_width(0, 100).is_err());
    sheet.set_style(Address::new(0, 0).unwrap(), plain).unwrap();
    sheet.set_column_width(0, 100).unwrap();
    assert!(
        Workbook::from_sheets(vec![
            (1, "One".into(), sheet.clone()),
            (2, "Two".into(), sheet)
        ])
        .is_err()
    );
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let end = Address::parse("XFD1048576").unwrap();
    book.format_range(id, end, end, 8, 1).unwrap();
    assert_eq!(
        book.edit_axis(id, Axis::Row, 0, true),
        Err(WorkbookEditError::Limit)
    );
    book.edit_axis(id, Axis::Row, 1048575, false).unwrap();
    book.resize_column(id, 16383, 200).unwrap();
    assert_eq!(
        book.edit_axis(id, Axis::Column, 0, true),
        Err(WorkbookEditError::Limit)
    );
    book.edit_axis(id, Axis::Column, 16383, false).unwrap();
    assert!(!book.sheet(id).unwrap().has_presentation());
}

#[test]
fn copied_styles_and_values_are_one_history_action() {
    use cellweave_core::{Address, CellStyle, Workbook, WorkbookEditError};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("Other").unwrap();
    let a = Address::parse("A1").unwrap();
    let b = Address::parse("B1").unwrap();
    let yellow = CellStyle::default().with_field(4, 0xfcd34d).unwrap();
    book.set_many_styled(id, &[(a, "5".into())], &[(a, yellow)])
        .unwrap();
    book.copy_range(id, a, a, other, b).unwrap();
    assert_eq!(book.input(other, b), "5");
    assert_eq!(book.sheet(other).unwrap().style(b), yellow);
    book.undo().unwrap();
    assert_eq!(book.input(other, b), "");
    assert_eq!(book.sheet(other).unwrap().style(b), CellStyle::default());
    book.redo().unwrap();
    assert_eq!(
        book.set_many_styled(
            other,
            &[(b, "X".repeat(16385))],
            &[(b, CellStyle::default())]
        ),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(book.sheet(other).unwrap().style(b), yellow);
    book.set_many_styled(other, &[], &[(b, CellStyle::default())])
        .unwrap();
    assert_eq!(book.input(other, b), "5");
    assert_eq!(book.sheet(other).unwrap().style(b), CellStyle::default());
}

#[test]
fn conditional_fill_reacts_to_results_and_structural_edits() {
    use cellweave_core::{
        Address, Axis, CellStyle, ConditionalRule, DEFAULT_BACKGROUND, Workbook, WorkbookEditError,
    };
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let rule = ConditionalRule::new(a("A2"), a("A1"), 0, 10., 0xff0000).unwrap();
    assert_eq!(rule.parts(), (a("A1"), a("A2"), 0, 10., 0xff0000));
    book.conditional_rule(id, rule).unwrap();
    book.set(id, a("A1"), "=B1*2").unwrap();
    book.set(id, a("B1"), "7").unwrap();
    assert_eq!(book.display_style(id, a("A1")).words()[4], 0xff0000);
    assert_eq!(
        book.sheet(id).unwrap().style(a("A1")).words()[4],
        DEFAULT_BACKGROUND
    );
    assert_eq!(book.display_style(id, a("B1")), CellStyle::default());
    assert_eq!(book.display_style(999, a("A1")), CellStyle::default());
    book.set(id, a("B1"), "5").unwrap();
    assert_eq!(
        book.display_style(id, a("A1")).words()[4],
        DEFAULT_BACKGROUND
    );
    for (comparison, threshold, expected) in [
        (1, 11., true),
        (2, 10., true),
        (3, 10., false),
        (4, 10., true),
        (5, 9., false),
    ] {
        book.clear_conditions(id, a("A1"), a("A1")).unwrap();
        book.conditional_rule(
            id,
            ConditionalRule::new(a("A1"), a("A1"), comparison, threshold, 0xffff00).unwrap(),
        )
        .unwrap();
        assert_eq!(
            book.display_style(id, a("A1")).words()[4],
            if expected {
                0xffff00
            } else {
                DEFAULT_BACKGROUND
            }
        );
    }
    book.conditional_rule(
        id,
        ConditionalRule::new(a("A1"), a("A2"), 4, 10., 0x123456).unwrap(),
    )
    .unwrap();
    assert_eq!(book.display_style(id, a("A1")).words()[4], 0x123456);
    book.edit_axis(id, Axis::Row, 0, true).unwrap();
    assert_eq!(book.display_style(id, a("A2")).words()[4], 0x123456);
    book.clear_conditions(id, a("A2"), a("A2")).unwrap();
    assert_eq!(
        book.display_style(id, a("A2")).words()[4],
        DEFAULT_BACKGROUND
    );
    book.undo().unwrap();
    assert_eq!(book.display_style(id, a("A2")).words()[4], 0x123456);
    book.set(id, a("A2"), "text").unwrap();
    assert_eq!(
        book.display_style(id, a("A2")).words()[4],
        DEFAULT_BACKGROUND
    );
    for (comparison, threshold, color) in [(6, 1., 0), (0, f64::NAN, 0), (0, 1., 0x1000000)] {
        assert!(ConditionalRule::new(a("A1"), a("A1"), comparison, threshold, color).is_none());
    }
    assert_eq!(
        book.conditional_rule(999, rule),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        book.clear_conditions(999, a("A1"), a("A1")),
        Err(WorkbookEditError::MissingSheet)
    );
    let mut sheet = cellweave_core::Sheet::default();
    for _ in 0..256 {
        sheet.add_conditional_rule(rule).unwrap();
    }
    assert!(sheet.add_conditional_rule(rule).is_err());
}

#[test]
fn cross_sheet_cut_retargets_dependents_and_preserves_moved_formula_sources() {
    use cellweave_core::{Address, CellRange, CellStyle, Workbook};
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let sheet = book.first_sheet();
    let other = book.add_sheet("O'Brien").unwrap();
    book.set(sheet, a("A1"), "7").unwrap();
    book.set(sheet, a("A2"), "=A1*B1").unwrap();
    book.set(sheet, a("B1"), "3").unwrap();
    book.set(sheet, a("C1"), "=SUM(A1:A2)").unwrap();
    book.set(other, a("A1"), "=Sheet1!$A$2").unwrap();
    book.format_range(sheet, a("A1"), a("A2"), 4, 0x123456)
        .unwrap();
    let source = CellRange::new(a("A1"), a("A2"));
    book.move_range(sheet, source, other, a("B2")).unwrap();
    assert_eq!(book.input(sheet, a("A1")), "");
    assert_eq!(book.input(other, a("B2")), "7");
    assert_eq!(book.input(other, a("B3")), "=B2*'Sheet1'!B1");
    assert_eq!(book.value(other, a("B3")).to_string(), "21");
    assert_eq!(book.input(sheet, a("C1")), "=SUM('O''Brien'!B2:B3)");
    assert_eq!(book.value(sheet, a("C1")).to_string(), "28");
    assert_eq!(book.input(other, a("A1")), "=$B$3");
    assert_eq!(
        book.sheet(other).unwrap().style(a("B2")).words()[4],
        0x123456
    );
    assert_eq!(
        book.sheet(sheet).unwrap().style(a("A1")),
        CellStyle::default()
    );
    book.undo().unwrap();
    assert_eq!(book.input(sheet, a("A2")), "=A1*B1");
    book.redo().unwrap();
    assert_eq!(book.value(sheet, a("C1")).to_string(), "28");
}
#[test]
fn cut_overlap_and_partial_reference_rejection_are_atomic() {
    use cellweave_core::{Address, CellRange, Workbook, WorkbookEditError};
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "1").unwrap();
    book.set(id, a("A2"), "2").unwrap();
    book.set(id, a("A3"), "3").unwrap();
    book.set(id, a("B1"), "=SUM(A1:A3)").unwrap();
    let source = CellRange::new(a("A1"), a("A2"));
    assert_eq!(
        book.move_range(id, source, id, a("A2")),
        Err(WorkbookEditError::PartialReference)
    );
    assert_eq!(book.input(id, a("A1")), "1");
    book.set(id, a("B1"), "=SUM(A1:A2)").unwrap();
    book.move_range(id, source, id, a("A2")).unwrap();
    assert_eq!(book.input(id, a("A1")), "");
    assert_eq!(book.input(id, a("A2")), "1");
    assert_eq!(book.input(id, a("A3")), "2");
    assert_eq!(book.input(id, a("B1")), "=SUM(A2:A3)");
    assert_eq!(
        book.move_range(id, source, id, a("XFD1048576")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.move_range(id, CellRange::new(a("A1"), a("XFD1048576")), id, a("A1")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.move_range(999, source, id, a("A1")),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        book.move_range(id, source, 999, a("A1")),
        Err(WorkbookEditError::MissingSheet)
    );
    book.move_range(id, source, id, a("A1")).unwrap();
    assert_eq!(book.input(id, a("A3")), "2");
    book.undo().unwrap();
    assert_eq!(book.input(id, a("A3")), "3");
}

#[test]
fn merged_cells_reject_hidden_data_and_follow_history_structural_edits_and_transfers() {
    use cellweave_core::{Address, Axis, CellRange, Workbook, WorkbookEditError};
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("Other").unwrap();
    book.set(id, a("A1"), "Title").unwrap();
    book.set(id, a("B1"), "Unmerged data").unwrap();
    assert_eq!(
        book.merge(id, r("A1", "B2")),
        Err(WorkbookEditError::MergedCells)
    );
    book.set(id, a("B1"), "").unwrap();
    book.merge(id, r("B2", "A1")).unwrap();
    assert_eq!(
        book.sheet(id).unwrap().merged_range(a("B2")),
        Some(r("A1", "B2"))
    );
    assert!(book.set(id, a("B2"), "hidden").is_err());
    assert!(book.set_many(id, &[(a("B2"), "hidden".into())]).is_err());
    assert_eq!(
        book.merge(id, r("B2", "C3")),
        Err(WorkbookEditError::MergedCells)
    );
    assert_eq!(
        book.merge(id, r("C1", "C1")),
        Err(WorkbookEditError::MergedCells)
    );
    assert_eq!(
        book.merge(999, r("A1", "A2")),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        book.unmerge(999, r("A1", "A2")),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        book.move_range(id, r("A1", "A2"), other, a("A1")),
        Err(WorkbookEditError::MergedCells)
    );
    assert_eq!(
        book.copy_range(id, a("A1"), a("A2"), other, a("A1")),
        Err(WorkbookEditError::MergedCells)
    );
    book.copy_range(id, a("A1"), a("B2"), other, a("C3"))
        .unwrap();
    assert_eq!(book.input(other, a("C3")), "Title");
    assert_eq!(
        book.sheet(other).unwrap().merged_range(a("D4")),
        Some(r("C3", "D4"))
    );
    book.move_range(id, r("A1", "B2"), other, a("A1")).unwrap();
    assert_eq!(book.sheet(id).unwrap().merged_ranges().count(), 0);
    assert_eq!(
        book.sheet(other).unwrap().merged_range(a("B1")),
        Some(r("A1", "B2"))
    );
    assert_eq!(
        book.move_range(other, r("A1", "B2"), other, a("B2")),
        Err(WorkbookEditError::MergedCells)
    ); // partial overlap existing C3:D4
    book.edit_axis(other, Axis::Column, 1, true).unwrap();
    assert_eq!(
        book.sheet(other).unwrap().merged_range(a("C2")),
        Some(r("A1", "C2"))
    );
    book.edit_axis(other, Axis::Row, 0, false).unwrap();
    assert_eq!(
        book.sheet(other).unwrap().merged_range(a("C1")),
        Some(r("A1", "C1"))
    );
    book.unmerge(other, r("B1", "B1")).unwrap();
    assert!(book.sheet(other).unwrap().merged_range(a("C1")).is_none());
    book.undo().unwrap();
    assert!(book.sheet(other).unwrap().merged_range(a("C1")).is_some());
    book.redo().unwrap();
    book.set(other, a("B1"), "now editable").unwrap();
}

#[test]
fn merge_and_rule_edge_cases_cover_geometry_capacity_and_transfers() {
    use cellweave_core::{
        Address, Axis, CellRange, CellStyle, ConditionalRule, MAX_PRESENTATION_ITEMS, Sheet,
        Workbook, WorkbookEditError,
    };
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("Other").unwrap();
    let rule = ConditionalRule::new(a("C3"), a("D4"), 0, 0., 0x123456).unwrap();
    book.conditional_rule(id, rule).unwrap();
    for pos in ["A1", "E3", "C8", "C1"] {
        assert!(!rule.contains(a(pos)));
    }
    for pos in ["A1", "E3", "C8", "C1"] {
        book.clear_conditions(id, a(pos), a(pos)).unwrap();
    }
    assert_eq!(book.sheet(id).unwrap().conditional_rules().count(), 1);
    book.copy_range(id, a("C3"), a("D4"), other, a("A1"))
        .unwrap();
    assert_eq!(book.sheet(other).unwrap().conditional_rules().count(), 1);
    book.format_range(id, a("A1"), a("A1"), 8, 1).unwrap();
    book.move_range(id, r("C3", "D4"), other, a("C1")).unwrap();
    assert_eq!(book.sheet(id).unwrap().conditional_rules().count(), 0);
    assert_eq!(book.sheet(other).unwrap().conditional_rules().count(), 2);
    assert_eq!(book.sheet(id).unwrap().style(a("A1")).words()[0], 1);
    book.merge(id, r("A3", "B3")).unwrap();
    assert_eq!(
        book.copy_range(other, a("C1"), a("C1"), id, a("B3")),
        Err(WorkbookEditError::MergedCells)
    );
    book.copy_range(other, a("C1"), a("D1"), id, a("A3"))
        .unwrap();
    assert!(book.sheet(id).unwrap().merged_range(a("A3")).is_none());
    book.merge(id, r("A5", "B5")).unwrap();
    book.move_range(id, r("A5", "B5"), id, a("B5")).unwrap();
    assert!(book.sheet(id).unwrap().merged_range(a("C5")).is_some());
    book.edit_axis(id, Axis::Column, 2, false).unwrap();
    assert!(book.sheet(id).unwrap().merged_range(a("B5")).is_none());
    book.merge(id, r("A8", "B8")).unwrap();
    book.edit_axis(id, Axis::Row, 7, false).unwrap();
    assert!(book.sheet(id).unwrap().merged_range(a("A8")).is_none());
    book.merge(id, r("XFC1", "XFD1")).unwrap();
    assert_eq!(
        book.edit_axis(id, Axis::Column, 0, true),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.merge(id, r("A1", "XFD1048576")),
        Err(WorkbookEditError::MergedCells)
    );
    let mut sheet = Sheet::default();
    for i in 0..256 {
        let x = Address::new(i, 0).unwrap();
        let y = Address::new(i, 1).unwrap();
        sheet.add_merged_range(CellRange::new(x, y)).unwrap();
    }
    assert!(sheet.add_merged_range(r("A300", "B300")).is_err());
    // Conditions alone must disappear when their only axis is deleted.
    book.conditional_rule(
        id,
        ConditionalRule::new(a("A50"), a("B50"), 0, 0., 0).unwrap(),
    )
    .unwrap();
    book.edit_axis(id, Axis::Row, 49, false).unwrap();
    assert!(book.sheet(id).unwrap().row_heights().is_empty());
    let style = CellStyle::default().with_field(0, 1).unwrap();
    let mut full = Sheet::default();
    for row in 0..MAX_PRESENTATION_ITEMS {
        full.set_style(Address::new(row as u32, 0).unwrap(), style)
            .unwrap();
    }
    assert!(full.add_conditional_rule(rule).is_err());
    assert!(full.add_merged_range(r("A1", "B1")).is_err());
}

#[test]
fn conditional_expression_dependencies_are_lazy_and_rename_keeps_string_literals() {
    use cellweave_core::{Address, Value, Workbook};
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let one = book.first_sheet();
    let two = book.add_sheet("Data").unwrap();
    book.set(two, a("A1"), "4").unwrap();
    book.set(one, a("A1"), "TRUE").unwrap();
    book.set(one, a("A2"), "=IF(A1,Data!A1,B1)").unwrap();
    book.set(one, a("B1"), "=1/0").unwrap();
    assert_eq!(book.value(one, a("A2")), Value::Number(4.));
    let count = book.calculations();
    book.set(one, a("B1"), "9").unwrap();
    assert_eq!(book.value(one, a("A2")), Value::Number(4.));
    assert_eq!(book.calculations(), count);
    book.set(one, a("A1"), "FALSE").unwrap();
    assert_eq!(book.value(one, a("A2")), Value::Number(9.));
    book.set(
        one,
        a("C1"),
        "=IF(FALSE,\"Data!A1\",\"Data!A1\"\"Data!B2\")",
    )
    .unwrap();
    book.rename_sheet(two, "New").unwrap();
    assert_eq!(
        book.input(one, a("C1")),
        "=IF(FALSE,\"Data!A1\",\"Data!A1\"\"Data!B2\")"
    );
    assert_eq!(
        book.value(one, a("C1")),
        Value::Text("Data!A1\"Data!B2".into())
    );
    book.set(one, a("A3"), "=XLOOKUP(4,New!A1:A1,New!A1:A1)")
        .unwrap();
    assert_eq!(book.value(one, a("A3")), Value::Number(4.));
    book.set(one, a("A4"), "=SUMIF(New!A1:New!A1,4,New!A1)")
        .unwrap();
    assert_eq!(book.value(one, a("A4")), Value::Number(4.));
}

#[test]
fn sorting_rows_stably_copies_relative_formulas_styles_and_undo() {
    use cellweave_core::{Address, CellRange, Workbook, WorkbookEditError};
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let id = book.first_sheet();
    for (cell, v) in [
        ("A1", "Name"),
        ("B1", "Qty"),
        ("A2", "Zed"),
        ("B2", "3"),
        ("C2", "=B2*2"),
        ("A3", "Ana"),
        ("B3", "1"),
        ("C3", "=B3*2"),
        ("A4", "Ben"),
        ("B4", "1"),
        ("C4", "=B4*2"),
        ("A5", "Empty"),
    ] {
        book.set(id, a(cell), v).unwrap();
    }
    book.format_range(id, a("A2"), a("A2"), 4, 0x112233)
        .unwrap();
    let range = CellRange::new(a("A2"), a("C5"));
    book.sort_rows(id, range, 1, false).unwrap();
    assert_eq!(book.input(id, a("A2")), "Ana");
    assert_eq!(book.input(id, a("A3")), "Ben");
    assert_eq!(book.input(id, a("A4")), "Zed");
    assert_eq!(book.input(id, a("A5")), "Empty");
    assert_eq!(book.input(id, a("C4")), "=B4*2");
    assert_eq!(book.value(id, a("C4")).to_string(), "6");
    assert_eq!(book.sheet(id).unwrap().style(a("A4")).words()[4], 0x112233);
    book.undo().unwrap();
    assert_eq!(book.input(id, a("A2")), "Zed");
    book.sort_rows(id, range, 1, true).unwrap();
    assert_eq!(book.input(id, a("A2")), "Zed");
    assert_eq!(book.input(id, a("A5")), "Empty");
    book.merge(id, CellRange::new(a("D2"), a("E2"))).unwrap();
    assert_eq!(
        book.sort_rows(id, CellRange::new(a("A2"), a("E5")), 1, false),
        Err(WorkbookEditError::MergedCells)
    );
    assert!(book.sort_rows(id, range, 4, false).is_err());
    assert!(
        book.sort_rows(id, CellRange::new(a("A1"), a("XFD1048576")), 0, false)
            .is_err()
    );
}

#[test]
fn sparse_find_and_replace_uses_raw_text_and_one_undo() {
    use cellweave_core::{Address, Workbook};
    let a = |s| Address::parse(s).unwrap();
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "é CAT cat").unwrap();
    book.set(id, a("C7"), "cat").unwrap();
    book.set(id, a("XFD1048576"), "CAT").unwrap();
    assert_eq!(
        book.find_next(id, "cat", a("A1"), false).unwrap(),
        Some(a("C7"))
    );
    assert_eq!(
        book.find_next(id, "cat", a("XFD1048576"), false).unwrap(),
        Some(a("A1"))
    );
    assert_eq!(
        book.find_next(id, "CAT", a("A1"), true).unwrap(),
        Some(a("XFD1048576"))
    );
    assert_eq!(book.find_next(id, "nothing", a("A1"), true).unwrap(), None);
    assert_eq!(book.replace_all(id, "cat", "dog", false).unwrap(), 3);
    assert_eq!(book.input(id, a("A1")), "é dog dog");
    assert_eq!(book.input(id, a("XFD1048576")), "dog");
    book.undo().unwrap();
    assert_eq!(book.input(id, a("A1")), "é CAT cat");
    assert_eq!(book.replace_all(id, "CAT", "bird", true).unwrap(), 2);
    assert_eq!(book.input(id, a("A1")), "é bird cat");
    assert!(book.replace_all(id, "", "x", true).is_err());
    assert!(
        book.replace_all(id, "bird", &"x".repeat(16385), true)
            .is_err()
    );
    assert_eq!(book.input(id, a("A1")), "é bird cat");
}

#[test]
fn list_validation_enforces_atomic_edits_and_moves_with_complete_ranges() {
    use cellweave_core::{Address, Axis, CellRange, ValidationRule, Workbook};
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let other = book.add_sheet("Other").unwrap();
    let rule = ValidationRule::new(r("A1", "A2"), vec!["Yes".into(), "No".into()]).unwrap();
    book.set(id, a("A1"), "maybe").unwrap();
    assert!(book.add_validation(id, rule.clone()).is_err());
    book.set(id, a("A1"), "Yes").unwrap();
    book.add_validation(id, rule.clone()).unwrap();
    assert!(book.add_validation(id, rule.clone()).is_err());
    assert!(book.set(id, a("A2"), "maybe").is_err());
    assert!(
        book.set_many(id, &[(a("B1"), "first".into()), (a("A2"), "bad".into())])
            .is_err()
    );
    assert_eq!(book.input(id, a("B1")), "");
    book.set(id, a("A2"), "No").unwrap();
    book.copy_range(id, a("A1"), a("A2"), other, a("B1"))
        .unwrap();
    assert!(book.set(other, a("B2"), "bad").is_err());
    assert_eq!(
        book.sheet(other)
            .unwrap()
            .validation(a("B1"))
            .unwrap()
            .choices(),
        ["Yes", "No"]
    );
    book.move_range(id, r("A1", "A2"), other, a("C1")).unwrap();
    assert!(book.sheet(id).unwrap().validation(a("A1")).is_none());
    assert!(book.set(other, a("C2"), "bad").is_err());
    book.edit_axis(other, Axis::Row, 0, true).unwrap();
    assert!(book.set(other, a("C3"), "bad").is_err());
    book.clear_validation(other, r("C3", "C3")).unwrap();
    book.set(other, a("C3"), "bad").unwrap();
    book.undo().unwrap();
    book.undo().unwrap();
    assert!(book.set(other, a("C3"), "bad").is_err());
    for choices in [
        vec![],
        vec!["".into()],
        vec!["=A1".into()],
        vec!["line\nbreak".into()],
        vec!["yes".into(), "yes".into()],
        vec!["x".repeat(129)],
        vec!["x".into(); 33],
    ] {
        assert!(ValidationRule::new(r("A1", "A2"), choices).is_none());
    }
}
#[test]
fn filter_and_frozen_panes_are_persistent_undoable_and_follow_structure() {
    use cellweave_core::{Address, Axis, CellRange, FilterRule, Workbook};
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "group").unwrap();
    book.set(id, a("A2"), "Fruit").unwrap();
    book.set(id, a("A3"), "veg").unwrap();
    book.set(id, a("A4"), "=A2").unwrap();
    let rule = FilterRule::new(r("A1", "B4"), 0, "FRUIT".into()).unwrap();
    book.filter(id, Some(rule)).unwrap();
    assert_eq!(book.hidden_rows(id).unwrap(), vec![2]);
    book.set(id, a("A2"), "veg").unwrap();
    assert_eq!(book.hidden_rows(id).unwrap(), vec![1, 2, 3]);
    book.undo().unwrap();
    assert_eq!(book.hidden_rows(id).unwrap(), vec![2]);
    book.freeze(id, 1, 1).unwrap();
    assert_eq!(book.sheet(id).unwrap().frozen(), (1, 1));
    book.edit_axis(id, Axis::Row, 0, true).unwrap();
    assert_eq!(book.sheet(id).unwrap().frozen(), (2, 1));
    assert_eq!(book.hidden_rows(id).unwrap(), vec![3]);
    book.edit_axis(id, Axis::Column, 0, true).unwrap();
    assert_eq!(book.sheet(id).unwrap().frozen(), (2, 2));
    assert_eq!(book.hidden_rows(id).unwrap(), vec![3]);
    assert!(book.merge(id, r("A3", "A4")).is_err());
    assert!(book.freeze(id, 17, 0).is_err());
    assert!(book.freeze(id, 0, 9).is_err());
    book.filter(id, None).unwrap();
    assert!(book.hidden_rows(id).unwrap().is_empty());
    book.undo().unwrap();
    assert_eq!(book.hidden_rows(id).unwrap(), vec![3]);
    book.edit_axis(id, Axis::Column, 1, false).unwrap();
    assert!(book.hidden_rows(id).unwrap().is_empty());
    assert!(FilterRule::new(r("A1", "A1"), 0, "x".into()).is_none());
    assert!(FilterRule::new(r("A1", "A10002"), 0, "x".into()).is_none());
    assert!(FilterRule::new(r("A1", "A2"), 1, "x".into()).is_none());
}

#[test]
fn chart_data_tracks_formula_changes_and_structural_range_edits() {
    use cellweave_core::{Address, Axis, CellRange, ChartSpec, Workbook, WorkbookEditError};
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut book = Workbook::default();
    let id = book.first_sheet();
    for (c, v) in [
        ("A1", "Month"),
        ("B1", "Sales"),
        ("A2", "Jan"),
        ("B2", "5"),
        ("A3", "Feb"),
        ("B3", "=B2*2"),
    ] {
        book.set(id, a(c), v).unwrap();
    }
    let chart = ChartSpec::new(r("A1", "B3"), 0, "Sales".into()).unwrap();
    book.edit_chart(id, 0, Some(chart.clone())).unwrap();
    let data = book.chart_data(id, 0).unwrap();
    assert_eq!(data.labels, ["Jan", "Feb"]);
    assert_eq!(data.series[0].values, [Some(5.), Some(10.)]);
    assert_eq!(data.x, [None, None]);
    book.set(id, a("B2"), "6").unwrap();
    assert_eq!(
        book.chart_data(id, 0).unwrap().series[0].values,
        [Some(6.), Some(12.)]
    );
    book.edit_axis(id, Axis::Row, 1, true).unwrap();
    assert_eq!(
        book.chart_data(id, 0).unwrap().series[0].values,
        [None, Some(6.), Some(12.)]
    );
    book.undo().unwrap();
    assert_eq!(
        book.chart_data(id, 0).unwrap().series[0].values,
        [Some(6.), Some(12.)]
    );
    let other = book.add_sheet("Other").unwrap();
    assert_eq!(
        book.move_range(id, r("A2", "B3"), other, a("A1")),
        Err(WorkbookEditError::PartialReference)
    );
    book.move_range(id, r("A1", "B3"), other, a("C1")).unwrap();
    assert_eq!(book.sheet(id).unwrap().charts().count(), 0);
    assert_eq!(
        book.chart_data(other, 0).unwrap().series[0].values,
        [Some(6.), Some(12.)]
    );
    book.edit_chart(other, 0, None).unwrap();
    assert!(book.chart_data(other, 0).is_err());
    book.undo().unwrap();
    book.edit_chart(
        other,
        0,
        Some(ChartSpec::new(r("C1", "D3"), 4, "Scatter".into()).unwrap()),
    )
    .unwrap();
    assert_eq!(
        book.sheet(other).unwrap().charts().next().unwrap().kind(),
        4
    );
    assert!(book.edit_chart(other, 2, None).is_err());
    assert!(book.edit_chart(999, 0, Some(chart)).is_err());
}

#[test]
fn chart_limits_and_data_metadata_edge_cases() {
    use cellweave_core::{
        Address, Axis, CellRange, ChartSpec, FilterRule, Sheet, ValidationRule, Workbook,
        WorkbookEditError,
    };
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    for (range, kind, title) in [
        (r("A1", "B2"), 6, "bad".into()),
        (r("A1", "C2"), 5, "multi-series area".into()),
        (r("A1", "B2"), 0, "x".repeat(129)),
        (r("A1", "B2"), 0, "\0".into()),
        (r("A1", "B1"), 0, "row".into()),
        (r("A1", "A2"), 0, "col".into()),
        (r("A1", "B1200"), 0, "huge".into()),
        (r("A1", "R2"), 0, "wide".into()),
    ] {
        assert!(ChartSpec::new(range, kind, title).is_none());
    }
    let chart = ChartSpec::new(r("A1", "B2"), 0, "chart".into()).unwrap();
    let mut sheet = Sheet::default();
    for _ in 0..32 {
        sheet.add_chart(chart.clone()).unwrap();
    }
    assert!(sheet.add_chart(chart.clone()).is_err());
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.edit_chart(id, 0, Some(chart)).unwrap();
    book.edit_axis(id, Axis::Row, 1, false).unwrap();
    assert_eq!(book.sheet(id).unwrap().charts().count(), 0);
    book.edit_chart(
        id,
        0,
        Some(ChartSpec::new(r("A1", "B1024"), 0, "full".into()).unwrap()),
    )
    .unwrap();
    assert_eq!(
        book.edit_axis(id, Axis::Row, 1, true),
        Err(WorkbookEditError::Limit)
    );
    book.edit_chart(
        id,
        0,
        Some(ChartSpec::new(r("XFC1", "XFD2"), 0, "last".into()).unwrap()),
    )
    .unwrap();
    assert_eq!(
        book.edit_axis(id, Axis::Column, 0, true),
        Err(WorkbookEditError::Limit)
    );
    book.edit_chart(id, 0, None).unwrap();
    book.merge(id, r("A1", "B2")).unwrap();
    assert!(book.freeze(id, 1, 1).is_err());
    assert!(
        book.filter(
            id,
            Some(FilterRule::new(r("C1", "D2"), 2, "x".into()).unwrap())
        )
        .is_err()
    );
    book.unmerge(id, r("A1", "B2")).unwrap();
    book.freeze(id, 1, 1).unwrap();
    assert!(book.merge(id, r("A1", "B2")).is_err());
    assert!(FilterRule::new(r("B1", "C2"), 0, "x".into()).is_none());
    assert!(FilterRule::new(r("B1", "C2"), 1, "x".repeat(16385)).is_none());
    assert!(
        book.replace_all(id, &"x".repeat(16385), "x", false)
            .is_err()
    );
    assert!(
        book.find_next(id, &"x".repeat(16385), a("A1"), false)
            .is_err()
    );
    book.set(id, a("A1"), "hello").unwrap();
    assert_eq!(book.replace_all(id, "hello", "hello", true).unwrap(), 0);
    book.add_validation(
        id,
        ValidationRule::new(r("B20", "B20"), vec!["yes".into()]).unwrap(),
    )
    .unwrap();
    book.edit_axis(id, Axis::Row, 19, false).unwrap();
    assert_eq!(book.sheet(id).unwrap().validations().count(), 0);
}

#[test]
fn advanced_formulas_recalculate_after_cross_sheet_changes() {
    let mut book = Workbook::default();
    let sheet = book.first_sheet();
    let sales = book.add_sheet("Transactions").unwrap();
    let a = |s| Address::parse(s).unwrap();
    book.set(sales, a("A1"), "West").unwrap();
    book.set(sales, a("A2"), "East").unwrap();
    book.set(sales, a("B1"), "4").unwrap();
    book.set(sales, a("B2"), "6").unwrap();
    book.set(
        sheet,
        a("A1"),
        "=LET(revenue,SUMIFS(Transactions!B1:B2,Transactions!A1:A2,\"West\"),revenue*2)",
    )
    .unwrap();
    book.set(
        sheet,
        a("A2"),
        "=INDEX(Transactions!B1:B2,MATCH(\"East\",Transactions!A1:A2,0))",
    )
    .unwrap();
    assert_eq!(book.value(sheet, a("A1")), Value::Number(8.));
    assert_eq!(book.value(sheet, a("A2")), Value::Number(6.));
    book.set(sales, a("A2"), "West").unwrap();
    assert_eq!(book.value(sheet, a("A1")), Value::Number(20.));
    assert_eq!(
        book.value(sheet, a("A2")),
        Value::Error(CellError::NotAvailable)
    );
    book.undo().unwrap();
    assert_eq!(book.value(sheet, a("A1")), Value::Number(8.));
    assert_eq!(book.value(sheet, a("A2")), Value::Number(6.));
}

#[test]
fn named_ranges_scope_dependency_history_and_structural_edits() {
    let mut book = Workbook::default();
    let first = book.first_sheet();
    let data = book.add_sheet("Data").unwrap();
    let a = |s| Address::parse(s).unwrap();
    let region = |x, y| cellweave_core::CellRange::new(a(x), a(y));
    book.set(data, a("A1"), "10").unwrap();
    book.set(data, a("A2"), "20").unwrap();
    book.define_name("Revenue", None, data, region("A1", "A2"))
        .unwrap();
    book.define_name("UnitPrice", None, data, region("A1", "A1"))
        .unwrap();
    book.define_name("Revenue", Some(data), data, region("A2", "A2"))
        .unwrap();
    book.set(first, a("A1"), "=SUM(revenue)+UnitPrice").unwrap();
    book.set(data, a("B1"), "=SUM(Revenue)").unwrap();
    book.set(first, a("A2"), "=INDEX(Revenue,2)").unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(40.));
    assert_eq!(book.value(data, a("B1")), Value::Number(20.));
    assert_eq!(book.value(first, a("A2")), Value::Number(20.));
    book.set(data, a("A2"), "30").unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    assert_eq!(book.value(data, a("B1")), Value::Number(30.));
    book.edit_axis(data, cellweave_core::Axis::Row, 1, true)
        .unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    assert_eq!(book.value(first, a("A2")), Value::Number(0.));
    book.undo().unwrap();
    assert_eq!(book.value(first, a("A2")), Value::Number(30.));
    let names: Vec<_> = book.named_ranges().collect();
    assert_eq!(names.len(), 3);
    book.remove_name("revenue", None).unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Error(CellError::Ref));
    book.undo().unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    book.rename_sheet(data, "Sales").unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    book.move_range(data, region("A1", "A2"), first, a("C1"))
        .unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    assert_eq!(book.value(data, a("B1")), Value::Number(30.));
    book.undo().unwrap();
    book.delete_sheet(data).unwrap();
    assert_eq!(book.named_ranges().count(), 0);
    assert_eq!(book.value(first, a("A1")), Value::Error(CellError::Ref));
    book.undo().unwrap();
    assert_eq!(book.value(first, a("A1")), Value::Number(50.));
    assert!(
        book.define_name("B1", None, first, region("A1", "A1"))
            .is_err()
    );
    assert!(
        book.define_name("Bad Scope", None, first, region("A1", "A1"))
            .is_err()
    );
    assert!(
        book.define_name("Revenue", Some(999), first, region("A1", "A1"))
            .is_err()
    );
    assert!(
        book.define_name("Revenue", None, 999, region("A1", "A1"))
            .is_err()
    );
    assert!(book.remove_name("missing", None).is_err());
}

#[test]
fn structured_table_references_are_dynamic_and_preserve_coordinates() {
    let mut book = Workbook::default();
    let data = book.first_sheet();
    let report = book.add_sheet("Report").unwrap();
    let a = |s| Address::parse(s).unwrap();
    let region = |x, y| cellweave_core::CellRange::new(a(x), a(y));
    for (address, input) in [
        ("A1", "Region"),
        ("B1", "A1"),
        ("C1", "Revenue"),
        ("A2", "West"),
        ("A3", "East"),
        ("B2", "10"),
        ("B3", "20"),
    ] {
        book.set(data, a(address), input).unwrap();
    }
    book.define_table("Sales", data, region("A1", "C3"))
        .unwrap();
    book.set(data, a("C2"), "=Sales[@A1]*2").unwrap();
    book.set(data, a("C3"), "=Sales[@A1]*2").unwrap();
    book.set(report, a("A1"), "=SUM(Sales[Revenue])").unwrap();
    book.set(
        report,
        a("A2"),
        "=SUMIFS(Sales[Revenue],Sales[Region],\"East\")",
    )
    .unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Number(60.));
    assert_eq!(book.value(report, a("A2")), Value::Number(40.));
    book.set(data, a("B3"), "25").unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Number(70.));
    assert_eq!(
        cellweave_core::translate_formula("=Sales[@A1]+B2", 1, 0),
        "=Sales[@A1]+B3"
    );
    book.edit_axis(data, cellweave_core::Axis::Row, 0, true)
        .unwrap();
    assert_eq!(book.input(data, a("C3")), "=Sales[@A1]*2");
    assert_eq!(book.value(report, a("A1")), Value::Number(70.));
    book.undo().unwrap();
    book.set(data, a("B4"), "30").unwrap();
    book.set(data, a("C4"), "=Sales[@A1]*2").unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Number(130.));
    assert_eq!(book.tables().next().unwrap().range, region("A1", "C4"));
    book.undo().unwrap();
    book.undo().unwrap();
    assert_eq!(book.tables().next().unwrap().range, region("A1", "C3"));
    assert_eq!(book.value(report, a("A1")), Value::Number(70.));
    assert!(book.define_table("Bad", data, region("A1", "D3")).is_err());
    assert!(
        book.define_table("Sales", report, region("A1", "A2"))
            .is_err()
    );
    assert!(
        book.define_table("Overlap", data, region("A1", "B2"))
            .is_err()
    );
    assert!(
        book.move_range(data, region("B1", "B2"), report, a("D1"))
            .is_err()
    );
    book.move_range(data, region("A1", "C3"), report, a("D1"))
        .unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Number(70.));
    book.remove_table("sales").unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Error(CellError::Ref));
    book.undo().unwrap();
    assert_eq!(book.value(report, a("A1")), Value::Number(70.));
}

#[test]
fn table_definition_reference_errors_and_removal_are_bounded() {
    use cellweave_core::WorkbookEditError;
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| cellweave_core::CellRange::new(a(x), a(y));
    assert_eq!(
        book.define_table("A1", id, r("A1", "B2")),
        Err(WorkbookEditError::InvalidName)
    );
    assert_eq!(
        book.define_table("Orders", id, r("A1", "A1")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.define_table("Orders", id, r("A1", "XFD50")),
        Err(WorkbookEditError::Limit)
    );
    assert_eq!(
        book.define_table("Orders", 999, r("A1", "B2")),
        Err(WorkbookEditError::MissingSheet)
    );
    book.set(id, a("A1"), "Header").unwrap();
    for bad in ["", "=1", "@row", "#Total", "Hello, world", "Header"] {
        book.set(id, a("B1"), bad).unwrap();
        assert_eq!(
            book.define_table("Orders", id, r("A1", "B2")),
            Err(WorkbookEditError::InvalidName)
        );
    }
    book.set(id, a("B1"), "Amount").unwrap();
    book.set(id, a("B2"), "5").unwrap();
    book.define_table("Orders", id, r("A1", "B2")).unwrap();
    assert_eq!(
        book.define_name("Orders", None, id, r("B2", "B2")),
        Err(WorkbookEditError::DuplicateName)
    );
    assert_eq!(
        book.remove_table("notfound"),
        Err(WorkbookEditError::InvalidName)
    );
    for (formula, error) in [
        ("=SUM(BadTable[Amount])", CellError::Ref),
        ("=Orders[Wrong]", CellError::Ref),
        ("=Orders[Amount", CellError::Parse),
        ("=Orders[@Amount]", CellError::Value),
    ] {
        book.set(id, a("D1"), formula).unwrap();
        assert_eq!(book.value(id, a("D1")), Value::Error(error), "{formula}");
    }
    book.set(id, a("B3"), "7").unwrap();
    book.set(id, a("D1"), "=Orders[Amount]").unwrap();
    assert_eq!(book.value(id, a("D1")), Value::Error(CellError::Value));
    book.set(id, a("D1"), "=SUM(Orders[Amount])").unwrap();
    assert_eq!(book.value(id, a("D1")), Value::Number(12.));
    book.set(id, a("A1"), "Amount").unwrap();
    assert_eq!(book.value(id, a("D1")), Value::Error(CellError::Ref));
    book.undo().unwrap();
    assert_eq!(book.value(id, a("D1")), Value::Number(12.));
    book.edit_axis(id, cellweave_core::Axis::Row, 0, false)
        .unwrap();
    assert_eq!(book.tables().count(), 0);
    book.undo().unwrap();
    assert_eq!(book.tables().count(), 1);
}

#[test]
fn table_totals_and_batch_expansion() {
    use cellweave_core::{CellRange, WorkbookEditError};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set_many(
        s,
        &[
            (a("A1"), "Region".into()),
            (a("B1"), "Revenue".into()),
            (a("A2"), "East".into()),
            (a("B2"), "5".into()),
        ],
    )
    .unwrap();
    w.define_table("Sales", s, CellRange::new(a("A1"), a("B2")))
        .unwrap();
    w.set_many(
        s,
        &[
            (a("A3"), "West".into()),
            (a("B3"), "7".into()),
            (a("A4"), "South".into()),
            (a("B4"), "4".into()),
        ],
    )
    .unwrap();
    assert_eq!(w.tables().next().unwrap().range.last(), a("B4"));
    w.undo().unwrap();
    assert_eq!(w.tables().next().unwrap().range.last(), a("B2"));
    w.redo().unwrap();
    w.table_totals("Sales", true).unwrap();
    assert_eq!(w.input(s, a("A5")), "Total");
    assert_eq!(w.value(s, a("B5")), Value::Number(16.));
    assert_eq!(w.display_style(s, a("A1")).words()[4], 0xd6e9e3);
    assert_eq!(w.display_style(s, a("A3")).words()[4], 0xf2f8f5);
    w.set(s, a("D1"), "=Sales[[#Totals],[Revenue]]").unwrap();
    assert_eq!(w.value(s, a("D1")), Value::Number(16.));
    w.set(
        s,
        a("D2"),
        "=SUMIFS(Sales[[#Data],[Revenue]],Sales[Region],\"West\")",
    )
    .unwrap();
    assert_eq!(w.value(s, a("D2")), Value::Number(7.));
    w.table_add_row("Sales").unwrap();
    w.set(s, a("B5"), "3").unwrap();
    assert_eq!(w.value(s, a("B6")), Value::Number(19.));
    w.set(s, a("B6"), "custom").unwrap();
    assert_eq!(
        w.table_totals("Sales", false),
        Err(WorkbookEditError::PartialReference)
    );
    w.undo().unwrap();
    w.table_totals("Sales", false).unwrap();
    assert_eq!(w.input(s, a("B6")), "");
    assert_eq!(w.value(s, a("D1")), Value::Error(CellError::Ref));
    w.table_add_row("Sales").unwrap();
    assert_eq!(w.tables().next().unwrap().range.last(), a("B6"));
    assert_eq!(
        w.table_add_row("missing"),
        Err(WorkbookEditError::InvalidName)
    );
    w.set(s, a("B8"), "existing").unwrap();
    w.table_totals("Sales", true).unwrap();
    assert_eq!(w.value(s, a("B7")), Value::Number(19.));
}

#[test]
fn pivot_groups_two_axes_filters_and_updates() {
    use cellweave_core::{CellRange, PivotSpec, WorkbookEditError};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    let rows = [
        ["Region", "Month", "Amount"],
        ["East", "Jan", "4"],
        ["East", "Feb", "8"],
        ["West", "Jan", "10"],
        ["West", "Jan", "2"],
        ["West", "Feb", ""],
    ];
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            w.set(s, Address::new(r as u32, c as u32).unwrap(), v)
                .unwrap();
        }
    }
    let range = CellRange::new(a("A1"), a("C6"));
    w.define_table("Sales", s, range).unwrap();
    let mut pivot = PivotSpec {
        name: "By region".into(),
        sheet: s,
        range,
        row_group: 0,
        column_group: Some(1),
        value: 2,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    };
    w.define_pivot(pivot.clone()).unwrap();
    let p = w.pivot_data("By region").unwrap();
    assert_eq!(p.rows, vec!["East", "West"]);
    assert_eq!(p.columns, vec!["Feb", "Jan"]);
    assert_eq!(
        p.values,
        vec![vec![Some(8.), Some(4.)], vec![Some(0.), Some(12.)]]
    );
    assert_eq!(p.grand_total, Some(24.));
    for (mode, expected) in [(1, 4.), (2, 6.), (3, 2.), (4, 10.)] {
        pivot.aggregate = mode;
        w.define_pivot(pivot.clone()).unwrap();
        assert_eq!(
            w.pivot_data("By region").unwrap().grand_total,
            Some(expected)
        );
    }
    pivot.aggregate = 0;
    pivot.filter = Some((1, "Jan".into()));
    w.define_pivot(pivot.clone()).unwrap();
    assert_eq!(w.pivot_data("By region").unwrap().grand_total, Some(16.));
    pivot.filter = None;
    pivot.column_group = None;
    w.define_pivot(pivot).unwrap();
    w.set_many(
        s,
        &[
            (a("A7"), "North".into()),
            (a("B7"), "Mar".into()),
            (a("C7"), "6".into()),
        ],
    )
    .unwrap();
    assert_eq!(w.pivot_data("By region").unwrap().grand_total, Some(30.));
    w.materialize_pivot("By region", s, a("E1")).unwrap();
    assert_eq!(w.value(s, a("E2")), Value::Text("East".into()));
    assert_eq!(
        w.materialize_pivot("By region", s, a("E1")),
        Err(WorkbookEditError::PartialReference)
    );
    w.undo().unwrap();
    w.remove_table("Sales").unwrap();
    assert_eq!(w.pivot_data("By region").unwrap().grand_total, Some(30.));
    w.remove_pivot("By region").unwrap();
    assert!(w.pivot_data("By region").is_err());
    w.undo().unwrap();
    assert_eq!(w.pivot_data("By region").unwrap().grand_total, Some(30.));
}

#[test]
fn pivot_validation_limits_and_structural_repairs() {
    use cellweave_core::{Axis, CellRange, PivotSpec, WorkbookEditError};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    let other = w.add_sheet("Output").unwrap();
    w.set_many(
        s,
        &[
            (a("A1"), "Group".into()),
            (a("B1"), "Amount".into()),
            (a("A2"), "East".into()),
            (a("B2"), "4".into()),
            (a("A3"), "West".into()),
            (a("B3"), "8".into()),
        ],
    )
    .unwrap();
    let range = CellRange::new(a("A1"), a("B3"));
    let p = PivotSpec {
        name: "Analysis".into(),
        sheet: s,
        range,
        row_group: 0,
        column_group: None,
        value: 1,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    };
    for malformed in [
        PivotSpec {
            name: "".into(),
            ..p.clone()
        },
        PivotSpec {
            name: "\n".into(),
            ..p.clone()
        },
        PivotSpec {
            name: "x".repeat(129),
            ..p.clone()
        },
        PivotSpec {
            sheet: 999,
            ..p.clone()
        },
        PivotSpec {
            range: CellRange::new(a("A1"), a("B1")),
            ..p.clone()
        },
        PivotSpec {
            range: CellRange::new(a("A1"), a("XFD100")),
            ..p.clone()
        },
        PivotSpec {
            row_group: 2,
            ..p.clone()
        },
        PivotSpec {
            column_group: Some(2),
            ..p.clone()
        },
        PivotSpec {
            value: 2,
            ..p.clone()
        },
        PivotSpec {
            aggregate: 5,
            ..p.clone()
        },
        PivotSpec {
            filter: Some((2, "x".into())),
            ..p.clone()
        },
        PivotSpec {
            filter: Some((0, "x".repeat(129))),
            ..p.clone()
        },
        PivotSpec {
            table: Some("missing".into()),
            ..p.clone()
        },
    ] {
        assert!(w.define_pivot(malformed).is_err());
    }
    w.define_pivot(p.clone()).unwrap();
    w.define_pivot(p.clone()).unwrap();
    assert!(w.remove_pivot("missing").is_err());
    assert_eq!(
        w.materialize_pivot("Analysis", 999, a("A1")),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        w.materialize_pivot("Analysis", other, a("XFD1048576")),
        Err(WorkbookEditError::Limit)
    );
    w.edit_axis(s, Axis::Column, 0, true).unwrap();
    assert_eq!(w.pivot_spec("Analysis").unwrap().range.first(), a("B1"));
    assert_eq!(w.pivot_data("Analysis").unwrap().grand_total, Some(12.));
    assert_eq!(
        w.edit_axis(s, Axis::Column, 1, false),
        Err(WorkbookEditError::PartialReference)
    );
    assert_eq!(
        w.move_range(s, CellRange::new(a("B2"), a("C3")), other, a("D1")),
        Err(WorkbookEditError::PartialReference)
    );
    w.move_range(s, CellRange::new(a("B1"), a("C3")), other, a("D1"))
        .unwrap();
    assert_eq!(w.pivot_spec("Analysis").unwrap().range.first(), a("D1"));
    assert_eq!(w.pivot_data("Analysis").unwrap().grand_total, Some(12.));
    w.delete_sheet(other).unwrap();
    assert!(w.pivot_data("Analysis").is_err());
    w.undo().unwrap();
    w.define_pivot(PivotSpec {
        filter: Some((0, "no matches".into())),
        sheet: other,
        range: CellRange::new(a("D1"), a("E3")),
        aggregate: 2,
        ..p.clone()
    })
    .unwrap();
    assert_eq!(w.pivot_data("Analysis").unwrap().grand_total, None);
    w.define_pivot(PivotSpec {
        sheet: other,
        range: CellRange::new(a("D1"), a("E3")),
        ..p
    })
    .unwrap();
    w.set(other, a("D2"), "").unwrap();
    w.set(other, a("E2"), "1e308").unwrap();
    w.set(other, a("E3"), "1e308").unwrap();
    assert_eq!(w.pivot_data("Analysis"), Err(WorkbookEditError::Limit));
    w.set(other, a("E3"), "=SUM(A1:XFD1048576)").unwrap();
    assert_eq!(w.pivot_data("Analysis"), Err(WorkbookEditError::Limit));
}

#[test]
fn table_total_conflicts_axes_and_header_references() {
    use cellweave_core::{Axis, CellRange, WorkbookEditError};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    let range = CellRange::new(a("A1"), a("B2"));
    w.set(s, a("A1"), "Region").unwrap();
    w.set(s, a("B1"), "Amount").unwrap();
    w.set(s, a("B2"), "10").unwrap();
    w.set(s, a("B3"), "Other data").unwrap();
    w.define_table("Data", s, range).unwrap();
    assert_eq!(
        w.table_totals("missing", true),
        Err(WorkbookEditError::InvalidName)
    );
    assert_eq!(
        w.table_totals("Data", true),
        Err(WorkbookEditError::PartialReference)
    );
    w.set(s, a("B3"), "").unwrap();
    w.table_totals("Data", true).unwrap();
    w.table_totals("Data", true).unwrap();
    w.set(s, a("D1"), "=Data[[#Headers],[Region]]").unwrap();
    assert_eq!(w.value(s, a("D1")), Value::Text("Region".into()));
    w.set(s, a("D2"), "=SUM(Data[[#All],[Amount]])").unwrap();
    assert_eq!(w.value(s, a("D2")), Value::Number(20.));
    w.set(s, a("D3"), "=Data[[#Bogus],[Amount]]").unwrap();
    assert_eq!(w.value(s, a("D3")), Value::Error(CellError::Ref));
    w.edit_axis(s, Axis::Row, 2, false).unwrap();
    assert!(!w.tables().next().unwrap().totals);
}

#[test]
fn dynamic_arrays_spill_recalculate_and_block_writes() {
    use cellweave_core::WorkbookEditError;
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set(s, a("A1"), "=SEQUENCE(3,2,10,2)").unwrap();
    assert_eq!(w.value(s, a("A1")), Value::Number(10.));
    assert_eq!(w.value(s, a("B3")), Value::Number(20.));
    assert_eq!(w.spill_owner(s, a("B3")), Some(a("A1")));
    assert_eq!(w.spill_shape(s, a("A1")), Some((3, 2)));
    assert_eq!(w.input(s, a("B3")), "");
    assert_eq!(
        w.set(s, a("B3"), "wrong"),
        Err(WorkbookEditError::PartialReference)
    );
    w.set(s, a("D1"), "=SUM(A1#)").unwrap();
    assert_eq!(w.value(s, a("D1")), Value::Number(90.));
    w.set(s, a("D2"), "=B3*2").unwrap();
    assert_eq!(w.value(s, a("D2")), Value::Number(40.));
    w.set(s, a("A1"), "=SEQUENCE(2,2,1,1)").unwrap();
    assert_eq!(w.value(s, a("B3")), Value::Blank);
    assert_eq!(w.value(s, a("D1")), Value::Number(10.));
    assert_eq!(w.value(s, a("D2")), Value::Number(0.));
    w.undo().unwrap();
    assert_eq!(w.value(s, a("D2")), Value::Number(40.));
    w.redo().unwrap();
    assert_eq!(w.value(s, a("D2")), Value::Number(0.));
    w.set(s, a("B3"), "literal").unwrap();
    w.set(s, a("A1"), "=SEQUENCE(3,2)").unwrap();
    assert_eq!(w.value(s, a("A1")), Value::Error(CellError::Spill));
    assert_eq!(w.value(s, a("B3")), Value::Text("literal".into()));
    w.set(s, a("B3"), "").unwrap();
    assert_eq!(w.value(s, a("B3")), Value::Number(6.));
    w.set_many(
        s,
        &[
            (a("A1"), "".into()),
            (a("A2"), "".into()),
            (a("B2"), "".into()),
        ],
    )
    .unwrap();
    assert_eq!(w.value(s, a("B3")), Value::Blank);
    assert_eq!(w.value(s, a("D1")), Value::Error(CellError::Ref));
}

#[test]
fn filter_follows_structured_table_expansion_and_preserves_blocker() {
    use cellweave_core::CellRange;
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set_many(
        s,
        &[
            (a("A1"), "Region".into()),
            (a("B1"), "Revenue".into()),
            (a("A2"), "West".into()),
            (a("B2"), "12".into()),
            (a("A3"), "East".into()),
            (a("B3"), "33".into()),
            (a("A4"), "West".into()),
            (a("B4"), "40".into()),
        ],
    )
    .unwrap();
    w.define_table("Sales", s, CellRange::new(a("A1"), a("B4")))
        .unwrap();
    w.set(s, a("E4"), "protected").unwrap();
    w.set(s, a("E2"), "=FILTER(Sales[Revenue],Sales[Region]=\"West\")")
        .unwrap();
    assert_eq!(w.value(s, a("E3")), Value::Number(40.));
    w.set_many(s, &[(a("A5"), "West".into()), (a("B5"), "19".into())])
        .unwrap();
    assert_eq!(w.value(s, a("E2")), Value::Error(CellError::Spill));
    assert_eq!(w.value(s, a("E3")), Value::Blank);
    assert_eq!(w.value(s, a("E4")), Value::Text("protected".into()));
    w.undo().unwrap();
    assert_eq!(w.value(s, a("E3")), Value::Number(40.));
    w.redo().unwrap();
    assert_eq!(w.value(s, a("E2")), Value::Error(CellError::Spill));
    w.set(s, a("E4"), "").unwrap();
    assert_eq!(w.value(s, a("E4")), Value::Number(19.));
    assert_eq!(w.input(s, a("E3")), "");
    assert_eq!(w.input(s, a("E4")), "");
    assert_eq!(w.tables().next().unwrap().range.last(), a("B5"));
}

#[test]
fn array_functions_composition_shapes_and_cross_sheet_dependencies() {
    let mut w = Workbook::default();
    let s = w.first_sheet();
    let out = w.add_sheet("Report").unwrap();
    w.set_many(
        s,
        &[
            (a("A1"), "c".into()),
            (a("A2"), "a".into()),
            (a("A3"), "C".into()),
            (a("A4"), "b".into()),
            (a("B1"), "3".into()),
            (a("B2"), "1".into()),
            (a("B3"), "3".into()),
            (a("B4"), "2".into()),
        ],
    )
    .unwrap();
    w.set(out, a("A1"), "=SORT(UNIQUE(Sheet1!A1:B4),2,-1)")
        .unwrap();
    assert_eq!(w.value(out, a("A1")), Value::Text("c".into()));
    assert_eq!(w.value(out, a("A3")), Value::Text("a".into()));
    assert_eq!(w.value(out, a("B2")), Value::Number(2.));
    assert_eq!(w.spill_shape(out, a("A1")), Some((3, 2)));
    w.set(
        out,
        a("D1"),
        "=LET(x,FILTER(Sheet1!A1:B4,Sheet1!B1:B4>1),SORT(x,2))",
    )
    .unwrap();
    assert_eq!(w.value(out, a("D1")), Value::Text("b".into()));
    assert_eq!(w.spill_shape(out, a("D1")), Some((3, 2)));
    w.set(out, a("G1"), "=SEQUENCE(2,2)*10+1").unwrap();
    assert_eq!(w.value(out, a("H2")), Value::Number(41.));
    w.set(out, a("J1"), "=FILTER(SEQUENCE(2,3),SEQUENCE(1,3)>1)")
        .unwrap();
    assert_eq!(w.spill_shape(out, a("J1")), Some((2, 2)));
    assert_eq!(w.value(out, a("K2")), Value::Number(6.));
    w.set(out, a("M1"), "=SORT(SEQUENCE(2,3),2,-1,TRUE)")
        .unwrap();
    assert_eq!(w.value(out, a("M1")), Value::Number(3.));
    assert_eq!(w.value(out, a("O2")), Value::Number(4.));
    w.set(out, a("Q1"), "=UNIQUE(Sheet1!A1:A4,FALSE,TRUE)")
        .unwrap();
    assert_eq!(w.value(out, a("Q1")), Value::Text("a".into()));
    assert_eq!(w.value(out, a("Q2")), Value::Text("b".into()));
    w.set(out, a("S1"), "=FILTER(SEQUENCE(2),SEQUENCE(2)>9,\"none\")")
        .unwrap();
    assert_eq!(w.value(out, a("S1")), Value::Text("none".into()));
    w.set(out, a("S2"), "=FILTER(SEQUENCE(2),SEQUENCE(2)>9)")
        .unwrap();
    assert_eq!(w.value(out, a("S2")), Value::Error(CellError::Calc));
    w.set(out, a("S3"), "=SEQUENCE(9000)").unwrap();
    assert_eq!(w.value(out, a("S3")), Value::Error(CellError::Limit));
    w.set(out, a("S4"), "=SEQUENCE(0)").unwrap();
    assert_eq!(w.value(out, a("S4")), Value::Error(CellError::Value));
    w.set(s, a("B2"), "6").unwrap();
    assert_eq!(w.value(out, a("A1")), Value::Text("a".into()));
}

#[test]
fn spill_reference_to_later_anchor_works_without_render_order() {
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set(s, a("A1"), "=SEQUENCE(2,1,F2,1)").unwrap();
    w.set(s, a("E1"), "=SEQUENCE(2,2,10,1)").unwrap();
    assert_eq!(w.value(s, a("A2")), Value::Number(14.));
    assert_eq!(w.value(s, a("A1")), Value::Number(13.));
    // A blank read inside the eventual spill must not mask a circular dependency.
    w.set(s, a("H1"), "=SEQUENCE(2,1,H2+1,1)").unwrap();
    assert_eq!(w.value(s, a("H1")), Value::Error(CellError::Cycle));
    w.set(s, a("XFD1048576"), "=SEQUENCE(2)").unwrap();
    assert_eq!(w.value(s, a("XFD1048576")), Value::Error(CellError::Spill));
}

#[test]
fn advanced_data_tools_are_atomic_and_keep_formulas_styles() {
    use cellweave_core::{Axis, CellRange, CellStyle, FilterRule, WorkbookEditError};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let r = |first, last| CellRange::new(a(first), a(last));
    for (addr, raw) in [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("C1", "Double"),
        ("A2", "West"),
        ("B2", "10"),
        ("C2", "=B2*2"),
        ("A3", "East"),
        ("B3", "5"),
        ("C3", "=B3*2"),
        ("A4", "West"),
        ("B4", "30"),
        ("C4", "=B4*2"),
        ("A5", "west"),
        ("B5", "30"),
        ("C5", "=B5*2"),
        ("D5", "outside"),
    ] {
        w.set(id, a(addr), raw).unwrap();
    }
    let style = CellStyle::default().with_field(0, 1).unwrap();
    w.set_many_styled(id, &[], &[(a("C4"), style)]).unwrap();
    w.sort_rows_by(id, r("A2", "C5"), &[(0, false), (1, true)])
        .unwrap();
    assert_eq!(w.input(id, a("A2")), "East");
    assert_eq!(w.input(id, a("B3")), "30");
    assert_eq!(w.input(id, a("C3")), "=B3*2");
    assert_eq!(w.sheet(id).unwrap().style(a("C3")), style);
    assert_eq!(w.remove_duplicates(id, r("A2", "C5"), &[0, 1]).unwrap(), 1);
    assert_eq!(w.input(id, a("C4")), "=B4*2");
    assert_eq!(w.input(id, a("A5")), "");
    assert_eq!(w.input(id, a("D5")), "outside");
    w.undo().unwrap();
    assert_eq!(w.input(id, a("C5")), "=B5*2");
    w.redo().unwrap();
    let rule = FilterRule::advanced(
        r("A1", "C4"),
        vec![(0, 0, "WEST".into()), (1, 2, "15".into())],
    )
    .unwrap();
    w.filter(id, Some(rule)).unwrap();
    assert_eq!(w.hidden_rows(id).unwrap(), vec![1, 3]);
    w.edit_axis(id, Axis::Column, 0, true).unwrap();
    assert_eq!(w.sheet(id).unwrap().filter().unwrap().clauses()[0].0, 1);
    assert_eq!(w.hidden_rows(id).unwrap(), vec![1, 3]);
    w.undo().unwrap();
    for (op, expected) in [
        (1, vec![1, 3]),
        (2, vec![1, 3]),
        (3, vec![2]),
        (4, vec![2]),
        (5, vec![3]),
    ] {
        let q = if op == 5 { "10" } else { "15" };
        w.filter(
            id,
            Some(FilterRule::advanced(r("A1", "C4"), vec![(1, op, q.into())]).unwrap()),
        )
        .unwrap();
        assert_eq!(w.hidden_rows(id).unwrap(), expected);
    }
    for keys in [vec![], vec![0, 0], vec![4], vec![0, 1, 2, 3, 4, 5, 6, 7, 8]] {
        assert_eq!(
            w.remove_duplicates(id, r("A2", "C5"), &keys),
            Err(WorkbookEditError::Limit)
        );
    }
    assert_eq!(
        w.sort_rows_by(999, r("A2", "C5"), &[(0, false)]),
        Err(WorkbookEditError::MissingSheet)
    );
    assert_eq!(
        w.sort_rows_by(id, r("A2", "XFD1048576"), &[(0, false)]),
        Err(WorkbookEditError::Limit)
    );
    for clauses in [
        vec![],
        vec![(0, 1, "NaN".into())],
        vec![(2, 7, "3".into())],
        vec![(0, 0, "x".into()), (0, 2, "10".into())],
        vec![(5, 0, "x".into())],
    ] {
        assert!(FilterRule::advanced(r("A1", "C4"), clauses).is_none());
    }
    w.set(id, a("H1"), "=SEQUENCE(3)").unwrap();
    assert_eq!(
        w.sort_rows_by(id, r("H1", "H3"), &[(7, false)]),
        Err(WorkbookEditError::PartialReference)
    );
    w.filter(id, None).unwrap();
    w.merge(id, r("E1", "F1")).unwrap();
    assert_eq!(
        w.remove_duplicates(id, r("E1", "F4"), &[4]),
        Err(WorkbookEditError::MergedCells)
    );
}
#[test]
fn split_columns_handles_quotes_literals_and_overwrite_protection() {
    use cellweave_core::{CellRange, WorkbookEditError};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let r = |first, last| CellRange::new(a(first), a(last));
    w.set(
        id,
        a("A1"),
        "\"hello, world\",\"say \"\"hi\"\"\",=1+1,'name",
    )
    .unwrap();
    w.text_to_columns(id, r("A1", "A1"), ',').unwrap();
    assert_eq!(w.value(id, a("A1")).to_string(), "hello, world");
    assert_eq!(w.value(id, a("B1")).to_string(), "say \"hi\"");
    assert_eq!(w.value(id, a("C1")).to_string(), "=1+1");
    assert_eq!(w.value(id, a("D1")).to_string(), "'name");
    w.undo().unwrap();
    assert_eq!(w.input(id, a("B1")), "");
    w.redo().unwrap();
    w.set(id, a("A2"), "x,y").unwrap();
    w.set(id, a("B2"), "occupied").unwrap();
    assert_eq!(
        w.text_to_columns(id, r("A2", "A2"), ','),
        Err(WorkbookEditError::PartialReference)
    );
    assert_eq!(w.input(id, a("A2")), "x,y");
    for text in ["\"unterminated", "\"closed\"x", "=1+1"] {
        w.set(id, a("A3"), text).unwrap();
        assert!(w.text_to_columns(id, r("A3", "A3"), ',').is_err());
    }
    assert!(w.text_to_columns(id, r("A1", "B1"), ',').is_err());
    assert!(w.text_to_columns(id, r("A1", "A1"), '\n').is_err());
    w.set(id, a("XFD2"), "x,y").unwrap();
    assert!(w.text_to_columns(id, r("XFD2", "XFD2"), ',').is_err());
    w.set(id, a("A4"), "'a|b|").unwrap();
    w.text_to_columns(id, r("A4", "A4"), '|').unwrap();
    assert_eq!(w.input(id, a("B4")), "b");
}

#[test]
fn lexical_formula_audit_ranges_and_cross_sheet_dependents() {
    use cellweave_core::CellRange;
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let data = w.add_sheet("Quarter 1").unwrap();
    let r = |first, last| CellRange::new(a(first), a(last));
    w.set(data, a("A1"), "Amount").unwrap();
    w.set(data, a("A2"), "10").unwrap();
    w.define_name("Revenue", None, data, r("A2", "A2")).unwrap();
    w.define_table("Sales", data, r("A1", "A2")).unwrap();
    let f = "=SUM('Quarter 1'!$A$1:A2)+Revenue+SUM(Sales[Amount])+A1# + LEN(\"C2\")";
    let refs = w.formula_references(id, a("B1"), f).unwrap();
    assert_eq!(
        refs.iter().map(|x| &f[x.start..x.end]).collect::<Vec<_>>(),
        vec!["'Quarter 1'!$A$1:A2", "Revenue", "Sales[Amount]", "A1#"]
    );
    assert_eq!(refs[0].sheet, data);
    assert_eq!(refs[0].range, r("A1", "A2"));
    assert_eq!(refs[2].range, r("A2", "A2"));
    w.set(id, a("B1"), f).unwrap();
    w.set(id, a("B2"), "=B1+1").unwrap();
    assert_eq!(
        w.formula_dependents(data, a("A2")).unwrap(),
        vec![(id, a("B1"))]
    );
    assert_eq!(
        w.formula_dependents(id, a("B1")).unwrap(),
        vec![(id, a("B2"))]
    );
    assert!(
        w.formula_references(
            id,
            a("A1"),
            "=Missing!A1 + 'Quarter 1'!A1:Other!B2 + \"unclosed"
        )
        .unwrap()
        .is_empty()
    );
    assert!(w.formula_references(id, a("A1"), "42").unwrap().is_empty());
    assert!(w.formula_references(999, a("A1"), "=B1").is_err());
    assert!(w.formula_dependents(999, a("A1")).is_err());
    assert!(
        w.formula_references(id, a("A1"), &format!("={}", "A1+".repeat(257)))
            .is_err()
    );
    assert!(
        w.formula_references(id, a("A1"), &"x".repeat(16385))
            .is_err()
    );
}

#[test]
fn disjoint_formatting_is_one_transaction_and_no_inputs_change() {
    use cellweave_core::{CellRange, CellStyle};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let r = |a1, b| CellRange::new(a(a1), a(b));
    w.set(id, a("A1"), "7").unwrap();
    w.set(id, a("C1"), "=A1*2").unwrap();
    w.format_ranges(id, &[r("A1", "A2"), r("C1", "C2"), r("A1", "A1")], 8, 1)
        .unwrap();
    for addr in ["A1", "A2", "C1", "C2"] {
        assert_eq!(w.sheet(id).unwrap().style(a(addr)).words()[0], 1);
    }
    assert_eq!(w.sheet(id).unwrap().style(a("B1")), CellStyle::default());
    assert_eq!(w.value(id, a("C1")).to_string(), "14");
    w.undo().unwrap();
    assert_eq!(w.sheet(id).unwrap().style(a("A1")), CellStyle::default());
    assert_eq!(w.sheet(id).unwrap().style(a("C1")), CellStyle::default());
    w.redo().unwrap();
    for ranges in [vec![], vec![r("A1", "XFD1048576")], vec![r("A1", "B1"); 17]] {
        assert!(w.format_ranges(id, &ranges, 8, 1).is_err());
    }
    assert!(w.format_ranges(999, &[r("A1", "A1")], 8, 1).is_err());
    assert!(
        w.format_ranges(id, &[r("B1", "B1"), r("C1", "C1")], 8, 3)
            .is_err()
    );
    assert_eq!(w.sheet(id).unwrap().style(a("B1")), CellStyle::default());
    w.set_many_styled(
        id,
        &[],
        &[(a("B1"), CellStyle::default().with_field(0, 2).unwrap())],
    )
    .unwrap();
    assert_eq!(w.input(id, a("B1")), "");
    assert_eq!(w.sheet(id).unwrap().style(a("B1")).words()[0], 2);
}

#[test]
fn advanced_formula_edge_cases_preserve_error_semantics() {
    use cellweave_core::CellRange;
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let other = w.add_sheet("Other").unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    for (a1, v) in [
        ("A1", "5"),
        ("A2", "2"),
        ("A3", "3"),
        ("B1", "12"),
        ("B2", "4"),
        ("B3", "8"),
        ("J1", "Header"),
        ("J2", "4"),
        ("K1", "Other"),
        ("K2", "8"),
    ] {
        w.set(id, a(a1), v).unwrap();
    }
    w.define_name("Revenue", None, id, r("A1", "A3")).unwrap();
    w.define_name("Huge", None, id, r("A1", "XFD1048576"))
        .unwrap();
    w.define_table("ReportTable", id, r("J1", "K2")).unwrap();
    for (formula, expected) in [
        ("=MATCH(4,A1:B3,1)", Value::Error(CellError::Value)),
        ("=MATCH(6,A1:A3,1)", Value::Number(1.)),
        ("=MATCH(1,A2:A3,-1)", Value::Number(1.)),
        ("=Revenue", Value::Error(CellError::Value)),
        ("=SUM(Huge)", Value::Error(CellError::Limit)),
        ("=INDEX(Huge,1)", Value::Error(CellError::Limit)),
        ("=INDEX(Revenue+1,1)", Value::Error(CellError::Ref)),
        (
            r#"=SUMIF(A1:A2,">0",A1:B2)"#,
            Value::Error(CellError::Value),
        ),
        ("=XLOOKUP(2,A1:A2,A1:B2)", Value::Error(CellError::Value)),
        ("=INDEX(A1:Other!B2,1)", Value::Error(CellError::Ref)),
        (r#"=COUNTIF(A1:A3,"1e309")"#, Value::Number(0.)),
        ("=LET(Revenue,10,SUM(Revenue))", Value::Number(10.)),
        ("=FALSE", Value::Bool(false)),
    ] {
        w.set(id, a("G1"), formula).unwrap();
        assert_eq!(w.value(id, a("G1")), expected, "{formula}");
    }
    for formula in [
        format!("=LET({},1,1)", "x".repeat(129)),
        format!("=CONCAT({})", vec!["1"; 257].join(",")),
        format!("=CONCAT({})", vec!["1"; 258].join(",")),
        format!("=FILTER({}1{},1)", "[".repeat(65), "]".repeat(65)),
        format!("=IF({}1{},1,0)", "(".repeat(65), ")".repeat(65)),
    ] {
        w.set(id, a("G1"), &formula).unwrap();
        assert!(matches!(w.value(id, a("G1")), Value::Error(_)), "{formula}");
    }
    w.set(other, a("A1"), "=ReportTable[@Header]").unwrap();
    assert_eq!(w.value(other, a("A1")), Value::Error(CellError::Value));
    w.set(id, a("K1"), "=ReportTable[@Header]").unwrap();
    assert_eq!(w.value(id, a("K1")), Value::Error(CellError::Value));
    assert_eq!(Value::Bool(false).to_string(), "FALSE");
    // Expanding Unicode uppercase can exceed the byte limit.
    w.set(id, a("G2"), &"ŉ".repeat(8000)).unwrap();
    w.set(id, a("G1"), "=UPPER(G2)").unwrap();
    assert_eq!(w.value(id, a("G1")), Value::Error(CellError::Limit));
    // Deep cell chains are bounded independently of expression nesting.
    let edits = (1..=70)
        .map(|i| {
            (
                a(&format!("M{i}")),
                if i == 70 {
                    "1".into()
                } else {
                    format!("=M{}", i + 1)
                },
            )
        })
        .collect::<Vec<_>>();
    w.set_many(id, &edits).unwrap();
    assert_eq!(w.value(id, a("M1")), Value::Error(CellError::Limit));
}
#[test]
fn named_table_pivot_metadata_limits_and_cross_sheet_repairs() {
    use cellweave_core::{
        Axis, CellRange, MAX_NAMES, MAX_PIVOTS, MAX_TABLES, NamedRange, PivotSpec, Sheet,
        TableSpec, WorkbookEditError,
    };
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let other = w.add_sheet("Other").unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let name = NamedRange {
        name: "NameOne".into(),
        scope: None,
        sheet: id,
        range: r("A1", "A1"),
    };
    let p = PivotSpec {
        name: "PivotOne".into(),
        sheet: id,
        range: r("A1", "B2"),
        row_group: 0,
        column_group: None,
        value: 1,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    };
    let make_sheets = || vec![(id, "Sheet1".into(), Sheet::default())];
    assert!(
        Workbook::from_sheets_with_analytics(
            make_sheets(),
            vec![name.clone(); MAX_NAMES + 1],
            vec![],
            vec![]
        )
        .is_err()
    );
    assert!(
        Workbook::from_sheets_with_analytics(
            make_sheets(),
            vec![],
            vec![],
            vec![p.clone(); MAX_PIVOTS + 1]
        )
        .is_err()
    );
    assert!(
        Workbook::from_sheets_with_analytics(
            make_sheets(),
            vec![],
            vec![],
            vec![p.clone(), p.clone()]
        )
        .is_err()
    );
    let table = TableSpec {
        name: "TableOne".into(),
        sheet: id,
        range: r("A1", "B2"),
        totals: false,
    };
    assert!(
        Workbook::from_sheets_with_analytics(
            make_sheets(),
            vec![],
            vec![table.clone(); MAX_TABLES + 1],
            vec![]
        )
        .is_err()
    );
    for i in 0..MAX_NAMES {
        w.define_name(&format!("_name_{i}"), None, id, r("A1", "A1"))
            .unwrap();
    }
    assert_eq!(
        w.define_name("_overflow", None, id, r("A1", "A1")),
        Err(WorkbookEditError::Limit)
    );
    w.define_name("_name_0", None, id, r("A1", "A1")).unwrap();
    w.define_name("_name_0", None, id, r("B1", "B1")).unwrap();
    assert!(w.define_table("_name_0", id, r("A1", "B2")).is_err());
    for i in 0..MAX_PIVOTS {
        w.define_pivot(PivotSpec {
            name: format!("Pivot {i}"),
            ..p.clone()
        })
        .unwrap();
    }
    assert_eq!(w.define_pivot(p.clone()), Err(WorkbookEditError::Limit));
    w.remove_pivot("Pivot 0").unwrap();
    assert!(
        w.define_pivot(PivotSpec {
            name: "Bad\nName".into(),
            ..p.clone()
        })
        .is_err()
    );
    // A name on a different worksheet is unaffected by structural edits.
    w.remove_name("_name_1", None).unwrap();
    w.define_name("_other", Some(other), other, r("A1", "A1"))
        .unwrap();
    w.edit_axis(id, Axis::Row, 1, true).unwrap();
    assert_eq!(
        w.named_ranges().find(|n| n.name == "_other").unwrap().sheet,
        other
    );
    w.remove_name("_name_2", None).unwrap();
    w.define_name("_far", None, id, r("XFD1048576", "XFD1048576"))
        .unwrap();
    assert!(w.edit_axis(id, Axis::Row, 0, true).is_err());
    w.remove_name("_far", None).unwrap();
    w.delete_sheet(other).unwrap();
    assert!(w.named_ranges().all(|n| n.scope != Some(other)));
    // Create a dense set of valid disjoint tables using only short headers.
    let mut t = Workbook::default();
    let id = t.first_sheet();
    let other = t.add_sheet("Other").unwrap();
    for i in 0..MAX_TABLES {
        let row = i as u32 * 3;
        let h = Address::new(row, 0).unwrap();
        t.set(id, h, "Amount").unwrap();
        let extent = CellRange::new(h, Address::new(row + 1, 0).unwrap());
        t.define_table(&format!("_table_{i}"), id, extent).unwrap();
    }
    t.set(id, a("D1"), "Amount").unwrap();
    assert_eq!(
        t.define_table("_overflow", id, r("D1", "D2")),
        Err(WorkbookEditError::Limit)
    );
    t.remove_table("_table_63").unwrap();
    assert_eq!(
        t.define_table("_overlap", id, r("A1", "A2")),
        Err(WorkbookEditError::DuplicateName)
    );
    t.set(id, a("D1"), &"x".repeat(129)).unwrap();
    assert!(t.define_table("_long", id, r("D1", "D2")).is_err());
    t.set(id, a("D1"), "Amount").unwrap();
    t.define_table("_fresh", id, r("D1", "D2")).unwrap();
    assert_eq!(
        t.move_range(id, r("D1", "D2"), id, a("A1")),
        Err(WorkbookEditError::PartialReference)
    );
    t.move_range(id, r("D1", "D2"), other, a("A1")).unwrap();
    assert!(t.tables().any(|t| t.sheet == other));
    t.edit_axis(id, Axis::Row, 1, false).unwrap();
    assert!(!t.tables().any(|t| t.name == "_table_0"));
    t.edit_axis(other, Axis::Column, 0, false).unwrap();
    assert!(!t.tables().any(|t| t.name == "_fresh"));
}
#[test]
fn bounded_data_tools_and_metadata_conflicts() {
    use cellweave_core::{Axis, CellRange, FilterRule, PivotSpec, WorkbookEditError};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let other = w.add_sheet("Other").unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    w.set(id, a("A1"), "Group").unwrap();
    w.set(id, a("B1"), "Value").unwrap();
    w.set(id, a("A2"), "East").unwrap();
    w.set(id, a("B2"), "1").unwrap();
    let p = PivotSpec {
        name: "P".into(),
        sheet: id,
        range: r("A1", "B2"),
        row_group: 0,
        column_group: None,
        value: 1,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    };
    w.define_pivot(p.clone()).unwrap();
    assert_eq!(
        w.edit_axis(id, Axis::Column, 1, false),
        Err(WorkbookEditError::PartialReference)
    );
    w.edit_axis(other, Axis::Column, 0, true).unwrap();
    w.edit_axis(id, Axis::Row, 0, false).unwrap();
    assert!(w.pivot_spec("P").is_err());
    w.undo().unwrap();
    w.merge(other, r("A1", "B1")).unwrap();
    assert_eq!(
        w.materialize_pivot("P", other, a("A1")),
        Err(WorkbookEditError::PartialReference)
    );
    w.set(other, a("D1"), "a,b").unwrap();
    w.merge(other, r("E1", "F1")).unwrap();
    assert!(w.text_to_columns(other, r("D1", "D1"), ',').is_err());
    w.set(id, a("B2"), "text").unwrap();
    w.filter(
        id,
        Some(FilterRule::advanced(r("A1", "B2"), vec![(1, 1, "3".into())]).unwrap()),
    )
    .unwrap();
    assert_eq!(w.hidden_rows(id).unwrap(), vec![1]);
    assert!(
        FilterRule::advanced(r("A1", "L2"), (0..9).map(|i| (i, 0, "a".into())).collect()).is_none()
    );
    w.set(id, a("M1"), &"x".repeat(9000)).unwrap();
    let edits = (1..=600)
        .map(|i| (a(&format!("N{i}")), "=M1".to_owned()))
        .collect::<Vec<_>>();
    w.set_many(id, &edits).unwrap();
    assert_eq!(
        w.sort_rows_by(id, r("N1", "N600"), &[(13, false)]),
        Err(WorkbookEditError::Limit)
    );
    w.set(id, a("P1"), &"a".repeat(9000)).unwrap();
    assert_eq!(
        w.replace_all(id, "a", "aaa", true),
        Err(WorkbookEditError::Limit)
    );
}

#[test]
fn let_named_array_is_discovered_and_partial_spill_moves_are_rejected() {
    use cellweave_core::{CellRange, WorkbookEditError};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    let r = |x, y| CellRange::new(a(x), a(y));
    w.set(id, a("A1"), "4").unwrap();
    w.set(id, a("A2"), "8").unwrap();
    w.set(id, a("C1"), "=LET(values,Revenue,values)").unwrap();
    assert!(matches!(w.value(id, a("C1")), Value::Error(_)));
    w.define_name("Revenue", None, id, r("A1", "A2")).unwrap();
    assert_eq!(w.value(id, a("C2")), Value::Number(8.));
    assert_eq!(w.spill_shape(id, a("C1")), Some((2, 1)));
    assert_eq!(
        w.move_range(id, r("C1", "C1"), id, a("E1")),
        Err(WorkbookEditError::PartialReference)
    );
    w.set(id, a("F1"), "1").unwrap();
    assert_eq!(
        w.move_range(id, r("F1", "F1"), id, a("C1")),
        Err(WorkbookEditError::PartialReference)
    );
    w.move_range(id, r("C1", "C2"), id, a("E1")).unwrap();
    assert_eq!(w.value(id, a("E2")), Value::Number(8.));
    w.set(id, a("A2"), "12").unwrap();
    assert_eq!(w.value(id, a("E2")), Value::Number(12.));
    w.remove_name("Revenue", None).unwrap();
    assert_eq!(w.value(id, a("E2")), Value::Blank);
    // A quoted name is not a reference; and scalar LETs do not enter the spill index.
    w.define_name("Revenue", None, id, r("A1", "A2")).unwrap();
    w.set(id, a("G1"), r#"=LET(x,"Revenue",x)"#).unwrap();
    assert_eq!(w.value(id, a("G1")), Value::Text("Revenue".into()));
    w.set(id, a("G2"), "=LET(local,2,local*3)").unwrap();
    assert_eq!(w.value(id, a("G2")), Value::Number(6.));
}

#[test]
fn conditional_analytics_dependencies_follow_selection_and_cross_sheet_edits() {
    let mut w = Workbook::default();
    let root = w.first_sheet();
    let data = w.add_sheet("Data").unwrap();
    w.set(data, a("A1"), "East").unwrap();
    w.set(data, a("A2"), "West").unwrap();
    w.set(data, a("B1"), "10").unwrap();
    w.set(data, a("B2"), "100").unwrap();
    w.set(root, a("A1"), "East").unwrap();
    w.set(root, a("B1"), "=AVERAGEIFS(Data!B1:B2,Data!A1:A2,A1)")
        .unwrap();
    assert_eq!(w.value(root, a("B1")), Value::Number(10.));
    w.set(data, a("B2"), "200").unwrap();
    assert_eq!(w.value(root, a("B1")), Value::Number(10.));
    w.set(root, a("A1"), "West").unwrap();
    assert_eq!(w.value(root, a("B1")), Value::Number(200.));
    w.undo().unwrap();
    assert_eq!(w.value(root, a("B1")), Value::Number(10.));
}

#[test]
fn stacked_charts_use_separate_positive_negative_baselines_and_finite_geometry() {
    use cellweave_core::{CellRange, ChartData, ChartSeries, ChartSpec};
    let data = ChartData {
        labels: vec!["A".into(), "B".into(), "C".into()],
        x: vec![None; 3],
        series: vec![
            ChartSeries {
                name: "First".into(),
                values: vec![Some(10.), Some(-5.), None],
            },
            ChartSeries {
                name: "Second".into(),
                values: vec![Some(20.), Some(-15.), Some(0.)],
            },
            ChartSeries {
                name: "Third".into(),
                values: vec![Some(-10.), Some(5.), Some(10.)],
            },
        ],
    };
    let stack = data.stacked().unwrap();
    assert_eq!(stack.unit, 20.);
    assert_eq!((stack.min, stack.max), (-1., 1.5));
    assert_eq!(
        stack.segments[0],
        vec![Some((0., 0.5)), Some((0., -0.25)), None]
    );
    assert_eq!(
        stack.segments[1],
        vec![Some((0.5, 1.5)), Some((-0.25, -1.)), Some((0., 0.))]
    );
    assert_eq!(
        stack.segments[2],
        vec![Some((0., -0.5)), Some((0., 0.25)), Some((0., 0.5))]
    );
    let huge = ChartData {
        labels: vec!["Large".into()],
        x: vec![None],
        series: vec![
            ChartSeries {
                name: "A".into(),
                values: vec![Some(f64::MAX)],
            },
            ChartSeries {
                name: "B".into(),
                values: vec![Some(f64::MAX)],
            },
        ],
    };
    let stack = huge.stacked().unwrap();
    assert_eq!(stack.max, 2.);
    assert_eq!(stack.unit, f64::MAX);
    let zero = ChartData {
        labels: vec!["Zero".into()],
        x: vec![None],
        series: vec![ChartSeries {
            name: "Zero".into(),
            values: vec![Some(0.)],
        }],
    };
    assert_eq!(zero.stacked().unwrap().max, 1.);
    let mut invalid = data.clone();
    invalid.series[0].values.pop();
    assert!(invalid.stacked().is_none());
    let mut invalid = data.clone();
    invalid.series[0].values[0] = Some(f64::INFINITY);
    assert!(invalid.stacked().is_none());
    assert!(ChartSpec::new(CellRange::new(a("A1"), a("B3")), 6, "One series".into()).is_none());
    assert!(ChartSpec::new(CellRange::new(a("A1"), a("C3")), 7, "Stacked".into()).is_some());
}

#[test]
fn selection_summary_unique_numeric_cells_and_errors() {
    use cellweave_core::{CellRange, MAX_SUMMARY_CELLS};
    let mut w = Workbook::default();
    let id = w.first_sheet();
    for (cell, value) in [
        ("A1", "4"),
        ("A2", "=A1*2"),
        ("A3", "'11"),
        ("A4", "TRUE"),
        ("A5", "=1/0"),
    ] {
        w.set(id, a(cell), value).unwrap();
    }
    let range = |x, y| CellRange::new(a(x), a(y));
    let selection = [
        range("A1", "A3"),
        range("A2", "A6"),
        range("XFD1048576", "XFD1048576"),
    ];
    let s = w.selection_summary(id, &selection).unwrap();
    assert_eq!((s.cells, s.nonblank, s.numeric, s.errors), (7, 5, 2, 1));
    assert_eq!(
        (s.sum, s.average, s.min, s.max),
        (Some(12.), Some(6.), Some(4.), Some(8.))
    );
    assert_eq!(w.selection_summary(id, &[]), None);
    assert_eq!(w.selection_summary(u32::MAX, &selection), None);
    assert_eq!(w.selection_summary(id, &[range("A1", "XFD1048576")]), None);
    assert_eq!(
        w.selection_summary(id, &[range("A1", "A4096")])
            .unwrap()
            .cells,
        MAX_SUMMARY_CELLS as usize
    );
    assert_eq!(w.selection_summary(id, &[range("A1", "A1"); 17]), None);
    let s = w.selection_summary(id, &[range("A3", "A7")]).unwrap();
    assert_eq!((s.nonblank, s.numeric, s.errors), (3, 0, 1));
    assert_eq!((s.sum, s.average, s.min, s.max), (None, None, None, None));
    w.set(id, a("A1"), "1e308").unwrap();
    w.set(id, a("A2"), "1e308").unwrap();
    let s = w.selection_summary(id, &[range("A1", "A2")]).unwrap();
    assert_eq!(
        (s.numeric, s.sum, s.average, s.min, s.max),
        (2, None, None, Some(1e308), Some(1e308))
    );
    w.set(id, a("B1"), "=SEQUENCE(2,2)").unwrap();
    let s = w.selection_summary(id, &[range("B1", "C2")]).unwrap();
    assert_eq!((s.numeric, s.sum), (4, Some(10.)));
    w.set(id, a("D1"), "=SUM(E1:E60000)").unwrap();
    w.set(id, a("D2"), "=SUM(F1:F60000)").unwrap();
    assert_eq!(w.selection_summary(id, &[range("D1", "D2")]), None);
    assert_eq!(
        w.selection_summary(id, &[range("A1", "A1")]).unwrap().sum,
        Some(1e308)
    );
}

#[test]
fn professional_number_formats_are_bounded_and_display_only() {
    use cellweave_core::{CellStyle, Value};
    let plain = CellStyle::default();
    for (kind, number, expected) in [
        (5, -1234.5, "($1,234.50)"),
        (5, 0.0, "$ —"),
        (6, 1234.5, "1.23E+03"),
        (6, -0.000123, "-1.23E-04"),
        (7, 1.5, "12:00:00"),
        (7, 0.99999999, "00:00:00"),
        (7, -0.25, "-0.25"),
        (8, 2.5, "60:00:00"),
        (8, -2.5, "-2.5"),
        (10, 1.25, "1"),
        (13, 1.25, "1.250"),
        (20, -1234.5, "-1,234"),
        (23, -1234.5, "-1,234.500"),
        (32, 0.125, "12.50%"),
        (44, 12.345, "$12.3450"),
    ] {
        let style = plain.with_field(6, kind).unwrap();
        assert_eq!(style.display(&Value::Number(number)), expected);
        assert_eq!(style.display(&Value::Text("text".into())), "text");
    }
    for invalid in [9, 17, 19, 27, 37, 47, u32::MAX] {
        assert!(plain.with_field(6, invalid).is_none());
    }
}

#[test]
fn workbook_find_replace_wraps_and_is_one_atomic_undo() {
    use cellweave_core::{CellRange, ValidationRule, Workbook};
    let mut book = Workbook::default();
    let first = book.sheets().next().unwrap().0;
    let second = book.add_sheet("Other").unwrap();
    book.set(first, a("A1"), "Cat").unwrap();
    book.set(second, a("B2"), "cathedral").unwrap();
    book.set(second, a("C3"), "CAT").unwrap();
    assert_eq!(
        book.find_next_workbook(first, "cat", a("A1"), false)
            .unwrap(),
        Some((second, a("B2")))
    );
    assert_eq!(
        book.find_next_workbook(second, "cat", a("C3"), false)
            .unwrap(),
        Some((first, a("A1")))
    );
    assert_eq!(
        book.find_next_workbook(first, "cat", a("A1"), true)
            .unwrap(),
        Some((second, a("B2")))
    );
    assert_eq!(
        book.find_next_workbook(first, "none", a("A1"), false)
            .unwrap(),
        None
    );
    assert_eq!(book.replace_all_workbook("cat", "dog", false).unwrap(), 3);
    assert_eq!(book.sheet(first).unwrap().input(a("A1")), "dog");
    assert_eq!(book.sheet(second).unwrap().input(a("B2")), "doghedral");
    book.undo().unwrap();
    assert_eq!(book.sheet(first).unwrap().input(a("A1")), "Cat");
    assert_eq!(book.sheet(second).unwrap().input(a("B2")), "cathedral");
    book.redo().unwrap();
    assert_eq!(book.sheet(second).unwrap().input(a("C3")), "dog");
    let rule = ValidationRule::new(CellRange::new(a("C3"), a("C3")), vec!["dog".into()]).unwrap();
    book.add_validation(second, rule).unwrap();
    assert!(book.replace_all_workbook("dog", "bird", false).is_err());
    assert_eq!(book.sheet(first).unwrap().input(a("A1")), "dog");
    assert_eq!(book.sheet(second).unwrap().input(a("C3")), "dog");
    assert!(book.replace_all_workbook("", "x", false).is_err());
    assert_eq!(book.replace_all_workbook("none", "x", true).unwrap(), 0);
}

#[test]
fn formula_evaluation_trace_uses_real_precedence_and_lazy_branching() {
    use cellweave_core::Workbook;
    let mut book = Workbook::default();
    let id = book.sheets().next().unwrap().0;
    book.set(id, a("A1"), "2").unwrap();
    book.set(id, a("B1"), "=IF(A1>0,A1+3*4,1/0)").unwrap();
    let trace = book.evaluate_formula_steps(id, a("B1")).unwrap();
    assert_eq!(trace.result, "14");
    assert!(
        trace
            .steps
            .iter()
            .any(|s| s.expression == "3*4" && s.value == "12")
    );
    assert!(
        trace
            .steps
            .iter()
            .any(|s| s.expression == "A1+3*4" && s.value == "14")
    );
    assert!(!trace.steps.iter().any(|s| s.expression == "1/0"));
    assert!(!trace.truncated);
    book.set(id, a("B1"), "=1/0").unwrap();
    assert_eq!(
        book.evaluate_formula_steps(id, a("B1")).unwrap().result,
        "#DIV/0!"
    );
    assert!(book.evaluate_formula_steps(id, a("A1")).is_err());
    book.set(id, a("B1"), &format!("={}", vec!["1"; 200].join("+")))
        .unwrap();
    let trace = book.evaluate_formula_steps(id, a("B1")).unwrap();
    assert_eq!(trace.result, "200");
    assert!(trace.truncated);
    assert_eq!(trace.steps.len(), 128);
}

#[test]
fn annotations_and_protected_worksheets_are_bounded_and_undoable() {
    use cellweave_core::{Axis, CellAnnotation, CellRange, Workbook, WorkbookEditError};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "Visit").unwrap();
    let annotation = CellAnnotation::new("A note", "#B2").unwrap();
    book.annotate(id, a("A1"), annotation.clone()).unwrap();
    assert_eq!(
        book.sheet(id).unwrap().annotation(a("A1")),
        Some(&annotation)
    );
    assert!(CellAnnotation::new("x", "javascript:alert(1)").is_none());
    assert!(CellAnnotation::new("x", "https://user@example.org").is_none());
    assert!(CellAnnotation::new("x", "https://example.org/path?q=1").is_some());
    assert!(CellAnnotation::new(&"x".repeat(1025), "").is_none());
    assert!(CellAnnotation::new("x", "#XFE1").is_none());
    book.edit_axis(id, Axis::Row, 0, true).unwrap();
    assert_eq!(
        book.sheet(id).unwrap().annotation(a("A2")),
        Some(&annotation)
    );
    book.move_range(id, CellRange::new(a("A2"), a("A2")), id, a("C2"))
        .unwrap();
    assert_eq!(
        book.sheet(id).unwrap().annotation(a("C2")),
        Some(&annotation)
    );
    assert!(book.sheet(id).unwrap().annotation(a("A2")).is_none());
    book.protect_sheet(id, true).unwrap();
    assert!(book.sheet(id).unwrap().protected());
    assert_eq!(
        book.set(id, a("C2"), "oops"),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(
        book.set_many(id, &[(a("C2"), "oops".into())]),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(
        book.annotate(id, a("C2"), CellAnnotation::default()),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(
        book.format_range(id, a("C2"), a("C2"), 0, 1),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(
        book.replace_all_workbook("Visit", "changed", true),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(book.delete_sheet(id), Err(WorkbookEditError::Protected));
    assert_eq!(
        book.edit_axis(id, Axis::Row, 0, false),
        Err(WorkbookEditError::Protected)
    );
    book.protect_sheet(id, false).unwrap();
    book.annotate(id, a("C2"), CellAnnotation::default())
        .unwrap();
    assert!(book.sheet(id).unwrap().annotation(a("C2")).is_none());
    book.undo().unwrap();
    assert_eq!(
        book.sheet(id).unwrap().annotation(a("C2")),
        Some(&annotation)
    );
    book.undo().unwrap();
    assert!(book.sheet(id).unwrap().protected());
}

#[test]
fn annotations_follow_full_copy_sort_and_axis_edits() {
    use cellweave_core::{Axis, CellAnnotation, CellRange, Workbook};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.set(id, a("A1"), "2").unwrap();
    book.set(id, a("A2"), "1").unwrap();
    let n = CellAnnotation::new("two", "https://example.org/").unwrap();
    book.annotate(id, a("A1"), n.clone()).unwrap();
    book.copy_range(id, a("A1"), a("A1"), id, a("B1")).unwrap();
    assert_eq!(book.sheet(id).unwrap().annotation(a("B1")), Some(&n));
    book.sort_rows(id, CellRange::new(a("A1"), a("A2")), 0, false)
        .unwrap();
    assert_eq!(book.sheet(id).unwrap().annotation(a("A2")), Some(&n));
    assert!(book.sheet(id).unwrap().annotation(a("A1")).is_none());
    book.edit_axis(id, Axis::Row, 1, false).unwrap();
    assert!(book.sheet(id).unwrap().annotation(a("A2")).is_none());
    book.undo().unwrap();
    assert_eq!(book.sheet(id).unwrap().annotation(a("A2")), Some(&n));
}

#[test]
fn annotation_limits_and_protection_preserve_data() {
    use cellweave_core::{
        Address, Axis, CellAnnotation, CellRange, Sheet, Workbook, WorkbookEditError,
    };
    for (note, link) in [
        ("bad\0", ""),
        ("", "https://"),
        ("", "http://a%20b"),
        ("", "https://a/white space"),
        ("", "https://a/\u{0007}"),
        ("", "https://a/\\path"),
    ] {
        assert!(CellAnnotation::new(note, link).is_none(), "{link}");
    }
    assert!(CellAnnotation::new("line\nline\tline\r", "http://example.org:8080").is_some());
    assert!(CellAnnotation::new("", &format!("https://a/{}", "x".repeat(1024))).is_none());
    let mut sheet = Sheet::default();
    let value = CellAnnotation::new("small", "").unwrap();
    for row in 0..1024 {
        sheet
            .annotate(Address::new(row, 0).unwrap(), value.clone())
            .unwrap();
    }
    assert!(sheet.annotate(a("B1"), value.clone()).is_err());
    sheet.annotate(a("A1"), value.clone()).unwrap();
    let mut big = Sheet::default();
    let value = CellAnnotation::new(&"z".repeat(1024), "").unwrap();
    for row in 0..120 {
        big.annotate(Address::new(row, 0).unwrap(), value.clone())
            .unwrap();
    }
    assert!(big.annotate(a("B1"), value).is_err());
    let mut book = Workbook::default();
    let id = book.first_sheet();
    assert!(
        book.annotate(u32::MAX, a("A1"), CellAnnotation::default())
            .is_err()
    );
    assert!(book.protect_sheet(u32::MAX, true).is_err());
    book.annotate(id, a("XFD1"), CellAnnotation::new("edge", "").unwrap())
        .unwrap();
    assert!(book.edit_axis(id, Axis::Column, 0, true).is_err());
    book.set(id, a("A1"), "Header").unwrap();
    book.set(id, a("A2"), "3").unwrap();
    book.define_table("Table1", id, CellRange::new(a("A1"), a("A2")))
        .unwrap();
    book.protect_sheet(id, true).unwrap();
    assert_eq!(
        book.remove_table("Table1"),
        Err(WorkbookEditError::Protected)
    );
    assert_eq!(
        book.rename_sheet(id, "Renamed"),
        Err(WorkbookEditError::Protected)
    );
    let next = book.add_sheet("Other").unwrap();
    book.set(next, a("A1"), "works").unwrap();
    book.copy_range(id, a("A2"), a("A2"), next, a("B1"))
        .unwrap();
    assert_eq!(book.sheet(next).unwrap().input(a("B1")), "3");
    book.protect_sheet(id, false).unwrap();
    assert!(!book.sheet(id).unwrap().protected());
}

#[test]
fn dedupe_discards_duplicate_rows_annotations_and_keeps_first() {
    use cellweave_core::{CellAnnotation, CellRange, Workbook};
    let mut book = Workbook::default();
    let id = book.first_sheet();
    for c in ["A1", "A2"] {
        book.set(id, a(c), "same").unwrap();
    }
    book.annotate(id, a("A1"), CellAnnotation::new("first", "").unwrap())
        .unwrap();
    book.annotate(id, a("A2"), CellAnnotation::new("second", "").unwrap())
        .unwrap();
    assert_eq!(
        book.remove_duplicates(id, CellRange::new(a("A1"), a("A2")), &[0])
            .unwrap(),
        1
    );
    assert_eq!(
        book.sheet(id).unwrap().annotation(a("A1")).unwrap().note(),
        "first"
    );
    assert!(book.sheet(id).unwrap().annotation(a("A2")).is_none());
}

#[test]
fn modern_array_slices_and_stable_multi_key_sort() {
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set(s, a("A1"), "=TAKE(SEQUENCE(4,3),-2,2)").unwrap();
    assert_eq!(w.spill_shape(s, a("A1")), Some((2, 2)));
    assert_eq!(w.value(s, a("A1")), Value::Number(7.));
    assert_eq!(w.value(s, a("B2")), Value::Number(11.));
    w.set(s, a("D1"), "=DROP(SEQUENCE(4,3),1,-1)").unwrap();
    assert_eq!(w.spill_shape(s, a("D1")), Some((3, 2)));
    assert_eq!(w.value(s, a("E3")), Value::Number(11.));
    w.set(s, a("G1"), "=SORTBY(SEQUENCE(3,2),SEQUENCE(3),-1)")
        .unwrap();
    assert_eq!(w.value(s, a("G1")), Value::Number(5.));
    assert_eq!(w.value(s, a("H3")), Value::Number(2.));
    for (address, value) in [
        ("K1", "a"),
        ("K2", "b"),
        ("K3", "c"),
        ("L1", "1"),
        ("L2", "1"),
        ("L3", "2"),
        ("M1", "5"),
        ("M2", "8"),
        ("M3", "1"),
    ] {
        w.set(s, a(address), value).unwrap();
    }
    w.set(s, a("P1"), "=SORTBY(K1:M3,L1:L3,1,M1:M3,-1)")
        .unwrap();
    assert_eq!(w.value(s, a("P1")), Value::Text("b".into()));
    assert_eq!(w.value(s, a("P2")), Value::Text("a".into()));
    w.set(s, a("S1"), "=TAKE(SEQUENCE(3),0)").unwrap();
    assert_eq!(w.value(s, a("S1")), Value::Error(CellError::Calc));
    w.set(s, a("S2"), "=DROP(SEQUENCE(3),3)").unwrap();
    assert_eq!(w.value(s, a("S2")), Value::Error(CellError::Calc));
    w.set(s, a("S3"), "=SORTBY(SEQUENCE(3),SEQUENCE(2))")
        .unwrap();
    assert_eq!(w.value(s, a("S3")), Value::Error(CellError::Value));
}

#[test]
fn goal_seek_preview_isolated_accept_atomic_and_scenarios() {
    use cellweave_core::{AnalysisError, CellRange, GoalSeekRequest, ScenarioEdit, ValidationRule};
    let mut w = Workbook::default();
    let i = w.first_sheet();
    w.rename_sheet(i, "Inputs").unwrap();
    let f = w.add_sheet("Forecast").unwrap();
    w.set(i, a("B2"), "7").unwrap();
    w.set(f, a("B2"), "=Inputs!B2*12").unwrap();
    let request = GoalSeekRequest {
        input_sheet: i,
        input: a("B2"),
        formula_sheet: f,
        formula: a("B2"),
        target: 120.,
    };
    let preview = w.goal_seek(request).unwrap();
    assert!((preview.input_value() - 10.).abs() < 1e-8);
    assert_eq!(w.input(i, a("B2")), "7");
    assert_eq!(w.value(f, a("B2")), Value::Number(84.));
    let scenario = w
        .scenario_preview(
            &[ScenarioEdit {
                sheet: i,
                address: a("B2"),
                value: 20.,
            }],
            f,
            a("B2"),
        )
        .unwrap();
    assert_eq!(scenario, Value::Number(240.));
    assert_eq!(w.input(i, a("B2")), "7");
    w.accept_goal_seek(preview).unwrap();
    assert_eq!(w.value(f, a("B2")), Value::Number(120.));
    w.undo().unwrap();
    assert_eq!(w.input(i, a("B2")), "7");
    assert_eq!(w.value(f, a("B2")), Value::Number(84.));
    w.redo().unwrap();
    assert_eq!(w.value(f, a("B2")), Value::Number(120.));
    w.undo().unwrap();
    let stale = w.goal_seek(request).unwrap();
    w.set(f, a("B2"), "=Inputs!B2*9").unwrap();
    assert!(matches!(
        w.accept_goal_seek(stale),
        Err(AnalysisError::Stale)
    ));
    w.set(f, a("B2"), "=Inputs!B2*Inputs!B2").unwrap();
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            target: -1.,
            ..request
        }),
        Err(AnalysisError::NoSolution)
    ));
    assert_eq!(w.input(i, a("B2")), "7");
    w.protect_sheet(i, true).unwrap();
    assert!(matches!(w.goal_seek(request), Err(AnalysisError::Rejected)));
    w.protect_sheet(i, false).unwrap();
    w.set(f, a("B2"), "=Inputs!B2*12").unwrap();
    w.add_validation(
        i,
        ValidationRule::numeric(CellRange::new(a("B2"), a("B2")), 0, 1., 8.).unwrap(),
    )
    .unwrap();
    assert!(w.goal_seek(request).is_err());
    assert_eq!(w.input(i, a("B2")), "7");
}

#[test]
fn multi_axis_pivot_subtotals_are_weighted_and_slicers_filter() {
    use cellweave_core::{CellRange, PivotLayout, PivotSpec};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    for (r, row) in [
        ["Region", "Product", "Year", "Month", "Channel", "Sales"],
        ["East", "A", "2026", "Jan", "Online", "10"],
        ["East", "A", "2026", "Jan", "Store", "20"],
        ["East", "B", "2026", "Feb", "Online", "90"],
        ["West", "A", "2027", "Jan", "Online", "100"],
    ]
    .iter()
    .enumerate()
    {
        for (c, v) in row.iter().enumerate() {
            w.set(s, Address::new(r as u32, c as u32).unwrap(), v)
                .unwrap();
        }
    }
    let mut spec = PivotSpec {
        name: "Advanced".into(),
        sheet: s,
        range: CellRange::new(a("A1"), a("F5")),
        row_group: 0,
        column_group: Some(2),
        value: 5,
        aggregate: 2,
        filter: None,
        table: None,
        layout: PivotLayout {
            additional_rows: vec![1],
            additional_columns: vec![3],
            subtotals: true,
            slicers: vec![],
        },
    };
    w.define_pivot(spec.clone()).unwrap();
    let data = w.pivot_data("Advanced").unwrap();
    let east = data
        .rows
        .iter()
        .position(|x| x == "East (subtotal)")
        .unwrap();
    let year = data
        .columns
        .iter()
        .position(|x| x == "2026 (subtotal)")
        .unwrap();
    assert_eq!(data.row_totals[east], Some(40.));
    assert_eq!(data.values[east][year], Some(40.));
    assert_eq!(data.grand_total, Some(55.));
    assert!(data.row_subtotals[east]);
    assert!(data.column_subtotals[year]);
    spec.layout.slicers = vec![(4, vec!["Online".into()]), (2, vec!["2026".into()])];
    w.define_pivot(spec.clone()).unwrap();
    let filtered = w.pivot_data("Advanced").unwrap();
    assert_eq!(filtered.grand_total, Some(50.));
    assert!(!filtered.rows.iter().any(|r| r.starts_with("West")));
    w.undo().unwrap();
    assert_eq!(w.pivot_data("Advanced").unwrap().grand_total, Some(55.));
    spec.layout.additional_rows = vec![0];
    assert!(w.define_pivot(spec).is_err());
}

#[test]
fn advanced_chart_geometry_is_bounded_and_recalculates() {
    use cellweave_core::{CellRange, ChartData, ChartSeries, ChartSpec};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    let range = CellRange::new(a("A1"), a("C5"));
    for (r, row) in [
        ["Month", "Revenue", "Margin"],
        ["Jan", "100", "0.1"],
        ["Feb", "200", "0.2"],
        ["Mar", "300", "0.3"],
        ["Apr", "400", "0.4"],
    ]
    .iter()
    .enumerate()
    {
        for (c, v) in row.iter().enumerate() {
            w.set(s, Address::new(r as u32, c as u32).unwrap(), v)
                .unwrap();
        }
    }
    let combo = ChartSpec::new(range, 8, "Revenue and margin".into()).unwrap();
    w.edit_chart(s, 0, Some(combo)).unwrap();
    let data = w.chart_data(s, 0).unwrap();
    let scales = data.combo_scales().unwrap();
    assert_eq!(scales.0.unit, 400.);
    assert_eq!(scales.1.unit, 1.);
    assert!((scales.1.max - 0.4).abs() < 1e-12);
    let trend = data.linear_trend(0).unwrap();
    assert!((trend[0] - 100.).abs() < 1e-9);
    assert!((trend[1] - 400.).abs() < 1e-9);
    let histogram = data.histogram().unwrap();
    assert_eq!(histogram.series[0].values.iter().flatten().sum::<f64>(), 4.);
    assert_eq!(histogram.labels.len(), 2);
    w.set(s, a("B5"), "500").unwrap();
    assert_ne!(w.chart_data(s, 0).unwrap().linear_trend(0), Some(trend));
    for kind in [9, 10, 11] {
        assert!(ChartSpec::new(CellRange::new(a("A1"), a("B5")), kind, "Chart".into()).is_some());
    }
    assert!(ChartSpec::new(CellRange::new(a("A1"), a("B5")), 8, "Bad".into()).is_none());
    assert!(ChartSpec::new(range, 12, "Bad".into()).is_none());
    let empty = ChartData {
        labels: vec![],
        x: vec![],
        series: vec![],
    };
    assert!(empty.histogram().is_none());
    assert!(empty.combo_scales().is_none());
    assert!(empty.linear_trend(0).is_none());
    let extreme = ChartData {
        labels: vec!["a".into(), "b".into()],
        x: vec![None, None],
        series: vec![ChartSeries {
            name: "x".into(),
            values: vec![Some(-1e308), Some(1e308)],
        }],
    };
    assert_eq!(
        extreme.histogram().unwrap().series[0]
            .values
            .iter()
            .flatten()
            .sum::<f64>(),
        2.
    );
}

#[test]
fn analysis_solver_limits_stale_dependencies_and_validation() {
    use cellweave_core::{AnalysisError, CellRange, GoalSeekRequest, ScenarioEdit, ValidationRule};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    w.set(s, a("A1"), "2").unwrap();
    w.set(s, a("B1"), "=A1*A1").unwrap();
    w.set(s, a("C1"), "3").unwrap();
    let base = GoalSeekRequest {
        input_sheet: s,
        input: a("A1"),
        formula_sheet: s,
        formula: a("B1"),
        target: 5.,
    };
    assert!((w.goal_seek(base).unwrap().input_value() - 5_f64.sqrt()).abs() < 1e-8);
    assert_eq!(
        w.goal_seek(GoalSeekRequest { target: 4., ..base })
            .unwrap()
            .input_value(),
        2.
    );
    assert_eq!(
        w.goal_seek(GoalSeekRequest { target: 9., ..base })
            .unwrap()
            .input_value(),
        3.
    );
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            target: f64::NAN,
            ..base
        }),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            formula: a("C1"),
            ..base
        }),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            input_sheet: 999,
            ..base
        }),
        Err(AnalysisError::Invalid)
    ));
    w.set(s, a("D1"), "=SEQUENCE(2)").unwrap();
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            input: a("D2"),
            ..base
        }),
        Err(AnalysisError::Rejected)
    ));
    w.set(s, a("A2"), "text").unwrap();
    assert!(matches!(
        w.goal_seek(GoalSeekRequest {
            input: a("A2"),
            ..base
        }),
        Err(AnalysisError::Invalid)
    ));
    w.set(s, a("B1"), "=1/0").unwrap();
    assert!(matches!(w.goal_seek(base), Err(AnalysisError::Invalid)));
    w.set(s, a("B1"), "=A1*C1").unwrap();
    let edit = ScenarioEdit {
        sheet: s,
        address: a("A1"),
        value: 5.,
    };
    assert!(matches!(
        w.scenario_preview(&[], s, a("B1")),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.scenario_preview(&[edit; 9], s, a("B1")),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.scenario_preview(&[edit], s, a("C1")),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.scenario_preview(
            &[ScenarioEdit {
                value: f64::INFINITY,
                ..edit
            }],
            s,
            a("B1")
        ),
        Err(AnalysisError::Invalid)
    ));
    assert!(matches!(
        w.scenario_preview(&[edit, edit], s, a("B1")),
        Err(AnalysisError::Invalid)
    ));
    assert_eq!(
        w.scenario_preview(
            &[
                edit,
                ScenarioEdit {
                    address: a("C1"),
                    value: 4.,
                    ..edit
                }
            ],
            s,
            a("B1")
        )
        .unwrap(),
        Value::Number(20.)
    );
    let preview = w.goal_seek(base).unwrap();
    w.set(s, a("C1"), "4").unwrap();
    assert_eq!(w.accept_goal_seek(preview), Err(AnalysisError::Stale));
    let preview = w.goal_seek(base).unwrap();
    w.set(s, a("A1"), "3").unwrap();
    assert_eq!(w.accept_goal_seek(preview), Err(AnalysisError::Stale));
    w.add_validation(
        s,
        ValidationRule::numeric(CellRange::new(a("A1"), a("A1")), 0, 1., 4.).unwrap(),
    )
    .unwrap();
    assert_eq!(
        w.scenario_preview(&[edit], s, a("B1")),
        Err(AnalysisError::Rejected)
    );
    w.set(s, a("B1"), "=12").unwrap();
    assert!(matches!(w.goal_seek(base), Err(AnalysisError::NoSolution)));
    w.set(s, a("B1"), "=IF(A1<3,0,10)").unwrap();
    assert!(matches!(w.goal_seek(base), Err(AnalysisError::NoSolution)));
}

#[test]
fn chart_analysis_constant_sparse_insufficient_and_nonfinite() {
    use cellweave_core::{CellRange, ChartData, ChartScale, ChartSeries, ChartSpec};
    let series = |values: Vec<Option<f64>>| ChartData {
        labels: vec!["group".into(); values.len()],
        x: vec![None; values.len()],
        series: vec![ChartSeries {
            name: "Series".into(),
            values,
        }],
    };
    assert!(ChartScale::from_values(std::iter::empty()).is_none());
    let zero = ChartScale::from_values([0.].into_iter()).unwrap();
    assert_eq!(zero.at(0.), 0.);
    assert!(ChartScale::from_values([f64::NAN].into_iter()).is_none());
    assert!(series(vec![Some(1.)]).linear_trend(0).is_none());
    assert!(series(vec![Some(1.), None]).linear_trend(0).is_none());
    assert!(series(vec![None, None]).histogram().is_none());
    assert!(series(vec![Some(1.); 2049]).histogram().is_none());
    assert!(series(vec![Some(f64::NAN)]).histogram().is_none());
    let same = series(vec![Some(4.), Some(4.), None]).histogram().unwrap();
    assert_eq!(same.series[0].values, vec![Some(2.)]);
    assert!(ChartSpec::new(CellRange::new(a("A1"), a("C4")), 10, "Invalid".into()).is_none());
}

#[test]
fn advanced_pivot_validation_filters_and_slicer_limits() {
    use cellweave_core::{Axis, CellRange, PivotLayout, PivotSpec, WorkbookEditError};
    let mut w = Workbook::default();
    let s = w.first_sheet();
    for (r, row) in [
        ["Region", "Product", "Year", "Month", "Channel", "Sales"],
        ["East / West", "A", "2026", "Jan", "Online", "10"],
        ["(blank)", "A", "2026", "Jan", "Store", "20"],
        ["", "B", "2026", "Feb", "Online", "90"],
        ["East / West", "A", "2027", "Jan", "Online", "100"],
    ]
    .iter()
    .enumerate()
    {
        for (c, v) in row.iter().enumerate() {
            w.set(s, Address::new(r as u32, c as u32).unwrap(), v)
                .unwrap();
        }
    }
    let mut p = PivotSpec {
        name: "Analytics".into(),
        sheet: s,
        range: CellRange::new(a("A1"), a("F5")),
        row_group: 0,
        column_group: Some(2),
        value: 5,
        aggregate: 0,
        filter: None,
        table: None,
        layout: PivotLayout {
            additional_rows: vec![1],
            additional_columns: vec![3],
            slicers: vec![(4, vec!["Online".into(), "Store".into()])],
            subtotals: false,
        },
    };
    w.define_pivot(p.clone()).unwrap();
    let d = w.pivot_data("Analytics").unwrap();
    assert_eq!(d.grand_total, Some(220.));
    assert_eq!(d.rows.len(), 3);
    assert!(d.rows.iter().any(|r| r.contains("\"(blank)\"")));
    assert!(d.rows.iter().any(|r| r.contains("\"East / West\"")));
    p.filter = Some((3, "Jan".into()));
    w.define_pivot(p.clone()).unwrap();
    assert_eq!(w.pivot_data("Analytics").unwrap().grand_total, Some(130.));
    let baseline = p.clone();
    let layout = p.layout.clone();
    for invalid in [
        PivotLayout {
            additional_rows: vec![1, 2, 3, 4],
            ..layout.clone()
        },
        PivotLayout {
            additional_columns: vec![0, 1, 3, 4],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(4, vec!["x".into()]); 9],
            ..layout.clone()
        },
        PivotLayout {
            additional_rows: vec![10],
            ..layout.clone()
        },
        PivotLayout {
            additional_columns: vec![2],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(9, vec!["x".into()])],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(4, vec![])],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(4, vec!["x".into(); 17])],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(4, vec!["x".repeat(129)])],
            ..layout.clone()
        },
        PivotLayout {
            slicers: vec![(4, vec!["a".into()]), (4, vec!["b".into()])],
            ..layout.clone()
        },
    ] {
        assert!(
            w.define_pivot(PivotSpec {
                layout: invalid,
                ..baseline.clone()
            })
            .is_err()
        );
    }
    assert!(
        w.define_pivot(PivotSpec {
            column_group: None,
            ..baseline.clone()
        })
        .is_err()
    );
    assert!(w.edit_axis(s, Axis::Column, 1, false).is_err());
    w.edit_axis(s, Axis::Column, 1, true).unwrap();
    assert_eq!(
        w.pivot_spec("Analytics").unwrap().layout.additional_rows,
        vec![2]
    );
    assert_eq!(
        w.pivot_spec("Analytics").unwrap().layout.additional_columns,
        vec![4]
    );
    assert_eq!(w.pivot_spec("Analytics").unwrap().layout.slicers[0].0, 5);
    w.undo().unwrap();
    w.set(s, a("E5"), &"x".repeat(129)).unwrap();
    assert_eq!(
        w.pivot_slicer_values(&baseline, 4),
        Err(WorkbookEditError::Limit)
    );
    assert!(w.pivot_slicer_values(&baseline, 99).is_err());
    // Column groups are bounded before a report can grow without limit.
    p = baseline;
    p.filter = None;
    p.layout.slicers.clear();
    p.range = CellRange::new(a("A1"), a("F260"));
    p.layout.additional_rows.clear();
    p.layout.additional_columns.clear();
    p.layout.subtotals = true;
    for r in 1..260 {
        w.set(s, Address::new(r, 0).unwrap(), &format!("Region {r}"))
            .unwrap();
        w.set(s, Address::new(r, 2).unwrap(), "2026").unwrap();
        w.set(s, Address::new(r, 5).unwrap(), "1").unwrap();
    }
    w.define_pivot(p.clone()).unwrap();
    assert_eq!(w.pivot_data("Analytics"), Err(WorkbookEditError::Limit));
    assert_eq!(w.pivot_slicer_values(&p, 0), Err(WorkbookEditError::Limit));
    p.range = CellRange::new(a("A1"), a("F20"));
    for r in 1..20 {
        w.set(s, Address::new(r, 0).unwrap(), "Group").unwrap();
        w.set(s, Address::new(r, 2).unwrap(), &r.to_string())
            .unwrap();
    }
    w.define_pivot(p).unwrap();
    assert_eq!(w.pivot_data("Analytics"), Err(WorkbookEditError::Limit));
}
