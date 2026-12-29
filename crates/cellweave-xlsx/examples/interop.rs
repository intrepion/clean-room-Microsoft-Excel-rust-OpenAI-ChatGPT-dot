//! Generate or inspect a small public interoperability fixture.
use cellweave_core::{Address, Workbook};
use cellweave_xlsx::{decode_xlsx, encode_xlsx};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("export"), Some(path)) => {
            let mut book = Workbook::default();
            let id = book.first_sheet();
            for (pos, raw) in [
                ("A1", "Item"),
                ("B1", "Units"),
                ("C1", "Rate"),
                ("D1", "Subtotal"),
                ("A2", "Notebooks"),
                ("B2", "18"),
                ("C2", "4.5"),
                ("D2", "=B2*C2"),
                ("A3", "Pens"),
                ("B3", "40"),
                ("C3", "1.25"),
                ("D3", "=B3*C3"),
                ("A4", "Total"),
                ("D4", "=SUM(D2:D3)"),
            ] {
                book.set(id, Address::parse(pos).unwrap(), raw)?;
            }
            std::fs::write(path, encode_xlsx(&book)?)?;
        }
        (Some("inspect"), Some(path)) => {
            let book = decode_xlsx(&std::fs::read(path)?)?;
            for (id, name, sheet) in book.sheets() {
                println!("{name}");
                for (address, input) in sheet.cells() {
                    println!("{address}\t{input}\t{}", book.value(id, address));
                }
            }
        }
        _ => return Err("usage: interop export|inspect FILE".into()),
    }
    Ok(())
}
