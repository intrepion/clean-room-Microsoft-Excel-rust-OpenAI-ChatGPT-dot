//! Native worksheet commands. All model changes delegate to shared transactions.
use super::{Editor, Grid, Position};
use cellweave_core::{
    Axis, ChartSpec, ConditionalRule, FilterRule, ValidationRule, WorkbookEditError,
};
type Result<T> = std::result::Result<T, String>;
fn number<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.parse().map_err(|_| "Expected a number".into())
}
fn rgb(text: &str) -> Result<u32> {
    u32::from_str_radix(text.trim_start_matches('#'), 16)
        .map_err(|_| "Expected an RGB hex color".into())
}
fn pair(text: &str) -> Result<(&str, &str)> {
    text.split_once('|')
        .ok_or_else(|| "Separate the two values with |".into())
}
fn choice(text: &str, options: &[&str]) -> Result<u32> {
    options
        .iter()
        .position(|s| *s == text)
        .map(|i| i as u32)
        .ok_or_else(|| "Unknown option".into())
}
fn error(e: WorkbookEditError) -> String {
    e.to_string()
}
impl Editor {
    /// Run a documented command against the current selection. Failed commands
    /// leave the worksheet unchanged; each successful edit is one undo unit.
    pub fn apply_tool(&mut self, command: &str, g: Grid) -> Result<()> {
        let (verb, arg) = command
            .trim()
            .split_once(' ')
            .unwrap_or((command.trim(), ""));
        let arg = arg.trim();
        let r = self.selection();
        let a = r.first();
        let b = r.last();
        let id = self.active;
        let result = match verb {
            "insert-row" => self.book.edit_axis(id, Axis::Row, a.row(), true),
            "delete-row" => self.book.edit_axis(id, Axis::Row, a.row(), false),
            "insert-col" => self.book.edit_axis(id, Axis::Column, a.col(), true),
            "delete-col" => self.book.edit_axis(id, Axis::Column, a.col(), false),
            "width" => self.book.resize_column(id, a.col(), number(arg)?),
            "merge" => self.book.merge(id, r),
            "unmerge" => self.book.unmerge(id, r),
            "plain" => self.book.format_range(id, a, b, 7, 0),
            "bold" | "italic" | "underline" | "wrap" | "border" => {
                let bit = 1 << choice(verb, &["bold", "italic", "underline", "wrap", "border"])?;
                let field = 8 + usize::from(self.sheet().style(a).words()[0] & bit != 0);
                self.book.format_range(id, a, b, field, bit)
            }
            "font" => self
                .book
                .format_range(id, a, b, 1, choice(arg, &["sans", "serif", "mono"])?),
            "size" => self.book.format_range(id, a, b, 2, number(arg)?),
            "fg" => self.book.format_range(id, a, b, 3, rgb(arg)?),
            "bg" => self.book.format_range(id, a, b, 4, rgb(arg)?),
            "align" => self.book.format_range(
                id,
                a,
                b,
                5,
                choice(arg, &["default", "left", "center", "right"])?,
            ),
            "number" => self.book.format_range(
                id,
                a,
                b,
                6,
                choice(arg, &["general", "number", "currency", "percent", "date"])?,
            ),
            "sort" => self
                .book
                .sort_rows(id, r, a.col(), choice(arg, &["asc", "desc"])? == 1),
            "filter" => self.book.filter(
                id,
                Some(
                    FilterRule::new(r, a.col(), arg.into())
                        .ok_or("Select a table with a header and data rows")?,
                ),
            ),
            "unfilter" => self.book.filter(id, None),
            "freeze" => self.book.freeze(id, a.row(), a.col()),
            "unfreeze" => self.book.freeze(id, 0, 0),
            "condition" => {
                let (op, rest) = arg.split_once(' ').ok_or("Use condition gt 10 | ff0000")?;
                let (value, color) = pair(rest)?;
                let op = choice(op, &["gt", "lt", "eq", "ne", "ge", "le"])? as u8;
                let rule =
                    ConditionalRule::new(a, b, op, number(value.trim())?, rgb(color.trim())?)
                        .ok_or("Invalid conditional fill")?;
                self.book.conditional_rule(id, rule)
            }
            "clear-conditions" => self.book.clear_conditions(id, a, b),
            "list" => {
                let values = arg.split('|').map(|s| s.trim().to_owned()).collect();
                let rule = ValidationRule::new(r, values).ok_or("Invalid validation choices")?;
                self.book.add_validation(id, rule)
            }
            "clear-list" => self.book.clear_validation(id, r),
            "choose" => {
                self.set_cell(self.selected, arg)?;
                return Ok(());
            }
            "find" => {
                let found = self
                    .book
                    .find_next(id, arg, self.selected.address(), false)
                    .map_err(error)?
                    .ok_or("No matching input")?;
                self.select(
                    Position {
                        row: found.row(),
                        col: found.col(),
                    },
                    g,
                );
                self.status = format!("Found {found}");
                return Ok(());
            }
            "replace" => {
                let (from, to) = pair(arg)?;
                let count = self
                    .book
                    .replace_all(id, from.trim(), to.trim(), false)
                    .map_err(error)?;
                self.changed();
                self.status = format!("Replaced {count} cells");
                return Ok(());
            }
            "chart" | "chart-edit" => {
                let (index, rest) = match verb {
                    "chart" => (self.sheet().charts().count(), arg),
                    _ => {
                        let (index, rest) =
                            arg.split_once(' ').ok_or("Use chart-edit 1 column Title")?;
                        (
                            number::<usize>(index)?
                                .checked_sub(1)
                                .ok_or("Chart numbers begin at 1")?,
                            rest,
                        )
                    }
                };
                let (kind, title) = rest.split_once(' ').unwrap_or((rest, ""));
                let kind = choice(kind, &["column", "bar", "line", "pie", "scatter"])? as u8;
                let chart = ChartSpec::new(r, kind, title.into())
                    .ok_or("Select a table with headers and numeric data")?;
                self.book.edit_chart(id, index, Some(chart))
            }
            "chart-remove" => self.book.edit_chart(
                id,
                number::<usize>(arg)?
                    .checked_sub(1)
                    .ok_or("Chart numbers begin at 1")?,
                None,
            ),
            _ => return Err("Unknown worksheet command".into()),
        };
        result.map_err(error)?;
        self.changed();
        self.status = format!("Applied {verb}");
        Ok(())
    }
}
