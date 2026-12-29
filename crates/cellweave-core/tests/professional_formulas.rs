use cellweave_core::{Address, CellError, Sheet, Value};

fn addr(s: &str) -> Address {
    Address::parse(s).unwrap()
}
fn check(sheet: &mut Sheet, formula: &str, expected: Value) {
    sheet.set(addr("Z1"), formula).unwrap();
    let result = sheet.value(addr("Z1"));
    match (&result, &expected) {
        (Value::Number(a), Value::Number(b)) => assert!(
            (a - b).abs() <= 1e-10 * b.abs().max(1.),
            "{formula}: {result:?} != {expected:?}"
        ),
        _ => assert_eq!(result, expected, "{formula}"),
    }
}
fn n(x: f64) -> Value {
    Value::Number(x)
}
fn e(x: CellError) -> Value {
    Value::Error(x)
}

#[test]
fn numeric_rounding_and_math() {
    let mut s = Sheet::default();
    for (formula, result) in [
        ("=ABS(-8)", n(8.)),
        ("=INT(-2.1)", n(-3.)),
        ("=ROUND(2.55,1)", n(2.6)),
        ("=ROUND(-155,-1)", n(-160.)),
        ("=ROUNDUP(-2.01,1)", n(-2.1)),
        ("=ROUNDDOWN(-2.99,1)", n(-2.9)),
        ("=ROUND(100,400)", n(100.)),
        ("=ROUND(100,-400)", n(0.)),
        ("=ROUNDUP(100,-400)", e(CellError::Num)),
        ("=MOD(-7,3)", n(2.)),
        ("=MOD(7,-3)", n(-2.)),
        ("=MOD(6,-3)", n(0.)),
        ("=MOD(7,0)", e(CellError::DivZero)),
        ("=POWER(3,4)", n(81.)),
        ("=POWER(0,-1)", e(CellError::DivZero)),
        ("=POWER(-1,0.5)", e(CellError::Num)),
        ("=SQRT(81)", n(9.)),
        ("=SQRT(-1)", e(CellError::Num)),
        ("=ABS()", e(CellError::Parse)),
        ("=ROUNDUP(1)", e(CellError::Parse)),
        ("=INT(\"x\")", e(CellError::Value)),
        ("=ROUND(POWER(10,300),100)", n(1e300)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn statistics_and_array_products() {
    let mut s = Sheet::default();
    for (a, x) in [
        ("A1", "2"),
        ("A2", "4"),
        ("A3", "6"),
        ("A4", "text"),
        ("A5", "TRUE"),
        ("B1", "3"),
        ("B2", "5"),
        ("B3", "7"),
        ("C1", "=1/0"),
        ("C2", "=NA()"),
    ] {
        s.set(addr(a), x).unwrap();
    }
    for (formula, result) in [
        ("=MEDIAN(A1:A6)", n(4.)),
        ("=MEDIAN(2,5,9,10)", n(7.)),
        ("=MEDIAN(A6)", e(CellError::Num)),
        ("=VAR.S(A1:A3)", n(4.)),
        ("=VAR.P(A1:A3)", n(8. / 3.)),
        ("=STDEV.S(A1:A3)", n(2.)),
        ("=STDEV.P(A1:A3)", n((8f64 / 3.).sqrt())),
        ("=VAR(A1:A3)", n(4.)),
        ("=STDEV(A1:A3)", n(2.)),
        ("=VARP(A1:A3)", n(8. / 3.)),
        ("=STDEVP(A1:A3)", n((8f64 / 3.).sqrt())),
        ("=STDEV.S(A1)", e(CellError::DivZero)),
        ("=VAR.P(A6)", e(CellError::DivZero)),
        ("=COUNTA(A1:A6,C1:C2)", n(7.)),
        ("=COUNTBLANK(A1:A6)", n(1.)),
        ("=COUNTBLANK(A1:A6,A1)", e(CellError::Parse)),
        ("=MEDIAN(A1,C1)", e(CellError::DivZero)),
        ("=SUMPRODUCT(A1:A3,B1:B3)", n(68.)),
        ("=SUMPRODUCT(A1:A6)", n(12.)),
        ("=SUMPRODUCT(A1:A3,B1:B2)", e(CellError::Value)),
        ("=SUMPRODUCT(C1:C2)", e(CellError::DivZero)),
        ("=SUMPRODUCT()", e(CellError::Parse)),
        ("=MEDIAN(A1:XFD1048576)", e(CellError::Limit)),
    ] {
        check(&mut s, formula, result);
    }
    s.set(addr("A1"), "10").unwrap();
    check(&mut s, "=SUMPRODUCT(A1:A3,B1:B3)", n(92.));
}

#[test]
fn logical_and_error_functions() {
    let mut s = Sheet::default();
    s.set(addr("A1"), "TRUE").unwrap();
    s.set(addr("A2"), "FALSE").unwrap();
    s.set(addr("A3"), "text").unwrap();
    s.set(addr("A4"), "=1/0").unwrap();
    for (formula, result) in [
        ("=AND(TRUE,1)", Value::Bool(true)),
        ("=AND(A1:A3)", Value::Bool(false)),
        ("=OR(FALSE,A1:A3)", Value::Bool(true)),
        ("=OR(A2,0)", Value::Bool(false)),
        ("=NOT(0)", Value::Bool(true)),
        ("=NOT(TRUE)", Value::Bool(false)),
        ("=AND(A3:A3)", e(CellError::Value)),
        ("=OR(A1:A4)", e(CellError::DivZero)),
        ("=AND()", e(CellError::Parse)),
        ("=NOT(1,2)", e(CellError::Parse)),
        ("=NA()", e(CellError::NotAvailable)),
        ("=NA(1)", e(CellError::Parse)),
        ("=IFERROR(7,1/0)", n(7.)),
        ("=IFERROR(A4,9)", n(9.)),
        ("=IFNA(NA(),4)", n(4.)),
        ("=IFNA(1/0,4)", e(CellError::DivZero)),
        ("=IFNA(6,1/0)", n(6.)),
        ("=IFERROR(SUM(A1:XFD1048576),0)", e(CellError::Limit)),
        ("=IFERROR(Z1,0)", e(CellError::Cycle)),
        ("=IFERROR(1)", e(CellError::Parse)),
    ] {
        check(&mut s, formula, result);
    }
}

fn t(value: &str) -> Value {
    Value::Text(value.into())
}

#[test]
fn practical_text_functions() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "sea"),
        ("A3", "wind"),
        ("A4", "=1/0"),
        ("A5", "=\"\""),
    ] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, result) in [
        (
            "=SUBSTITUTE(\"red red red\",\"red\",\"blue\")",
            t("blue blue blue"),
        ),
        (
            "=SUBSTITUTE(\"red red red\",\"red\",\"blue\",2)",
            t("red blue red"),
        ),
        ("=SUBSTITUTE(\"sea\",\"\",\"x\")", t("sea")),
        ("=SUBSTITUTE(\"sea\",\"s\",\"x\",9)", t("sea")),
        ("=SUBSTITUTE(\"sea\",\"s\",\"x\",0)", e(CellError::Value)),
        ("=SUBSTITUTE(\"sea\",\"s\")", e(CellError::Parse)),
        ("=FIND(\"猫\",\"a猫b猫\")", n(2.)),
        ("=FIND(\"猫\",\"a猫b猫\",3)", n(4.)),
        ("=FIND(\"a\",\"A\")", e(CellError::Value)),
        ("=SEARCH(\"é\",\"AÉB\")", n(2.)),
        ("=SEARCH(\"a?c\",\"XYZ AbC xyz\")", n(5.)),
        ("=SEARCH(\"a*c\",\"abbbc\")", n(1.)),
        ("=SEARCH(\"~*\",\"a*b\")", n(2.)),
        ("=FIND(\"\",\"sea\",4)", n(4.)),
        ("=SEARCH(\"x\",\"sea\",0)", e(CellError::Value)),
        ("=FIND(\"a\",\"sea\",5)", e(CellError::Value)),
        ("=FIND(\"a\")", e(CellError::Parse)),
        ("=TEXTJOIN(\"|\",TRUE,A1:A3,A5)", t("sea|wind")),
        ("=TEXTJOIN(\"|\",FALSE,A1:A3,A5)", t("sea||wind|")),
        ("=TEXTJOIN(\"|\",TRUE,A4)", e(CellError::DivZero)),
        ("=TEXTJOIN(\"|\",TRUE)", e(CellError::Parse)),
        ("=TEXTJOIN(\"|\",TRUE,A2)", t("")),
    ] {
        check(&mut s, formula, result);
    }
    s.set(addr("B1"), &"x".repeat(12000)).unwrap();
    check(&mut s, "=SUBSTITUTE(B1,\"x\",\"xx\")", e(CellError::Limit));
    check(&mut s, "=TEXTJOIN(\"|\",TRUE,B1,B1)", e(CellError::Limit));
}

#[test]
fn dates_and_finance() {
    let mut s = Sheet::default();
    for (address, input) in [("A1", "100"), ("A2", "150"), ("A3", "225")] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, result) in [
        ("=DAY(EDATE(DATE(2024,1,31),1))", n(29.)),
        ("=DAY(EDATE(DATE(2023,3,31),-1))", n(28.)),
        ("=DAY(EDATE(DATE(2024,2,12),1))", n(12.)),
        ("=DAY(EOMONTH(DATE(2024,1,12),1))", n(29.)),
        ("=YEAR(EDATE(DATE(2024,12,15),2))", n(2025.)),
        ("=DAY(EOMONTH(DATE(1900,1,1),1))", n(29.)),
        ("=EDATE(DATE(1900,1,1),-1)", e(CellError::Num)),
        ("=EOMONTH(DATE(9999,12,1),0)", n(2958465.)),
        ("=EDATE(0,1)", e(CellError::Num)),
        ("=EDATE(1)", e(CellError::Parse)),
        ("=WEEKDAY(DATE(2024,1,1))", n(2.)),
        ("=WEEKDAY(DATE(2024,1,1),2)", n(1.)),
        ("=WEEKDAY(DATE(2024,1,1),3)", n(0.)),
        ("=WEEKDAY(DATE(2024,1,1),17)", n(2.)),
        ("=WEEKDAY(DATE(2024,1,1),12)", n(7.)),
        ("=WEEKDAY(DATE(2024,1,1),4)", e(CellError::Num)),
        ("=WEEKDAY(0)", e(CellError::Num)),
        ("=PMT(0,10,1000)", n(-100.)),
        ("=PMT(0.01,12,1000)", n(-88.8487886783417)),
        ("=PV(0,10,-100)", n(1000.)),
        ("=FV(0,10,-100)", n(1000.)),
        ("=FV(0.1,2,-100,0,1)", n(231.)),
        ("=PV(0.1,2,-100,0,1)", n(190.9090909090909)),
        ("=PMT(0.1,2,190.9090909090909,0,1)", n(-100.)),
        ("=NPV(0.1,A1:A3)", n(383.9218632607062)),
        ("=NPV(0,100,150,225)", n(475.)),
        ("=NPV(-1,A1:A3)", e(CellError::Num)),
        ("=NPV(0)", e(CellError::Parse)),
        ("=PMT(0,0,1000)", e(CellError::DivZero)),
        ("=PMT(-1,10,1000)", e(CellError::Num)),
        ("=PV(0.1,2,-100,0,2)", e(CellError::Value)),
        ("=FV(0.1,-2,-100)", e(CellError::Num)),
        ("=PMT(0.1,2)", e(CellError::Parse)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn vertical_and_horizontal_lookup() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "10"),
        ("A2", "20"),
        ("A3", "30"),
        ("B1", "low"),
        ("B2", "middle"),
        ("B3", "high"),
        ("A5", "north"),
        ("B5", "south"),
        ("C5", "west"),
        ("A6", "2"),
        ("B6", "3"),
        ("C6", "4"),
    ] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, result) in [
        ("=VLOOKUP(20,A1:B3,2,FALSE)", t("middle")),
        ("=VLOOKUP(25,A1:B3,2)", t("middle")),
        ("=VLOOKUP(5,A1:B3,2)", e(CellError::NotAvailable)),
        ("=VLOOKUP(25,A1:B3,2,FALSE)", e(CellError::NotAvailable)),
        ("=HLOOKUP(\"SOUTH\",A5:C6,2,FALSE)", n(3.)),
        ("=HLOOKUP(\"souz\",A5:C6,2,TRUE)", n(3.)),
        ("=VLOOKUP(20,A1:B3,3,FALSE)", e(CellError::Ref)),
        ("=VLOOKUP(20,A1:B3,0,FALSE)", e(CellError::Value)),
        ("=VLOOKUP(20,A1:B3)", e(CellError::Parse)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn professional_boundaries_and_errors() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "=NA()"),
        ("A2", "=\"\""),
        ("A3", "=A3"),
        ("A4", "=SUM(A1:XFD1048576)"),
        ("B1", "1e308"),
        ("B2", "1e308"),
        ("C1", "1"),
        ("C2", "1"),
        ("D1", "x"),
        ("D2", "a"),
    ] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, result) in [
        ("=ROUND(0,5)", n(0.)),
        ("=MOD(-7,-3)", n(-1.)),
        ("=POWER(0,2)", n(0.)),
        ("=COUNTA(A1)", n(1.)),
        ("=COUNTBLANK(A1)", n(0.)),
        ("=COUNTBLANK(A1:A2)", n(1.)),
        ("=COUNTA(A3)", e(CellError::Cycle)),
        ("=COUNTBLANK(A4)", e(CellError::Limit)),
        ("=COUNTA(A1:A3)", e(CellError::Cycle)),
        ("=MEDIAN()", e(CellError::Parse)),
        ("=SUMPRODUCT(B1:B2,C1:C2)", e(CellError::Num)),
        ("=SUMPRODUCT(B1:B2,B1:B2)", e(CellError::Num)),
        ("=SUMPRODUCT(D1:D2,C1:C2)", n(0.)),
        ("=TEXTJOIN(\"|\",TRUE,A1:A2)", e(CellError::NotAvailable)),
        ("=FIND(\"*\",\"a*b\")", n(2.)),
        ("=FIND(\"?\",\"a?b\")", n(2.)),
        ("=FIND(\"~\",\"a~b\")", n(2.)),
        ("=SEARCH(\"~x\",\"a~xb\")", n(2.)),
        ("=SEARCH(\"a*z\",\"abbbc\")", e(CellError::Value)),
        ("=EDATE(DATE(2024,1,1),120001)", e(CellError::Num)),
        ("=DAY(EDATE(DATE(2000,1,31),1))", n(29.)),
        ("=DAY(EDATE(DATE(2100,1,31),1))", n(28.)),
        ("=DAY(EOMONTH(DATE(2024,3,1),1))", n(30.)),
        ("=PV(-0.5,2000,-100)", e(CellError::Num)),
        ("=NPV(0,A1:A2)", e(CellError::NotAvailable)),
        ("=NPV(0,D1:D2)", n(0.)),
        ("=VLOOKUP(1,C1:D2,2)", t("a")),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn expanded_conditional_analytics() {
    let mut s = Sheet::default();
    for (address, value) in [
        ("A1", "East"),
        ("A2", "West"),
        ("A3", "east"),
        ("A4", "East"),
        ("A5", "East"),
        ("B1", "10"),
        ("B2", "100"),
        ("B3", "-4"),
        ("B4", "text"),
        ("C1", "1"),
        ("C2", "1"),
        ("C3", "2"),
        ("C4", "2"),
        ("C5", "2"),
        ("D1", "=1/0"),
        ("D2", "3"),
    ] {
        s.set(addr(address), value).unwrap();
    }
    for (formula, result) in [
        ("=AVERAGEIF(A1:A5,\"East\",B1:B5)", n(3.)),
        ("=AVERAGEIF(B1:B5,\">0\")", n(55.)),
        ("=AVERAGEIF(A1:A5,\"North\",B1:B5)", e(CellError::DivZero)),
        ("=AVERAGEIF(A1:A5,\"East\",B1:B4)", e(CellError::Value)),
        ("=AVERAGEIF(A1:A5,\"East\",B1:B5,1)", e(CellError::Parse)),
        ("=AVERAGEIFS(B1:B5,A1:A5,\"East\",C1:C5,2)", n(-4.)),
        ("=AVERAGEIFS(B1:B5,A1:A5,\"North\")", e(CellError::DivZero)),
        ("=MINIFS(B1:B5,A1:A5,\"East\")", n(-4.)),
        ("=MAXIFS(B1:B5,A1:A5,\"East\")", n(10.)),
        ("=MAXIFS(B1:B5,A1:A5,\"North\")", n(0.)),
        ("=MINIFS(B1:B5,A1:A5,\"North\")", n(0.)),
        ("=MAXIFS(B1:B5,A1:A4,\"East\")", e(CellError::Value)),
        ("=MINIFS(B1:B5,A1:A5)", e(CellError::Parse)),
        ("=MAXIFS(D1:D2,C1:C2,1)", e(CellError::DivZero)),
        (
            "=AVERAGEIFS(B1:B5,A1:A5,\"East\",C1:C5,99)",
            e(CellError::DivZero),
        ),
        (
            "=AVERAGEIFS(A1:XFD1048576,A1:XFD1048576,1)",
            e(CellError::Limit),
        ),
    ] {
        check(&mut s, formula, result);
    }
    s.set(addr("B3"), "14").unwrap();
    check(&mut s, "=AVERAGEIF(A1:A5,\"East\",B1:B5)", n(12.));
}

#[test]
fn decision_formulas_only_evaluate_selected_branches() {
    let mut s = Sheet::default();
    for (formula, result) in [
        ("=IFS(FALSE,1/0,TRUE,42,TRUE,Z1)", n(42.)),
        ("=IFS(FALSE(),1/0,TRUE(),42)", n(42.)),
        ("=TRUE()", Value::Bool(true)),
        ("=FALSE()", Value::Bool(false)),
        ("=TRUE(1)", e(CellError::Parse)),
        ("=IFS(FALSE,1)", e(CellError::NotAvailable)),
        ("=IFS(TRUE)", e(CellError::Parse)),
        ("=IFS(1/0,1)", e(CellError::DivZero)),
        ("=SWITCH(\"west\",\"East\",1/0,\"WEST\",23,Z1)", n(23.)),
        ("=SWITCH(3,1,1/0,9)", n(9.)),
        ("=SWITCH(3,1,1/0)", e(CellError::NotAvailable)),
        ("=SWITCH(3,1)", e(CellError::Parse)),
        ("=SWITCH(1,1,1/0)", e(CellError::DivZero)),
        ("=CHOOSE(2.9,1/0,4,Z1)", n(4.)),
        ("=CHOOSE(0,1)", e(CellError::Value)),
        ("=CHOOSE(3,1,2)", e(CellError::Value)),
        ("=CHOOSE(1)", e(CellError::Parse)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn percentile_quartile_and_correlation() {
    let mut s = Sheet::default();
    for (address, value) in [
        ("A1", "2"),
        ("A2", "4"),
        ("A3", "6"),
        ("A4", "8"),
        ("A5", "text"),
        ("A6", "TRUE"),
        ("B1", "10"),
        ("B2", "8"),
        ("B3", "6"),
        ("B4", "4"),
        ("B5", "3"),
        ("C1", "=1/0"),
        ("D1", "1e300"),
        ("D2", "-1e300"),
        ("E1", "5"),
        ("E2", "5"),
    ] {
        s.set(addr(address), value).unwrap();
    }
    for (formula, result) in [
        ("=PERCENTILE.INC(A1:A7,0.25)", n(3.5)),
        ("=PERCENTILE.INC(A1:A4,0)", n(2.)),
        ("=PERCENTILE.INC(A1:A4,1)", n(8.)),
        ("=QUARTILE.INC(A1:A4,2)", n(5.)),
        ("=QUARTILE(A1:A4,2)", n(5.)),
        ("=PERCENTILE(A1:A4,0.25)", n(3.5)),
        ("=QUARTILE.INC(A1:A4,2.7)", n(5.)),
        ("=PERCENTILE.INC(A1,0.5)", n(2.)),
        ("=PERCENTILE.INC(D1:D2,0.5)", n(0.)),
        ("=PERCENTILE.INC(A5:A7,0.5)", e(CellError::Num)),
        ("=PERCENTILE.INC(A1:A4,-0.1)", e(CellError::Num)),
        ("=PERCENTILE.INC(A1:A4,1.1)", e(CellError::Num)),
        ("=QUARTILE.INC(A1:A4,5)", e(CellError::Num)),
        ("=PERCENTILE.INC(A1:A4,\"x\")", e(CellError::Value)),
        ("=PERCENTILE.INC(A1:A4)", e(CellError::Parse)),
        ("=PERCENTILE.INC(C1,0.5)", e(CellError::DivZero)),
        ("=PERCENTILE.INC(A1:XFD1048576,0.5)", e(CellError::Limit)),
        ("=CORREL(A1:A5,B1:B5)", n(-1.)),
        ("=CORREL(A1:A4,A1:A4)", n(1.)),
        ("=CORREL(D1:D2,D1:D2)", n(1.)),
        ("=CORREL(A1:A2,E1:E2)", e(CellError::DivZero)),
        ("=CORREL(A1:A4,B1:B3)", e(CellError::NotAvailable)),
        ("=CORREL(A5:A7,B1:B3)", e(CellError::DivZero)),
        ("=CORREL(A1)", e(CellError::Parse)),
        ("=CORREL(C1,A1)", e(CellError::DivZero)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn working_day_calendar_with_holidays_and_bounds() {
    let mut s = Sheet::default();
    s.set(addr("A1"), "=DATE(2026,1,7)").unwrap();
    s.set(addr("A2"), "=DATE(2026,1,7)").unwrap(); // duplicate must not count twice
    s.set(addr("A3"), "=DATE(2026,1,10)").unwrap(); // Saturday
    s.set(addr("B1"), "invalid").unwrap();
    s.set(addr("B2"), "=1/0").unwrap();
    for (formula, result) in [
        ("=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9))", n(5.)),
        ("=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9),A1:A4)", n(4.)),
        ("=NETWORKDAYS(DATE(2026,1,9),DATE(2026,1,5),A1:A4)", n(-4.)),
        ("=NETWORKDAYS(DATE(2026,1,10),DATE(2026,1,10),A1:A3)", n(0.)),
        ("=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,5))", n(1.)),
        (
            "=WORKDAY(DATE(2026,1,5),4.9,A1:A4)=DATE(2026,1,12)",
            Value::Bool(true),
        ),
        (
            "=WORKDAY(DATE(2026,1,9),-3.9,A1:A4)=DATE(2026,1,5)",
            Value::Bool(true),
        ),
        (
            "=WORKDAY(DATE(2026,1,3),0)=DATE(2026,1,3)",
            Value::Bool(true),
        ),
        (
            "=WORKDAY(DATE(2026,1,9),1)=DATE(2026,1,12)",
            Value::Bool(true),
        ),
        (
            "=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9),B1)",
            e(CellError::Value),
        ),
        ("=WORKDAY(DATE(2026,1,5),1,B2)", e(CellError::DivZero)),
        ("=NETWORKDAYS(0,1)", e(CellError::Num)),
        ("=WORKDAY(DATE(9999,12,31),1)", e(CellError::Num)),
        ("=WORKDAY(DATE(2026,1,5),POWER(10,20))", e(CellError::Num)),
        (
            "=NETWORKDAYS(DATE(1900,1,1),DATE(9999,12,31))",
            e(CellError::Limit),
        ),
        ("=WORKDAY(DATE(2026,1,5))", e(CellError::Parse)),
    ] {
        check(&mut s, formula, result);
    }
}

#[test]
fn dated_returns_and_modern_match() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "-1000"),
        ("A2", "400"),
        ("A3", "700"),
        ("B1", "=DATE(2025,1,1)"),
        ("B2", "=DATE(2025,7,2)"),
        ("B3", "=DATE(2026,1,1)"),
        ("C1", "20"),
        ("C2", "10"),
        ("C3", "20"),
        ("C4", "40"),
        ("D1", "pear"),
        ("D2", "apple"),
        ("D3", "peach"),
    ] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, expected) in [
        ("=XNPV(0.1,A1:A3,B1:B3)", n(17.79846966377)),
        ("=XIRR(A1:A3,B1:B3)", n(0.124176830749)),
        ("=XNPV(XIRR(A1:A3,B1:B3),A1:A3,B1:B3)", n(0.)),
        ("=IRR(A1:A3)", n(0.0602325267042627)),
        ("=IRR(A2:A3)", e(CellError::Num)),
        ("=XIRR(A1:A3,B1:B2)", e(CellError::Num)),
        ("=XNPV(-1,A1:A3,B1:B3)", e(CellError::Num)),
        ("=XMATCH(20,C1:C4)", n(1.)),
        ("=XMATCH(20,C1:C4,0,-1)", n(3.)),
        ("=XMATCH(25,C1:C4,-1)", n(1.)),
        ("=XMATCH(25,C1:C4,1)", n(4.)),
        ("=XMATCH(25,C1:C4)", e(CellError::NotAvailable)),
        ("=XMATCH(20,C1:D3)", e(CellError::Value)),
        ("=XMATCH(20,C1:C4,5)", e(CellError::Value)),
        ("=XMATCH(\"pea*\",D1:D3,2,-1)", n(3.)),
    ] {
        check(&mut s, formula, expected);
    }
}

#[test]
fn return_and_xmatch_edge_cases() {
    let mut s = Sheet::default();
    for (address, input) in [
        ("A1", "-100"),
        ("A2", "110"),
        ("A3", "text"),
        ("B1", "=DATE(2025,1,1)"),
        ("B2", "=DATE(2026,1,1)"),
        ("B3", "0"),
        ("C1", "10"),
        ("C2", "20"),
        ("C3", "30"),
        ("D1", "30"),
        ("D2", "20"),
        ("D3", "10"),
        ("E1", "apple"),
        ("E2", "apricot"),
        ("E3", "a*b"),
        ("F1", "=1/0"),
        ("F2", "1"),
        ("G1", "-100"),
        ("G2", "100"),
        ("G3", "-100"),
    ] {
        s.set(addr(address), input).unwrap();
    }
    for (formula, expected) in [
        ("=IRR(A1:A3)", n(0.1)),
        ("=IRR(A1:A2,0.5)", n(0.1)),
        ("=IRR(A1:A2,-1)", e(CellError::Num)),
        ("=IRR()", e(CellError::Parse)),
        ("=IRR(G1:G3)", e(CellError::Num)),
        ("=IRR(F1:F2)", e(CellError::DivZero)),
        ("=XIRR(A1:A2,B1:B2,0.8)", n(0.1)),
        ("=XIRR(A1:A3,B1:B3)", e(CellError::Value)),
        ("=XIRR(A1:A2,B2:B3)", e(CellError::Num)),
        ("=XNPV(0,A1:A2,B1:B2)", n(10.)),
        ("=XNPV(0,A1:A2,B1:B1)", e(CellError::Num)),
        ("=XNPV(0,A1:A2,B1:B3)", e(CellError::Num)),
        ("=XMATCH(20,C1:C3,0,2)", n(2.)),
        ("=XMATCH(25,C1:C3,1,2)", n(3.)),
        ("=XMATCH(25,C1:C3,-1,2)", n(2.)),
        ("=XMATCH(25,D1:D3,1,-2)", n(1.)),
        ("=XMATCH(25,D1:D3,-1,-2)", n(2.)),
        ("=XMATCH(35,D1:D3,1,-2)", e(CellError::NotAvailable)),
        ("=XMATCH(25,D1:D3,0,-2)", e(CellError::NotAvailable)),
        ("=XMATCH(25,D1:D3,1,2)", e(CellError::Value)),
        ("=XMATCH(20,C1:C3,0,3)", e(CellError::Value)),
        ("=XMATCH(1,F1:F2)", e(CellError::DivZero)),
        ("=XMATCH(\"ap\",E1:E3,2)", e(CellError::NotAvailable)),
        ("=XMATCH(\"ap?le\",E1:E3,2)", n(1.)),
        ("=XMATCH(\"a~*b\",E1:E3,2)", n(3.)),
        ("=XMATCH(\"a*\",E1:E3,2,2)", e(CellError::Value)),
        ("=XMATCH(1)", e(CellError::Parse)),
    ] {
        check(&mut s, formula, expected);
    }
}

#[test]
fn analytical_formula_limits_and_search_directions() {
    let mut s = Sheet::default();
    for (a, v) in [
        ("A1", "-100"),
        ("A2", "110"),
        ("A3", "-100"),
        ("B1", "=DATE(2026,1,1)"),
        ("B2", "=DATE(2025,1,1)"),
        ("C1", "10"),
        ("C2", "30"),
        ("C3", "20"),
        ("D1", "1"),
        ("E1", "4"),
        ("F1", "8"),
        ("G1", "abc"),
        ("H1", "3"),
        ("H2", "-2"),
        ("H3", "-1"),
    ] {
        s.set(addr(a), v).unwrap();
    }
    for (formula, expected) in [
        ("=XIRR(A1:A2,B1:B2)", e(CellError::Num)),
        ("=IRR(A1:A1)", e(CellError::Num)),
        ("=IRR(H1:H3)", n(0.)),
        ("=IRR(A1:A2,1000000)", n(0.1)),
        ("=IRR(A1:A3,0)", e(CellError::Num)),
        ("=XMATCH(4,D1:F1)", n(2.)),
        ("=XMATCH(90,D1:F1,1,2)", e(CellError::NotAvailable)),
        ("=XMATCH(0,D1:F1,-1,2)", e(CellError::NotAvailable)),
        ("=XMATCH(15,C1:C3,1)", n(3.)),
        ("=XMATCH(40,C1:C3,-1)", n(2.)),
        ("=XMATCH(\"?\",D1:F1,2)", e(CellError::NotAvailable)),
        ("=XMATCH(\"abc?\",G1:G1,2)", e(CellError::NotAvailable)),
        ("=XMATCH(2,C1:C3,0,2)", e(CellError::Value)),
        ("=TAKE(SEQUENCE(2))", e(CellError::Parse)),
        ("=DROP(SEQUENCE(2),1,1,1)", e(CellError::Parse)),
        ("=SORTBY(SEQUENCE(2))", e(CellError::Parse)),
        ("=SORTBY(SEQUENCE(2),SEQUENCE(2),2)", e(CellError::Value)),
        ("=SORTBY(SEQUENCE(2),SEQUENCE(2)/0)", e(CellError::DivZero)),
        ("=SORTBY(SEQUENCE(2,3),SEQUENCE(1,3),-1)", n(3.)),
        (
            "=SORTBY(SEQUENCE(2,3),SEQUENCE(1,3),1,SEQUENCE(2),1)",
            e(CellError::Value),
        ),
        ("=SORTBY(SEQUENCE(2),SEQUENCE(2),)", n(1.)),
        ("=TAKE(SEQUENCE(2,3),,2)", n(1.)),
    ] {
        check(&mut s, formula, expected);
    }
}
