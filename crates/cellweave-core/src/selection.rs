//! Bounded, deterministic status-bar aggregates for selected cells.
use crate::{Address, CellError, CellRange, CellRef, MAX_WORK, SheetId, Value, Workbook};
use std::collections::BTreeSet;

pub const MAX_SUMMARY_CELLS: u64 = 4096;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectionSummary {
    pub cells: usize,
    pub nonblank: usize,
    pub numeric: usize,
    pub errors: usize,
    pub sum: Option<f64>,
    pub average: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Workbook {
    /// Inclusive rectangles, including hidden cells, with overlaps counted once.
    /// Reject excessive work before evaluating any cells. Text and booleans
    /// count as nonblank, but not numeric; errors are counted separately.
    pub fn selection_summary(
        &self,
        sheet: SheetId,
        ranges: &[CellRange],
    ) -> Option<SelectionSummary> {
        if ranges.is_empty()
            || ranges.len() > 16
            || ranges.iter().map(|r| r.area()).sum::<u64>() > MAX_SUMMARY_CELLS
            || self.sheet(sheet).is_none()
        {
            return None;
        }
        let mut addresses = BTreeSet::new();
        for range in ranges {
            for row in range.first().row()..=range.last().row() {
                for col in range.first().col()..=range.last().col() {
                    addresses.insert(Address::new(row, col).expect("validated rectangle"));
                }
            }
        }
        let mut summary = SelectionSummary {
            cells: addresses.len(),
            ..Default::default()
        };
        let mut sum = 0.;
        let mut evaluation = self.audit_evaluation(MAX_WORK);
        for address in addresses {
            let value = match evaluation.cell(CellRef { sheet, address }) {
                Ok(v) => v,
                Err(CellError::Limit) => return None,
                Err(e) => Value::Error(e),
            };
            evaluation.cache.clear();
            // Evaluation resolves array anchors and children through the
            // existing spill state, so each address contributes its scalar.
            if value == Value::Blank {
                continue;
            }
            summary.nonblank += 1;
            match value {
                Value::Number(n) => {
                    summary.numeric += 1;
                    sum += n;
                    summary.min = Some(summary.min.map_or(n, |v| v.min(n)));
                    summary.max = Some(summary.max.map_or(n, |v| v.max(n)));
                }
                Value::Error(_) => summary.errors += 1,
                _ => {}
            }
        }
        if summary.numeric > 0 && sum.is_finite() {
            summary.sum = Some(sum);
            summary.average = Some(sum / summary.numeric as f64);
        }
        Some(summary)
    }
}
