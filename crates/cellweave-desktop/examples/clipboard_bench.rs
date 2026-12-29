//! Deterministic clipboard workload, headless uninstrumented release model.
use cellweave_desktop::{Editor, Grid, Position};
use std::time::Instant;
fn main() {
    let mut editor = Editor::default();
    let grid = Grid::new(1200., 800.);
    for row in 0..100u32 {
        for col in 0..20u32 {
            editor
                .set_cell(Position { row, col }, &(row * 20 + col).to_string())
                .unwrap();
        }
    }
    let start = Instant::now();
    let mut digest = 0u64;
    for _ in 0..20 {
        editor.select(Position::default(), grid);
        editor.extend(Position { row: 99, col: 19 }, grid);
        let tsv = editor.selection_text().unwrap();
        editor.select(Position { row: 1000, col: 0 }, grid);
        assert!(editor.paste_text(&tsv, grid));
        digest = digest.wrapping_add(tsv.len() as u64);
    }
    assert_eq!(
        editor
            .sheet()
            .input(Position { row: 1099, col: 19 }.address()),
        "1999"
    );
    assert_eq!(digest, 177780);
    println!(
        "clipboard 20 × 2000 cells: {:.3} ms, digest={digest}",
        start.elapsed().as_secs_f64() * 1000.
    );
}
