//! Sparse explicit row heights, manual visibility and independent flat outlines.
use super::{Address, Axis, CellError, CellRange, MAX_PRESENTATION_ITEMS, references::AxisEdit};
use std::collections::{BTreeMap, BTreeSet};

pub const MIN_ROW_HEIGHT: u16 = 18;
pub const MAX_ROW_HEIGHT: u16 = 800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxisGroup {
    pub first: u32,
    pub last: u32,
    pub collapsed: bool,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct AxisLayout {
    pub heights: BTreeMap<u32, u16>,
    hidden: [BTreeSet<u32>; 2],
    groups: [Vec<AxisGroup>; 2],
}

fn slot(axis: Axis) -> usize {
    usize::from(axis == Axis::Column)
}
fn check(axis: Axis, first: u32, last: u32) -> Result<usize, CellError> {
    if first > last || last >= axis.limit() {
        return Err(CellError::Value);
    }
    let count = (last - first + 1) as usize;
    if count > MAX_PRESENTATION_ITEMS {
        return Err(CellError::Limit);
    }
    Ok(count)
}

impl AxisLayout {
    pub fn len(&self) -> usize {
        self.heights.len()
            + self.hidden.iter().map(BTreeSet::len).sum::<usize>()
            + self
                .groups
                .iter()
                .flatten()
                .map(|g| (g.last - g.first + 1) as usize)
                .sum::<usize>()
    }
    pub fn manual_hidden(&self, axis: Axis) -> impl Iterator<Item = u32> + '_ {
        self.hidden[slot(axis)].iter().copied()
    }
    pub fn groups(&self, axis: Axis) -> impl Iterator<Item = AxisGroup> + '_ {
        self.groups[slot(axis)].iter().copied()
    }
    pub fn hidden(&self, axis: Axis) -> Vec<u32> {
        let mut values = self.hidden[slot(axis)].clone();
        for g in self.groups(axis).filter(|g| g.collapsed) {
            values.extend(g.first..=g.last);
        }
        values.into_iter().collect()
    }
    pub fn resize(
        &mut self,
        first: u32,
        last: u32,
        height: Option<u16>,
        available: usize,
    ) -> Result<(), CellError> {
        let count = check(Axis::Row, first, last)?;
        if let Some(height) = height {
            if !(MIN_ROW_HEIGHT..=MAX_ROW_HEIGHT).contains(&height) {
                return Err(CellError::Value);
            }
            if count - self.heights.range(first..=last).count() > available {
                return Err(CellError::Limit);
            }
            self.heights.extend((first..=last).map(|r| (r, height)));
        } else {
            self.heights.retain(|&r, _| r < first || r > last);
        }
        Ok(())
    }
    fn would_hide_all_columns(&self, axis: Axis, first: u32, last: u32) -> bool {
        if axis != Axis::Column {
            return false;
        }
        let bound = self.hidden[1].len()
            + self.groups[1]
                .iter()
                .filter(|g| g.collapsed)
                .map(|g| (g.last - g.first + 1) as usize)
                .sum::<usize>()
            + (last - first + 1) as usize;
        if bound < super::COLS as usize {
            return false;
        }
        let mut hidden: BTreeSet<_> = self.hidden(axis).into_iter().collect();
        hidden.extend(first..=last);
        hidden.len() == super::COLS as usize
    }
    pub fn hide(
        &mut self,
        axis: Axis,
        first: u32,
        last: u32,
        hide: bool,
        available: usize,
    ) -> Result<(), CellError> {
        let count = check(axis, first, last)?;
        if hide && self.would_hide_all_columns(axis, first, last) {
            return Err(CellError::Value);
        }
        let hidden = &mut self.hidden[slot(axis)];
        if hide {
            if count - hidden.range(first..=last).count() > available {
                return Err(CellError::Limit);
            }
            hidden.extend(first..=last);
        } else {
            hidden.retain(|&r| r < first || r > last);
        }
        Ok(())
    }
    pub fn group(
        &mut self,
        axis: Axis,
        first: u32,
        last: u32,
        collapsed: Option<bool>,
        available: usize,
    ) -> Result<(), CellError> {
        let count = check(axis, first, last)?;
        if count < 2 {
            return Err(CellError::Value);
        }
        if collapsed == Some(true) && self.would_hide_all_columns(axis, first, last) {
            return Err(CellError::Value);
        }
        let groups = &mut self.groups[slot(axis)];
        let existing = groups
            .iter()
            .position(|g| g.first == first && g.last == last);
        if let Some(collapsed) = collapsed {
            if let Some(i) = existing {
                groups[i].collapsed = collapsed;
                return Ok(());
            }
            if groups.iter().any(|g| g.first <= last && first <= g.last) {
                return Err(CellError::Value);
            }
            if count > available {
                return Err(CellError::Limit);
            }
            groups.push(AxisGroup {
                first,
                last,
                collapsed,
            });
            groups.sort_by_key(|g| g.first);
        } else if let Some(i) = existing {
            groups.remove(i);
        }
        Ok(())
    }
    pub fn shifted(&self, edit: &AxisEdit) -> Result<Self, CellError> {
        let mut next = self.clone();
        let move_index = |i| {
            edit.axis
                .with_index(Address::new(0, 0).unwrap(), i)
                .and_then(|a| edit.move_address(a))
                .map(|a| edit.axis.index(a))
        };
        if edit.axis == Axis::Row {
            next.heights.clear();
            for (&row, &height) in &self.heights {
                if let Some(r) = move_index(row) {
                    next.heights.insert(r, height);
                } else if edit.insert {
                    return Err(CellError::Limit);
                }
            }
        }
        let index = slot(edit.axis);
        next.hidden[index].clear();
        for &i in &self.hidden[index] {
            if let Some(i) = move_index(i) {
                next.hidden[index].insert(i);
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        next.groups[index].clear();
        for g in self.groups(edit.axis) {
            let pos = |i| {
                edit.axis
                    .with_index(Address::new(0, 0).unwrap(), i)
                    .unwrap()
            };
            if let Some(r) = CellRange::new(pos(g.first), pos(g.last)).shifted(edit) {
                let first = edit.axis.index(r.first());
                let last = edit.axis.index(r.last());
                if first < last {
                    next.groups[index].push(AxisGroup { first, last, ..g });
                }
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        if next.len() > MAX_PRESENTATION_ITEMS {
            return Err(CellError::Limit);
        }
        Ok(next)
    }
}
