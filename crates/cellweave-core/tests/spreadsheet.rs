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

#[test]
fn typed_expressions_and_lazy_if() {
    use cellweave_core::{Address, CellError, Sheet, Value};
    let mut sheet = Sheet::default();
    let a = |s| Address::parse(s).unwrap();
    sheet.set(a("A1"), "Hello").unwrap();
    sheet.set(a("A2"), "TRUE").unwrap();
    for (r, formula, expected) in [
        (1, "=A1", Value::Text("Hello".into())),
        (2, "=A2", Value::Bool(true)),
        (3, "=\"a\"\"b\"&A1", Value::Text("a\"bHello".into())),
        (4, "=2+3*4=14", Value::Bool(true)),
        (5, "=\"HELLO\"=A1", Value::Bool(true)),
        (6, "=3<>4", Value::Bool(true)),
        (7, "=2<=2", Value::Bool(true)),
        (8, "=4>=5", Value::Bool(false)),
        (9, "=3>2", Value::Bool(true)),
        (10, "=1<2", Value::Bool(true)),
        (11, "=IF(2>1,\"yes\",1/0)", Value::Text("yes".into())),
        (12, "=IF(FALSE,1/0,8)", Value::Number(8.)),
        (13, "=IF(TRUE,IF(0,1/0,3),99)", Value::Number(3.)),
        (14, "=IF(0,1)", Value::Bool(false)),
        (15, "=IF(\"bad\",1,2)", Value::Error(CellError::Value)),
        (16, "=IF(TRUE)", Value::Error(CellError::Parse)),
        (17, "=\"unterminated", Value::Error(CellError::Parse)),
        (18, "=\"abc\"+2", Value::Error(CellError::Value)),
        (19, "=IF(FALSE,7,)", Value::Error(CellError::Parse)),
        (20, "=A9", Value::Number(0.)),
        (21, "=\"A\"&2+3", Value::Text("A5".into())),
        (22, "=TRUE+FALSE", Value::Number(1.)),
        (23, "=IF(TRUE,7,BOGUS())", Value::Number(7.)),
        (24, "=IF(TRUE,\"x,y(z)\",1/0)", Value::Text("x,y(z)".into())),
    ] {
        let cell = Address::new(r - 1, 1).unwrap();
        sheet.set(cell, formula).unwrap();
        assert_eq!(sheet.value(cell), expected, "{formula}");
    }
}

#[test]
fn criteria_lookup_and_text_functions() {
    use cellweave_core::{Address, CellError, Sheet, Value};
    let mut s = Sheet::default();
    let a = |text| Address::parse(text).unwrap();
    for (name, raw) in [
        ("A1", "Fruit"),
        ("A2", "fruit"),
        ("A3", "Veg"),
        ("B1", "2"),
        ("B2", "3"),
        ("B3", "5"),
        ("C1", "red"),
        ("C2", "green"),
        ("C3", "blue"),
    ] {
        s.set(a(name), raw).unwrap();
    }
    for (i, (f, v)) in [
        ("=SUMIF(A1:A3,\"FRUIT\",B1:B3)", Value::Number(5.)),
        ("=SUMIF(B1:B3,\">2\")", Value::Number(8.)),
        ("=COUNTIF(B1:B3,\"<=3\")", Value::Number(2.)),
        ("=COUNTIF(B1:B3,\"<>2\")", Value::Number(2.)),
        ("=COUNTIF(B1:B3,\">=3\")", Value::Number(2.)),
        ("=COUNTIF(B1:B3,\"<3\")", Value::Number(1.)),
        ("=COUNTIF(B1:B3,\"=2\")", Value::Number(1.)),
        ("=COUNTIF(B1:B3,\"3\")", Value::Number(1.)),
        ("=COUNTIF(A1:A3,\">fruit\")", Value::Number(1.)),
        ("=COUNTIF(A1:A3,\"fruit\")", Value::Number(2.)),
        ("=COUNTIF(B1:B3,3)", Value::Number(1.)),
        ("=SUMIF(A1:A3,\"fruit\")", Value::Number(0.)),
        (
            "=SUMIF(A1:A3,\"fruit\",B1:B2)",
            Value::Error(CellError::Value),
        ),
        ("=COUNTIF(A1)", Value::Error(CellError::Parse)),
        ("=COUNTIF(A1,A2,A3)", Value::Error(CellError::Parse)),
        ("=COUNTIF(A1+1,1)", Value::Error(CellError::Ref)),
        ("=COUNTIF(A1:XFD1048576,1)", Value::Error(CellError::Limit)),
        ("=XLOOKUP(\"FRUIT\",A1:A3,C1:C3)", Value::Text("red".into())),
        (
            "=XLOOKUP(\"missing\",A1:A3,C1:C3,\"none\")",
            Value::Text("none".into()),
        ),
        (
            "=XLOOKUP(\"missing\",A1:A3,C1:C3)",
            Value::Error(CellError::NotAvailable),
        ),
        (
            "=XLOOKUP(\"fruit\",A1:A3,C1:C3,1/0)",
            Value::Text("red".into()),
        ),
        ("=XLOOKUP(1,A1:A3)", Value::Error(CellError::Parse)),
        ("=XLOOKUP(1,A1:B2,B1:C2)", Value::Error(CellError::Value)),
        ("=XLOOKUP(1,A1:A3,C1:C2)", Value::Error(CellError::Value)),
        ("=LEN(\"é猫\")", Value::Number(2.)),
        ("=UPPER(\"hello\")", Value::Text("HELLO".into())),
        ("=LOWER(\"HELLO\")", Value::Text("hello".into())),
        ("=TRIM(\"  a   b  \")", Value::Text("a b".into())),
        ("=LEFT(\"abc\")", Value::Text("a".into())),
        ("=LEFT(\"abc\",2)", Value::Text("ab".into())),
        ("=RIGHT(\"abc\",2)", Value::Text("bc".into())),
        ("=MID(\"abc\",2,2)", Value::Text("bc".into())),
        ("=MID(\"abc\",0,2)", Value::Error(CellError::Value)),
        ("=LEFT(\"abc\",-1)", Value::Error(CellError::Value)),
        ("=LEFT(\"abc\",100)", Value::Text("abc".into())),
        ("=CONCAT(\"x\",A1,3)", Value::Text("xFruit3".into())),
        ("=CONCAT()", Value::Error(CellError::Parse)),
        ("=LEN(1,2)", Value::Error(CellError::Parse)),
        ("=A1>0", Value::Bool(true)),
        ("=0<A1", Value::Bool(true)),
        ("=D100=\"\"", Value::Bool(true)),
        ("=\"\"=D100", Value::Bool(true)),
    ]
    .into_iter()
    .enumerate()
    {
        let cell = Address::new(i as u32, 3).unwrap();
        s.set(cell, f).unwrap();
        assert_eq!(s.value(cell), v, "{f}");
    }
}

#[test]
fn date_formula_serials_and_validation() {
    use cellweave_core::{Address, CellError, Sheet, Value};
    let mut s = Sheet::default();
    let a = Address::parse("A1").unwrap();
    for (formula, expected) in [
        ("=DATE(1970,1,1)", Value::Number(25569.)),
        ("=DATE(1900,1,1)", Value::Number(1.)),
        ("=DATE(1900,2,29)", Value::Number(60.)),
        ("=DATE(1900,3,1)", Value::Number(61.)),
        ("=DATE(2024,13,1)=DATE(2025,1,1)", Value::Bool(true)),
        ("=DATE(2024,3,0)=DATE(2024,2,29)", Value::Bool(true)),
        ("=YEAR(DATE(24,1,1))", Value::Number(1924.)),
        ("=MONTH(DATE(2024,12,1))", Value::Number(12.)),
        ("=DAY(DATE(2024,2,29))", Value::Number(29.)),
        ("=DAYS(DATE(2024,3,1),DATE(2024,2,28))", Value::Number(2.)),
        ("=DATE(10000,1,1)", Value::Error(CellError::Num)),
        ("=DATE(2024,999999,1)", Value::Error(CellError::Num)),
        ("=DATE(2024,1,99999999)", Value::Error(CellError::Num)),
        ("=YEAR(0)", Value::Error(CellError::Num)),
        ("=DAYS(1,0)", Value::Error(CellError::Num)),
        ("=DATE(2024,1)", Value::Error(CellError::Parse)),
    ] {
        s.set(a, formula).unwrap();
        assert_eq!(s.value(a), expected, "{formula}");
    }
}

#[test]
fn advanced_criteria_and_lookup_formulas() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "West"),
        ("A2", "East"),
        ("A3", "West"),
        ("A4", "West"),
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "30"),
        ("B4", "40"),
        ("C1", "2"),
        ("C2", "2"),
        ("C3", "1"),
        ("C4", "2"),
        ("D1", "40"),
        ("D2", "30"),
        ("D3", "20"),
        ("D4", "10"),
    ] {
        set(&mut s, address, input);
    }
    for (formula, expected) in [
        ("=SUMIFS(B1:B4,A1:A4,\"west\",C1:C4,2)", Value::Number(50.)),
        (
            "=COUNTIFS(A1:A4,\"West\",B1:B4,\">=30\")",
            Value::Number(2.),
        ),
        ("=COUNTIFS(A1:A4,\"South\",C1:C4,2)", Value::Number(0.)),
        ("=SUMIFS(B1:B4,A1:A4,\"East\")", Value::Number(20.)),
        ("=COUNTIFS(A1:A4,\"West\")", Value::Number(3.)),
        ("=INDEX(A1:C4,2,1)", Value::Text("East".into())),
        ("=INDEX(B1:B4,3)", Value::Number(30.)),
        ("=INDEX(A1:D1,3)", Value::Number(2.)),
        ("=INDEX(B1:B4,MATCH(30,B1:B4,0))", Value::Number(30.)),
        ("=MATCH(\"west\",A1:A4,0)", Value::Number(1.)),
        ("=MATCH(25,B1:B4)", Value::Number(2.)),
        ("=MATCH(25,D1:D4,-1)", Value::Number(2.)),
        ("=MATCH(30,D1:D4,-1)", Value::Number(2.)),
        ("=MATCH(41,D1:D4,-1)", Value::Error(CellError::NotAvailable)),
        ("=MATCH(3,B1:B4,0)", Value::Error(CellError::NotAvailable)),
        ("=MATCH(3,B1:B4)", Value::Error(CellError::NotAvailable)),
        ("=MATCH(3,B1:B4,2)", Value::Error(CellError::Value)),
        ("=MATCH(3,A1:C4)", Value::Error(CellError::Value)),
        ("=MATCH(1)", Value::Error(CellError::Parse)),
        ("=MATCH(1,foo)", Value::Error(CellError::Ref)),
        ("=INDEX(A1:C4,2)", Value::Error(CellError::Value)),
        ("=INDEX(A1:C4,5,1)", Value::Error(CellError::Ref)),
        ("=INDEX(A1:C4,1,4)", Value::Error(CellError::Ref)),
        ("=INDEX(A1:C4,0,1)", Value::Error(CellError::Value)),
        ("=INDEX(A1:C4,1.2,1)", Value::Error(CellError::Value)),
        ("=INDEX(A1:C4,4294967296,1)", Value::Error(CellError::Value)),
        ("=INDEX(A1:C4,1,0)", Value::Error(CellError::Value)),
        ("=INDEX(A1:C4)", Value::Error(CellError::Parse)),
        (
            "=COUNTIFS(A1:A4,\"West\",B1:B3,2)",
            Value::Error(CellError::Value),
        ),
        (
            "=SUMIFS(B1:B4,A1:A3,\"West\")",
            Value::Error(CellError::Value),
        ),
        ("=COUNTIFS(A1:A4)", Value::Error(CellError::Parse)),
        ("=SUMIFS(B1:B4,A1:A4)", Value::Error(CellError::Parse)),
        ("=SUMIFS(A1:A4,A1:A4,\"West\")", Value::Number(0.)),
    ] {
        set(&mut s, "F1", formula);
        assert_eq!(value(&s, "F1"), expected, "{formula}");
    }
}

#[test]
fn let_lexical_scope_and_dependency_tracking() {
    let mut s = Sheet::default();
    set(&mut s, "A1", "3");
    set(&mut s, "A2", "=LET(rate,2,LET(rate,rate+1,rate)*rate+A1)");
    assert_eq!(value(&s, "A2"), Value::Number(9.));
    set(&mut s, "A1", "5");
    assert_eq!(value(&s, "A2"), Value::Number(11.));
    set(&mut s, "A3", "=LET(rate,2,amount,rate*4,SUM(amount,rate))");
    assert_eq!(value(&s, "A3"), Value::Number(10.));
    set(&mut s, "A4", "=LET(rate,2,RATE)");
    assert_eq!(value(&s, "A4"), Value::Number(2.));
    set(&mut s, "B4", "=LET(label,\"hello\",label&\" world\")");
    assert_eq!(value(&s, "B4"), Value::Text("hello world".into()));
    set(&mut s, "B5", "=LET(_n,2,_n)");
    assert_eq!(value(&s, "B5"), Value::Number(2.));
    set(&mut s, "A5", "=rate");
    set(&mut s, "A6", "=LET(rate,1,A5)");
    assert_eq!(value(&s, "A6"), Value::Error(CellError::Ref));
    for (formula, error) in [
        ("=LET(rate,1)", CellError::Parse),
        ("=LET(rate,1,other,2)", CellError::Parse),
        ("=LET(A1,1,1)", CellError::Name),
        ("=LET(TRUE,1,1)", CellError::Name),
        ("=LET(1x,1,1)", CellError::Name),
        ("=LET(rate!,1,1)", CellError::Name),
        ("=LET(rate,1/0,1)", CellError::DivZero),
    ] {
        set(&mut s, "B1", formula);
        assert_eq!(value(&s, "B1"), Value::Error(error), "{formula}");
    }
}

#[test]
fn delimited_dialects_preview_and_literal_import() {
    use cellweave_core::{delimited_preview, detect_delimiter};
    for separator in [',', '\t', ';', '|'] {
        let text = format!(
            "Name{separator}Amount\r\n\"A{separator}B\"{separator}001\r\n\"line\n2\"{separator}=1+2\r\n"
        );
        assert_eq!(detect_delimiter(&text), separator);
        let preview = delimited_preview(&text, separator).unwrap();
        assert_eq!(preview[1], [format!("A{separator}B"), "001".into()]);
        assert_eq!(preview[2], ["line\n2", "=1+2"]);
        let typed = Sheet::from_delimited(&text, separator, false).unwrap();
        assert_eq!(value(&typed, "B3"), Value::Number(3.));
        let literal = Sheet::from_delimited(&text, separator, true).unwrap();
        assert_eq!(value(&literal, "B2"), Value::Text("001".into()));
        assert_eq!(value(&literal, "B3"), Value::Text("=1+2".into()));
    }
    assert_eq!(detect_delimiter("one\ntwo"), ',');
    assert_eq!(detect_delimiter("a;b;c\nx;y"), ',');
    assert!(delimited_preview("\"bad", ';').is_err());
    assert!(delimited_preview("x", ':').is_err());
    let input = ("a,".repeat(9) + "c\n").repeat(9);
    let rows = delimited_preview(&input, ',').unwrap();
    assert_eq!(rows.len(), 8);
    assert!(rows.iter().all(|r| r.len() == 8));
    assert!(Sheet::from_delimited("a;\"bad", ';', true).is_err());
    assert!(Sheet::from_delimited("a;", ';', true).is_ok());
}
