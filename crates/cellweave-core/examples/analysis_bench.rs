//! Deterministic what-if and multi-axis pivot benchmark; uninstrumented release.
use cellweave_core::{Address, CellRange, GoalSeekRequest, PivotLayout, PivotSpec, Workbook};
use std::{hint::black_box, time::Instant};
fn main() {
    let mut book = Workbook::default();
    let input = book.first_sheet();
    let source = book.add_sheet("Sales").unwrap();
    let a = |r, c| Address::new(r, c).unwrap();
    book.set(input, a(0, 0), "7").unwrap();
    book.set(input, a(0, 1), "=A1*12").unwrap();
    let mut entries = Vec::new();
    for (col, label) in ["Region", "Product", "Year", "Quarter", "Channel", "Value"]
        .into_iter()
        .enumerate()
    {
        entries.push((a(0, col as u32), label.into()));
    }
    let mut expected = 0.;
    for i in 0..1200u32 {
        let online = i % 3 != 0;
        let value = i % 97 + 1;
        if online {
            expected += f64::from(value);
        }
        for (col, v) in [
            format!("Region {}", i % 4),
            format!("Product {}", (i / 4) % 5),
            format!("{}", 2025 + (i / 20) % 2),
            format!("Q{}", 1 + (i / 40) % 4),
            if online {
                "Online".into()
            } else {
                "Store".into()
            },
            value.to_string(),
        ]
        .into_iter()
        .enumerate()
        {
            entries.push((a(i + 1, col as u32), v));
        }
    }
    book.set_many(source, &entries).unwrap();
    book.define_pivot(PivotSpec {
        name: "Sales analysis".into(),
        sheet: source,
        range: CellRange::new(a(0, 0), a(1200, 5)),
        row_group: 0,
        column_group: Some(2),
        value: 5,
        aggregate: 0,
        filter: None,
        table: None,
        layout: PivotLayout {
            additional_rows: vec![1],
            additional_columns: vec![3],
            subtotals: true,
            slicers: vec![(4, vec!["Online".into()])],
        },
    })
    .unwrap();
    let start = Instant::now();
    let mut goal = 0.;
    for i in 1..=100 {
        let target = f64::from(i * 12);
        let p = black_box(
            book.goal_seek(GoalSeekRequest {
                input_sheet: input,
                input: a(0, 0),
                formula_sheet: input,
                formula: a(0, 1),
                target,
            })
            .unwrap(),
        );
        assert!((p.input_value() - f64::from(i)).abs() < 1e-8);
        goal += p.input_value();
    }
    let goal_us = start.elapsed().as_micros();
    assert_eq!(book.input(input, a(0, 0)), "7");
    let start = Instant::now();
    let mut digest = 0.;
    for _ in 0..20 {
        let p = black_box(book.pivot_data("Sales analysis").unwrap());
        assert_eq!(p.grand_total, Some(expected));
        assert_eq!((p.rows.len(), p.columns.len()), (24, 10));
        digest += p.grand_total.unwrap();
    }
    let pivot_us = start.elapsed().as_micros();
    assert!((goal - 5050.).abs() < 1e-8);
    assert_eq!(digest, expected * 20.);
    println!(
        "goals=100 solved_sum={goal:.5} goal_us={goal_us} pivot_rows=1200 pivot_reports=20 digest={digest:.0} pivot_us={pivot_us}"
    );
}
