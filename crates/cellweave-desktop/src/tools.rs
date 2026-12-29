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
fn column(text: &str) -> Result<u32> {
    cellweave_core::Address::parse(&format!("{}1", text.trim()))
        .map(|a| a.col())
        .ok_or("Expected column letters".into())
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
            "protect" => self.book.protect_sheet(id, true),
            "unprotect" => self.book.protect_sheet(id, false),
            "note" | "link" => {
                let existing = self.sheet().annotation(a).cloned().unwrap_or_default();
                let (note, link) = if verb == "note" {
                    (arg, existing.link())
                } else {
                    (existing.note(), arg)
                };
                let value = cellweave_core::CellAnnotation::new(note, link)
                    .ok_or("Invalid note or link")?;
                self.book.annotate(id, a, value)
            }
            "inspect-note" => {
                let info = self.sheet().annotation(a).cloned().unwrap_or_default();
                self.status = format!("Note: {} | Link: {}", info.note(), info.link());
                return Ok(());
            }
            "insert-row" => self.book.edit_axis(id, Axis::Row, a.row(), true),
            "delete-row" => self.book.edit_axis(id, Axis::Row, a.row(), false),
            "insert-col" => self.book.edit_axis(id, Axis::Column, a.col(), true),
            "delete-col" => self.book.edit_axis(id, Axis::Column, a.col(), false),
            "height" => self
                .book
                .resize_rows(id, a.row(), b.row(), Some(number(arg)?)),
            "auto-height" => self.book.resize_rows(id, a.row(), b.row(), None),
            "hide-rows" => self.book.hide_axis(id, Axis::Row, a.row(), b.row(), true),
            "show-rows" => self.book.hide_axis(id, Axis::Row, a.row(), b.row(), false),
            "hide-cols" => self
                .book
                .hide_axis(id, Axis::Column, a.col(), b.col(), true),
            "show-cols" => self
                .book
                .hide_axis(id, Axis::Column, a.col(), b.col(), false),
            "group-rows" => self
                .book
                .set_axis_group(id, Axis::Row, a.row(), b.row(), Some(false)),
            "collapse-rows" => {
                self.book
                    .set_axis_group(id, Axis::Row, a.row(), b.row(), Some(true))
            }
            "ungroup-rows" => self
                .book
                .set_axis_group(id, Axis::Row, a.row(), b.row(), None),
            "group-cols" => {
                self.book
                    .set_axis_group(id, Axis::Column, a.col(), b.col(), Some(false))
            }
            "collapse-cols" => {
                self.book
                    .set_axis_group(id, Axis::Column, a.col(), b.col(), Some(true))
            }
            "ungroup-cols" => self
                .book
                .set_axis_group(id, Axis::Column, a.col(), b.col(), None),
            "validate-number" => {
                let mut args = arg.split_whitespace();
                let kind = choice(
                    args.next().ok_or("Use whole, decimal or date")?,
                    &["whole", "decimal", "date"],
                )? as u8;
                let min = number(args.next().ok_or("Enter minimum")?)?;
                let max = number(args.next().ok_or("Enter maximum")?)?;
                if args.next().is_some() {
                    return Err("Too many bounds".into());
                }
                let rule = ValidationRule::numeric(r, kind, min, max).ok_or("Invalid bounds")?;
                self.book.add_validation(id, rule)
            }
            "contains" | "duplicates" | "scale" | "bar" => {
                let (kind, text, min, max, low, high) = match verb {
                    "contains" => {
                        let (color, text) = pair(arg)?;
                        (0, text.trim().to_owned(), 0., 1., 0, rgb(color.trim())?)
                    }
                    "duplicates" => (1, String::new(), 0., 1., 0, rgb(arg)?),
                    "scale" => {
                        let fields: Vec<_> = arg.split_whitespace().collect();
                        let [min, max, low, high] = fields.as_slice() else {
                            return Err("Use scale MIN MAX LOW HIGH".into());
                        };
                        (
                            2,
                            String::new(),
                            number(min)?,
                            number(max)?,
                            rgb(low)?,
                            rgb(high)?,
                        )
                    }
                    _ => {
                        let fields: Vec<_> = arg.split_whitespace().collect();
                        let [min, max, color] = fields.as_slice() else {
                            return Err("Use bar MIN MAX COLOR".into());
                        };
                        (3, String::new(), number(min)?, number(max)?, 0, rgb(color)?)
                    }
                };
                let rule = cellweave_core::RichCondition::new(r, kind, text, min, max, low, high)
                    .ok_or("Invalid rule")?;
                self.book.rich_condition(id, rule)
            }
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
                choice(
                    arg,
                    &[
                        "general",
                        "number",
                        "currency",
                        "percent",
                        "date",
                        "accounting",
                        "scientific",
                        "time",
                        "elapsed",
                    ],
                )
                .or_else(|_| number::<u32>(arg))?,
            ),
            "sort" => self
                .book
                .sort_rows(id, r, a.col(), choice(arg, &["asc", "desc"])? == 1),
            "table-sort" => {
                let (name, fields) = pair(arg)?;
                let (key, dir) = fields
                    .trim()
                    .split_once(' ')
                    .ok_or("Use table-sort NAME | A asc")?;
                self.book.sort_table(
                    name.trim(),
                    column(key)?,
                    choice(dir.trim(), &["asc", "desc"])? == 1,
                )
            }
            "table-filter" => {
                let (name, fields) = pair(arg)?;
                let mut fields = fields.trim().splitn(3, ' ');
                let key = column(fields.next().unwrap_or_default())?;
                let op = choice(
                    fields.next().ok_or("Use table-filter NAME | A eq West")?,
                    &["eq", "gt", "ge", "lt", "le", "ne"],
                )? as u8;
                self.book.filter_table(
                    name.trim(),
                    Some((key, op, fields.next().unwrap_or_default().to_owned())),
                )
            }
            "table-unfilter" => self.book.filter_table(arg, None),
            "sort-keys" => {
                let keys = arg
                    .split(',')
                    .map(|k| {
                        let (col, direction) =
                            k.trim().split_once(' ').ok_or("Use A asc, B desc")?;
                        Ok((
                            column(col)?,
                            choice(direction.trim(), &["asc", "desc"])? == 1,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                self.book.sort_rows_by(id, r, &keys)
            }
            "dedupe" => {
                let keys = arg.split(',').map(column).collect::<Result<Vec<_>>>()?;
                self.book.remove_duplicates(id, r, &keys).map(|_| ())
            }
            "split" => {
                let ch = match arg {
                    "tab" => '\t',
                    "space" => ' ',
                    _ => {
                        let mut chars = arg.chars();
                        let ch = chars.next().ok_or("Enter a delimiter")?;
                        if chars.next().is_some() {
                            return Err("Enter a single delimiter".into());
                        }
                        ch
                    }
                };
                self.book.text_to_columns(id, r, ch).map(|_| ())
            }
            "filter-all" => {
                let clauses = arg
                    .split('|')
                    .map(|clause| {
                        let mut fields = clause.trim().splitn(3, ' ');
                        let col = column(fields.next().unwrap_or_default())?;
                        let op = choice(
                            fields.next().ok_or("Use A eq West | B ge 10")?,
                            &["eq", "gt", "ge", "lt", "le", "ne"],
                        )? as u8;
                        Ok((col, op, fields.next().unwrap_or_default().to_owned()))
                    })
                    .collect::<Result<Vec<_>>>()?;
                self.book.filter(
                    id,
                    Some(FilterRule::advanced(r, clauses).ok_or("Invalid filter conditions")?),
                )
            }
            "print-area" | "print-paper" | "print-margin" | "print-break-row"
            | "print-break-col" => {
                let mut p = self.sheet().print_settings().cloned().unwrap_or_default();
                match verb {
                    "print-area" => p.area = if arg == "clear" { None } else { Some(r) },
                    "print-paper" => {
                        let (paper, orientation) = arg
                            .split_once(' ')
                            .ok_or("Use print-paper letter portrait")?;
                        p.paper = choice(paper, &["letter", "a4", "legal"])? as u8;
                        p.landscape = choice(orientation, &["portrait", "landscape"])? == 1;
                    }
                    "print-margin" => {
                        p.margins = arg
                            .split_whitespace()
                            .map(number::<u16>)
                            .collect::<Result<Vec<_>>>()?
                            .try_into()
                            .map_err(
                                |_| "Enter four thousandths-of-inch margins: left right top bottom",
                            )?;
                    }
                    _ => {
                        let (list, index) = if verb == "print-break-row" {
                            (&mut p.row_breaks, a.row())
                        } else {
                            (&mut p.column_breaks, a.col())
                        };
                        match list.binary_search(&index) {
                            Ok(i) => {
                                list.remove(i);
                            }
                            Err(i) => list.insert(i, index),
                        }
                    }
                }
                self.book.set_print_settings(id, Some(p))
            }
            "print-reset" => self.book.set_print_settings(id, None),
            "print-plan" => {
                let plan = self.book.print_plan(id, None).map_err(error)?;
                self.status = format!(
                    "Print area {}:{} · {} page(s)",
                    plan.area.first(),
                    plan.area.last(),
                    plan.pages.len()
                );
                return Ok(());
            }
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
            "find-book" => {
                let (sheet, found) = self
                    .book
                    .find_next_workbook(id, arg, self.selected.address(), false)
                    .map_err(error)?
                    .ok_or("No matching input")?;
                self.select_sheet(sheet);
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
            "replace-book" => {
                let (from, to) = pair(arg)?;
                let count = self
                    .book
                    .replace_all_workbook(from.trim(), to.trim(), false)
                    .map_err(error)?;
                self.changed();
                self.status = format!("Replaced {count} cells");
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
                let kind = choice(
                    kind,
                    &[
                        "column",
                        "bar",
                        "line",
                        "pie",
                        "scatter",
                        "area",
                        "stacked-column",
                        "stacked-bar",
                        "combo",
                        "trendline",
                        "histogram",
                        "sparkline",
                    ],
                )? as u8;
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
