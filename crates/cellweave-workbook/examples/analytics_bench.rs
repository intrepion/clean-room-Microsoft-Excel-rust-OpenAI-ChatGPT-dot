//! Deterministic uninstrumented benchmark for the shipped synthetic workbook.
use cellweave_core::{Address, Value};
use cellweave_workbook::decode_workbook;
use std::{hint::black_box, time::Instant};
fn main() {
    let a = |s| Address::parse(s).unwrap();
    let start = Instant::now();
    let mut book = decode_workbook(include_str!(
        "../../../web/public/examples/northstar-analytics.json"
    ))
    .expect("valid synthetic workbook");
    let load = start.elapsed();
    let id = book.first_sheet();
    let start = Instant::now();
    let west = black_box(&book).value(id, a("G2"));
    let jan = book.value(id, a("B6"));
    let monthly = (6..=17)
        .map(|r| book.value(id, Address::new(r - 1, 1).unwrap()))
        .map(|v| match v {
            Value::Number(n) => n,
            _ => panic!("monthly calculation failed: {v:?}"),
        })
        .sum::<f64>();
    let read = start.elapsed();
    assert_eq!(
        (west, jan, monthly),
        (Value::Number(138970.), Value::Number(14240.), 138970.)
    );
    let start = Instant::now();
    let pivot = book.pivot_data("Revenue by region and product").unwrap();
    let pivot_time = start.elapsed();
    assert_eq!(pivot.grand_total, Some(553062.));
    let start = Instant::now();
    book.set(id, a("B2"), "East").unwrap();
    let east = book.value(id, a("G2"));
    let jan = book.value(id, a("B6"));
    let shape = book.spill_shape(3, a("A2")).unwrap();
    let update = start.elapsed();
    assert_eq!((east, jan), (Value::Number(132678.), Value::Number(11454.)));
    println!(
        "transactions=2400 digest=553062 west=138970 east=132678 east_spill_rows={} load_ns={} dashboard_ns={} pivot_ns={} region_update_ns={}",
        shape.0,
        load.as_nanos(),
        read.as_nanos(),
        pivot_time.as_nanos(),
        update.as_nanos()
    );
}
