use cellweave_core::{COLS, ROWS};
use cellweave_desktop::{
    CELL_H, CELL_W, Editor, FileAction, Grid, HEADER_H, LEFT, MAX_TEXT, Modal, Position, TOP,
    TextField,
};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn cell(name: &str) -> Position {
    Position::parse(name).unwrap()
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "cellweave-editor-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn formula_editor_recalculates_and_undo_redo_are_independent() {
    let mut e = Editor::default();
    let g = Grid::new(1000., 700.);
    e.set_cell(cell("A1"), "7").unwrap();
    e.select(cell("B1"), g);
    e.start_edit(true);
    e.field().unwrap().insert("=A1*3");
    assert!(e.commit_edit());
    assert_eq!(e.raw(), "=A1*3");
    assert_eq!(e.cached_value(cell("B1")).to_string(), "21");
    e.set_cell(cell("A1"), "9").unwrap();
    assert_eq!(e.cached_value(cell("B1")).to_string(), "27");
    e.undo(g);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "21");
    e.redo(g);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "27");
    e.start_edit(false);
    e.field().unwrap().insert("5");
    e.cancel_edit();
    assert_eq!(e.raw(), "9");
    assert!(e.set_cell(cell("A1"), &"x".repeat(MAX_TEXT + 1)).is_err());
    assert_eq!(e.raw(), "9");
    e.set_cell(cell("A1"), "").unwrap();
    assert_eq!(e.cached_value(cell("B1")).to_string(), "0");
    e.undo(g);
    assert_eq!(e.raw(), "9");
    e.redo(g);
    assert_eq!(e.raw(), "");
    e.redo(g);
    assert_eq!(e.status, "Nothing to redo");
}

#[test]
fn unicode_cursor_selection_and_limits() {
    let mut f = TextField::new("éあx", 16, false);
    f.left();
    assert_eq!(f.cursor, 5);
    f.backspace();
    assert_eq!(f.text, "éx");
    f.home();
    f.delete();
    assert_eq!(f.text, "x");
    assert_eq!(f.cursor, 0);
    f.right();
    f.insert("🐈");
    assert_eq!(f.text, "x🐈");
    f.end();
    f.right();
    assert_eq!(f.cursor, f.text.len());
    f.all = true;
    f.insert("漢字");
    assert_eq!(f.text, "漢字");
    f.insert(&"x".repeat(17));
    assert_eq!(f.text, "漢字");
    f.all = true;
    f.left();
    assert_eq!(f.cursor, 0);
    assert!(!f.all);
    f.all = true;
    f.right();
    assert_eq!(f.cursor, f.text.len());
    f.all = true;
    f.delete();
    assert!(f.text.is_empty());
    f.insert("q\u{7}z");
    assert_eq!(f.text, "qz");
    f.all = true;
    f.backspace();
    assert!(f.text.is_empty());
}

#[test]
fn virtualized_grid_and_navigation_to_farthest_address() {
    let mut e = Editor::default();
    let g = Grid::new(1000., 700.);
    assert_eq!(cell("a01"), Position::default());
    assert!(Position::parse("A0").is_none());
    assert!(Position::parse("XFE1").is_none());
    assert!(g.hit(e.origin, LEFT - 1., TOP + HEADER_H).is_none());
    assert!(g.hit(e.origin, LEFT, TOP + HEADER_H - 1.).is_none());
    assert_eq!(
        g.hit(e.origin, LEFT + CELL_W + 1., TOP + HEADER_H + CELL_H + 1.),
        Some(cell("B2"))
    );
    e.select(cell("XFD1048576"), g);
    assert_eq!(e.origin.row, ROWS - g.rows);
    assert_eq!(e.origin.col, COLS - g.cols);
    e.navigate(999, 999, g);
    assert_eq!(e.selected, cell("XFD1048576"));
    e.navigate(-1, -1, g);
    assert_eq!(e.selected, cell("XFC1048575"));
    e.scroll(-i32::MAX, -i32::MAX, g);
    assert_eq!(e.origin, Position::default());
    e.scroll(i32::MAX, i32::MAX, g);
    assert_eq!(e.origin.row, ROWS - g.rows);
    assert!(Position::from_offset(cell("XFD1048576"), 0, 1).is_none());
    assert!(Position::from_offset(cell("A1"), u32::MAX, 0).is_none());
    e.open_address();
    if let Some(Modal::Address(f)) = &mut e.modal {
        f.insert("A0");
    }
    assert!(!e.submit_modal(g));
    assert!(e.modal.is_some());
    if let Some(Modal::Address(f)) = &mut e.modal {
        f.all = true;
        f.insert("B20");
    }
    assert!(!e.submit_modal(g));
    assert_eq!(e.selected, cell("B20"));
    assert!(e.modal.is_none());
}

#[test]
fn portable_workbook_csv_and_transactional_failure() {
    let p = Scratch::new();
    let workbook = p.0.join("book.json");
    let csv = p.0.join("sheet.csv");
    let broken = p.0.join("bad.json");
    let mut e = Editor::default();
    e.set_cell(cell("A1"), "6").unwrap();
    e.set_cell(cell("B1"), "=A1*2").unwrap();
    assert!(e.dirty);
    e.save_path(&workbook, FileAction::Save, false).unwrap();
    assert!(!e.dirty);
    assert_eq!(e.path, Some(workbook.clone()));
    e.save_path(&csv, FileAction::ExportCsv, false).unwrap();
    assert_eq!(fs::read_to_string(&csv).unwrap(), "6,12\r\n");
    e.set_cell(cell("A1"), "8").unwrap();
    assert!(e.save_path(&workbook, FileAction::Save, false).is_err());
    assert!(e.dirty);
    let mut other = Editor::default();
    other.load_path(&workbook, FileAction::Open).unwrap();
    assert_eq!(other.sheet().input(cell("B1").address()), "=A1*2");
    assert_eq!(other.cached_value(cell("B1")).to_string(), "12");
    fs::write(&broken, "{bad").unwrap();
    assert!(other.load_path(&broken, FileAction::Open).is_err());
    assert_eq!(other.sheet().input(cell("B1").address()), "=A1*2");
    fs::write(&broken, [255]).unwrap();
    assert!(other.load_path(&broken, FileAction::Open).is_err());
    fs::write(&broken, "\"\"\",bad").unwrap();
    assert!(other.load_path(&broken, FileAction::ImportCsv).is_err());
    assert_eq!(other.cached_value(cell("B1")).to_string(), "12");
    e.save_path(&workbook, FileAction::Save, true).unwrap();
    other.load_path(&workbook, FileAction::Open).unwrap();
    assert_eq!(other.cached_value(cell("B1")).to_string(), "16");
    other.load_path(&csv, FileAction::ImportCsv).unwrap();
    assert!(other.dirty);
    assert_eq!(other.path, Some(workbook.clone()));
    assert_eq!(other.sheet().input(cell("B1").address()), "12");
    assert!(other.save_path(&p.0, FileAction::ExportCsv, true).is_err());
}

#[test]
fn modal_confirmations_protect_unsaved_work_and_existing_files() {
    let scratch = Scratch::new();
    let path = scratch.0.join("existing.json");
    fs::write(&path, "preserve").unwrap();
    let g = Grid::new(1000., 700.);
    let mut e = Editor::default();
    e.set_cell(cell("A1"), "old").unwrap();
    e.request_new();
    assert!(matches!(e.modal, Some(Modal::ConfirmNew)));
    assert_eq!(e.raw(), "old");
    e.modal = None;
    assert!(!e.request_quit());
    assert!(e.submit_modal(g));
    e.request_file(FileAction::Save);
    e.field().unwrap().insert(&path.to_string_lossy());
    assert!(!e.submit_modal(g));
    assert!(matches!(
        e.modal,
        Some(Modal::File {
            confirmed: true,
            ..
        })
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "preserve");
    assert!(!e.submit_modal(g));
    assert!(e.modal.is_none());
    assert!(!e.dirty);
    assert!(fs::read_to_string(&path).unwrap().contains("old"));
    e.set_cell(cell("A1"), "newer").unwrap();
    e.request_file(FileAction::Open);
    e.field().unwrap().insert(&path.to_string_lossy());
    e.submit_modal(g);
    assert!(matches!(
        e.modal,
        Some(Modal::File {
            confirmed: true,
            ..
        })
    ));
    assert_eq!(e.raw(), "newer");
    e.submit_modal(g);
    assert_eq!(e.raw(), "old");
    assert!(!e.dirty);
    e.request_new();
    assert!(e.sheet().is_empty());
    assert!(e.request_quit());
}

#[test]
fn boundary_cache_history_and_noop_paths() {
    let mut e = Editor::example();
    let g = Grid::new(1000., 700.);
    assert_eq!(e.cached_value(cell("D6")).to_string(), "2730");
    assert!(e.commit_edit());
    e.set_cell(cell("A1"), "Project").unwrap();
    assert!(!e.dirty);
    e.undo(g);
    assert_eq!(e.status, "Nothing to undo");
    for n in 0..130 {
        e.set_cell(cell("A1"), &n.to_string()).unwrap();
    }
    for _ in 0..128 {
        e.undo(g);
    }
    assert_eq!(e.sheet().input(cell("A1").address()), "1");
    e.undo(g);
    assert_eq!(e.status, "Nothing to undo");
    for _ in 0..128 {
        e.redo(g);
    }
    assert_eq!(e.raw(), "129");
    for row in 0..16_390 {
        e.cached_value(Position { row, col: 7 });
    }
    assert_eq!(e.cached_value(cell("D6")).to_string(), "2730");
    e.start_edit(false);
    e.editing.as_mut().unwrap().text = "x".repeat(MAX_TEXT + 1);
    assert!(!e.commit_edit());
    assert!(e.editing.is_some());
    assert_eq!(e.raw(), "129");
    e.cancel_edit();
    let mut clean = Editor::default();
    clean.start_edit(false);
    assert!(!clean.request_quit());
    assert!(clean.field().is_none());
    assert!(clean.submit_modal(g));
    assert!(!clean.submit_modal(g));
    e.request_new();
    assert!(matches!(e.modal, Some(Modal::ConfirmNew)));
    assert!(!e.submit_modal(g));
    assert!(e.sheet().is_empty());
    let g = Grid::new(650., 410.);
    assert!(
        g.hit(Position::default(), g.width + 1., TOP + HEADER_H + 2.)
            .is_none()
    );
    assert!(
        g.hit(Position::default(), LEFT + 2., g.height - 1.)
            .is_none()
    );
    assert!(
        g.hit(
            Position::default(),
            LEFT + g.cols as f32 * CELL_W + 1.,
            TOP + HEADER_H + 2.
        )
        .is_none()
    );
    assert!(
        g.hit(
            Position::default(),
            LEFT + 2.,
            TOP + HEADER_H + g.rows as f32 * CELL_H + 1.
        )
        .is_none()
    );
    assert!(
        Position::from_offset(
            Position {
                row: u32::MAX,
                col: 0
            },
            1,
            0
        )
        .is_none()
    );
    assert!(
        Position::from_offset(
            Position {
                row: 0,
                col: u32::MAX
            },
            0,
            1
        )
        .is_none()
    );
    let mut f = TextField::new("", 32, false);
    f.insert("line\n\tend");
    assert_eq!(f.text, "line\n\tend");
}

#[test]
fn invalid_file_paths_limits_and_modals_preserve_original_sheet() {
    let scratch = Scratch::new();
    let g = Grid::new(1000., 700.);
    let file = scratch.0.join("fixture.json");
    let oversized = scratch.0.join("huge.txt");
    let mut e = Editor::default();
    e.set_cell(cell("A1"), "hello").unwrap();
    e.request_file(FileAction::Save);
    e.field().unwrap().insert("");
    e.submit_modal(g);
    assert!(matches!(
        e.modal,
        Some(Modal::File {
            confirmed: false,
            ..
        })
    ));
    assert_eq!(e.status, "Enter a local file path");
    e.field().unwrap().all = true;
    e.field().unwrap().insert(&file.to_string_lossy());
    e.submit_modal(g);
    assert!(e.modal.is_none());
    assert!(!e.dirty);
    e.set_cell(cell("A1"), "new").unwrap();
    e.request_file(FileAction::Save);
    assert!(!e.dirty);
    assert!(e.status.starts_with("Saved "));
    // A missing parent directory cannot stage a file or dirty a saved workbook.
    assert!(
        e.save_path(
            &scratch.0.join("missing").join("file.json"),
            FileAction::Save,
            false
        )
        .is_err()
    );
    assert!(e.save_path(&file, FileAction::Open, false).is_err());
    assert!(e.load_path(&file, FileAction::ExportCsv).is_err());
    assert!(
        e.load_path(&scratch.0.join("missing"), FileAction::Open)
            .is_err()
    );
    fs::write(
        &oversized,
        vec![b'x'; cellweave_workbook::MAX_WORKBOOK_BYTES + 1],
    )
    .unwrap();
    assert!(e.load_path(&oversized, FileAction::Open).is_err());
    assert_eq!(e.raw(), "new");
    assert!(e.load_path(&scratch.0, FileAction::Open).is_err());
    e.request_file(FileAction::ImportCsv);
    assert_eq!(FileAction::ImportCsv.default_name(), "sheet.csv");
    assert_eq!(FileAction::ImportCsv.title(), "Import CSV");
    assert_eq!(FileAction::ExportCsv.title(), "Export CSV");
    e.field()
        .unwrap()
        .insert(&scratch.0.join("missing.csv").to_string_lossy());
    e.submit_modal(g);
    assert!(e.modal.is_some());
    assert!(e.status.starts_with("Could not open"));
    e.modal = None;
    e.set_cell(cell("XFD1048576"), "far").unwrap();
    assert!(e.save_path(&file, FileAction::ExportCsv, true).is_err());
    assert_eq!(e.raw(), "new");
}

#[test]
fn multi_sheet_workbook_history_and_reopen() {
    let mut e = Editor::default();
    let grid = Grid::new(900., 600.);
    let root = e.active;
    e.request_sheet_name(false);
    e.field().unwrap().insert("Sales data");
    e.submit_modal(grid);
    let data = e.active;
    assert_ne!(root, data);
    assert_eq!(e.sheet_name(), "Sales data");
    e.set_cell(cell("A1"), "6").unwrap();
    e.step_sheet(-1);
    assert_eq!(e.active, root);
    e.set_cell(cell("B1"), "='Sales data'!A1*4").unwrap();
    assert_eq!(e.cached_value(cell("B1")).to_string(), "24");
    e.step_sheet(1);
    e.set_cell(cell("A1"), "7").unwrap();
    e.step_sheet(-1);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "28");
    e.undo(grid);
    assert_eq!(e.active, data);
    assert_eq!(e.raw(), "6");
    e.redo(grid);
    assert_eq!(e.raw(), "7");
    e.request_sheet_name(true);
    e.field().unwrap().insert("New data");
    e.submit_modal(grid);
    assert_eq!(e.sheet_name(), "New data");
    e.move_sheet(-1);
    assert_eq!(e.sheet_index(), 0);
    e.step_sheet(1);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "28");
    let scratch = Scratch::new();
    let path = scratch.0.join("multi.json");
    e.save_path(&path, FileAction::Save, false).unwrap();
    let mut next = Editor::default();
    next.load_path(&path, FileAction::Open).unwrap();
    assert_eq!(next.active, data);
    next.step_sheet(1);
    assert_eq!(next.cached_value(cell("B1")).to_string(), "28");
    next.step_sheet(-1);
    next.request_delete_sheet();
    next.submit_modal(grid);
    assert_eq!(next.cached_value(cell("B1")).to_string(), "#REF!");
    next.undo(grid);
    assert_eq!(next.cached_value(cell("B1")).to_string(), "28");
}

#[test]
fn worksheet_ui_rejects_invalid_actions() {
    let mut e = Editor::default();
    let g = Grid::new(700., 500.);
    assert!(!e.select_sheet(99));
    e.step_sheet(1);
    e.request_delete_sheet();
    assert!(e.modal.is_none());
    e.move_sheet(1);
    assert!(e.status.contains("limit"));
    e.request_sheet_name(false);
    e.field().unwrap().insert("Sheet1");
    e.submit_modal(g);
    assert!(e.modal.is_some());
    assert!(e.status.contains("already exists"));
    e.field().unwrap().all = true;
    e.field().unwrap().insert("Sheet2");
    e.submit_modal(g);
    assert_eq!(e.sheet_name(), "Sheet2");
    e.request_sheet_name(true);
    e.field().unwrap().insert("Sheet1");
    e.submit_modal(g);
    assert!(e.modal.is_some());
    assert!(e.status.contains("already exists"));
}

#[test]
fn xlsx_file_actions_keep_formulas_styles_and_unsaved_data_safe() {
    let scratch = Scratch::new();
    let path = scratch.0.join("book.xlsx");
    let mut e = Editor::default();
    e.set_cell(cell("A1"), "7").unwrap();
    e.book
        .format_range(e.active, cell("A1").address(), cell("A1").address(), 6, 2)
        .unwrap();
    assert_eq!(FileAction::ImportXlsx.title(), "Import XLSX");
    assert_eq!(FileAction::ExportXlsx.title(), "Export XLSX");
    assert_eq!(FileAction::ImportXlsx.default_name(), "workbook.xlsx");
    assert_eq!(FileAction::ExportXlsx.default_name(), "workbook.xlsx");
    e.save_path(&path, FileAction::ExportXlsx, false).unwrap();
    assert!(e.save_path(&path, FileAction::ExportXlsx, false).is_err());
    assert!(e.dirty);
    let mut next = Editor::default();
    next.set_cell(cell("A1"), "old").unwrap();
    next.request_file(FileAction::ImportXlsx);
    next.field().unwrap().insert(path.to_str().unwrap());
    assert!(!next.submit_modal(Grid::new(800., 600.)));
    assert_eq!(next.raw(), "old");
    assert!(!next.submit_modal(Grid::new(800., 600.)));
    assert_eq!(next.raw(), "7");
    assert_eq!(next.sheet().style(cell("A1").address()).words()[6], 2);
    assert!(next.dirty);
    assert!(next.path.is_none());
    let broken = scratch.0.join("broken.xlsx");
    fs::write(&broken, b"bad").unwrap();
    assert!(next.load_path(&broken, FileAction::ImportXlsx).is_err());
    assert_eq!(next.raw(), "7");
}

#[test]
fn range_clipboard_snapshot_and_cut_are_atomic() {
    use cellweave_core::{Address, Axis, CellRange};
    let g = Grid::new(800., 600.);
    let mut e = Editor::default();
    e.paste_selection(g);
    assert_eq!(e.status, "Clipboard is empty");
    e.set_cell(cell("A1"), "2").unwrap();
    e.set_cell(cell("B1"), "=A1*3").unwrap();
    e.select(cell("A1"), g);
    e.extend_by(0, 1, g);
    assert_eq!(e.selection().area(), 2);
    e.format_selection(8, 1);
    e.copy_selection(false);
    e.set_cell(cell("A1"), "8").unwrap();
    e.select(cell("A3"), g);
    e.paste_selection(g);
    assert_eq!(e.book.input(e.active, cell("A3").address()), "2");
    assert_eq!(e.book.input(e.active, cell("B3").address()), "=A3*3");
    assert_eq!(e.sheet().style(cell("B3").address()).words()[0], 1);
    e.select(cell("XFD1048576"), g);
    e.paste_selection(g);
    assert!(!e.status.eq("Pasted range"));
    e.select(cell("A4"), g);
    e.paste_selection(g);
    assert_eq!(e.cached_value(cell("B4")).to_string(), "6");
    e.undo(g);
    assert_eq!(e.sheet().input(cell("A4").address()), "");
    e.select(cell("A1"), g);
    e.extend(cell("B1"), g);
    e.copy_selection(true);
    e.set_cell(cell("A1"), "9").unwrap();
    e.select(cell("A5"), g);
    e.paste_selection(g);
    assert!(e.status.contains("source changed"));
    e.select(cell("A1"), g);
    e.extend(cell("B1"), g);
    e.copy_selection(true);
    let data = e.book.add_sheet("Data").unwrap();
    e.select_sheet(data);
    e.paste_selection(g);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "27");
    assert_eq!(e.book.input(1, cell("A1").address()), "");
    e.paste_selection(g);
    assert_eq!(e.status, "Clipboard is empty");
    e.clear_selection();
    assert_eq!(e.raw(), "");
    e.undo(g);
    assert_eq!(e.cached_value(cell("B1")).to_string(), "27");
    e.select(cell("A1"), g);
    e.edit_selection_axis(Axis::Row, true);
    assert_eq!(e.cached_value(cell("B2")).to_string(), "27");
    e.edit_selection_axis(Axis::Column, false);
    assert_eq!(e.book.input(data, cell("A2").address()), "=#REF!*3");
    // Full merged ranges are selected even when the user clicks a covered cell.
    let r = CellRange::new(Address::parse("C5").unwrap(), Address::parse("D6").unwrap());
    e.book.merge(data, r).unwrap();
    e.select(cell("D6"), g);
    assert_eq!(e.selected, cell("C5"));
    assert_eq!(e.selection(), r);
    e.navigate(0, 1, g);
    assert_eq!(e.selected, cell("E5"));
    e.select(cell("C5"), g);
    e.extend_by(1, 0, g);
    assert_eq!(e.selected, cell("C7"));
    e.select(cell("C5"), g);
    e.copy_selection(false);
    e.select(cell("F8"), g);
    e.paste_selection(g);
    assert_eq!(
        e.sheet()
            .merged_range(cell("G9").address())
            .unwrap()
            .first(),
        cell("F8").address()
    );
}

#[test]
fn fill_style_geometry_and_filtered_hit_testing() {
    use cellweave_core::{Axis, CellRange, FilterRule};
    let g = Grid::new(800., 600.);
    let mut e = Editor::default();
    e.set_cell(cell("A1"), "2").unwrap();
    e.set_cell(cell("B1"), "=A1*2").unwrap();
    e.select(cell("A1"), g);
    e.extend(cell("B3"), g);
    e.format_selection(8, 8);
    e.fill_direction(Axis::Row, g);
    assert_eq!(e.cached_value(cell("B3")).to_string(), "4");
    assert_eq!(e.sheet().style(cell("B3").address()).words()[0], 8);
    e.select(cell("A3"), g);
    e.extend(cell("D3"), g);
    e.fill_direction(Axis::Column, g);
    assert_eq!(e.cached_value(cell("D3")).to_string(), "2");
    e.resize_selected_column(0, 200);
    assert_eq!(e.sheet().column_width(0), 200);
    e.resize_selected_column(0, 1);
    assert_ne!(e.status, "Resized column");
    e.format_selection(200, 0);
    assert_ne!(e.status, "Formatted range");
    e.book.freeze(e.active, 1, 1).unwrap();
    let table = CellRange::new(cell("A1").address(), cell("D3").address());
    e.book
        .filter(
            e.active,
            Some(FilterRule::new(table, 1, "not present".into()).unwrap()),
        )
        .unwrap();
    e.scroll(0, 1, g);
    let l = e.layout(g);
    assert!(l.columns[0].frozen);
    assert_eq!(l.columns[0].size, 200.);
    assert!(l.rows[0].frozen);
    assert!(l.rows[0].size > CELL_H);
    assert!(l.rows.iter().all(|s| s.index != 1 && s.index != 2));
    assert_eq!(l.hit(LEFT + 5., TOP + HEADER_H + 5.), Some(cell("A1")));
    assert!(l.hit(0., 0.).is_none());
    assert!(l.hit(LEFT + 5., 0.).is_none());
    assert!(l.cell_rect(cell("B2")).is_none());
    assert!(l.cell_rect(Position { row: ROWS, col: 0 }).is_none());
    assert!(
        l.rect(CellRange::new(
            cell("XFD1").address(),
            cell("XFD2").address()
        ))
        .is_none()
    );
    // Clip an oversized frozen column on a narrow viewport without losing scrolling.
    e.resize_selected_column(0, 800);
    let l = e.layout(Grid::new(300., 400.));
    assert!(!l.columns[0].frozen);
    e.select(cell("B4"), g);
    assert_eq!(e.origin.col, 1);
    e.select(cell("A10"), g);
    let source = CellRange::new(cell("A10").address(), cell("A10").address());
    e.fill(
        source,
        CellRange::new(cell("B10").address(), cell("B11").address()),
        g,
    );
    assert!(e.status.contains("Fill exceeds"));
    e.book.unmerge(e.active, table).unwrap();
    e.book
        .merge(
            e.active,
            CellRange::new(cell("B10").address(), cell("C10").address()),
        )
        .unwrap();
    e.fill(
        source,
        CellRange::new(cell("A10").address(), cell("D10").address()),
        g,
    );
    assert!(e.status.contains("Fill exceeds"));
    e.book
        .unmerge(
            e.active,
            CellRange::new(cell("B10").address(), cell("C10").address()),
        )
        .unwrap();
    e.set_cell(cell("A10"), &"x".repeat(16000)).unwrap();
    e.fill(
        source,
        CellRange::new(cell("A10").address(), cell("A300").address()),
        g,
    );
    assert!(e.status.contains("byte limit"));
    e.set_cell(cell("A10"), "good").unwrap();
    e.book
        .add_validation(
            e.active,
            cellweave_core::ValidationRule::new(
                CellRange::new(cell("A11").address(), cell("A11").address()),
                vec!["other".into()],
            )
            .unwrap(),
        )
        .unwrap();
    e.fill(
        source,
        CellRange::new(cell("A10").address(), cell("A11").address()),
        g,
    );
    assert_ne!(e.status, "Filled range");
}

#[test]
fn visible_layout_limits_and_large_variable_cells() {
    use cellweave_core::{CellRange, CellStyle, Sheet};
    use cellweave_desktop::Layout;
    use std::collections::BTreeSet;
    let mut sheet = Sheet::default();
    sheet.set_frozen(2, 2).unwrap();
    let huge = Layout::new(
        Grid::new(100000., 100000.),
        &sheet,
        Position::default(),
        &BTreeSet::from([0, 3]),
    );
    assert_eq!(huge.rows.len(), 128);
    assert_eq!(huge.columns.len(), 64);
    assert_eq!(
        huge.cell_rect(cell("A2")).unwrap(),
        (LEFT, TOP + HEADER_H, CELL_W, CELL_H)
    );
    assert!(!huge.rows.iter().any(|s| s.index == 0 || s.index == 3));
    sheet.set_column_width(0, 800).unwrap();
    let narrow = Layout::new(
        Grid::new(200., 250.),
        &sheet,
        Position::default(),
        &BTreeSet::new(),
    );
    assert_eq!(narrow.columns.len(), 1);
    assert!(!narrow.columns[0].frozen);
    assert_eq!(narrow.columns[0].size, 140.);
    let mut e = Editor::default();
    let g = Grid::new(420., 350.);
    e.resize_selected_column(0, 800);
    e.select(cell("B1"), g);
    assert_eq!(e.origin.col, 1);
    let style = CellStyle::from_words([8, 0, 32, 0, 0x1000000, 0, 0]).unwrap();
    let mut sheet = Sheet::default();
    sheet.set_style(cell("A1").address(), style).unwrap();
    e.book.replace_sheet(e.active, sheet).unwrap();
    e.select(cell("A2"), g);
    assert_eq!(e.origin.row, 1);
    e.fill(
        CellRange::new(cell("A1").address(), cell("A1").address()),
        CellRange::new(cell("A1").address(), cell("XFD100").address()),
        g,
    );
    assert!(e.status.contains("Fill exceeds"));
    let zero = Layout::new(
        Grid::new(30., 30.),
        e.sheet(),
        Position::default(),
        &BTreeSet::new(),
    );
    assert!(zero.rows.is_empty() && zero.columns.is_empty());
}

#[test]
fn worksheet_tools_cover_formatting_data_and_chart_commands() {
    let mut e = Editor::default();
    let g = Grid::new(900., 650.);
    e.open_tools("nonsense");
    assert!(matches!(e.modal, Some(Modal::Tools(_))));
    assert!(!e.submit_modal(g));
    assert!(e.status.contains("Unknown"));
    e.field().unwrap().all = true;
    e.field().unwrap().insert("width 180");
    assert!(!e.submit_modal(g));
    assert!(e.modal.is_none());
    assert_eq!(e.sheet().column_width(0), 180);
    for c in ["A1", "B1", "A2", "B2", "A3", "B3"] {
        e.set_cell(
            cell(c),
            match c {
                "A1" => "Category",
                "B1" => "Value",
                "A2" => "2",
                "B2" => "10",
                "A3" => "1",
                _ => "20",
            },
        )
        .unwrap();
    }
    e.select(cell("A2"), g);
    e.extend(cell("B3"), g);
    for cmd in [
        "bold",
        "bold",
        "italic",
        "underline",
        "wrap",
        "border",
        "font serif",
        "font mono",
        "size 18",
        "fg 233445",
        "bg fffff0",
        "align center",
        "number currency",
        "plain",
        "sort asc",
        "sort desc",
        "sort-keys A asc, B desc",
        "dedupe A,B",
        "condition gt 10 | ff0000",
        "clear-conditions",
    ] {
        e.apply_tool(cmd, g)
            .unwrap_or_else(|err| panic!("{cmd}: {err}"));
    }
    e.select(cell("A1"), g);
    e.extend(cell("B3"), g);
    for cmd in [
        "filter 2",
        "filter-all A eq 2 | B ge 1",
        "unfilter",
        "chart column Comparison",
        "chart bar Other",
        "chart-edit 1 line Revenue",
        "chart-remove 2",
        "chart-edit 1 scatter Plot",
        "chart-edit 1 pie Share",
    ] {
        e.apply_tool(cmd, g)
            .unwrap_or_else(|err| panic!("{cmd}: {err}"));
    }
    assert_eq!(e.sheet().charts().next().unwrap().kind(), 3);
    assert_eq!(
        e.book.chart_data(e.active, 0).unwrap().series[0]
            .values
            .len(),
        2
    );
    e.select(cell("B2"), g);
    e.apply_tool("freeze", g).unwrap();
    assert_eq!(e.sheet().frozen(), (1, 1));
    e.apply_tool("unfreeze", g).unwrap();
    e.select(cell("D1"), g);
    e.extend(cell("E1"), g);
    e.apply_tool("merge", g).unwrap();
    e.apply_tool("unmerge", g).unwrap();
    e.select(cell("D2"), g);
    e.extend(cell("D3"), g);
    e.apply_tool("list Yes | No", g).unwrap();
    e.apply_tool("choose Yes", g).unwrap();
    assert!(e.apply_tool("choose invalid", g).is_err());
    e.apply_tool("clear-list", g).unwrap();
    e.apply_tool("find Category", g).unwrap();
    assert_eq!(e.selected, cell("A1"));
    e.apply_tool("replace Category | Label", g).unwrap();
    assert_eq!(e.raw(), "Label");
    for cmd in ["insert-row", "delete-row", "insert-col", "delete-col"] {
        e.apply_tool(cmd, g).unwrap();
    }
    for bad in [
        "unknown",
        "width x",
        "width 0",
        "fg no",
        "font unknown",
        "sort sideways",
        "filter no",
        "condition",
        "condition gt 1",
        "condition unknown 1 | ffffff",
        "condition gt NaN | ffffff",
        "condition gt 1 | ffffffff",
        "list ",
        "find no-such-cell",
        "replace no-pipe",
        "chart-edit",
        "chart-remove 0",
        "chart-edit 0 column Bad",
        "chart column",
        "chart-remove 99",
    ] {
        assert!(e.apply_tool(bad, g).is_err(), "{bad}");
    }
}

#[test]
fn native_chart_preview_navigation_is_bounded() {
    let mut e = Editor::default();
    let g = Grid::new(800., 600.);
    e.open_charts();
    assert!(e.modal.is_none());
    assert!(e.status.contains("No charts"));
    e.select(cell("A1"), g);
    e.extend(cell("B3"), g);
    e.apply_tool("chart line One", g).unwrap();
    e.apply_tool("chart pie Two", g).unwrap();
    e.open_charts();
    assert!(matches!(e.modal, Some(Modal::ChartPreview(0))));
    assert!(!e.submit_modal(g));
    assert!(matches!(e.modal, Some(Modal::ChartPreview(1))));
    assert!(!e.submit_modal(g));
    assert!(matches!(e.modal, Some(Modal::ChartPreview(0))));
    e.apply_tool("chart-remove 1", g).unwrap();
    e.apply_tool("chart-remove 1", g).unwrap();
    assert!(!e.submit_modal(g));
    assert!(e.modal.is_none());
}

#[test]
fn native_filter_pauses_visibly_instead_of_showing_wrong_rows() {
    let mut e = Editor::default();
    let g = Grid::new(800., 600.);
    e.set_cell(cell("A1"), "group").unwrap();
    e.set_cell(cell("A2"), "Yes").unwrap();
    e.set_cell(cell("A3"), "No").unwrap();
    e.select(cell("A1"), g);
    e.extend(cell("A3"), g);
    e.apply_tool("filter Yes", g).unwrap();
    assert!(!e.layout(g).filter_paused);
    e.set_cell(cell("A2"), "=SUM(A1:XFD1048576)").unwrap();
    assert!(e.layout(g).filter_paused);
    assert!(e.layout(g).rows.iter().any(|s| s.index == 2));
}

#[test]
fn native_advanced_data_commands_validate_and_split() {
    let mut e = Editor::default();
    let g = Grid::new(800., 600.);
    for (c, v) in [
        ("A1", "region"),
        ("B1", "sales"),
        ("A2", "West"),
        ("B2", "10"),
        ("A3", "East"),
        ("B3", "20"),
        ("D1", "a,b"),
        ("D2", "x y"),
        ("D3", "x\ty"),
    ] {
        e.set_cell(cell(c), v).unwrap();
    }
    e.select(cell("A2"), g);
    e.extend(cell("B3"), g);
    e.apply_tool("sort-keys A asc,B desc", g).unwrap();
    assert_eq!(e.sheet().input(cell("B2").address()), "20");
    for cmd in [
        "sort-keys A",
        "sort-keys ? asc",
        "sort-keys A sideways",
        "dedupe Z",
        "filter-all",
        "filter-all A",
        "filter-all A unknown hi",
        "filter-all A gt not-number",
        "split",
        "split abc",
        "split ,",
    ] {
        assert!(e.apply_tool(cmd, g).is_err(), "{cmd}");
    }
    e.select(cell("A1"), g);
    e.extend(cell("B3"), g);
    e.apply_tool("filter-all A eq East | B ge 10", g).unwrap();
    e.apply_tool("unfilter", g).unwrap();
    for (address, cmd) in [
        ("D1", "split ,"),
        ("D2", "split space"),
        ("D3", "split tab"),
    ] {
        e.select(cell(address), g);
        e.apply_tool(cmd, g).unwrap();
    }
    assert_eq!(e.sheet().input(cell("E1").address()), "b");
    assert_eq!(e.sheet().input(cell("E2").address()), "y");
    assert_eq!(e.sheet().input(cell("E3").address()), "y");
}

#[test]
fn native_print_layout_commands_use_shared_state() {
    let mut e = Editor::default();
    let g = Grid::new(800., 600.);
    e.select(cell("A1"), g);
    e.extend(cell("C10"), g);
    e.apply_tool("print-area", g).unwrap();
    e.apply_tool("print-paper a4 landscape", g).unwrap();
    e.apply_tool("print-margin 500 250 500 250", g).unwrap();
    e.select(cell("B5"), g);
    e.apply_tool("print-break-row", g).unwrap();
    e.apply_tool("print-break-col", g).unwrap();
    e.apply_tool("print-plan", g).unwrap();
    assert!(e.status.contains("4 page(s)"));
    e.apply_tool("print-break-row", g).unwrap();
    e.apply_tool("print-break-col", g).unwrap();
    e.apply_tool("print-area clear", g).unwrap();
    assert!(e.sheet().print_settings().unwrap().area.is_none());
    e.apply_tool("print-reset", g).unwrap();
    assert!(e.sheet().print_settings().is_none());
    for bad in [
        "print-paper a4",
        "print-paper tabloid portrait",
        "print-paper a4 rotated",
        "print-margin 1 2 3",
        "print-margin a 2 3 4",
        "print-margin 4000 500 500 500",
    ] {
        assert!(e.apply_tool(bad, g).is_err(), "{bad}");
    }
}

#[test]
fn native_axis_commands_render_visible_layout_and_skip_hidden_axes() {
    use cellweave_core::Axis;
    let g = Grid::new(1000., 720.);
    let mut e = Editor::default();
    e.select(cell("A2"), g);
    e.apply_tool("height 24", g).unwrap();
    assert_eq!(
        e.layout(g).rows.iter().find(|s| s.index == 1).unwrap().size,
        24.
    );
    e.apply_tool("auto-height", g).unwrap();
    e.select(cell("B2"), g);
    e.extend(cell("C3"), g);
    for command in ["group-rows", "collapse-rows", "group-cols", "collapse-cols"] {
        e.apply_tool(command, g).unwrap();
    }
    assert!(
        !e.layout(g)
            .columns
            .iter()
            .any(|s| s.index == 1 || s.index == 2)
    );
    assert!(
        !e.layout(g)
            .rows
            .iter()
            .any(|s| s.index == 1 || s.index == 2)
    );
    e.select(cell("A1"), g);
    e.navigate(0, 1, g);
    assert_eq!(e.selected, cell("D1"));
    e.navigate(1, 0, g);
    assert_eq!(e.selected, cell("D4"));
    e.select(cell("B2"), g);
    e.extend(cell("C3"), g);
    for command in [
        "group-rows",
        "group-cols",
        "ungroup-rows",
        "ungroup-cols",
        "hide-rows",
        "hide-cols",
    ] {
        e.apply_tool(command, g).unwrap();
    }
    e.select(cell("D4"), g);
    e.apply_tool("freeze", g).unwrap();
    assert!(
        !e.layout(g)
            .columns
            .iter()
            .any(|s| s.index == 1 || s.index == 2)
    );
    e.select(cell("B2"), g);
    e.extend(cell("C3"), g);
    e.apply_tool("show-rows", g).unwrap();
    e.apply_tool("show-cols", g).unwrap();
    assert!(e.sheet().hidden_axes(Axis::Row).is_empty());
    assert!(e.sheet().hidden_axes(Axis::Column).is_empty());
    assert!(e.apply_tool("height bad", g).is_err());
    e.select(cell("XFD1048576"), g);
    e.apply_tool("hide-rows", g).unwrap();
    e.apply_tool("hide-cols", g).unwrap();
    e.select(cell("XFC1048575"), g);
    e.navigate(1, 0, g);
    e.navigate(0, 1, g);
    assert_eq!(e.selected, cell("XFC1048575"));
}

#[test]
fn native_numeric_validation_command() {
    let g = Grid::new(800., 600.);
    let mut e = Editor::default();
    for bad in [
        "validate-number",
        "validate-number wrong 0 1",
        "validate-number whole",
        "validate-number whole 0",
        "validate-number whole x 1",
        "validate-number whole 0 2 extra",
        "validate-number whole 3 1",
    ] {
        assert!(e.apply_tool(bad, g).is_err(), "{bad}");
    }
    e.apply_tool("validate-number decimal 0.5 2.5", g).unwrap();
    assert!(e.book.set(e.active, cell("A1").address(), "3").is_err());
    assert!(e.book.set(e.active, cell("A1").address(), "1.5").is_ok());
    e.apply_tool("clear-list", g).unwrap();
}

#[test]
fn native_rich_condition_commands() {
    let g = Grid::new(800., 600.);
    let mut e = Editor::default();
    e.book.set(e.active, cell("A1").address(), "50").unwrap();
    for bad in [
        "contains",
        "contains badz | text",
        "contains ff0000 |",
        "duplicates badz",
        "scale 0 100",
        "scale x 100 0 ffffff",
        "scale 0 x 0 ffffff",
        "scale 0 100 badz ffffff",
        "scale 0 100 0 badz",
        "bar 0 100",
        "bar x 100 ffffff",
        "bar 0 x ffffff",
        "bar 0 100 badz",
        "bar 100 0 ffffff",
    ] {
        assert!(e.apply_tool(bad, g).is_err(), "{bad}");
    }
    for cmd in [
        "contains ff0000 | West",
        "duplicates ffdd00",
        "scale 0 100 000000 ffffff",
        "bar 0 100 008866",
    ] {
        e.apply_tool(cmd, g).unwrap();
    }
    assert_eq!(
        e.book.display_style(e.active, cell("A1").address()).words()[4],
        0x808080
    );
    assert_eq!(
        e.book.data_bar(e.active, cell("A1").address()),
        Some((0x008866, 500))
    );
}

#[test]
fn native_table_workflow_commands() {
    let g = Grid::new(800., 600.);
    let mut e = Editor::default();
    let id = e.active;
    for (a, v) in [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("A2", "West"),
        ("B2", "30"),
        ("A3", "East"),
        ("B3", "10"),
    ] {
        e.book.set(id, cell(a).address(), v).unwrap();
    }
    e.book
        .define_table(
            "Orders",
            id,
            cellweave_core::CellRange::new(cell("A1").address(), cell("B3").address()),
        )
        .unwrap();
    for bad in [
        "table-sort",
        "table-sort Orders | A",
        "table-sort Orders | ? asc",
        "table-sort Orders | A sideways",
        "table-filter",
        "table-filter Orders | ?",
        "table-filter Orders | A",
        "table-filter Orders | A nope West",
    ] {
        assert!(e.apply_tool(bad, g).is_err(), "{bad}");
    }
    e.apply_tool("table-sort Orders | B asc", g).unwrap();
    assert_eq!(e.book.input(id, cell("B2").address()), "10");
    e.apply_tool("table-sort Orders | B desc", g).unwrap();
    assert_eq!(e.book.input(id, cell("B2").address()), "30");
    e.apply_tool("table-filter Orders | A eq West", g).unwrap();
    assert_eq!(e.book.hidden_rows(id).unwrap(), vec![2]);
    e.apply_tool("table-unfilter Orders", g).unwrap();
    assert!(e.book.hidden_rows(id).unwrap().is_empty());
}

#[test]
fn native_editor_can_create_and_edit_stacked_charts() {
    let mut editor = Editor::default();
    let grid = Grid::new(900., 700.);
    for (address, raw) in [
        ("A1", "Month"),
        ("B1", "Income"),
        ("C1", "Expense"),
        ("A2", "Jan"),
        ("B2", "10"),
        ("C2", "-4"),
    ] {
        editor.set_cell(cell(address), raw).unwrap();
    }
    editor.select(cell("A1"), grid);
    editor.extend(cell("B2"), grid);
    assert!(
        editor
            .apply_tool("chart stacked-column One series", grid)
            .is_err()
    );
    editor.extend(cell("C2"), grid);
    editor
        .apply_tool("chart stacked-column Budget", grid)
        .unwrap();
    assert_eq!(editor.sheet().charts().next().unwrap().kind(), 6);
    let stack = editor
        .book
        .chart_data(editor.active, 0)
        .unwrap()
        .stacked()
        .unwrap();
    assert_eq!(
        stack.segments,
        vec![vec![Some((0., 1.))], vec![Some((0., -0.4))]]
    );
    editor
        .apply_tool("chart-edit 1 stacked-bar Budget", grid)
        .unwrap();
    assert_eq!(editor.sheet().charts().next().unwrap().kind(), 7);
    editor.undo(grid);
    assert_eq!(editor.sheet().charts().next().unwrap().kind(), 6);
}

#[test]
fn professional_format_and_workbook_search_commands() {
    let mut e = Editor::default();
    let g = Grid::new(900., 650.);
    let first = e.active;
    e.set_cell(cell("A1"), "Cat").unwrap();
    let second = e.book.add_sheet("Other").unwrap();
    assert!(e.select_sheet(second));
    e.set_cell(cell("B2"), "cathedral").unwrap();
    e.set_cell(cell("C3"), "-1234.5").unwrap();
    e.select(cell("C3"), g);
    e.apply_tool("number accounting", g).unwrap();
    assert_eq!(e.sheet().style(cell("C3").address()).words()[6], 5);
    e.apply_tool("number 23", g).unwrap();
    assert_eq!(e.sheet().style(cell("C3").address()).words()[6], 23);
    assert!(e.apply_tool("number 99", g).is_err());
    assert!(e.apply_tool("number invalid", g).is_err());
    assert!(e.select_sheet(first));
    e.apply_tool("find-book cat", g).unwrap();
    assert_eq!(e.active, second);
    assert_eq!(e.selected, cell("B2"));
    assert!(e.apply_tool("find-book nope", g).is_err());
    e.apply_tool("replace-book cat | dog", g).unwrap();
    assert_eq!(e.raw(), "doghedral");
    assert!(e.select_sheet(first));
    assert_eq!(e.raw(), "dog");
    assert!(e.apply_tool("replace-book no-pipe", g).is_err());
}

#[test]
fn note_links_and_protection_are_shared_editor_commands() {
    let mut e = Editor::default();
    let g = Grid::new(900., 650.);
    e.select(cell("A1"), g);
    e.apply_tool("note Explanation", g).unwrap();
    e.apply_tool("link #B2", g).unwrap();
    e.apply_tool("inspect-note", g).unwrap();
    assert!(e.status.contains("Explanation"));
    assert!(e.status.contains("#B2"));
    assert!(e.apply_tool("link javascript:bad", g).is_err());
    e.apply_tool("protect", g).unwrap();
    assert!(e.sheet().protected());
    assert!(e.set_cell(cell("A1"), "bad").is_err());
    assert!(e.apply_tool("note changed", g).is_err());
    e.apply_tool("unprotect", g).unwrap();
    e.apply_tool("note", g).unwrap();
    assert_eq!(
        e.sheet().annotation(cell("A1").address()).unwrap().note(),
        ""
    );
    e.apply_tool("link", g).unwrap();
    assert!(e.sheet().annotation(cell("A1").address()).is_none());
}
