//! Release-only deterministic end-to-end analysis workload using original fixture.
use cellweave_core::{Address, Value};
use std::{hint::black_box, time::Instant};

fn main() {
    let mut book = cellweave_workbook::decode_workbook(include_str!(
        "../../../web/src/examples/service-analysis.json"
    ))
    .unwrap();
    let a = |s| Address::parse(s).unwrap();
    let overview = book.first_sheet();
    let tickets = book
        .sheets()
        .find(|(_, name, _)| *name == "Tickets")
        .unwrap()
        .0;
    const STEPS: u32 = 64;
    let before = Instant::now();
    let mut digest = 0_u64;
    for i in 0..STEPS {
        let edited = 2 + i % 14;
        book.set(tickets, a("C2"), &edited.to_string()).unwrap();
        let Value::Number(average) = book.value(overview, a("B4")) else {
            panic!("expected average");
        };
        assert!((average - f64::from(40 + edited) / 6.).abs() < 1e-10);
        let Value::Number(minimum) = book.value(overview, a("B5")) else {
            panic!("expected minimum");
        };
        let Value::Number(maximum) = book.value(overview, a("B6")) else {
            panic!("expected maximum");
        };
        assert_eq!(minimum, f64::from(edited.min(4)));
        assert_eq!(maximum, f64::from(edited.max(12)));
        let Value::Number(p90) = book.value(overview, a("B7")) else {
            panic!("expected percentile");
        };
        let chart = black_box(book.chart_data(overview, 1).unwrap());
        let positive = 9 + (i64::from(edited) - 6).max(0);
        let negative = -5 + (i64::from(edited) - 6).min(0);
        assert_eq!(chart.series[0].values[0], Some(positive as f64));
        assert_eq!(chart.series[1].values[0], Some(negative as f64));
        let stacked = black_box(chart.stacked().unwrap());
        assert!(stacked.min <= 0. && stacked.max >= 0.);
        digest = digest.rotate_left(7)
            ^ (average * 100.).round().to_bits()
            ^ minimum.to_bits()
            ^ maximum.to_bits()
            ^ p90.to_bits()
            ^ positive as u64
            ^ (negative as u64).rotate_left(9);
    }
    assert_eq!(digest, 0x8bdc6b3f8099e7c5);
    println!(
        "tickets=12 edits={STEPS} formulas=4 charts=1 digest={digest:016x} total_us={}",
        before.elapsed().as_micros()
    );
}
