//! Bounded selection summary latency in a sparse, multi-sheet workbook.
use cellweave_core::{Address, CellRange, Workbook};
use std::{hint::black_box, time::Instant};
fn main() {
    let mut book = Workbook::default();
    let sheet = book.first_sheet();
    let data = book.add_sheet("Data").unwrap();
    let mut entries = Vec::new();
    for i in 0..8192 {
        entries.push((Address::new(i * 100, 0).unwrap(), (i + 1).to_string()));
    }
    book.set_many(data, &entries).unwrap();
    let mut observations = Vec::new();
    for i in 0..2048 {
        observations.push((
            Address::new(i, 0).unwrap(),
            format!("=Data!A{}", i * 100 + 1),
        ));
    }
    book.set_many(sheet, &observations).unwrap();
    let r = |a, b| CellRange::new(Address::new(a, 0).unwrap(), Address::new(b, 0).unwrap());
    let ranges = [r(0, 2047), r(1024, 3071)];
    let start = Instant::now();
    let mut digest = 0_u64;
    for i in 0..32 {
        book.set(data, Address::new(0, 0).unwrap(), &(i + 1).to_string())
            .unwrap();
        let summary = black_box(book.selection_summary(sheet, &ranges).unwrap());
        assert_eq!(
            (
                summary.cells,
                summary.numeric,
                summary.nonblank,
                summary.errors
            ),
            (3072, 2048, 2048, 0)
        );
        let expected = 2048. * 2049. / 2. + f64::from(i);
        assert_eq!(summary.sum, Some(expected));
        assert_eq!(summary.average, Some(expected / 2048.));
        digest = digest.rotate_left(7)
            ^ summary.sum.unwrap().to_bits()
            ^ summary.average.unwrap().to_bits();
    }
    assert_eq!(digest, 0x3a774e9d3a774e9d);
    println!(
        "sparse_cells=8192 formula_cells=2048 selected_cells=3072 edits=32 digest={digest:016x} total_us={}",
        start.elapsed().as_micros()
    );
}
