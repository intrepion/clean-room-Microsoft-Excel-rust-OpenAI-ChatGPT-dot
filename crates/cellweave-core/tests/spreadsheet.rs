use cellweave_core::{Address, CellError, Sheet, Value};

fn set(sheet: &mut Sheet, address: &str, input: &str) {
    sheet.set(Address::parse(address).unwrap(), input).unwrap();
}
fn value(sheet: &Sheet, address: &str) -> Value {
    sheet.value(Address::parse(address).unwrap())
}

#[test]
fn address_bounds_and_roundtrip() {
    for name in ["A1", "Z99", "AA2", "XFD1048576"] {
        assert_eq!(Address::parse(name).unwrap().to_string(), name);
    }
    for name in ["", "A0", "XFE1", "A1048577", "1A", "A1A", "A-2"] {
        assert!(Address::parse(name).is_none(), "{name}");
    }
    assert_eq!(Address::parse("a1"), Address::parse("A1"));
}

#[test]
fn typed_cells_and_clear() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "12.5");
    set(&mut s, "A2", "north");
    set(&mut s, "A3", "TRUE");
    assert_eq!(value(&s, "A1"), Value::Number(12.5));
    assert_eq!(value(&s, "A2"), Value::Text("north".into()));
    assert_eq!(value(&s, "A3"), Value::Bool(true));
    set(&mut s, "A1", "");
    assert_eq!(value(&s, "A1"), Value::Blank);
    assert_eq!(s.len(), 2);
}

#[test]
fn formula_precedence_references_and_recalculation() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "5");
    set(&mut s, "A2", "=A1*2+3");
    set(&mut s, "B1", "=-(A2-3)/2");
    assert_eq!(value(&s, "A2"), Value::Number(13.));
    assert_eq!(value(&s, "B1"), Value::Number(-5.));
    set(&mut s, "A1", "8");
    assert_eq!(value(&s, "B1"), Value::Number(-8.));
    assert_eq!(s.input(Address::parse("B1").unwrap()), "=-(A2-3)/2");
}

#[test]
fn aggregate_ranges_ignore_text_and_blanks() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "2");
    set(&mut s, "A2", "6");
    set(&mut s, "A3", "text");
    for (cell, formula, expected) in [
        ("B1", "=SUM(A1:A4, 2)", 10.),
        ("B2", "=AVERAGE(A1:A4)", 4.),
        ("B3", "=MIN(A2:A1)", 2.),
        ("B4", "=MAX(A1:A4)", 6.),
        ("B5", "=COUNT(A1:A4)", 2.),
        ("B6", "=SUM()", 0.),
    ] {
        set(&mut s, cell, formula);
        assert_eq!(value(&s, cell), Value::Number(expected));
    }
}

#[test]
fn errors_and_cycles_recover() {
    let mut s = Sheet::default();
    for (cell, formula, err) in [
        ("A1", "=1/0", CellError::DivZero),
        ("A2", "=SUM(A1)", CellError::DivZero),
        ("A3", "=Z0", CellError::Ref),
        ("A4", "=BOGUS(2)", CellError::Name),
        ("A5", "=1+)", CellError::Parse),
        ("A6", "=A6", CellError::Cycle),
        ("A7", "=AVERAGE()", CellError::DivZero),
    ] {
        set(&mut s, cell, formula);
        assert_eq!(value(&s, cell), Value::Error(err));
    }
    set(&mut s, "C1", "=C2");
    set(&mut s, "C2", "=C1");
    assert_eq!(value(&s, "C1"), Value::Error(CellError::Cycle));
    set(&mut s, "C2", "42");
    assert_eq!(value(&s, "C1"), Value::Number(42.));
}

#[test]
fn formula_limits() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "=SUM(A1:XFD1048576)");
    assert_eq!(value(&s, "A1"), Value::Error(CellError::Limit));
    set(
        &mut s,
        "A1",
        &format!("={}1{}", "(".repeat(128), ")".repeat(128)),
    );
    assert_eq!(value(&s, "A1"), Value::Error(CellError::Limit));
    assert!(
        s.set(Address::parse("A1").unwrap(), &"x".repeat(16385))
            .is_err()
    );
}

#[test]
fn csv_handles_quotes_newlines_and_raw_formulas() {
    let s=Sheet::from_csv("Name,Amount,Note\r\n\"A, B\",4,\"line 1\nline 2\"\r\nTotal,=SUM(B2:B2),\"He said \"\"yes\"\"\"\r\n").unwrap();
    assert_eq!(s.input(Address::parse("A2").unwrap()), "A, B");
    assert_eq!(value(&s, "B3"), Value::Number(4.));
    assert_eq!(s.input(Address::parse("C2").unwrap()), "line 1\nline 2");
    assert_eq!(s.input(Address::parse("C3").unwrap()), "He said \"yes\"");
    let exported = s.to_csv().unwrap();
    assert!(exported.contains("Total,4,"));
    assert!(Sheet::from_csv("\"unterminated").is_err());
    assert!(Sheet::from_csv("\"quoted\"unexpected").is_err());
}

#[test]
fn csv_preserves_literal_excel_sensitive_text() {
    let mut sheet = Sheet::default();
    set(&mut sheet, "A1", "@unsafe");
    set(&mut sheet, "A2", "-2");
    assert_eq!(sheet.to_csv().unwrap(), "'@unsafe\r\n-2\r\n");
}

#[test]
fn sheet_memory_limit_and_replacement_are_atomic() {
    let mut s = Sheet::default();
    assert!(s.is_empty());
    let payload = "x".repeat(16384);
    for row in 0..64 {
        s.set(Address::new(row, 0).unwrap(), &payload).unwrap();
    }
    let next = Address::new(64, 0).unwrap();
    assert_eq!(s.set(next, "extra"), Err(CellError::Limit));
    assert_eq!(s.input(next), "");
    s.set(Address::new(0, 0).unwrap(), "").unwrap();
    s.set(next, "extra").unwrap();
    assert_eq!(s.len(), 64);
}

#[test]
fn arithmetic_and_other_invalid_inputs() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "FALSE"),
        ("A2", "TRUE"),
        ("A3", "hello"),
        ("A4", "NaN"),
        ("B1", "=A1+A2"),
        ("B2", "=A3*2"),
        ("B3", "=+2-(-1)"),
        ("B4", "=1 2"),
        ("B5", "=SUM(A1,A2)"),
        ("B6", "=SUM(A1:A0)"),
        ("B7", "=(2"),
        ("B8", "=SUM(1 2)"),
        ("B9", "=1..2"),
        ("B10", "=A100"),
        ("B11", "=A100+A100"),
        ("B12", "=MIN()"),
    ] {
        set(&mut s, address, input);
    }
    let expected = [
        ("B1", "1"),
        ("B2", "#VALUE!"),
        ("B3", "3"),
        ("B4", "#PARSE!"),
        ("B5", "0"),
        ("B6", "#REF!"),
        ("B7", "#PARSE!"),
        ("B8", "#PARSE!"),
        ("B9", "#PARSE!"),
        ("B10", "0"),
        ("B11", "0"),
        ("B12", "0"),
        ("A4", "NaN"),
    ];
    for (cell, result) in expected {
        assert_eq!(value(&s, cell).to_string(), result);
    }
}
#[test]
fn cross_formula_recursion_is_bounded() {
    let mut s = Sheet::default();
    for r in 1..=8 {
        set(
            &mut s,
            &format!("A{r}"),
            &format!("={}A{}{}", "(".repeat(12), r + 1, ")".repeat(12)),
        );
    }
    set(&mut s, "A9", "1");
    assert_eq!(value(&s, "A1"), Value::Error(CellError::Limit));
}

#[test]
fn more_csv_edge_cases() {
    assert!(Sheet::from_csv("un\"quoted").is_err());
    assert!(Sheet::from_csv(&"x".repeat(4 * 1024 * 1024 + 1)).is_err());
    assert!(Sheet::from_csv(&"x".repeat(16385)).is_err());
    let s = Sheet::from_csv("\u{feff}a,b\n2,\n").unwrap();
    assert_eq!(s.len(), 3);
    assert_eq!(s.to_csv().unwrap(), "a,b\r\n2,\r\n");
    assert_eq!(Sheet::default().to_csv().unwrap(), "");
    let mut far = Sheet::default();
    set(&mut far, "XFD1048576", "far");
    assert!(far.to_csv().is_err());
}
#[test]
fn finite_math_and_shared_range_error() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "1e308");
    set(&mut s, "A2", "=A1*10");
    set(&mut s, "B1", "=SUM(A1:A2)");
    set(&mut s, "B2", "=SUM(A1,A1)");
    for cell in ["A2", "B1", "B2"] {
        assert_eq!(value(&s, cell), Value::Error(CellError::Num));
    }
}

#[test]
fn generated_address_roundtrips_and_arithmetic_properties() {
    let mut seed = 17_u32;
    let mut sheet = Sheet::default();
    for i in 0..2048 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let row = seed % cellweave_core::ROWS;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let col = seed % cellweave_core::COLS;
        let address = Address::new(row, col).unwrap();
        assert_eq!(Address::parse(&address.to_string()), Some(address));
        let n = i % 97;
        set(&mut sheet, "A1", &n.to_string());
        set(&mut sheet, "B1", "=(A1+3)*2-A1*2");
        assert_eq!(value(&sheet, "B1"), Value::Number(6.));
    }
}
