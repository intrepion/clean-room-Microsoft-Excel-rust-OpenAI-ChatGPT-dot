//! Uninstrumented deterministic report layout workload; does not render PDFs.
use cellweave_core::{Address, Axis, CellRange, PrintSettings, Workbook};
use std::{hint::black_box, time::Instant};

fn main() {
    let mut book = Workbook::default();
    let id = book.first_sheet();
    let area = CellRange::new(Address::new(0, 0).unwrap(), Address::new(399, 7).unwrap());
    book.set_print_settings(
        id,
        Some(PrintSettings {
            area: Some(area),
            repeat_rows: Some((0, 1)),
            fit_width: true,
            row_breaks: vec![100, 200, 300],
            ..Default::default()
        }),
    )
    .unwrap();
    book.hide_axis(id, Axis::Column, 3, 4, true).unwrap();
    book.hide_axis(id, Axis::Row, 20, 29, true).unwrap();
    book.resize_rows(id, 40, 59, Some(40)).unwrap();
    let plan = book.print_plan(id, None).unwrap();
    assert_eq!(plan.repeat_rows, Some((0, 1)));
    assert_eq!(plan.hidden_rows.len(), 10);
    assert_eq!(plan.pages.first().unwrap().first(), area.first());
    assert_eq!(plan.pages.last().unwrap().last(), area.last());
    assert!(
        plan.pages
            .windows(2)
            .all(|p| p[0].last().row() + 1 == p[1].first().row())
    );
    let digest = plan.pages.iter().fold(0_u64, |hash, page| {
        hash.rotate_left(7) ^ u64::from(page.first().row()) << 32 ^ u64::from(page.last().row())
    });
    assert_eq!(
        (plan.pages.len(), plan.scale, digest),
        (12, 93, 0x8586b60b703821f0)
    );
    const REPETITIONS: u32 = 1000;
    let before = Instant::now();
    for _ in 0..REPETITIONS {
        assert_eq!(black_box(book.print_plan(id, None).unwrap()), plan);
    }
    println!(
        "area_cells={} pages={} scale={} digest={digest:016x} plans={REPETITIONS} total_us={}",
        area.area(),
        plan.pages.len(),
        plan.scale,
        before.elapsed().as_micros()
    );
}
