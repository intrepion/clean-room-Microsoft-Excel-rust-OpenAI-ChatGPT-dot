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
