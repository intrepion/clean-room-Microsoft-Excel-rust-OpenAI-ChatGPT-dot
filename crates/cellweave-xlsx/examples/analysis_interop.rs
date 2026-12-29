//! Reproducible synthetic fixture for independent office-suite QA.
use cellweave_core::{Address, CellRange, ChartSpec, Workbook};
use cellweave_xlsx::encode_xlsx;
fn main() {
    let path = std::env::args().nth(1).expect("output xlsx");
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let a = |s| Address::parse(s).unwrap();
    for (addr, input) in [
        ("A1", "Date"),
        ("B1", "Cash flow"),
        ("A2", "=DATE(2025,1,1)"),
        ("A3", "=DATE(2025,7,2)"),
        ("A4", "=DATE(2026,1,1)"),
        ("B2", "-1000"),
        ("B3", "400"),
        ("B4", "700"),
        ("D1", "IRR"),
        ("E1", "=IRR(B2:B4)"),
        ("D2", "XIRR"),
        ("E2", "=XIRR(B2:B4,A2:A4)"),
        ("D3", "XNPV"),
        ("E3", "=XNPV(0.1,B2:B4,A2:A4)"),
        ("D4", "NPV at IRR"),
        ("E4", "=XNPV(E2,B2:B4,A2:A4)"),
        ("G1", "Month"),
        ("H1", "Revenue"),
        ("I1", "Margin"),
        ("G2", "Jan"),
        ("H2", "100"),
        ("I2", "0.1"),
        ("G3", "Feb"),
        ("H3", "200"),
        ("I3", "0.2"),
        ("G4", "Mar"),
        ("H4", "300"),
        ("I4", "0.3"),
    ] {
        book.set(id, a(addr), input).unwrap();
    }
    for (index, kind) in [8, 9].into_iter().enumerate() {
        book.edit_chart(
            id,
            index,
            Some(
                ChartSpec::new(
                    CellRange::new(a("G1"), a("I4")),
                    kind,
                    format!("Chart {kind}"),
                )
                .unwrap(),
            ),
        )
        .unwrap();
    }
    std::fs::write(path, encode_xlsx(&book).unwrap()).unwrap();
    for cell in ["E1", "E2", "E3", "E4"] {
        println!("{cell}={}", book.value(id, a(cell)));
    }
}
