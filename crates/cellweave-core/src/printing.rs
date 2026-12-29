//! Deterministic bounded page layout, shared by all hosts.
use crate::presentation::DEFAULT_ROW_HEIGHT;
use crate::references::AxisEdit;
use crate::{
    Address, Axis, COLS, CellError, CellRange, ROWS, Sheet, SheetId, Workbook, WorkbookEditError,
};
use std::collections::BTreeSet;

pub const MAX_PRINT_CELLS: u64 = 20_000;
pub const MAX_PRINT_PAGES: usize = 128;
pub const MAX_PRINT_BREAKS: usize = 128;
pub const MAX_PRINT_TITLE_ROWS: u32 = 20;

/// Sizes are in thousandths of one inch; margins are left, right, top, bottom.
/// Manual break coordinates are zero-based and start the next page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintSettings {
    pub area: Option<CellRange>,
    pub paper: u8, // 0 Letter, 1 A4, 2 Legal
    pub landscape: bool,
    pub margins: [u16; 4],
    pub gridlines: bool,
    /// Print percentage (10–400). Does not change worksheet geometry.
    pub scale: u16,
    pub fit_width: bool,
    pub header: String,
    pub footer: String,
    pub page_numbers: bool,
    /// Inclusive absolute row indices at the start of an explicit print area.
    pub repeat_rows: Option<(u32, u32)>,
    pub row_breaks: Vec<u32>,
    pub column_breaks: Vec<u32>,
}
impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            area: None,
            paper: 0,
            landscape: false,
            margins: [500; 4],
            gridlines: true,
            scale: 100,
            fit_width: false,
            header: String::new(),
            footer: String::new(),
            page_numbers: false,
            repeat_rows: None,
            row_breaks: Vec::new(),
            column_breaks: Vec::new(),
        }
    }
}
impl PrintSettings {
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        let (w, h) = match self.paper {
            0 => (8500, 11000),
            1 => (8268, 11693),
            2 => (8500, 14000),
            _ => return None,
        };
        Some(if self.landscape { (h, w) } else { (w, h) })
    }
    pub fn validate(&self) -> Result<(), CellError> {
        let (w, h) = self.dimensions().ok_or(CellError::Value)?;
        let invalid_label =
            |label: &str| label.encode_utf16().count() > 128 || label.chars().any(char::is_control);
        let encoded_len = |label: &str| {
            label.encode_utf16().count() + label.bytes().filter(|&v| v == b'&').count() + 2
        };
        if invalid_label(&self.header)
            || invalid_label(&self.footer)
            || encoded_len(&self.header) > 255
            || encoded_len(&self.footer) + if self.page_numbers { 15 } else { 0 } > 255
            || (!self.header.is_empty() && self.margins[2] < 300)
            || ((!self.footer.is_empty() || self.page_numbers) && self.margins[3] < 300)
            || !(10..=400).contains(&self.scale)
            || self.margins.iter().any(|&m| m > 3000)
            || u32::from(self.margins[0]) + u32::from(self.margins[1]) + 1000 > w
            || u32::from(self.margins[2]) + u32::from(self.margins[3]) + 1000 > h
        {
            return Err(CellError::Value);
        }
        if let Some((first, last)) = self.repeat_rows {
            let Some(area) = self.area else {
                return Err(CellError::Value);
            };
            if first != area.first().row()
                || last < first
                || last >= area.last().row()
                || last - first >= MAX_PRINT_TITLE_ROWS
                || self.row_breaks.iter().any(|b| *b > first && *b <= last + 1)
            {
                return Err(CellError::Value);
            }
        }
        for (breaks, limit) in [(&self.row_breaks, ROWS), (&self.column_breaks, COLS)] {
            if breaks.len() > MAX_PRINT_BREAKS
                || breaks.iter().any(|&b| b == 0 || b >= limit)
                || breaks.windows(2).any(|w| w[0] >= w[1])
            {
                return Err(CellError::Value);
            }
        }
        Ok(())
    }
    pub(super) fn shifted(&self, edit: &AxisEdit) -> Result<Self, CellError> {
        let mut next = self.clone();
        if let Some(area) = self.area {
            next.area = area.shifted(edit);
            if next.area.is_none() && edit.insert {
                return Err(CellError::Limit);
            }
        }
        if edit.axis == Axis::Row
            && let Some((first, last)) = self.repeat_rows
        {
            let titles = CellRange::new(
                Address::new(first, 0).unwrap(),
                Address::new(last, 0).unwrap(),
            );
            next.repeat_rows = titles
                .shifted(edit)
                .map(|r| (r.first().row(), r.last().row()));
            if next.repeat_rows.is_none() && edit.insert {
                return Err(CellError::Limit);
            }
        }
        if let Some((_, last)) = next.repeat_rows
            && next.area.is_none_or(|area| last >= area.last().row())
        {
            next.repeat_rows = None;
        }
        let breaks = match edit.axis {
            Axis::Row => &mut next.row_breaks,
            Axis::Column => &mut next.column_breaks,
        };
        let mut changed = Vec::new();
        for &index in breaks.iter() {
            if let Some(addr) = edit.move_address(match edit.axis {
                Axis::Row => Address::new(index, 0).unwrap(),
                Axis::Column => Address::new(0, index).unwrap(),
            }) {
                let index = match edit.axis {
                    Axis::Row => addr.row(),
                    Axis::Column => addr.col(),
                };
                if index != 0 {
                    changed.push(index);
                }
            } else if edit.insert {
                return Err(CellError::Limit);
            }
        }
        *breaks = changed;
        if let Some((first, last)) = next.repeat_rows {
            next.row_breaks.retain(|b| *b <= first || *b > last + 1);
        }
        next.validate()?;
        Ok(next)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintPlan {
    pub area: CellRange,
    pub pages: Vec<CellRange>,
    pub hidden_rows: BTreeSet<u32>,
    pub scale: u16,
    pub repeat_rows: Option<(u32, u32)>,
}

fn sections(
    first: u32,
    last: u32,
    breaks: &[u32],
    capacity: u32,
    repeat_height: u32,
    mut size: impl FnMut(u32) -> u32,
) -> Result<Vec<(u32, u32)>, WorkbookEditError> {
    let mut result = Vec::new();
    let mut start = first;
    let mut used = 0;
    let mut page_capacity = capacity;
    for i in first..=last {
        let pixels = size(i);
        if i > start && (breaks.binary_search(&i).is_ok() || used + pixels > page_capacity) {
            if used > 0 {
                result.push((start, i - 1));
                page_capacity = capacity - repeat_height;
            }
            start = i;
            used = 0;
        }
        if pixels > page_capacity {
            return Err(WorkbookEditError::Limit);
        }
        used += pixels;
    }
    if used > 0 {
        result.push((start, last));
    }
    if result.len() > MAX_PRINT_PAGES {
        return Err(WorkbookEditError::Limit);
    }
    Ok(result)
}
pub(super) fn paginate(
    sheet: &Sheet,
    settings: &PrintSettings,
    area: CellRange,
    hidden_rows: BTreeSet<u32>,
) -> Result<PrintPlan, WorkbookEditError> {
    if area.area() > MAX_PRINT_CELLS || settings.validate().is_err() {
        return Err(WorkbookEditError::Limit);
    }
    let (w, h) = settings.dimensions().expect("validated size");
    let [left, right, top, bottom] = settings.margins.map(u32::from);
    // Leave two pixels for table borders and physical rounding.
    let available_width = (w - left - right) * 96 / 1000 - 2;
    let available_height = (h - top - bottom) * 96 / 1000 - 2;
    let rows = sheet.row_heights();
    let hidden_cols: BTreeSet<_> = sheet.hidden_axes(super::Axis::Column).into_iter().collect();
    let col_width = |c| {
        if hidden_cols.contains(&c) {
            0
        } else {
            u32::from(sheet.column_width(c))
        }
    };
    let scale = if settings.fit_width {
        let total: u32 = (area.first().col()..=area.last().col())
            .map(col_width)
            .sum();
        let scale = (available_width * 100 / total.max(1)).min(100);
        if scale < 10 {
            return Err(WorkbookEditError::Limit);
        }
        scale
    } else {
        u32::from(settings.scale)
    };
    let width = available_width * 100 / scale;
    let height = available_height * 100 / scale;
    let row_height = |r| {
        if hidden_rows.contains(&r) {
            0
        } else {
            u32::from(*rows.get(&r).unwrap_or(&DEFAULT_ROW_HEIGHT))
        }
    };
    let repeated_height = if let Some((first, last)) = settings.repeat_rows {
        if first != area.first().row() || last >= area.last().row() {
            return Err(WorkbookEditError::Limit);
        }
        let pixels: u32 = (first..=last).map(row_height).sum();
        if pixels >= height {
            return Err(WorkbookEditError::Limit);
        }
        pixels
    } else {
        0
    };
    let row_bands = sections(
        area.first().row(),
        area.last().row(),
        &settings.row_breaks,
        height,
        repeated_height,
        row_height,
    )?;
    let col_bands = sections(
        area.first().col(),
        area.last().col(),
        if settings.fit_width {
            &[]
        } else {
            &settings.column_breaks
        },
        width,
        0,
        col_width,
    )?;
    if row_bands.len() * col_bands.len() > MAX_PRINT_PAGES {
        return Err(WorkbookEditError::Limit);
    }
    let mut pages = Vec::new();
    let mut rendered_cells = 0u64;
    for (r1, r2) in row_bands {
        for &(c1, c2) in &col_bands {
            let title_count =
                settings.repeat_rows.map_or(
                    0,
                    |(first, last)| if r1 > last { last - first + 1 } else { 0 },
                );
            rendered_cells += u64::from(r2 - r1 + 1 + title_count) * u64::from(c2 - c1 + 1);
            if rendered_cells > MAX_PRINT_CELLS {
                return Err(WorkbookEditError::Limit);
            }
            pages.push(CellRange::new(
                Address::new(r1, c1).unwrap(),
                Address::new(r2, c2).unwrap(),
            ));
        }
    }
    Ok(PrintPlan {
        area,
        pages,
        hidden_rows,
        scale: scale as u16,
        repeat_rows: settings.repeat_rows,
    })
}
impl Workbook {
    /// Explicit override takes precedence, then persisted print area, then the
    /// occupied rectangle including derived spill shapes.
    pub fn print_plan(
        &self,
        id: SheetId,
        selection: Option<CellRange>,
    ) -> Result<PrintPlan, WorkbookEditError> {
        let sheet = self.sheet(id).ok_or(WorkbookEditError::MissingSheet)?;
        let settings = sheet.print_settings().cloned().unwrap_or_default();
        let area = selection.or(settings.area).unwrap_or_else(|| {
            let mut extent: Option<CellRange> = None;
            for address in sheet
                .cells()
                .map(|(a, _)| a)
                .chain(sheet.styles().map(|(a, _)| a))
                .chain(
                    self.spill_shapes(id)
                        .into_iter()
                        .flat_map(|(a, rows, cols)| {
                            [
                                a,
                                Address::new(a.row() + rows - 1, a.col() + cols - 1)
                                    .expect("bounded spill"),
                            ]
                        }),
                )
            {
                extent = Some(match extent {
                    None => CellRange::new(address, address),
                    Some(r) => CellRange::new(
                        Address::new(
                            r.first().row().min(address.row()),
                            r.first().col().min(address.col()),
                        )
                        .unwrap(),
                        Address::new(
                            r.last().row().max(address.row()),
                            r.last().col().max(address.col()),
                        )
                        .unwrap(),
                    ),
                });
            }
            extent.unwrap_or_else(|| {
                CellRange::new(Address::new(0, 0).unwrap(), Address::new(0, 0).unwrap())
            })
        });
        let hidden_rows = self
            .hidden_rows(id)?
            .into_iter()
            .chain(sheet.hidden_axes(super::Axis::Row))
            .collect();
        paginate(sheet, &settings, area, hidden_rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(text: &str) -> Address {
        Address::parse(text).unwrap()
    }
    fn range(x: &str, y: &str) -> CellRange {
        CellRange::new(a(x), a(y))
    }
    #[test]
    fn page_layout_uses_sparse_geometry_filtered_rows_and_manual_breaks() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        w.set(id, a("B2"), "Item").unwrap();
        w.set(id, a("D40"), "=SEQUENCE(2)").unwrap();
        let inferred = w.print_plan(id, None).unwrap();
        assert_eq!(inferred.area, range("B2", "D41"));
        assert!(inferred.pages.len() > 1);
        let p = PrintSettings {
            area: Some(range("A1", "D8")),
            row_breaks: vec![3],
            column_breaks: vec![2],
            paper: 1,
            landscape: true,
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        let plan = w.print_plan(id, None).unwrap();
        assert_eq!(
            plan.pages,
            vec![
                range("A1", "B3"),
                range("C1", "D3"),
                range("A4", "B8"),
                range("C4", "D8")
            ]
        );
        w.edit_axis(id, Axis::Row, 2, true).unwrap();
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().row_breaks,
            vec![4]
        );
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().area,
            Some(range("A1", "D9"))
        );
        w.undo().unwrap();
        assert_eq!(w.sheet(id).unwrap().print_settings(), Some(&p));
        w.redo().unwrap();
        w.undo().unwrap();
        w.edit_axis(id, Axis::Column, 2, false).unwrap();
        assert!(
            w.sheet(id)
                .unwrap()
                .print_settings()
                .unwrap()
                .column_breaks
                .is_empty()
        );
        w.undo().unwrap();
        w.set(id, a("A1"), "Status").unwrap();
        w.set(id, a("A2"), "yes").unwrap();
        w.set(id, a("A3"), "no").unwrap();
        w.filter(
            id,
            Some(crate::FilterRule::new(range("A1", "A3"), 0, "yes".into()).unwrap()),
        )
        .unwrap();
        let plan = w.print_plan(id, Some(range("A2", "B3"))).unwrap();
        assert!(plan.hidden_rows.contains(&2));
        assert_eq!(plan.pages.len(), 1);
        assert!(
            w.print_plan(id, Some(range("A3", "A3")))
                .unwrap()
                .pages
                .is_empty()
        );
        w.set_print_settings(id, None).unwrap();
        assert!(w.sheet(id).unwrap().print_settings().is_none());
    }
    #[test]
    fn report_labels_are_bounded_and_require_space_in_margins() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let mut p = PrintSettings {
            header: "Revenue & expenses | Q1".into(),
            footer: "Internal report".into(),
            page_numbers: true,
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert_eq!(w.sheet(id).unwrap().print_settings(), Some(&p));
        p.header = "bad\nline".into();
        assert!(p.validate().is_err());
        p.header = "a".repeat(129);
        assert!(p.validate().is_err());
        p.header = "&".repeat(128);
        assert!(p.validate().is_err());
        p.header = "Report".into();
        p.footer = "&".repeat(120);
        assert!(p.validate().is_err());
        p.footer = "Internal".into();
        p.margins[2] = 299;
        assert!(p.validate().is_err());
        p.header.clear();
        p.margins[3] = 299;
        assert!(p.validate().is_err());
        p.footer.clear();
        p.page_numbers = false;
        assert!(p.validate().is_ok());
    }
    #[test]
    fn print_title_rows_reserve_space_and_follow_row_edits() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let mut p = PrintSettings {
            area: Some(range("B2", "D45")),
            repeat_rows: Some((1, 2)),
            row_breaks: vec![20],
            scale: 150,
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        let plan = w.print_plan(id, None).unwrap();
        assert!(plan.pages.len() >= 2);
        assert_eq!(plan.repeat_rows, Some((1, 2)));
        assert!(plan.pages.iter().skip(1).all(|r| r.first().row() > 2));
        let with_titles = plan.pages.clone();
        p.repeat_rows = None;
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert_ne!(w.print_plan(id, None).unwrap().pages, with_titles);
        w.undo().unwrap();
        w.edit_axis(id, Axis::Row, 2, true).unwrap();
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().repeat_rows,
            Some((1, 3))
        );
        w.undo().unwrap();
        w.edit_axis(id, Axis::Row, 1, false).unwrap();
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().repeat_rows,
            Some((1, 1))
        );
        let mut p = w.sheet(id).unwrap().print_settings().unwrap().clone();
        p.repeat_rows = Some((2, 3));
        assert!(p.validate().is_err());
        p.repeat_rows = Some((1, 21));
        assert!(p.validate().is_err());
        p.repeat_rows = Some((1, 1));
        p.row_breaks = vec![2];
        assert!(p.validate().is_err());
        p.row_breaks.clear();
        w.set_print_settings(id, Some(p)).unwrap();
        assert!(w.print_plan(id, Some(range("A5", "B20"))).is_err());
    }
    #[test]
    fn repeated_titles_count_toward_physical_limits() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let mut p = PrintSettings {
            area: Some(range("A1", "T1000")),
            repeat_rows: Some((0, 19)),
            fit_width: true,
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert!(w.print_plan(id, None).is_err());
        p.repeat_rows = None;
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert!(w.print_plan(id, None).is_ok());
        p.area = Some(range("A1", "B20"));
        p.repeat_rows = Some((0, 1));
        p.fit_width = false;
        w.set_print_settings(id, Some(p.clone())).unwrap();
        w.resize_rows(id, 0, 1, Some(800)).unwrap();
        assert!(w.print_plan(id, None).is_err());
        w.hide_axis(id, Axis::Row, 0, 1, true).unwrap();
        assert!(w.print_plan(id, None).is_ok());
        p.area = None;
        assert!(p.validate().is_err());
        p.area = Some(range("A1", "B3"));
        p.repeat_rows = Some((0, 2));
        assert!(p.validate().is_err());
        p.repeat_rows = Some((0, 1));
        w.set_print_settings(id, Some(p)).unwrap();
        w.edit_axis(id, Axis::Row, 2, false).unwrap();
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().repeat_rows,
            None
        );
    }
    #[test]
    fn fit_width_uses_visible_columns_and_retains_manual_breaks() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let mut p = PrintSettings {
            area: Some(range("A1", "J20")),
            fit_width: true,
            column_breaks: vec![4],
            row_breaks: vec![10],
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        let plan = w.print_plan(id, None).unwrap();
        assert!(plan.scale < 100);
        assert_eq!(plan.pages, vec![range("A1", "J10"), range("A11", "J20")]);
        assert_eq!(
            w.sheet(id).unwrap().print_settings().unwrap().column_breaks,
            vec![4]
        );
        w.hide_axis(id, Axis::Column, 2, 9, true).unwrap();
        assert_eq!(w.print_plan(id, None).unwrap().scale, 100);
        w.hide_axis(id, Axis::Column, 2, 9, false).unwrap();
        p.area = Some(range("A1", "B3"));
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert_eq!(w.print_plan(id, None).unwrap().scale, 100);
        p.area = Some(range("A1", "XFD1"));
        w.set_print_settings(id, Some(p)).unwrap();
        assert!(w.print_plan(id, None).is_err());
    }
    #[test]
    fn percent_scale_changes_page_capacity_and_rejects_invalid_values() {
        let mut w = Workbook::default();
        let id = w.first_sheet();
        let mut p = PrintSettings {
            area: Some(range("A1", "J20")),
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert!(w.print_plan(id, None).unwrap().pages.len() > 1);
        p.scale = 50;
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert_eq!(
            w.print_plan(id, None).unwrap().pages,
            vec![range("A1", "J20")]
        );
        p.scale = 200;
        w.set_print_settings(id, Some(p.clone())).unwrap();
        assert!(w.print_plan(id, None).unwrap().pages.len() > 2);
        for invalid in [0, 9, 401] {
            p.scale = invalid;
            assert!(w.set_print_settings(id, Some(p.clone())).is_err());
        }
        w.undo().unwrap();
        assert_eq!(w.sheet(id).unwrap().print_settings().unwrap().scale, 50);
    }
    #[test]
    fn print_rejects_invalid_settings_and_unbounded_layout() {
        let mut p = PrintSettings::default();
        assert_eq!(p.dimensions(), Some((8500, 11000)));
        p.paper = 2;
        assert_eq!(p.dimensions(), Some((8500, 14000)));
        p.landscape = true;
        assert_eq!(p.dimensions(), Some((14000, 8500)));
        p.paper = 3;
        assert!(p.validate().is_err());
        p.paper = 0;
        p.margins[0] = 3001;
        assert!(p.validate().is_err());
        p.margins = [500; 4];
        for bad in [
            vec![0],
            vec![ROWS],
            vec![2, 1],
            vec![1, 1],
            (1..=129).collect(),
        ] {
            p.row_breaks = bad;
            assert!(p.validate().is_err());
        }
        p.row_breaks.clear();
        let mut w = Workbook::default();
        let id = w.first_sheet();
        assert_eq!(w.print_plan(id, None).unwrap().area, range("A1", "A1"));
        assert!(w.print_plan(999, None).is_err());
        assert!(w.set_print_settings(999, None).is_err());
        assert!(w.print_plan(id, Some(range("A1", "XFD1048576"))).is_err());
        w.resize_column(id, 0, 800).unwrap();
        assert!(w.print_plan(id, None).is_err());
        w.resize_column(id, 0, 128).unwrap();
        assert!(w.print_plan(id, Some(range("A1", "A20000"))).is_err());
        p.area = Some(range("XFD1048576", "XFD1048576"));
        p.row_breaks = vec![ROWS - 1];
        p.column_breaks = vec![COLS - 1];
        w.set_print_settings(id, Some(p)).unwrap();
        assert!(w.edit_axis(id, Axis::Row, 0, true).is_err());
        let p = PrintSettings {
            area: Some(range("B1", "B2")),
            row_breaks: vec![1],
            ..PrintSettings::default()
        };
        w.set_print_settings(id, Some(p)).unwrap();
        w.edit_axis(id, Axis::Column, 1, false).unwrap();
        assert!(
            w.sheet(id)
                .unwrap()
                .print_settings()
                .unwrap()
                .area
                .is_none()
        );
        assert!(sections(0, 129, &(1..130).collect::<Vec<_>>(), 10, 0, |_| 1).is_err());
        assert!(
            paginate(
                &Sheet::default(),
                &PrintSettings {
                    paper: 5,
                    ..PrintSettings::default()
                },
                range("A1", "A2"),
                BTreeSet::new()
            )
            .is_err()
        );
    }
}
