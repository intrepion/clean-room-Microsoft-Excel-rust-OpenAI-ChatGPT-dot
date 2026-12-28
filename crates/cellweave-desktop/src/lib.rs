//! Native editor model. Calculations and interchange remain in the shared crates.
use cellweave_core::{Address, COLS, ROWS, Sheet, Value};
use cellweave_workbook::{MAX_WORKBOOK_BYTES, decode, encode};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const LEFT: f32 = 60.;
pub const TOP: f32 = 146.;
pub const CELL_W: f32 = 120.;
pub const CELL_H: f32 = 30.;
pub const HEADER_H: f32 = 28.;
pub const STATUS_H: f32 = 34.;
pub const MAX_TEXT: usize = 16_384;
const HISTORY_LIMIT: usize = 128;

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
}
impl FileAction {
    pub fn title(self) -> &'static str {
        match self {
            Self::Open => "Open workbook",
            Self::Save => "Save workbook",
            Self::ImportCsv => "Import CSV",
            Self::ExportCsv => "Export CSV",
        }
    }
    pub fn default_name(self) -> &'static str {
        match self {
            Self::Open | Self::Save => "workbook.cellweave.json",
            Self::ImportCsv | Self::ExportCsv => "sheet.csv",
        }
    }
}
#[derive(Debug)]
pub enum Modal {
    Address(TextField),
    File {
        action: FileAction,
        field: TextField,
        confirmed: bool,
    },
    ConfirmNew,
    ConfirmQuit,
}
#[derive(Clone)]
struct Change {
    addr: Position,
    before: String,
    after: String,
}
pub struct Editor {
    pub sheet: Sheet,
    pub selected: Position,
    pub origin: Position,
    pub editing: Option<TextField>,
    pub modal: Option<Modal>,
    pub status: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    /// Calculated visible values are memoized until the next sheet edit.
    calculated: BTreeMap<Address, Value>,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            sheet: Sheet::default(),
            selected: Position::default(),
            origin: Position::default(),
            editing: None,
            modal: None,
            status: "Ready · Enter or double-click to edit".into(),
            path: None,
            dirty: false,
            undo: VecDeque::new(),
            redo: Vec::new(),
            calculated: BTreeMap::new(),
        }
    }
}
impl Editor {
    pub fn example() -> Self {
        let mut e = Self::default();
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
            e.sheet
                .set(Address::parse(cell).unwrap(), text)
                .expect("example cell");
        }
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
    }
    pub fn navigate(&mut self, dr: i32, dc: i32, g: Grid) {
        self.selected = self.selected.offset(dr, dc);
        self.ensure_visible(g);
    }
    pub fn scroll(&mut self, dr: i32, dc: i32, g: Grid) {
        self.origin = self.origin.offset(dr, dc);
        self.origin.row = self.origin.row.min(ROWS - g.rows);
        self.origin.col = self.origin.col.min(COLS - g.cols);
    }
    pub fn select(&mut self, p: Position, g: Grid) {
        self.selected = p;
        self.ensure_visible(g);
    }
    pub fn raw(&self) -> &str {
        self.sheet.input(self.selected.address())
    }
    pub fn cached_value(&mut self, p: Position) -> &Value {
        let a = p.address();
        if self.calculated.len() > 16_384 {
            self.calculated.clear();
        }
        self.calculated
            .entry(a)
            .or_insert_with(|| self.sheet.value(a))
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
        let old = self.sheet.input(pos.address()).to_owned();
        if old == text {
            return Ok(());
        }
        self.sheet
            .set(pos.address(), text)
            .map_err(|e| e.to_string())?;
        self.undo.push_back(Change {
            addr: pos,
            before: old,
            after: text.into(),
        });
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.changed();
        self.status = format!("Updated {}", pos.address());
        Ok(())
    }
    fn changed(&mut self) {
        self.dirty = true;
        self.calculated.clear();
    }
    pub fn undo(&mut self, g: Grid) {
        if let Some(change) = self.undo.pop_back() {
            match self.sheet.set(change.addr.address(), &change.before) {
                Ok(()) => {
                    self.select(change.addr, g);
                    self.changed();
                    self.redo.push(change);
                    self.status = "Undid last edit".into();
                }
                Err(e) => {
                    self.undo.push_back(change);
                    self.status = e.to_string();
                }
            }
        } else {
            self.status = "Nothing to undo".into();
        }
    }
    pub fn redo(&mut self, g: Grid) {
        if let Some(change) = self.redo.pop() {
            match self.sheet.set(change.addr.address(), &change.after) {
                Ok(()) => {
                    self.select(change.addr, g);
                    self.changed();
                    self.undo.push_back(change);
                    self.status = "Redid edit".into();
                }
                Err(e) => {
                    self.redo.push(change);
                    self.status = e.to_string();
                }
            }
        } else {
            self.status = "Nothing to redo".into();
        }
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
            Some(Modal::Address(field) | Modal::File { field, .. }) => Some(field),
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
                let reading = matches!(action, FileAction::Open | FileAction::ImportCsv);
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
        let text = read_bounded(path)?;
        let next = match action {
            FileAction::Open => decode(&text).map_err(|e| e.to_string())?,
            FileAction::ImportCsv => {
                Sheet::from_csv(&text).map_err(|e| format!("CSV import: {e:?}"))?
            }
            _ => return Err("Not an import action".into()),
        };
        self.sheet = next;
        self.selected = Position::default();
        self.origin = Position::default();
        self.editing = None;
        self.undo.clear();
        self.redo.clear();
        self.calculated.clear();
        self.path = (action == FileAction::Open).then(|| path.to_owned());
        self.dirty = action == FileAction::ImportCsv;
        Ok(())
    }
    pub fn save_path(
        &mut self,
        path: &Path,
        action: FileAction,
        replace: bool,
    ) -> Result<(), String> {
        let text = match action {
            FileAction::Save => encode(&self.sheet).map_err(|e| e.to_string())?,
            FileAction::ExportCsv => self
                .sheet
                .to_csv()
                .map_err(|e| format!("CSV export: {e:?}"))?,
            _ => return Err("Not an export action".into()),
        };
        atomic_write(path, text.as_bytes(), replace)?;
        if action == FileAction::Save {
            self.path = Some(path.to_owned());
            self.dirty = false;
        }
        Ok(())
    }
}

fn read_bounded(path: &Path) -> Result<String, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("Could not open: {e}"))?
        .take((MAX_WORKBOOK_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_WORKBOOK_BYTES {
        return Err("File exceeds 8 MiB limit".into());
    }
    String::from_utf8(bytes).map_err(|_| "File is not UTF-8".into())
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
