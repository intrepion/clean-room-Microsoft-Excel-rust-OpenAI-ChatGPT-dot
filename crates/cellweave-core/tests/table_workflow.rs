use cellweave_core::{Address, CellRange, Value, Workbook};
fn a(x: &str) -> Address {
    Address::parse(x).unwrap()
}
#[test]
fn named_table_sort_filter_and_growth_preserve_headers_totals() {
    let mut b = Workbook::default();
    let id = b.first_sheet();
    for (cell, input) in [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("A2", "West"),
        ("B2", "30"),
        ("A3", "East"),
        ("B3", "10"),
        ("A4", "West"),
        ("B4", "20"),
    ] {
        b.set(id, a(cell), input).unwrap();
    }
    b.define_table("Orders", id, CellRange::new(a("A1"), a("B4")))
        .unwrap();
    b.table_totals("Orders", true).unwrap();
    b.sort_table("orders", 1, false).unwrap();
    assert_eq!(b.input(id, a("A1")), "Region");
    assert_eq!(b.input(id, a("B2")), "10");
    assert_eq!(b.value(id, a("B5")), Value::Number(60.));
    b.filter_table("Orders", Some((0, 0, "West".into())))
        .unwrap();
    assert_eq!(b.hidden_rows(id).unwrap(), vec![1]);
    b.table_add_row("Orders").unwrap();
    assert_eq!(
        b.sheet(id).unwrap().filter().unwrap().range().last(),
        a("B5")
    );
    b.set(id, a("A5"), "East").unwrap();
    b.set(id, a("B5"), "70").unwrap();
    assert_eq!(b.hidden_rows(id).unwrap(), vec![1, 4]);
    assert_eq!(b.value(id, a("B6")), Value::Number(130.));
    b.filter_table("Orders", None).unwrap();
    assert!(b.hidden_rows(id).unwrap().is_empty());
    b.undo().unwrap();
    assert_eq!(b.hidden_rows(id).unwrap(), vec![1, 4]);
    assert!(b.sort_table("Unknown", 0, false).is_err());
    assert!(b.sort_table("Orders", 8, false).is_err());
    assert!(b.filter_table("Unknown", None).is_err());
    assert!(b.filter_table("Orders", Some((8, 0, "x".into()))).is_err());
    b.table_totals("Orders", false).unwrap();
    b.set(id, a("A6"), "East").unwrap();
    assert_eq!(
        b.sheet(id).unwrap().filter().unwrap().range().last(),
        a("B6")
    );
    assert_eq!(b.hidden_rows(id).unwrap(), vec![1, 4, 5]);
}
