use cellweave_core::{Address, Sheet, Value};
use std::{hint::black_box, time::Instant};
fn main() {
    let start = Instant::now();
    let mut sheet = Sheet::default();
    for row in 0..1000 {
        sheet
            .set(Address::new(row, 0).unwrap(), &(row + 1).to_string())
            .unwrap();
        sheet
            .set(Address::new(row, 1).unwrap(), &format!("=A{}*2+1", row + 1))
            .unwrap();
    }
    let setup = start.elapsed();
    let start = Instant::now();
    let mut digest = 0.0;
    for _ in 0..10 {
        for row in 0..1000 {
            if let Value::Number(n) = black_box(&sheet).value(Address::new(row, 1).unwrap()) {
                digest += n;
            }
        }
    }
    assert_eq!(digest, 10_020_000.0);
    println!(
        "cells={} evaluations=10000 digest={digest} setup_ns={} calc_ns={}",
        sheet.len(),
        setup.as_nanos(),
        start.elapsed().as_nanos()
    );
}
