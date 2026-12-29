use cellweave_core::{Address, Axis, CellRange, ValidationRule, Workbook};
fn a(x: &str) -> Address {
    Address::parse(x).unwrap()
}
fn r(a1: &str, a2: &str) -> CellRange {
    CellRange::new(a(a1), a(a2))
}
#[test]
fn numeric_validation_bounds_history_and_structural_edits() {
    let mut b = Workbook::default();
    let id = b.first_sheet();
    let whole = ValidationRule::numeric(r("A1", "A2"), 0, -5., 10.).unwrap();
    assert!(whole.allows("10"));
    assert!(whole.allows("-5"));
    assert!(whole.allows(""));
    assert!(!whole.allows("1.5"));
    assert!(!whole.allows("=2+3"));
    assert!(!whole.allows("NaN"));
    assert!(!whole.allows("11"));
    assert!(!whole.allows("-6"));
    b.add_validation(id, whole).unwrap();
    b.set(id, a("A1"), "5").unwrap();
    assert!(b.set(id, a("A1"), "2.5").is_err());
    b.edit_axis(id, Axis::Row, 0, true).unwrap();
    assert!(b.set(id, a("A2"), "100").is_err());
    assert!(b.set(id, a("A3"), "9").is_ok());
    b.clear_validation(id, r("A2", "A3")).unwrap();
    b.set(id, a("A2"), "100").unwrap();
    b.undo().unwrap();
    b.undo().unwrap();
    assert!(b.set(id, a("A2"), "100").is_err());
    let decimal = ValidationRule::numeric(r("B1", "B2"), 1, 0.25, 1.75).unwrap();
    assert!(decimal.allows("0.5"));
    assert!(!decimal.allows("Infinity"));
    b.add_validation(id, decimal).unwrap();
    let date = ValidationRule::numeric(r("C1", "C2"), 2, 45292., 45657.).unwrap();
    assert!(date.allows("45300"));
    assert!(!date.allows("45300.5"));
    assert!(!date.allows("2024-03-01"));
    b.add_validation(id, date).unwrap();
}
#[test]
fn malformed_numeric_bounds_rejected() {
    let range = r("A1", "A2");
    for (kind, min, max) in [
        (3, 0., 1.),
        (1, f64::NAN, 1.),
        (1, 0., f64::INFINITY),
        (1, 2., 1.),
        (0, 0.5, 10.),
        (0, 1., 10.5),
        (2, 0., 10.),
        (2, 1., 3_000_000.),
    ] {
        assert!(ValidationRule::numeric(range, kind, min, max).is_none());
    }
}
