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
        (Some(kind @ ("rich" | "sales" | "planner" | "service")), Some(path)) => {
            let json = if kind == "rich" {
                include_str!("../../../web/src/examples/household-budget.json")
            } else if kind == "service" {
                include_str!("../../../web/src/examples/service-analysis.json")
            } else if kind == "planner" {
                include_str!("../../../web/public/examples/harborlight-planner.json")
            } else {
                include_str!("../../../web/src/examples/sales-dashboard.json")
            };
            let book = cellweave_workbook::decode_workbook(json)?;
            std::fs::write(path, encode_xlsx(&book)?)?;
        }
        (Some("verify-service"), Some(path)) => {
            let mut book = decode_xlsx(&std::fs::read(path)?)?;
            let (overview, tickets) = (
                book.sheets()
                    .find(|(_, name, _)| *name == "Overview")
                    .ok_or("Missing overview")?
                    .0,
                book.sheets()
                    .find(|(_, name, _)| *name == "Tickets")
                    .ok_or("Missing tickets")?
                    .0,
            );
            let a = |s| Address::parse(s).unwrap();
            let expected = cellweave_core::Value::Number(10.);
            assert_eq!(book.value(overview, a("B4")), expected);
            assert_eq!(
                book.value(overview, a("B12")),
                cellweave_core::Value::Text("Review".into())
            );
            assert_eq!(
                book.sheet(overview)
                    .unwrap()
                    .charts()
                    .map(|c| c.kind())
                    .collect::<Vec<_>>(),
                vec![6, 7]
            );
            book.set(tickets, a("C3"), "3")?;
            assert_eq!(
                book.value(overview, a("B4")),
                cellweave_core::Value::Number(8.)
            );
            assert_eq!(
                book.value(overview, a("B12")),
                cellweave_core::Value::Text("Watch".into())
            );
            println!(
                "Cellweave independently resaved service workbook: average 10 -> 8, stacked charts preserved"
            );
        }
        (Some("inspect"), Some(path)) => {
            let book = decode_xlsx(&std::fs::read(path)?)?;
            for (id, name, sheet) in book.sheets() {
                println!(
                    "{name} ({} styles, {} charts, {} merges, {:?} frozen)",
                    sheet.styles().count(),
                    sheet.charts().count(),
                    sheet.merged_ranges().count(),
                    sheet.frozen()
                );
                for (address, input) in sheet.cells() {
                    println!("{address}\t{input}\t{}", book.value(id, address));
                }
            }
        }
        _ => {
            return Err(
                "usage: interop export|rich|sales|planner|service|verify-service|inspect FILE"
                    .into(),
            );
        }
    }
    Ok(())
}
