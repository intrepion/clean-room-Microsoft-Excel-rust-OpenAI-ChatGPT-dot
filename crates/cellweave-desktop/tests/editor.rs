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
