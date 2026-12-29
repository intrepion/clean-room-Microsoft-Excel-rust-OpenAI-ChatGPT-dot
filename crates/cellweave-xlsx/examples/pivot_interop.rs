//! Original synthetic two-column pivot fixture for independent testing.
use cellweave_core::{Address, CellRange, PivotSpec, Workbook};
use cellweave_xlsx::encode_xlsx;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: pivot_interop OUTPUT.xlsx")?;
    if std::env::args().nth(2).as_deref() == Some("verify-refreshed") {
        let mut b = cellweave_xlsx::decode_xlsx(&std::fs::read(path)?)?;
        let pivot = b.pivot_data("Revenue")?;
        assert_eq!(pivot.rows, ["East", "West"]);
        assert_eq!(pivot.row_totals, [Some(19.), Some(60.)]);
        assert_eq!(pivot.grand_total, Some(79.));
        let id = b.pivot_spec("Revenue")?.sheet;
        b.set(id, Address::parse("B2").unwrap(), "25")?;
        let pivot = b.pivot_data("Revenue")?;
        assert_eq!(pivot.row_totals, [Some(19.), Some(65.)]);
        assert_eq!(pivot.grand_total, Some(84.));
        println!(
            "Refreshed XLSX live pivot reimport: West=60 Total=79; after source edit West=65 Total=84"
        );
        return Ok(());
    }
    let mut b = Workbook::default();
    let id = b.first_sheet();
    b.rename_sheet(id, "Source")?;
    let a = |s| Address::parse(s).unwrap();
    for (cell, value) in [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("A2", "West"),
        ("B2", "12"),
        ("A3", "West"),
        ("B3", "40"),
        ("A4", "East"),
        ("B4", "19"),
    ] {
        b.set(id, a(cell), value)?;
    }
    b.define_pivot(PivotSpec {
        name: "Revenue".to_owned(),
        sheet: id,
        range: CellRange::new(a("A1"), a("B4")),
        row_group: 0,
        column_group: None,
        value: 1,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    })?;
    std::fs::write(path, encode_xlsx(&b)?)?;
    Ok(())
}
