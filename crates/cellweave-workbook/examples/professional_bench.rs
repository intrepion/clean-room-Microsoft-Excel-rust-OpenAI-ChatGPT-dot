//! Uninstrumented deterministic professional planning and presentation workload.
use cellweave_core::{Address, Value};
use cellweave_workbook::decode_workbook;
use std::{hint::black_box, time::Instant};
fn main() {
    let a = |name| Address::parse(name).unwrap();
    let now = Instant::now();
    let mut book = decode_workbook(include_str!(
        "../../../web/public/examples/harborlight-planner.json"
    ))
    .unwrap();
    let load = now.elapsed();
    assert_eq!(book.value(1, a("B4")), Value::Number(173100.));
    assert_eq!(book.value(1, a("B8")), Value::Number(7523.));
    let start = Instant::now();
    let mut payment_cents = 0_i64;
    let mut cash_total = 0.;
    for i in 0..64 {
        book.set(4, a("B3"), &format!("0.{:03}", 30 + i)).unwrap();
        let Value::Number(payment) = black_box(&book).value(1, a("B7")) else {
            panic!("payment")
        };
        payment_cents += (payment * 100.).round() as i64;
        let Value::Number(cash) = book.value(1, a("B3")) else {
            panic!("cash")
        };
        cash_total += cash;
    }
    let edits = start.elapsed();
    // Presentation uses the shared evaluator, not a simulated placeholder.
    let start = Instant::now();
    let mut presentation_digest = 0_u64;
    for _ in 0..128 {
        for row in 1..37 {
            let status = Address::new(row, 8).unwrap();
            let qty = Address::new(row, 6).unwrap();
            let style = black_box(&book).display_style(3, status).words();
            presentation_digest = presentation_digest.wrapping_add(u64::from(style[4]));
            if let Some((_, bar)) = book.data_bar(3, qty) {
                presentation_digest += u64::from(bar);
            }
        }
    }
    let render = start.elapsed();
    assert_eq!(payment_cents, 3409381);
    assert_eq!(presentation_digest, 76307615232);
    assert!((cash_total - 3940314.863405795).abs() < 0.00001);
    println!(
        "edits=64 presentation_cells=4608 payment_cents={payment_cents} presentation_digest={presentation_digest} cash_digest={:.2} load_ns={} edit_ns={} presentation_ns={}",
        cash_total,
        load.as_nanos(),
        edits.as_nanos(),
        render.as_nanos()
    );
}
