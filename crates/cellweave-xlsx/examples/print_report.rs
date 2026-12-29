//! Original synthetic report for independent XLSX/PDF interoperability checks.
use cellweave_core::{Address, CellRange, PrintSettings, Workbook};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .ok_or("Usage: print_report OUTPUT.xlsx")?;
    let mut book = Workbook::default();
    let id = book.first_sheet();
    book.rename_sheet(id, "Report")?;
    let a = |text| Address::parse(text).expect("valid fixture address");
    book.resize_column(id, 0, 180)?;
    book.resize_column(id, 1, 120)?;
    book.set(id, a("A1"), "REPORT TITLE")?;
    book.set(id, a("A2"), "Item heading")?;
    book.set(id, a("B2"), "Amount")?;
    for row in 2..82 {
        book.set(
            id,
            Address::new(row, 0).unwrap(),
            &format!("Record {}", row - 1),
        )?;
        book.set(id, Address::new(row, 1).unwrap(), &(row * 3).to_string())?;
    }
    book.set_print_settings(
        id,
        Some(PrintSettings {
            area: Some(CellRange::new(a("A1"), a("B82"))),
            scale: 120,
            header: "Original report".into(),
            footer: "Internal".into(),
            page_numbers: true,
            repeat_rows: Some((0, 1)),
            ..Default::default()
        }),
    )?;
    std::fs::write(out, cellweave_xlsx::encode_xlsx(&book)?)?;
    Ok(())
}
