//! Generate an original, small XLSX for independent spreadsheet consumers.
use cellweave_core::{Address, CellRange, FilterRule, PrintSettings, Workbook};
use std::{fs::OpenOptions, io::Write, path::PathBuf};
fn main() {
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("usage: interop_fixture OUTPUT.xlsx [dynamic]"),
    );
    let dynamic = std::env::args().nth(2).as_deref() == Some("dynamic");
    let a = |s| Address::parse(s).unwrap();
    let r = |x, y| CellRange::new(a(x), a(y));
    let mut w = Workbook::default();
    let dash = w.first_sheet();
    w.rename_sheet(dash, "Dashboard").unwrap();
    let data = w.add_sheet("Transactions").unwrap();
    for (addr, value) in [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("A2", "West"),
        ("B2", "10"),
        ("A3", "East"),
        ("B3", "20"),
        ("A4", "West"),
        ("B4", "30"),
    ] {
        w.set(data, a(addr), value).unwrap();
    }
    w.define_name("SalesAmounts", None, data, r("B2", "B4"))
        .unwrap();
    w.define_table("SalesData", data, r("A1", "B4")).unwrap();
    w.filter(
        data,
        Some(
            FilterRule::advanced(
                r("A1", "B4"),
                vec![(0, 0, "West".into()), (1, 1, "15".into())],
            )
            .unwrap(),
        ),
    )
    .unwrap();
    for (addr, value) in [
        ("A1", "Table sum"),
        ("B1", "=SUM(SalesData[Amount])"),
        ("A2", "Named sum"),
        ("B2", "=SUM(SalesAmounts)"),
        ("A3", "West sum"),
        (
            "B3",
            r#"=SUMIFS(SalesData[Amount],SalesData[Region],"West")"#,
        ),
        ("A4", "Lookup East"),
        (
            "B4",
            r#"=INDEX(SalesData[Amount],MATCH("East",SalesData[Region],0))"#,
        ),
    ] {
        w.set(dash, a(addr), value).unwrap();
    }
    if dynamic {
        w.set(dash, a("D1"), "=SEQUENCE(3,2)").unwrap();
        w.set(dash, a("G1"), "=SUM(D1#)").unwrap();
        w.set(dash, a("D5"), "=LET(values,SalesAmounts,values)")
            .unwrap();
    }
    w.set_print_settings(
        dash,
        Some(PrintSettings {
            area: Some(r("A1", "B4")),
            paper: 1,
            landscape: true,
            row_breaks: vec![2],
            ..PrintSettings::default()
        }),
    )
    .unwrap();
    let bytes = cellweave_xlsx::encode_xlsx(&w).unwrap();
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
}
