//! Native editor model. Calculations and interchange remain in the shared crates.
use cellweave_core::{Address, Axis, COLS, CellRange, ROWS, Sheet, SheetId, Value, Workbook};
mod layout;
mod tools;
use cellweave_workbook::{MAX_WORKBOOK_BYTES, decode_workbook, encode_workbook};
pub use layout::{Layout, Slot};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const LEFT: f32 = 60.;
pub const TOP: f32 = 224.;
pub const CELL_W: f32 = 120.;
pub const CELL_H: f32 = 30.;
pub const HEADER_H: f32 = 28.;
pub const STATUS_H: f32 = 34.;
pub const MAX_TEXT: usize = 16_384;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub row: u32,
    pub col: u32,
}
impl Position {
    pub fn address(self) -> Address {
        Address::new(self.row, self.col).expect("bounded position")
    }
    pub fn parse(text: &str) -> Option<Self> {
        let canonical = Address::parse(text.trim())?.to_string();
        let split = canonical.find(|c: char| c.is_ascii_digit())?;
        let col = canonical[..split]
            .bytes()
            .fold(0_u32, |v, b| v * 26 + u32::from(b - b'A' + 1));
        Some(Self {
            row: canonical[split..].parse::<u32>().ok()? - 1,
            col: col - 1,
        })
    }
    pub fn offset(self, dr: i32, dc: i32) -> Self {
        Self {
            row: self.row.saturating_add_signed(dr).min(ROWS - 1),
            col: self.col.saturating_add_signed(dc).min(COLS - 1),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub width: f32,
    pub height: f32,
    pub rows: u32,
    pub cols: u32,
}
impl Grid {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            rows: ((height - TOP - HEADER_H - STATUS_H) / CELL_H)
                .floor()
                .clamp(1., 128.) as u32,
            cols: ((width - LEFT) / CELL_W).floor().clamp(1., 64.) as u32,
        }
    }
    pub fn hit(self, origin: Position, x: f32, y: f32) -> Option<Position> {
        if x < LEFT || y < TOP + HEADER_H || x >= self.width || y >= self.height - STATUS_H {
            return None;
        }
        let col = ((x - LEFT) / CELL_W) as u32;
        let row = ((y - TOP - HEADER_H) / CELL_H) as u32;
        if row >= self.rows || col >= self.cols {
            return None;
        }
        Position::from_offset(origin, row, col)
    }
}
impl Position {
    pub fn from_offset(origin: Position, row: u32, col: u32) -> Option<Self> {
        let row = origin.row.checked_add(row)?;
        let col = origin.col.checked_add(col)?;
        Address::new(row, col).map(|_| Self { row, col })
    }
}

#[derive(Clone, Debug)]
pub struct TextField {
    pub text: String,
    pub cursor: usize,
    pub all: bool,
    limit: usize,
}
impl TextField {
    pub fn new(text: &str, limit: usize, all: bool) -> Self {
        Self {
            text: text.into(),
            cursor: text.len(),
            all,
            limit,
        }
    }
    pub fn insert(&mut self, text: &str) {
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();
        let keep = if self.all { 0 } else { self.text.len() };
        if keep + text.len() > self.limit {
            return;
        }
        if self.all {
            self.text.clear();
            self.cursor = 0;
            self.all = false;
        }
        self.text.insert_str(self.cursor, &text);
        self.cursor += text.len();
    }
    pub fn left(&mut self) {
        if self.all {
            self.cursor = 0;
            self.all = false;
            return;
        }
        self.cursor = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
    }
    pub fn right(&mut self) {
        if self.all {
            self.cursor = self.text.len();
            self.all = false;
            return;
        }
        self.cursor = self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8());
    }
    pub fn home(&mut self) {
        self.cursor = 0;
        self.all = false;
    }
    pub fn end(&mut self) {
        self.cursor = self.text.len();
        self.all = false;
    }
    pub fn backspace(&mut self) {
        if self.all {
            self.text.clear();
            self.home();
            return;
        }
        let end = self.cursor;
        self.left();
        self.text.drain(self.cursor..end);
    }
    pub fn delete(&mut self) {
        if self.all {
            self.text.clear();
            self.home();
            return;
        }
        let start = self.cursor;
        self.right();
        self.text.drain(start..self.cursor);
        self.cursor = start;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    Open,
    Save,
    ImportCsv,
    ExportCsv,
    ImportXlsx,
    ExportXlsx,
}
impl FileAction {
    pub fn title(self) -> &'static str {
        match self {
            Self::Open => "Open workbook",
            Self::Save => "Save workbook",
            Self::ImportCsv => "Import CSV",
            Self::ExportCsv => "Export CSV",
            Self::ImportXlsx => "Import XLSX",
            Self::ExportXlsx => "Export XLSX",
        }
    }
    pub fn default_name(self) -> &'static str {
        match self {
            Self::Open | Self::Save => "workbook.cellweave.json",
            Self::ImportCsv | Self::ExportCsv => "sheet.csv",
            Self::ImportXlsx | Self::ExportXlsx => "workbook.xlsx",
        }
    }
}
#[derive(Debug)]
pub enum Modal {
    Address(TextField),
    Tools(TextField),
    ChartPreview(usize),
    File {
        action: FileAction,
        field: TextField,
        confirmed: bool,
    },
    SheetName {
        rename: bool,
        field: TextField,
    },
    ConfirmDeleteSheet,
    ConfirmNew,
    ConfirmQuit,
}
struct Clipboard {
    sheet: SheetId,
    range: CellRange,
    snapshot: Sheet,
    cut: bool,
}
pub struct Editor {
    pub book: Workbook,
    pub active: SheetId,
    pub selected: Position,
    pub origin: Position,
    anchor: Position,
    clipboard: Option<Clipboard>,
    pub editing: Option<TextField>,
    pub modal: Option<Modal>,
    pub status: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    /// Calculated visible values are memoized until the next sheet edit.
    calculated: BTreeMap<Address, Value>,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            book: Workbook::default(),
            active: 1,
            selected: Position::default(),
            origin: Position::default(),
            anchor: Position::default(),
            clipboard: None,
            editing: None,
            modal: None,
            status: "Ready · Enter or double-click to edit".into(),
            path: None,
            dirty: false,
            calculated: BTreeMap::new(),
        }
    }
}
impl Editor {
    pub fn example() -> Self {
        let mut e = Self::default();
        let mut sheet = Sheet::default();
        for (cell, text) in [
            ("A1", "Project"),
            ("B1", "Hours"),
            ("C1", "Rate"),
            ("D1", "Total"),
            ("A2", "Design"),
            ("B2", "12"),
            ("C2", "65"),
            ("D2", "=B2*C2"),
            ("A3", "Build"),
            ("B3", "24"),
            ("C3", "65"),
            ("D3", "=B3*C3"),
            ("A4", "Review"),
            ("B4", "6"),
            ("C4", "65"),
            ("D4", "=B4*C4"),
            ("A6", "Total"),
            ("B6", "=SUM(B2:B4)"),
            ("D6", "=SUM(D2:D4)"),
        ] {
            sheet
                .set(Address::parse(cell).unwrap(), text)
                .expect("example cell");
        }
        e.book = Workbook::from_sheet(sheet);
        e.status = "Sample workbook · Make it yours, or create a blank workbook".into();
        e
    }
    pub fn ensure_visible(&mut self, g: Grid) {
        let p = self.selected;
        self.origin.row = self
            .origin
            .row
            .min(p.row)
            .max(p.row.saturating_sub(g.rows - 1))
            .min(ROWS - g.rows);
        self.origin.col = self
            .origin
            .col
            .min(p.col)
            .max(p.col.saturating_sub(g.cols - 1))
            .min(COLS - g.cols);
        let layout = self.layout(g);
        if !layout.rows.iter().any(|r| r.index == p.row) {
            self.origin.row = p.row;
        }
        if !layout.columns.iter().any(|c| c.index == p.col) {
            self.origin.col = p.col;
        }
    }
    pub fn navigate(&mut self, dr: i32, dc: i32, g: Grid) {
        self.select(self.next_position(dr, dc), g);
    }
    pub fn scroll(&mut self, dr: i32, dc: i32, g: Grid) {
        self.origin = self.origin.offset(dr, dc);
        self.origin.row = self.origin.row.min(ROWS - g.rows);
        self.origin.col = self.origin.col.min(COLS - g.cols);
    }
    pub fn select(&mut self, p: Position, g: Grid) {
        self.selected = self.anchor_for(p);
        self.anchor = self.selected;
        self.ensure_visible(g);
    }
    pub fn layout(&self, g: Grid) -> Layout {
        let hidden = self.book.hidden_rows(self.active);
        let paused = hidden.is_err();
        let hidden: BTreeSet<_> = hidden.unwrap_or_default().into_iter().collect();
        let mut layout = Layout::new(g, self.sheet(), self.origin, &hidden);
        layout.filter_paused = paused;
        layout
    }
    pub fn anchor_for(&self, p: Position) -> Position {
        self.sheet()
            .merged_range(p.address())
            .map_or(p, |r| Position {
                row: r.first().row(),
                col: r.first().col(),
            })
    }
    pub fn extend(&mut self, p: Position, g: Grid) {
        self.selected = self.anchor_for(p);
        self.ensure_visible(g);
    }
    pub fn extend_by(&mut self, dr: i32, dc: i32, g: Grid) {
        self.extend(self.next_position(dr, dc), g);
    }
    fn next_position(&self, dr: i32, dc: i32) -> Position {
        let mut p = self.selected;
        if let Some(range) = self.sheet().merged_range(p.address()) {
            if dr > 0 {
                p.row = range.last().row();
            }
            if dc > 0 {
                p.col = range.last().col();
            }
        }
        // Skip hidden axes for navigation, preserving direct-address selection
        // so a hidden range can be restored with worksheet commands.
        let hidden_rows: BTreeSet<_> = self
            .book
            .hidden_rows(self.active)
            .unwrap_or_default()
            .into_iter()
            .chain(self.sheet().hidden_axes(cellweave_core::Axis::Row))
            .collect();
        let hidden_cols: BTreeSet<_> = self
            .sheet()
            .hidden_axes(cellweave_core::Axis::Column)
            .into_iter()
            .collect();
        let next = p.offset(dr, dc);
        let step = |mut i: u32, prior: u32, d: i32, limit: u32, hidden: &BTreeSet<u32>| {
            if d == 0 {
                return i;
            }
            while hidden.contains(&i) {
                let Some(n) = i.checked_add_signed(d.signum()).filter(|&x| x < limit) else {
                    return prior;
                };
                i = n;
            }
            i
        };
        Position {
            row: step(next.row, p.row, dr, ROWS, &hidden_rows),
            col: step(next.col, p.col, dc, COLS, &hidden_cols),
        }
    }
    pub fn selection(&self) -> CellRange {
        let mut range = CellRange::new(self.anchor.address(), self.selected.address());
        loop {
            let before = range;
            for r in self.sheet().merged_ranges() {
                if range.intersects(r) {
                    range = CellRange::new(
                        Address::new(
                            range.first().row().min(r.first().row()),
                            range.first().col().min(r.first().col()),
                        )
                        .expect("bounded"),
                        Address::new(
                            range.last().row().max(r.last().row()),
                            range.last().col().max(r.last().col()),
                        )
                        .expect("bounded"),
                    );
                }
            }
            if range == before {
                return range;
            }
        }
    }
    /// Lossless raw-cell TSV for exchanging rectangular ranges with other applications.
    pub fn selection_text(&self) -> Result<String, String> {
        let range = self.selection();
        if range.area() > cellweave_core::MAX_BOOK_CELLS as u64 {
            return Err("Clipboard selection exceeds cell limit".into());
        }
        let mut text = String::new();
        for row in range.first().row()..=range.last().row() {
            for col in range.first().col()..=range.last().col() {
                if col != range.first().col() {
                    text.push('\t');
                }
                let address = Address::new(row, col).expect("bounded selection");
                let raw = self.book.input(self.active, address);
                if raw.is_empty() || raw.contains(['\t', '\r', '\n', '"']) {
                    text.push('"');
                    text.push_str(&raw.replace('"', "\"\""));
                    text.push('"');
                } else {
                    text.push_str(raw);
                }
                if text.len() > 1024 * 1024 {
                    return Err("Clipboard text exceeds size limit".into());
                }
            }
            if row != range.last().row() {
                text.push('\n');
            }
        }
        Ok(text)
    }
    /// External clipboard pastes do not reuse an old internal cut/copy snapshot.
    /// A complete parsed rectangle is applied as one workbook undo operation.
    pub fn paste_text(&mut self, text: &str, grid: Grid) -> bool {
        let Ok(records) = cellweave_core::delimited_records(text, '\t') else {
            self.status = "Invalid or oversized clipboard text".into();
            return false;
        };
        if records.is_empty() {
            self.status = "Clipboard is empty".into();
            return false;
        }
        let first = self.selection().first();
        let mut last = first;
        let mut edits = Vec::with_capacity(records.len());
        for (offset, value) in records {
            let Some(address) =
                Address::new(first.row() + offset.row(), first.col() + offset.col())
            else {
                self.status = "Clipboard range exceeds worksheet".into();
                return false;
            };
            last = Address::new(last.row().max(address.row()), last.col().max(address.col()))
                .expect("bounded");
            edits.push((address, value));
        }
        match self.book.set_many(self.active, &edits) {
            Ok(()) => {
                self.clipboard = None;
                self.select(
                    Position {
                        row: first.row(),
                        col: first.col(),
                    },
                    grid,
                );
                self.extend(
                    Position {
                        row: last.row(),
                        col: last.col(),
                    },
                    grid,
                );
                self.changed();
                self.status = "Pasted system clipboard".into();
                true
            }
            Err(error) => {
                self.status = error.to_string();
                false
            }
        }
    }
    pub fn copy_selection(&mut self, cut: bool) {
        self.clipboard = Some(Clipboard {
            sheet: self.active,
            range: self.selection(),
            snapshot: self.sheet().clone(),
            cut,
        });
        self.status = if cut {
            "Cut range; paste to move"
        } else {
            "Copied range"
        }
        .into();
    }
    pub fn paste_selection(&mut self, g: Grid) {
        let Some(data) = self.clipboard.take() else {
            self.status = "Clipboard is empty".into();
            return;
        };
        let target = self.selection().first();
        let result = if data.cut {
            if self.book.sheet(data.sheet) != Some(&data.snapshot) {
                self.status = "Cut source changed; cut it again".into();
                return;
            }
            self.book
                .move_range(data.sheet, data.range, self.active, target)
        } else {
            self.book
                .copy_snapshot(&data.snapshot, data.range, self.active, target)
        };
        match result {
            Ok(()) => {
                let dest = data.range.at(target).expect("successful bounded paste");
                let p = Position {
                    row: dest.first().row(),
                    col: dest.first().col(),
                };
                self.select(p, g);
                self.extend(
                    Position {
                        row: dest.last().row(),
                        col: dest.last().col(),
                    },
                    g,
                );
                self.changed();
                self.status = "Pasted range".into();
                if !data.cut {
                    self.clipboard = Some(data);
                }
            }
            Err(e) => {
                self.status = e.to_string();
                self.clipboard = Some(data);
            }
        }
    }
    pub fn clear_selection(&mut self) {
        let r = self.selection();
        let inputs = self
            .sheet()
            .cells()
            .filter(|(a, _)| r.contains(*a))
            .map(|(a, _)| (a, String::new()))
            .collect::<Vec<_>>();
        let result = self.book.set_many(self.active, &inputs);
        self.edit_result(result, "Cleared contents");
    }
    fn edit_result(
        &mut self,
        result: Result<(), cellweave_core::WorkbookEditError>,
        message: &str,
    ) {
        match result {
            Ok(()) => {
                self.changed();
                self.status = message.into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub fn edit_selection_axis(&mut self, axis: Axis, insert: bool) {
        let first = self.selection().first();
        let index = match axis {
            Axis::Row => first.row(),
            Axis::Column => first.col(),
        };
        let result = self.book.edit_axis(self.active, axis, index, insert);
        self.edit_result(
            result,
            if insert {
                "Inserted axis"
            } else {
                "Deleted axis"
            },
        );
        self.clipboard = None;
    }
    pub fn resize_selected_column(&mut self, column: u32, width: u16) {
        let result = self.book.resize_column(self.active, column, width);
        self.edit_result(result, "Resized column");
    }
    pub fn format_selection(&mut self, field: usize, value: u32) {
        let r = self.selection();
        let result = self
            .book
            .format_range(self.active, r.first(), r.last(), field, value);
        self.edit_result(result, "Formatted range");
    }
    pub fn fill(&mut self, source: CellRange, dest: CellRange, g: Grid) {
        if dest.area() > cellweave_core::MAX_BOOK_CELLS as u64
            || !dest.contains_range(source)
            || self.sheet().merged_ranges().any(|m| m.intersects(dest))
        {
            self.status = "Fill exceeds limits or overlaps merged cells".into();
            return;
        }
        let sheet = self.sheet();
        let rows = source.last().row() - source.first().row() + 1;
        let cols = source.last().col() - source.first().col() + 1;
        let (mut inputs, mut formats) = (Vec::new(), Vec::new());
        let mut bytes = 0usize;
        for row in dest.first().row()..=dest.last().row() {
            for col in dest.first().col()..=dest.last().col() {
                let a = Address::new(row, col).expect("bounded range");
                if source.contains(a) {
                    continue;
                }
                let sr = source.first().row()
                    + (row as i32 - source.first().row() as i32).rem_euclid(rows as i32) as u32;
                let sc = source.first().col()
                    + (col as i32 - source.first().col() as i32).rem_euclid(cols as i32) as u32;
                let b = Address::new(sr, sc).expect("bounded source");
                let value = cellweave_core::translate_formula(
                    sheet.input(b),
                    row as i32 - sr as i32,
                    col as i32 - sc as i32,
                );
                bytes += value.len();
                if bytes > cellweave_core::MAX_BOOK_INPUT {
                    self.status = "Fill exceeds workbook byte limit".into();
                    return;
                }
                inputs.push((a, value));
                formats.push((a, sheet.style(b)));
            }
        }
        match self.book.set_many_styled(self.active, &inputs, &formats) {
            Ok(()) => {
                self.select(
                    Position {
                        row: dest.first().row(),
                        col: dest.first().col(),
                    },
                    g,
                );
                self.extend(
                    Position {
                        row: dest.last().row(),
                        col: dest.last().col(),
                    },
                    g,
                );
                self.changed();
                self.status = "Filled range".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub fn fill_direction(&mut self, axis: Axis, g: Grid) {
        let dest = self.selection();
        let first = dest.first();
        let last = dest.last();
        let source = CellRange::new(
            first,
            match axis {
                Axis::Row => Address::new(first.row(), last.col()),
                Axis::Column => Address::new(last.row(), first.col()),
            }
            .expect("bounded source"),
        );
        self.fill(source, dest, g);
    }
    pub fn raw(&self) -> &str {
        self.book.input(self.active, self.selected.address())
    }
    pub fn cached_value(&mut self, p: Position) -> &Value {
        let a = p.address();
        if self.calculated.len() > 16_384 {
            self.calculated.clear();
        }
        self.calculated
            .entry(a)
            .or_insert_with(|| self.book.value(self.active, a))
    }
    pub fn start_edit(&mut self, replace: bool) {
        self.editing = Some(TextField::new(
            if replace { "" } else { self.raw() },
            MAX_TEXT,
            false,
        ));
        self.status = "Editing · Enter to commit, Esc to cancel".into();
    }
    pub fn cancel_edit(&mut self) {
        self.editing = None;
        self.status = "Edit canceled".into();
    }
    pub fn commit_edit(&mut self) -> bool {
        let Some(field) = &self.editing else {
            return true;
        };
        let text = field.text.clone();
        match self.set_cell(self.selected, &text) {
            Ok(()) => {
                self.editing = None;
                true
            }
            Err(e) => {
                self.status = e;
                false
            }
        }
    }
    pub fn set_cell(&mut self, pos: Position, text: &str) -> Result<(), String> {
        if self.book.input(self.active, pos.address()) == text {
            return Ok(());
        }
        self.book
            .set(self.active, pos.address(), text)
            .map_err(|e| e.to_string())?;
        self.changed();
        self.status = format!("Updated {}", pos.address());
        Ok(())
    }
    fn changed(&mut self) {
        self.dirty = true;
        self.calculated.clear();
    }
    pub fn sheet(&self) -> &Sheet {
        self.book.sheet(self.active).expect("active worksheet")
    }
    pub fn sheet_name(&self) -> &str {
        self.book
            .sheets()
            .find(|(id, _, _)| *id == self.active)
            .expect("active worksheet")
            .1
    }
    pub fn sheet_index(&self) -> usize {
        self.book
            .sheets()
            .position(|(id, _, _)| id == self.active)
            .expect("active worksheet")
    }
    pub fn select_sheet(&mut self, id: SheetId) -> bool {
        if self.book.sheet(id).is_none() {
            return false;
        }
        self.active = id;
        self.selected = Position::default();
        self.anchor = Position::default();
        self.origin = Position::default();
        self.calculated.clear();
        true
    }
    pub fn step_sheet(&mut self, offset: isize) {
        let index = self.sheet_index().saturating_add_signed(offset);
        let id = self.book.sheets().nth(index).map(|(id, _, _)| id);
        if let Some(id) = id {
            self.select_sheet(id);
        }
    }
    pub fn move_sheet(&mut self, offset: isize) {
        let index = self.sheet_index().saturating_add_signed(offset);
        match self.book.move_sheet(self.active, index) {
            Ok(()) => {
                self.changed();
                self.status = "Moved worksheet".into();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub fn request_sheet_name(&mut self, rename: bool) {
        let initial = if rename {
            self.sheet_name().to_owned()
        } else {
            (1..=cellweave_core::MAX_SHEETS + 1)
                .map(|number| format!("Sheet{number}"))
                .find(|name| {
                    !self
                        .book
                        .sheets()
                        .any(|(_, n, _)| n.eq_ignore_ascii_case(name))
                })
                .unwrap_or_else(|| "Sheet".into())
        };
        self.modal = Some(Modal::SheetName {
            rename,
            field: TextField::new(&initial, 128, true),
        });
    }
    pub fn request_delete_sheet(&mut self) {
        if self.book.sheets().count() == 1 {
            self.status = "Cannot delete the last worksheet".into();
        } else {
            self.modal = Some(Modal::ConfirmDeleteSheet);
        }
    }
    fn refresh_active(&mut self) {
        if self.book.sheet(self.active).is_none() {
            self.select_sheet(self.book.first_sheet());
        }
    }
    pub fn undo(&mut self, g: Grid) {
        self.history(false, g);
    }
    pub fn redo(&mut self, g: Grid) {
        self.history(true, g);
    }
    fn history(&mut self, redo: bool, g: Grid) {
        let target = self.book.history_cell(redo);
        let result = if redo {
            self.book.redo()
        } else {
            self.book.undo()
        };
        if result.is_ok() {
            self.refresh_active();
            if let Some((id, addr)) = target {
                if id != self.active {
                    self.select_sheet(id);
                }
                self.select(
                    Position::parse(&addr.to_string()).expect("bounded history address"),
                    g,
                );
            }
            self.changed();
            self.status = if redo {
                "Redid edit"
            } else {
                "Undid last edit"
            }
            .into();
        } else {
            self.status = if redo {
                "Nothing to redo"
            } else {
                "Nothing to undo"
            }
            .into();
        }
    }
    pub fn open_charts(&mut self) {
        if self.sheet().charts().next().is_none() {
            self.status = "No charts on this worksheet; use Tools to add one".into();
        } else {
            self.modal = Some(Modal::ChartPreview(0));
        }
    }
    pub fn open_tools(&mut self, initial: &str) {
        self.modal = Some(Modal::Tools(TextField::new(initial, 4096, false)));
        self.status = "Choose a worksheet command".into();
    }
    pub fn open_address(&mut self) {
        self.modal = Some(Modal::Address(TextField::new(
            &self.selected.address().to_string(),
            64,
            true,
        )));
    }
    pub fn request_file(&mut self, action: FileAction) {
        if action == FileAction::Save
            && let Some(path) = self.path.clone()
        {
            self.status = match self.save_path(&path, action, true) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => e,
            };
            return;
        }
        self.modal = Some(Modal::File {
            action,
            field: TextField::new(action.default_name(), 4096, true),
            confirmed: false,
        });
    }
    pub fn request_new(&mut self) {
        if self.dirty {
            self.modal = Some(Modal::ConfirmNew);
        } else {
            self.new_document();
        }
    }
    pub fn request_quit(&mut self) -> bool {
        if self.dirty || self.editing.is_some() {
            self.modal = Some(Modal::ConfirmQuit);
            false
        } else {
            true
        }
    }
    pub fn new_document(&mut self) {
        *self = Self::default();
        self.status = "New blank workbook".into();
    }
    pub fn field(&mut self) -> Option<&mut TextField> {
        match self.modal.as_mut() {
            Some(
                Modal::Address(field)
                | Modal::Tools(field)
                | Modal::File { field, .. }
                | Modal::SheetName { field, .. },
            ) => Some(field),
            Some(_) => None,
            None => self.editing.as_mut(),
        }
    }
    /// Returns true only when a confirmed Quit should close the app.
    pub fn submit_modal(&mut self, g: Grid) -> bool {
        let Some(modal) = self.modal.take() else {
            return false;
        };
        match modal {
            Modal::ConfirmQuit => return true,
            Modal::ConfirmNew => self.new_document(),
            Modal::ConfirmDeleteSheet => match self.book.delete_sheet(self.active) {
                Ok(()) => {
                    self.refresh_active();
                    self.changed();
                    self.status = "Deleted worksheet".into();
                }
                Err(e) => self.status = e.to_string(),
            },
            Modal::SheetName { rename, field } => {
                let result = if rename {
                    self.book
                        .rename_sheet(self.active, &field.text)
                        .map(|()| self.active)
                } else {
                    self.book.add_sheet(&field.text)
                };
                match result {
                    Ok(id) => {
                        self.select_sheet(id);
                        self.changed();
                        self.status = if rename {
                            "Renamed worksheet"
                        } else {
                            "Added worksheet"
                        }
                        .into();
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        self.modal = Some(Modal::SheetName { rename, field });
                    }
                }
            }
            Modal::ChartPreview(index) => {
                let count = self.sheet().charts().count();
                if count != 0 {
                    self.modal = Some(Modal::ChartPreview((index + 1) % count));
                }
            }
            Modal::Tools(field) => {
                if let Err(e) = self.apply_tool(&field.text, g) {
                    self.status = e;
                    self.modal = Some(Modal::Tools(field));
                }
            }
            Modal::Address(field) => match Position::parse(&field.text) {
                Some(p) => {
                    self.select(p, g);
                    self.status = format!("Selected {}", p.address());
                }
                None => {
                    self.status = "Invalid cell address".into();
                    self.modal = Some(Modal::Address(field));
                }
            },
            Modal::File {
                action,
                field,
                confirmed,
            } => {
                let path = PathBuf::from(field.text.trim());
                if path.as_os_str().is_empty() {
                    self.status = "Enter a local file path".into();
                    self.modal = Some(Modal::File {
                        action,
                        field,
                        confirmed: false,
                    });
                    return false;
                }
                let reading = matches!(
                    action,
                    FileAction::Open | FileAction::ImportCsv | FileAction::ImportXlsx
                );
                let confirm = if reading { self.dirty } else { path.exists() };
                if confirm && !confirmed {
                    self.status = if reading {
                        "Unsaved edits will be replaced. Enter again to confirm."
                    } else {
                        "File exists. Enter again to replace it."
                    }
                    .into();
                    self.modal = Some(Modal::File {
                        action,
                        field,
                        confirmed: true,
                    });
                    return false;
                }
                let result = if reading {
                    self.load_path(&path, action)
                } else {
                    self.save_path(&path, action, confirmed)
                };
                match result {
                    Ok(()) => self.status = format!("{}: {}", action.title(), path.display()),
                    Err(e) => {
                        self.status = e;
                        self.modal = Some(Modal::File {
                            action,
                            field,
                            confirmed: false,
                        });
                    }
                }
            }
        }
        false
    }
    pub fn load_path(&mut self, path: &Path, action: FileAction) -> Result<(), String> {
        let bytes = read_bounded(path)?;
        match action {
            FileAction::Open => {
                let next = decode_workbook(as_text(&bytes)?).map_err(|e| e.to_string())?;
                self.active = next.first_sheet();
                self.book = next;
                self.path = Some(path.to_owned());
                self.dirty = false;
            }
            FileAction::ImportCsv => {
                let text = as_text(&bytes)?;
                let next =
                    Sheet::from_delimited(text, cellweave_core::detect_delimiter(text), false)
                        .map_err(|e| format!("Delimited import: {e:?}"))?;
                self.book
                    .replace_sheet(self.active, next)
                    .map_err(|e| e.to_string())?;
                self.dirty = true;
            }
            FileAction::ImportXlsx => {
                let next = cellweave_xlsx::decode_xlsx(&bytes).map_err(|e| e.to_string())?;
                self.active = next.first_sheet();
                self.book = next;
                self.path = None;
                self.dirty = true;
            }
            _ => return Err("Not an import action".into()),
        }
        self.selected = Position::default();
        self.anchor = Position::default();
        self.origin = Position::default();
        self.editing = None;
        self.clipboard = None;
        self.calculated.clear();
        Ok(())
    }
    pub fn save_path(
        &mut self,
        path: &Path,
        action: FileAction,
        replace: bool,
    ) -> Result<(), String> {
        let data = match action {
            FileAction::Save => encode_workbook(&self.book)
                .map_err(|e| e.to_string())?
                .into_bytes(),
            FileAction::ExportCsv => self
                .book
                .to_csv(self.active)
                .map_err(|e| format!("CSV export: {e:?}"))?
                .into_bytes(),
            FileAction::ExportXlsx => {
                cellweave_xlsx::encode_xlsx(&self.book).map_err(|e| e.to_string())?
            }
            _ => return Err("Not an export action".into()),
        };
        atomic_write(path, &data, replace)?;
        if action == FileAction::Save {
            self.path = Some(path.to_owned());
            self.dirty = false;
        }
        Ok(())
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("Could not open: {e}"))?
        .take((MAX_WORKBOOK_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_WORKBOOK_BYTES {
        return Err("File exceeds 8 MiB limit".into());
    }
    Ok(bytes)
}
fn as_text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|_| "File is not UTF-8".into())
}
fn atomic_write(path: &Path, data: &[u8], replace: bool) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().ok_or("Invalid output filename")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let temp = parent.join(format!(
        ".{}.{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        stamp
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| format!("Cannot stage save: {e}"))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        // A hard-link publication is atomic and refuses an existing destination;
        // confirmed replacement uses a same-directory rename.
        if replace {
            fs::rename(&temp, path)
        } else {
            fs::hard_link(&temp, path)?;
            fs::remove_file(&temp)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("Save failed: {e}"))
}

#[cfg(test)]
mod system_clipboard_tests {
    use super::*;
    #[test]
    fn clipboard_size_and_protection() {
        let grid = Grid::new(1000., 700.);
        let mut e = Editor::default();
        let quotes = "\"".repeat(16_384);
        for row in 0..40 {
            e.set_cell(Position { row, col: 0 }, &quotes).unwrap();
        }
        e.select(Position::default(), grid);
        e.extend(Position { row: 39, col: 0 }, grid);
        assert!(e.selection_text().is_err());
        e.book.protect_sheet(e.active, true).unwrap();
        assert!(!e.paste_text("new", grid));
        assert_eq!(e.sheet().input(Address::parse("A1").unwrap()), quotes);
    }
    #[test]
    fn clipboard_explicit_trailing_blank_clears_destination() {
        let grid = Grid::new(1000., 700.);
        let mut e = Editor::default();
        e.set_cell(Position::default(), "1").unwrap();
        e.select(Position::default(), grid);
        e.extend(Position { row: 1, col: 0 }, grid);
        let text = e.selection_text().unwrap();
        assert_eq!(text, "1\n\"\"");
        e.set_cell(Position { row: 4, col: 0 }, "old").unwrap();
        e.select(Position { row: 3, col: 0 }, grid);
        assert!(e.paste_text(&text, grid));
        assert_eq!(e.sheet().input(Address::parse("A5").unwrap()), "");
    }
    #[test]
    fn rectangular_clipboard_roundtrip_and_history() {
        let grid = Grid::new(1000., 700.);
        let mut e = Editor::default();
        let a = Position { row: 0, col: 0 };
        let b = Position { row: 1, col: 1 };
        e.set_cell(a, "one\ttwo").unwrap();
        e.set_cell(Position { row: 0, col: 1 }, "quote\"\nline")
            .unwrap();
        e.set_cell(b, "=1+2").unwrap();
        e.select(a, grid);
        e.extend(b, grid);
        let text = e.selection_text().unwrap();
        assert_eq!(text, "\"one\ttwo\"\t\"quote\"\"\nline\"\n\"\"\t=1+2");
        e.select(Position { row: 3, col: 3 }, grid);
        e.set_cell(Position { row: 4, col: 3 }, "old").unwrap();
        assert!(e.paste_text(&text, grid));
        assert_eq!(e.sheet().input(Address::parse("D4").unwrap()), "one\ttwo");
        assert_eq!(
            e.sheet().input(Address::parse("E4").unwrap()),
            "quote\"\nline"
        );
        assert_eq!(e.sheet().input(Address::parse("D5").unwrap()), "");
        assert_eq!(e.sheet().input(Address::parse("E5").unwrap()), "=1+2");
        e.undo(grid);
        assert_eq!(e.sheet().input(Address::parse("D5").unwrap()), "old");
        assert!(!e.paste_text("\"unclosed", grid));
        assert!(!e.paste_text("", grid));
        e.select(
            Position {
                row: ROWS - 1,
                col: COLS - 1,
            },
            grid,
        );
        assert!(!e.paste_text("1\t2", grid));
        e.select(a, grid);
        e.extend(
            Position {
                row: ROWS - 1,
                col: COLS - 1,
            },
            grid,
        );
        assert!(e.selection_text().is_err());
    }
}
