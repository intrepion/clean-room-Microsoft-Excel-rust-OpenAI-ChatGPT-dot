use cellweave_core::{Address, Axis, CellRange, DEFAULT_BACKGROUND, RichCondition, Workbook};
fn a(x: &str) -> Address {
    Address::parse(x).unwrap()
}
fn r(a1: &str, a2: &str) -> CellRange {
    CellRange::new(a(a1), a(a2))
}
#[test]
fn colors_bars_and_duplicate_text_recalculate_and_move() {
    let mut b = Workbook::default();
    let id = b.first_sheet();
    let other = b.add_sheet("Other").unwrap();
    for (key, input) in [
        ("A1", "West"),
        ("A2", "west"),
        ("A3", "East"),
        ("B1", "0"),
        ("B2", "50"),
        ("B3", "100"),
        ("B4", "150"),
    ] {
        b.set(id, a(key), input).unwrap();
    }
    b.rich_condition(
        id,
        RichCondition::new(r("A1", "A3"), 0, "east".into(), 0., 0., 0, 0x117733).unwrap(),
    )
    .unwrap();
    b.rich_condition(
        id,
        RichCondition::new(r("A1", "A3"), 1, "".into(), 0., 0., 0, 0xffaa00).unwrap(),
    )
    .unwrap();
    b.rich_condition(
        id,
        RichCondition::new(r("B1", "B4"), 2, "".into(), 0., 100., 0, 0xffffff).unwrap(),
    )
    .unwrap();
    b.rich_condition(
        id,
        RichCondition::new(r("B1", "B4"), 3, "".into(), 0., 100., 0, 0x117733).unwrap(),
    )
    .unwrap();
    for (addr, color) in [
        ("A1", 0xffaa00),
        ("A2", 0xffaa00),
        ("A3", 0x117733),
        ("B1", 0),
        ("B2", 0x808080),
        ("B3", 0xffffff),
        ("B4", 0xffffff),
    ] {
        assert_eq!(b.display_style(id, a(addr)).words()[4], color, "{addr}");
    }
    assert_eq!(b.data_bar(id, a("B2")), Some((0x117733, 500)));
    assert_eq!(b.data_bar(id, a("B4")), Some((0x117733, 1000)));
    assert_eq!(b.data_bar(id, a("A1")), None);
    b.set(id, a("A2"), "North").unwrap();
    assert_eq!(b.display_style(id, a("A1")).words()[4], DEFAULT_BACKGROUND);
    b.set(id, a("B2"), "=B3/4").unwrap();
    assert_eq!(b.data_bar(id, a("B2")), Some((0x117733, 250)));
    b.set(id, a("B4"), "label").unwrap();
    assert_eq!(b.data_bar(id, a("B4")), None);
    b.copy_range(id, a("B1"), a("B4"), other, a("C1")).unwrap();
    assert_eq!(b.data_bar(other, a("C2")), Some((0x117733, 250)));
    b.move_range(other, r("C1", "C4"), other, a("D1")).unwrap();
    assert_eq!(b.data_bar(other, a("D2")), Some((0x117733, 250)));
    assert_eq!(b.data_bar(other, a("C2")), None);
    b.edit_axis(id, Axis::Row, 2, true).unwrap();
    assert_eq!(b.data_bar(id, a("B4")), Some((0x117733, 1000)));
    b.clear_conditions(id, a("B1"), a("B4")).unwrap();
    assert_eq!(b.data_bar(id, a("B4")), None);
    b.undo().unwrap();
    assert!(b.data_bar(id, a("B4")).is_some());
}
#[test]
fn malformed_and_big_rules_rejected() {
    let range = r("A1", "A3");
    for (kind, text, min, max, low, high) in [
        (4, "", 0., 1., 0, 0),
        (0, "", 0., 1., 0, 0),
        (1, "x", 0., 1., 0, 0),
        (2, "", 0., 0., 0, 0),
        (3, "", f64::NAN, 1., 0, 0),
        (3, "", 0., 1., 0x1000000, 0),
        (3, "", 0., 1., 0, 0x1000000),
    ] {
        assert!(RichCondition::new(range, kind, text.into(), min, max, low, high).is_none());
    }
    assert!(RichCondition::new(r("A1", "A257"), 1, "".into(), 0., 1., 0, 0).is_none());
}
