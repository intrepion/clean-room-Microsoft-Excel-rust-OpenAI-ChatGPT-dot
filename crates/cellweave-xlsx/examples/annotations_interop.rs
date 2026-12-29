//! Reproducible original annotation fixture for independent office-suite QA.
use cellweave_core::{Address, CellAnnotation, Workbook};
use cellweave_xlsx::{decode_xlsx, encode_xlsx};
fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("create or verify");
    let path = args.next().expect("path");
    let a = Address::parse("A1").unwrap();
    let b = Address::parse("B2").unwrap();
    if mode == "create" {
        let mut book = Workbook::default();
        let id = book.first_sheet();
        book.set(id, a, "External link").unwrap();
        book.set(id, b, "Internal link").unwrap();
        book.annotate(
            id,
            a,
            CellAnnotation::new("Synthetic note one", "https://example.invalid/cellweave").unwrap(),
        )
        .unwrap();
        book.annotate(
            id,
            b,
            CellAnnotation::new("Synthetic note two", "#A1").unwrap(),
        )
        .unwrap();
        book.protect_sheet(id, true).unwrap();
        std::fs::write(path, encode_xlsx(&book).unwrap()).unwrap();
    } else {
        assert_eq!(mode, "verify");
        let book = decode_xlsx(&std::fs::read(path).unwrap()).unwrap();
        let sheet = book.sheet(book.first_sheet()).unwrap();
        assert!(sheet.protected());
        assert_eq!(sheet.annotation(a).unwrap().note(), "Synthetic note one");
        assert_eq!(
            sheet.annotation(a).unwrap().link(),
            "https://example.invalid/cellweave"
        );
        assert_eq!(sheet.annotation(b).unwrap().note(), "Synthetic note two");
        assert_eq!(sheet.annotation(b).unwrap().link(), "#A1");
        println!("Verified both notes, both links and accidental-edit protection.");
    }
}
