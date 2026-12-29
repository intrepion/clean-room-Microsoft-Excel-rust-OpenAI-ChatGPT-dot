//! Tiny, bounded visible geometry shared by native rendering and hit testing.
use super::{CELL_H, CELL_W, Grid, HEADER_H, LEFT, Position, STATUS_H, TOP};
use cellweave_core::{Address, Axis, COLS, CellRange, ROWS, Sheet};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub index: u32,
    pub start: f32,
    pub size: f32,
    pub frozen: bool,
}
#[derive(Debug)]
pub struct Layout {
    pub rows: Vec<Slot>,
    pub columns: Vec<Slot>,
    pub filter_paused: bool,
}
fn axis(
    bounds: (f32, f32),
    (origin, freeze, limit, cap): (u32, u32, u32, usize),
    hidden: &BTreeSet<u32>,
    size: impl Fn(u32) -> f32,
) -> Vec<Slot> {
    let (start, end) = bounds;
    let mut result = Vec::new();
    let mut pos = start;
    let mut pinned = 0;
    // Leave a small scrollable region, even if a wide frozen pane fills the window.
    for index in 0..freeze {
        let width = if hidden.contains(&index) {
            0.
        } else {
            size(index)
        };
        if pos + width + 32. > end {
            break;
        }
        pinned = index + 1;
        if hidden.contains(&index) {
            continue;
        }
        result.push(Slot {
            index,
            start: pos,
            size: width,
            frozen: true,
        });
        pos += width;
    }
    for index in origin.max(pinned)..limit {
        if result.len() >= cap || pos >= end {
            break;
        }
        if hidden.contains(&index) {
            continue;
        }
        let width = size(index);
        if pos + width > end && result.last().is_some_and(|s| !s.frozen) {
            break;
        }
        result.push(Slot {
            index,
            start: pos,
            size: width.min(end - pos),
            frozen: false,
        });
        pos += width;
    }
    result
}
impl Layout {
    pub fn new(grid: Grid, sheet: &Sheet, origin: Position, hidden: &BTreeSet<u32>) -> Self {
        let (rows, cols) = sheet.frozen();
        let heights = sheet.row_heights();
        let hidden_rows: BTreeSet<_> = hidden
            .iter()
            .copied()
            .chain(sheet.hidden_axes(Axis::Row))
            .collect();
        let hidden_cols: BTreeSet<_> = sheet.hidden_axes(Axis::Column).into_iter().collect();
        Self {
            filter_paused: false,
            rows: axis(
                (TOP + HEADER_H, grid.height - STATUS_H),
                (origin.row, rows, ROWS, 128),
                &hidden_rows,
                |r| heights.get(&r).map_or(CELL_H, |h| f32::from(*h)),
            ),
            columns: axis(
                (LEFT, grid.width),
                (origin.col, cols, COLS, 64),
                &hidden_cols,
                |c| {
                    let w = sheet.column_width(c);
                    if w == cellweave_core::DEFAULT_COLUMN_WIDTH {
                        CELL_W
                    } else {
                        f32::from(w)
                    }
                },
            ),
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Position> {
        let col = self
            .columns
            .iter()
            .find(|c| x >= c.start && x < c.start + c.size)?
            .index;
        let row = self
            .rows
            .iter()
            .find(|r| y >= r.start && y < r.start + r.size)?
            .index;
        Some(Position { row, col })
    }
    pub fn rect(&self, range: CellRange) -> Option<(f32, f32, f32, f32)> {
        let mut row = self
            .rows
            .iter()
            .filter(|s| s.index >= range.first().row() && s.index <= range.last().row());
        let mut col = self
            .columns
            .iter()
            .filter(|s| s.index >= range.first().col() && s.index <= range.last().col());
        let first_y = row.clone().next()?.start;
        let last_y = row.next_back()?;
        let first_x = col.clone().next()?.start;
        let last_x = col.next_back()?;
        Some((
            first_x,
            first_y,
            last_x.start + last_x.size - first_x,
            last_y.start + last_y.size - first_y,
        ))
    }
    pub fn cell_rect(&self, p: Position) -> Option<(f32, f32, f32, f32)> {
        let a = Address::new(p.row, p.col)?;
        self.rect(CellRange::new(a, a))
    }
}
