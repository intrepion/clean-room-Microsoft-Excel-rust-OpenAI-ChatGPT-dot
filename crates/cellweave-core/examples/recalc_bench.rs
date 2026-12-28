//! Deterministic, release-only benchmark; measure warmed incremental vs cold evaluation.
use cellweave_core::{Address, Sheet, Value, Workbook};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};
const ROOTS: u32 = 2048;
const STEPS: u32 = 64;
fn cell(row: u32) -> Address {
    Address::new(row, 0).unwrap()
}
fn total(book: &Workbook) -> u64 {
    (0..ROOTS)
        .map(|row| match book.value(1, cell(row)) {
            Value::Number(n) => n as u64,
            v => panic!("unexpected {v}"),
        })
        .sum()
}
fn main() {
    let mut values = Sheet::default();
    let mut formulas = Sheet::default();
    for row in 0..ROOTS {
        values.set(cell(row), &(row + 1).to_string()).unwrap();
        formulas
            .set(cell(row), &format!("=Data!A{}*3+1", row + 1))
            .unwrap();
    }
    let mut hot = Workbook::from_sheets(vec![
        (1, "Results".into(), formulas.clone()),
        (2, "Data".into(), values.clone()),
    ])
    .unwrap();
    black_box(total(&hot));
    assert_eq!(hot.calculations(), u64::from(ROOTS));
    let mut incremental = Duration::ZERO;
    let mut full = Duration::ZERO;
    let mut digest = 0u64;
    let initial = hot.calculations();
    for step in 0..STEPS {
        let row = (step * 31) % ROOTS;
        let text = (10000 + step).to_string();
        values.set(cell(row), &text).unwrap();
        let before = Instant::now();
        hot.set(2, cell(row), &text).unwrap();
        let result = black_box(total(&hot));
        incremental += before.elapsed();
        let cold = Workbook::from_sheets(vec![
            (1, "Results".into(), formulas.clone()),
            (2, "Data".into(), values.clone()),
        ])
        .unwrap();
        let before = Instant::now();
        let expected = black_box(total(&cold));
        full += before.elapsed();
        assert_eq!(result, expected);
        assert_eq!(cold.calculations(), u64::from(ROOTS));
        digest = digest.rotate_left(5) ^ result;
    }
    let count = hot.calculations() - initial;
    assert_eq!(
        count,
        u64::from(STEPS),
        "incremental cache should evaluate only the affected root"
    );
    println!(
        "roots={ROOTS} edits={STEPS} incremental_calculations={count} cold_calculations={} digest={digest:016x} incremental_us={} cold_us={}",
        ROOTS * STEPS,
        incremental.as_micros(),
        full.as_micros()
    );
}
