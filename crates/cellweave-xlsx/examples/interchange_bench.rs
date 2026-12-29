//! Uninstrumented deterministic import and native-pivot XLSX workload.
use cellweave_core::{
    Address, CellRange, PivotSpec, Sheet, Workbook, delimited_preview, detect_delimiter,
};
use cellweave_xlsx::{decode_xlsx, encode_xlsx};
use std::{fmt::Write, hint::black_box, time::Instant};
fn main() {
    let mut text = String::from("Region;Amount;Note\n");
    for n in 1..=1024 {
        writeln!(text, "Region{:02};{n};\"Item; {n}\"", n % 16).unwrap();
    }
    let start = Instant::now();
    let dialect = detect_delimiter(black_box(&text));
    let preview = delimited_preview(&text, dialect).unwrap();
    let detect = start.elapsed();
    assert_eq!(dialect, ';');
    assert_eq!(preview[1][2], "Item; 1");
    let start = Instant::now();
    let sheet = Sheet::from_delimited(&text, dialect, false).unwrap();
    let parse = start.elapsed();
    let mut book = Workbook::from_sheets(vec![(1, "Source".into(), sheet)]).unwrap();
    book.define_pivot(PivotSpec {
        name: "Revenue".into(),
        sheet: 1,
        range: CellRange::new(
            Address::parse("A1").unwrap(),
            Address::parse("C1025").unwrap(),
        ),
        row_group: 0,
        column_group: None,
        value: 1,
        aggregate: 0,
        filter: None,
        layout: Default::default(),
        table: None,
    })
    .unwrap();
    let start = Instant::now();
    let bytes = encode_xlsx(black_box(&book)).unwrap();
    let export = start.elapsed();
    let start = Instant::now();
    let restored = decode_xlsx(black_box(&bytes)).unwrap();
    let import = start.elapsed();
    let pivot = restored.pivot_data("Revenue").unwrap();
    assert_eq!(pivot.rows.len(), 16);
    assert_eq!(pivot.grand_total, Some(524800.));
    println!(
        "rows=1024 groups=16 total=524800 text_bytes={} xlsx_bytes={} detect_preview_ns={} parse_ns={} export_ns={} import_ns={}",
        text.len(),
        bytes.len(),
        detect.as_nanos(),
        parse.as_nanos(),
        export.as_nanos(),
        import.as_nanos()
    );
}
