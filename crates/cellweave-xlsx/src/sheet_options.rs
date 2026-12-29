//! Shared worksheet metadata mapped to standard OOXML worksheet elements.
use super::{Address, Node, Result, XlsxError, xml_text};
use cellweave_core::RichCondition;
use cellweave_core::{
    Axis, COLS, CellRange, ConditionalRule, FilterRule, ROWS, Sheet, ValidationRule,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub(super) fn range_text(r: CellRange) -> String {
    format!("{}:{}", r.first(), r.last())
}
pub(super) fn range(s: &str) -> Result<CellRange> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let address = |v: &str| Address::parse(&v.replace('$', "")).ok_or(XlsxError::Workbook);
    Ok(CellRange::new(address(a)?, address(b)?))
}
fn number(n: &Node, key: &str, default: &str) -> Result<u32> {
    n.attr(key)
        .unwrap_or(default)
        .parse()
        .map_err(|_| XlsxError::Xml)
}
fn workbook<T>(r: std::result::Result<T, cellweave_core::CellError>) -> Result<T> {
    r.map_err(|_| XlsxError::Workbook)
}
const OPERATORS: [&str; 6] = [
    "greaterThan",
    "lessThan",
    "equal",
    "notEqual",
    "greaterThanOrEqual",
    "lessThanOrEqual",
];
const FILTER_OPERATORS: [&str; 5] = [
    "greaterThan",
    "greaterThanOrEqual",
    "lessThan",
    "lessThanOrEqual",
    "notEqual",
];
fn print_breaks(root: &Node, name: &str, full: u32) -> Result<Vec<u32>> {
    let mut result = Vec::new();
    if let Some(container) = root.child(name) {
        for b in container.named("brk") {
            if matches!(b.attr("man"), Some("1" | "true")) {
                if number(b, "min", "0")? != 0 || number(b, "max", &full.to_string())? != full {
                    return Err(XlsxError::Unsupported);
                }
                result.push(number(b, "id", "0")?);
            }
        }
    }
    result.sort_unstable();
    Ok(result)
}
const PAGE_NUMBER_FOOTER: &str = "&RPage &P of &N";

/// Narrow plain centered label subset; doubled ampersands are literal.
fn centered_label(text: &str) -> Option<String> {
    if text.is_empty() {
        return Some(String::new());
    }
    let mut chars = text.strip_prefix("&C")?.chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c == '&' && chars.next() != Some('&') {
            return None;
        }
        value.push(c);
    }
    Some(value)
}
fn read_print(root: &Node, sheet: &mut Sheet) -> Result<()> {
    let mut p = cellweave_core::PrintSettings::default();
    let mut present = false;
    if let Some(options) = root.child("printOptions") {
        present = true;
        p.gridlines = matches!(options.attr("gridLines"), Some("1" | "true"));
    } else {
        p.gridlines = false;
    }
    if let Some(margins) = root.child("pageMargins") {
        present = true;
        for (i, key) in ["left", "right", "top", "bottom"].iter().enumerate() {
            if let Some(value) = margins.attr(key) {
                let n = value.parse::<f64>().map_err(|_| XlsxError::Xml)?;
                if !n.is_finite() || !(0.0..=3.0).contains(&n) {
                    return Err(XlsxError::Unsupported);
                }
                p.margins[i] = (n * 1000.).round() as u16;
            }
        }
    }
    if let Some(setup) = root.child("pageSetup") {
        present = true;
        p.fit_width = root
            .child("sheetPr")
            .and_then(|p| p.child("pageSetUpPr"))
            .is_some_and(|p| matches!(p.attr("fitToPage"), Some("1" | "true")))
            && number(setup, "fitToWidth", "1")? == 1
            && number(setup, "fitToHeight", "1")? == 0;
        p.scale = number(setup, "scale", "100")?
            .try_into()
            .map_err(|_| XlsxError::Unsupported)?;
        p.paper = match number(setup, "paperSize", "1")? {
            0 | 1 => 0,
            9 => 1,
            5 => 2,
            _ => return Err(XlsxError::Unsupported),
        };
        p.landscape = match setup.attr("orientation") {
            None | Some("default" | "portrait") => false,
            Some("landscape") => true,
            _ => return Err(XlsxError::Unsupported),
        };
    }
    if let Some(hf) = root.child("headerFooter") {
        // Preserve only ordinary centered labels and our right page counter.
        // Other formatting/sections, images and first/even-page overrides are outside this subset.
        if !matches!(hf.attr("differentFirst"), Some("1" | "true"))
            && !matches!(hf.attr("differentOddEven"), Some("1" | "true"))
        {
            let mut candidate = p.clone();
            candidate.header = hf
                .child("oddHeader")
                .and_then(|n| centered_label(&n.text))
                .unwrap_or_default();
            if let Some(footer) = hf.child("oddFooter") {
                let content = footer.text.strip_suffix(PAGE_NUMBER_FOOTER);
                if let Some(label) = centered_label(content.unwrap_or(&footer.text)) {
                    candidate.footer = label;
                    candidate.page_numbers = content.is_some();
                }
            }
            if candidate.validate().is_ok() {
                p = candidate;
                present = true;
            }
        }
    }
    p.row_breaks = print_breaks(root, "rowBreaks", cellweave_core::COLS - 1)?;
    p.column_breaks = print_breaks(root, "colBreaks", cellweave_core::ROWS - 1)?;
    if present || !p.row_breaks.is_empty() || !p.column_breaks.is_empty() {
        sheet
            .set_print_settings(Some(p))
            .map_err(|_| XlsxError::Workbook)?;
    }
    Ok(())
}
fn write_print(xml: &mut String, sheet: &Sheet) -> Result<()> {
    if let Some(p) = sheet.print_settings() {
        let [l, r, t, b] = p.margins.map(|m| f64::from(m) / 1000.);
        let paper = [1, 9, 5][p.paper as usize];
        let orientation = if p.landscape { "landscape" } else { "portrait" };
        let fit = if p.fit_width {
            r#" fitToWidth="1" fitToHeight="0""#
        } else {
            ""
        };
        write!(xml,r#"<printOptions gridLines="{}"/><pageMargins left="{l:.3}" right="{r:.3}" top="{t:.3}" bottom="{b:.3}" header="0.25" footer="0.25"/><pageSetup paperSize="{paper}" orientation="{orientation}" scale="{}"{fit}/>"#,u8::from(p.gridlines),p.scale).unwrap();
        if !p.header.is_empty() || !p.footer.is_empty() || p.page_numbers {
            let label = |text: &str| {
                if text.is_empty() {
                    String::new()
                } else {
                    format!("&C{}", text.replace('&', "&&"))
                }
            };
            let header = label(&p.header);
            let mut footer = label(&p.footer);
            if p.page_numbers {
                footer.push_str(PAGE_NUMBER_FOOTER);
            }
            write!(
                xml,
                "<headerFooter><oddHeader>{}</oddHeader><oddFooter>{}</oddFooter></headerFooter>",
                xml_text(&header)?,
                xml_text(&footer)?
            )
            .unwrap();
        }
        for (name, breaks, full) in [
            ("rowBreaks", &p.row_breaks, cellweave_core::COLS - 1),
            ("colBreaks", &p.column_breaks, cellweave_core::ROWS - 1),
        ] {
            if breaks.is_empty() {
                continue;
            }
            write!(
                xml,
                r#"<{name} count="{}" manualBreakCount="{}">"#,
                breaks.len(),
                breaks.len()
            )
            .unwrap();
            for id in breaks {
                write!(xml, r#"<brk id="{id}" min="0" max="{full}" man="1"/>"#).unwrap();
            }
            write!(xml, "</{name}>").unwrap();
        }
    }
    Ok(())
}
fn flag(n: &Node, key: &str) -> Result<bool> {
    match n.attr(key) {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        _ => Err(XlsxError::Xml),
    }
}
#[derive(Clone, Copy, Default)]
struct AxisFlags {
    hidden: bool,
    outline: bool,
    collapsed: bool,
}
fn flags(node: &Node) -> Result<AxisFlags> {
    let level = number(node, "outlineLevel", "0")?;
    if level > 1 {
        return Err(XlsxError::Unsupported);
    }
    Ok(AxisFlags {
        hidden: flag(node, "hidden")?,
        outline: level == 1,
        collapsed: flag(node, "collapsed")?,
    })
}
fn restore_axes(sheet: &mut Sheet, axis: Axis, records: BTreeMap<u32, AxisFlags>) -> Result<()> {
    let outlined: Vec<_> = records
        .iter()
        .filter(|(_, f)| f.outline)
        .map(|(&i, _)| i)
        .collect();
    let mut collapsed_members = BTreeSet::new();
    let mut at = 0;
    while at < outlined.len() {
        let first = outlined[at];
        let mut last = first;
        at += 1;
        while at < outlined.len() && outlined[at] == last + 1 && !records[&outlined[at]].collapsed {
            last = outlined[at];
            at += 1;
        }
        if first == last {
            continue;
        }
        let marked = records.get(&(last + 1)).is_some_and(|f| f.collapsed);
        let collapsed = marked || (first..=last).all(|i| records[&i].hidden);
        workbook(sheet.set_axis_group(axis, first, last, Some(collapsed)))?;
        if collapsed {
            collapsed_members.extend(first..=last);
        }
    }
    let filter = sheet.filter().map(|f| f.range());
    for (i, f) in records {
        // With a standard autoFilter, hidden rows in its data region may have
        // been hidden by the filter rather than explicitly. Recompute those
        // from the live filter instead of permanently hiding matching rows.
        let filter_hidden =
            axis == Axis::Row && filter.is_some_and(|r| i > r.first().row() && i <= r.last().row());
        if f.hidden && !collapsed_members.contains(&i) && !filter_hidden {
            workbook(sheet.set_hidden_axes(axis, i, i, true))?;
        }
    }
    Ok(())
}
fn read_axes(root: &Node, sheet: &mut Sheet) -> Result<()> {
    let mut cols = BTreeMap::new();
    if let Some(group) = root.child("cols") {
        for c in group.named("col") {
            if c.attr("style").is_some_and(|s| s != "0") {
                return Err(XlsxError::Unsupported);
            }
            let first = number(c, "min", "0")?;
            let last = number(c, "max", "0")?;
            if first == 0 || first > last || last > COLS {
                return Err(XlsxError::Workbook);
            }
            let flags = flags(c)?;
            let pixels = if let Some(width) = c.attr("width") {
                let width = width.parse::<f64>().map_err(|_| XlsxError::Xml)?;
                if !width.is_finite() || !(0. ..=255.).contains(&width) {
                    return Err(XlsxError::Workbook);
                }
                Some((width * 7. + 5.).round().clamp(40., 800.) as u16)
            } else {
                None
            };
            for i in first - 1..last {
                if cols.insert(i, flags).is_some() {
                    return Err(XlsxError::Workbook);
                }
                if let Some(px) = pixels {
                    workbook(sheet.set_column_width(i, px))?;
                }
            }
        }
    }
    restore_axes(sheet, Axis::Column, cols)?;
    let mut rows = BTreeMap::new();
    for row in root
        .child("sheetData")
        .into_iter()
        .flat_map(|d| d.named("row"))
    {
        let flags = flags(row)?;
        if row.attr("ht").is_none() && !flags.hidden && !flags.outline && !flags.collapsed {
            continue;
        }
        let i = number(row, "r", "0")?;
        if i == 0 || i > ROWS || rows.insert(i - 1, flags).is_some() {
            return Err(XlsxError::Workbook);
        }
        if let Some(height) = row.attr("ht") {
            let height = height.parse::<f64>().map_err(|_| XlsxError::Xml)?;
            if !height.is_finite() || !(0. ..=600.).contains(&height) {
                return Err(XlsxError::Workbook);
            }
            let px = (height * 4. / 3.).round().clamp(
                f64::from(cellweave_core::MIN_ROW_HEIGHT),
                f64::from(cellweave_core::MAX_ROW_HEIGHT),
            ) as u16;
            workbook(sheet.set_row_heights(i - 1, i - 1, Some(px)))?;
        }
    }
    restore_axes(sheet, Axis::Row, rows)
}

fn dxf_color(node: &Node, dxfs: &[Option<u32>]) -> Result<u32> {
    dxfs.get(number(node, "dxfId", "0")? as usize)
        .copied()
        .flatten()
        .ok_or(XlsxError::Unsupported)
}
fn rich_color(node: &Node) -> Result<u32> {
    let color = node.attr("rgb").ok_or(XlsxError::Unsupported)?;
    if color.len() != 8 && color.len() != 6 {
        return Err(XlsxError::Unsupported);
    }
    Ok(u32::from_str_radix(color, 16).map_err(|_| XlsxError::Xml)? & 0xffffff)
}
fn explicit_cfvo(node: &Node) -> Result<(f64, f64)> {
    let values = node.named("cfvo").collect::<Vec<_>>();
    if values.len() != 2 || values.iter().any(|v| v.attr("type") != Some("num")) {
        return Err(XlsxError::Unsupported);
    }
    let parse = |v: &Node| {
        v.attr("val")
            .ok_or(XlsxError::Xml)?
            .parse::<f64>()
            .map_err(|_| XlsxError::Xml)
    };
    Ok((parse(values[0])?, parse(values[1])?))
}
fn read_rich_condition(node: &Node, r: CellRange, dxfs: &[Option<u32>]) -> Result<RichCondition> {
    let (kind, text, min, max, low, high) = match node.attr("type") {
        Some("containsText") => {
            if node.attr("operator").is_some_and(|op| op != "containsText") {
                return Err(XlsxError::Unsupported);
            }
            (
                0,
                node.attr("text").ok_or(XlsxError::Xml)?.to_owned(),
                0.,
                1.,
                0,
                dxf_color(node, dxfs)?,
            )
        }
        Some("duplicateValues") => (1, String::new(), 0., 1., 0, dxf_color(node, dxfs)?),
        Some("colorScale") => {
            let scale = node.require("colorScale")?;
            let (min, max) = explicit_cfvo(scale)?;
            let colors = scale.named("color").collect::<Vec<_>>();
            if colors.len() != 2 {
                return Err(XlsxError::Unsupported);
            }
            (
                2,
                String::new(),
                min,
                max,
                rich_color(colors[0])?,
                rich_color(colors[1])?,
            )
        }
        Some("dataBar") => {
            let bar = node.require("dataBar")?;
            let (min, max) = explicit_cfvo(bar)?;
            if bar
                .attr("showValue")
                .is_some_and(|v| matches!(v, "0" | "false"))
                || bar.attr("minLength").is_some_and(|v| v != "0")
                || bar.attr("maxLength").is_some_and(|v| v != "100")
            {
                return Err(XlsxError::Unsupported);
            }
            (
                3,
                String::new(),
                min,
                max,
                0,
                rich_color(bar.require("color")?)?,
            )
        }
        _ => return Err(XlsxError::Unsupported),
    };
    RichCondition::new(r, kind, text, min, max, low, high).ok_or(XlsxError::Workbook)
}
pub(super) fn read_options(root: &Node, sheet: &mut Sheet, dxfs: &[Option<u32>]) -> Result<()> {
    if let Some(p) = root
        .child("sheetViews")
        .and_then(|n| n.child("sheetView"))
        .and_then(|n| n.child("pane"))
    {
        if !matches!(p.attr("state"), Some("frozen" | "frozenSplit")) {
            return Err(XlsxError::Unsupported);
        }
        workbook(sheet.set_frozen(number(p, "ySplit", "0")?, number(p, "xSplit", "0")?))?;
    }
    if let Some(merges) = root.child("mergeCells") {
        for m in merges.named("mergeCell") {
            workbook(sheet.add_merged_range(range(m.attr("ref").ok_or(XlsxError::Xml)?)?))?;
        }
    }
    if let Some(filter) = root.child("autoFilter") {
        let r = range(filter.attr("ref").ok_or(XlsxError::Xml)?)?;
        let mut clauses = Vec::new();
        for c in filter.named("filterColumn") {
            let col = r
                .first()
                .col()
                .checked_add(number(c, "colId", "0")?)
                .ok_or(XlsxError::Workbook)?;
            if let Some(filters) = c.child("filters") {
                let mut values = filters.named("filter");
                let query = if let Some(v) = values.next() {
                    if values.next().is_some() || filters.attr("blank") == Some("1") {
                        return Err(XlsxError::Unsupported);
                    }
                    v.attr("val").ok_or(XlsxError::Xml)?
                } else if filters.attr("blank") == Some("1") {
                    ""
                } else {
                    return Err(XlsxError::Unsupported);
                };
                clauses.push((col, 0, query.to_owned()));
            } else if let Some(filters) = c.child("customFilters") {
                let mut values = filters.named("customFilter");
                let v = values.next().ok_or(XlsxError::Unsupported)?;
                if values.next().is_some() {
                    return Err(XlsxError::Unsupported);
                }
                let op = FILTER_OPERATORS
                    .iter()
                    .position(|o| Some(*o) == v.attr("operator"))
                    .ok_or(XlsxError::Unsupported)?;
                clauses.push((
                    col,
                    op as u8 + 1,
                    v.attr("val").ok_or(XlsxError::Xml)?.to_owned(),
                ));
            } else {
                return Err(XlsxError::Unsupported);
            }
        }
        if !clauses.is_empty() {
            let rule = FilterRule::advanced(r, clauses).ok_or(XlsxError::Workbook)?;
            workbook(sheet.set_filter(Some(rule)))?;
        }
    }
    // Priority one wins in OOXML. The engine applies conditions in reverse order
    // of preference (later rules override earlier rules).
    let mut conditions = Vec::new();
    let mut rich = Vec::new();
    for group in root.named("conditionalFormatting") {
        let r = range(group.attr("sqref").ok_or(XlsxError::Xml)?)?;
        for node in group.named("cfRule") {
            let priority = number(node, "priority", "1")?;
            if node.attr("type") == Some("cellIs") {
                let op = OPERATORS
                    .iter()
                    .position(|s| Some(*s) == node.attr("operator"))
                    .ok_or(XlsxError::Unsupported)? as u8;
                let threshold = node
                    .require("formula")?
                    .text
                    .parse()
                    .map_err(|_| XlsxError::Unsupported)?;
                let color = dxf_color(node, dxfs)?;
                conditions.push((
                    priority,
                    ConditionalRule::new(r.first(), r.last(), op, threshold, color)
                        .ok_or(XlsxError::Workbook)?,
                ));
            } else {
                rich.push((priority, read_rich_condition(node, r, dxfs)?));
            }
        }
    }
    conditions.sort_by_key(|(p, _)| std::cmp::Reverse(*p));
    rich.sort_by_key(|(p, _)| std::cmp::Reverse(*p));
    for (_, rule) in conditions {
        workbook(sheet.add_conditional_rule(rule))?;
    }
    for (_, rule) in rich {
        workbook(sheet.add_rich_condition(rule))?;
    }
    if let Some(rules) = root.child("dataValidations") {
        for node in rules.named("dataValidation") {
            let r = range(node.attr("sqref").ok_or(XlsxError::Xml)?)?;
            let formula = &node.require("formula1")?.text;
            let rule = match node.attr("type") {
                Some("list") => {
                    let list = formula
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .ok_or(XlsxError::Unsupported)?;
                    ValidationRule::new(r, list.split(',').map(str::to_owned).collect())
                }
                Some(kind @ ("whole" | "decimal" | "date")) => {
                    if node.attr("operator").is_some_and(|v| v != "between") {
                        return Err(XlsxError::Unsupported);
                    }
                    let kind = match kind {
                        "whole" => 0,
                        "decimal" => 1,
                        _ => 2,
                    };
                    let min = formula.parse::<f64>().map_err(|_| XlsxError::Unsupported)?;
                    let max = node
                        .require("formula2")?
                        .text
                        .parse::<f64>()
                        .map_err(|_| XlsxError::Unsupported)?;
                    ValidationRule::numeric(r, kind, min, max)
                }
                _ => return Err(XlsxError::Unsupported),
            }
            .ok_or(XlsxError::Workbook)?;
            workbook(sheet.add_validation(rule))?;
        }
    }
    read_axes(root, sheet)?;
    read_print(root, sheet)?;
    Ok(())
}
pub(super) fn write_before_data(xml: &mut String, sheet: &Sheet) {
    if sheet.print_settings().is_some_and(|p| p.fit_width) {
        xml.push_str(r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#);
    }
    let (rows, cols) = sheet.frozen();
    if rows != 0 || cols != 0 {
        let cell = Address::new(rows, cols).expect("bounded freeze");
        let pane = match (rows, cols) {
            (0, _) => "topRight",
            (_, 0) => "bottomLeft",
            _ => "bottomRight",
        };
        write!(xml,r#"<sheetViews><sheetView workbookViewId="0"><pane xSplit="{cols}" ySplit="{rows}" topLeftCell="{cell}" activePane="{pane}" state="frozen"/><selection pane="{pane}" activeCell="{cell}" sqref="{cell}"/></sheetView></sheetViews>"#).unwrap();
    }
    let hidden: BTreeSet<_> = sheet.hidden_axes(Axis::Column).into_iter().collect();
    let outlined: BTreeSet<_> = sheet
        .axis_groups(Axis::Column)
        .flat_map(|g| g.first..=g.last)
        .collect();
    let collapsed: BTreeSet<_> = sheet
        .axis_groups(Axis::Column)
        .filter(|g| g.collapsed && g.last + 1 < COLS)
        .map(|g| g.last + 1)
        .collect();
    let widths: BTreeMap<_, _> = sheet.column_widths().collect();
    let columns: BTreeSet<_> = widths
        .keys()
        .copied()
        .chain(hidden.iter().copied())
        .chain(outlined.iter().copied())
        .chain(collapsed.iter().copied())
        .collect();
    if !columns.is_empty() {
        xml.push_str("<cols>");
        for index in columns {
            let c = index + 1;
            write!(xml, r#"<col min="{c}" max="{c}""#).unwrap();
            if let Some(px) = widths.get(&index) {
                let width = (f64::from(*px) - 5.) / 7.;
                write!(xml, r#" width="{width:.8}" customWidth="1""#).unwrap();
            }
            if hidden.contains(&index) {
                xml.push_str(r#" hidden="1""#);
            }
            if outlined.contains(&index) {
                xml.push_str(r#" outlineLevel="1""#);
            }
            if collapsed.contains(&index) {
                xml.push_str(r#" collapsed="1""#);
            }
            xml.push_str("/>");
        }
        xml.push_str("</cols>");
    }
}
pub(super) fn write_after_data(
    xml: &mut String,
    sheet: &Sheet,
    colors: &std::collections::BTreeMap<u32, usize>,
) -> Result<()> {
    if sheet.protected() {
        xml.push_str(r#"<sheetProtection sheet="1" objects="1" scenarios="1"/>"#);
    }
    if let Some(f) = sheet.filter() {
        let r = range_text(f.range());
        write!(xml, r#"<autoFilter ref="{r}">"#).unwrap();
        for (col, op, query) in f.clauses() {
            let col = col - f.range().first().col();
            write!(xml, r#"<filterColumn colId="{col}">"#).unwrap();
            if *op != 0 {
                write!(
                    xml,
                    r#"<customFilters><customFilter operator="{}" val="{}"/></customFilters>"#,
                    FILTER_OPERATORS[*op as usize - 1],
                    xml_text(query)?
                )
                .unwrap();
            } else if query.is_empty() {
                xml.push_str(r#"<filters blank="1"/>"#);
            } else {
                write!(
                    xml,
                    r#"<filters><filter val="{}"/></filters>"#,
                    xml_text(query)?
                )
                .unwrap();
            }
            xml.push_str("</filterColumn>");
        }
        xml.push_str("</autoFilter>");
    }
    let count = sheet.merged_ranges().count();
    if count > 0 {
        write!(xml, r#"<mergeCells count="{count}">"#).unwrap();
        for r in sheet.merged_ranges() {
            write!(xml, r#"<mergeCell ref="{}"/>"#, range_text(r)).unwrap();
        }
        xml.push_str("</mergeCells>");
    }
    let count = sheet.conditional_rules().count();
    for (i, rule) in sheet.conditional_rules().enumerate() {
        let (a, b, op, threshold, color) = rule.parts();
        let dxf = colors[&color];
        let priority = count - i;
        write!(xml,r#"<conditionalFormatting sqref="{a}:{b}"><cfRule type="cellIs" dxfId="{dxf}" priority="{priority}" operator="{}"><formula>{threshold}</formula></cfRule></conditionalFormatting>"#,OPERATORS[op as usize]).unwrap();
    }
    let rich_count = sheet.rich_conditions().count();
    for (i, rule) in sheet.rich_conditions().enumerate() {
        let (kind, text, min, max, low, high) = rule.parts();
        let priority = count + rich_count - i;
        let range = range_text(rule.range());
        write!(xml, r#"<conditionalFormatting sqref="{range}">"#).unwrap();
        match kind{
            0=>{
                let dxf=colors.get(&high).ok_or(XlsxError::Workbook)?;
                let escaped=text.replace('~',"~~").replace('*',"~*").replace('?',"~?").replace('"',r#""""#);
                let a=rule.range().first();
                let formula=xml_text(&format!(r#"AND(ISTEXT({a}),ISNUMBER(SEARCH("{escaped}",{a})))"#))?;
                write!(xml,r#"<cfRule type="containsText" operator="containsText" text="{}" dxfId="{dxf}" priority="{priority}"><formula>{formula}</formula></cfRule>"#,xml_text(text)?).unwrap();
            }
            1=>{
                let dxf=colors.get(&high).ok_or(XlsxError::Workbook)?;
                write!(xml,r#"<cfRule type="duplicateValues" dxfId="{dxf}" priority="{priority}"/>"#).unwrap();
            }
            2=>write!(xml,r#"<cfRule type="colorScale" priority="{priority}"><colorScale><cfvo type="num" val="{min}"/><cfvo type="num" val="{max}"/><color rgb="FF{low:06X}"/><color rgb="FF{high:06X}"/></colorScale></cfRule>"#).unwrap(),
            _=>write!(xml,r#"<cfRule type="dataBar" priority="{priority}"><dataBar minLength="0" maxLength="100" showValue="1"><cfvo type="num" val="{min}"/><cfvo type="num" val="{max}"/><color rgb="FF{high:06X}"/></dataBar></cfRule>"#).unwrap(),
        }
        xml.push_str("</conditionalFormatting>");
    }
    let count = sheet.validations().count();
    if count > 0 {
        write!(xml, r#"<dataValidations count="{count}">"#).unwrap();
        for v in sheet.validations() {
            if let Some((kind, min, max)) = v.numeric_bounds() {
                let kind = ["whole", "decimal", "date"][kind as usize];
                write!(xml,r#"<dataValidation type="{kind}" operator="between" allowBlank="1" showErrorMessage="1" sqref="{}"><formula1>{min}</formula1><formula2>{max}</formula2></dataValidation>"#,range_text(v.range())).unwrap();
                continue;
            }
            if v.choices().iter().any(|c| c.contains([',', '"'])) {
                return Err(XlsxError::Unsupported);
            }
            let list = v.choices().join(",");
            if list.encode_utf16().count() > 253 {
                return Err(XlsxError::Unsupported);
            }
            write!(xml,r#"<dataValidation type="list" allowBlank="1" showErrorMessage="1" sqref="{}"><formula1>"{}"</formula1></dataValidation>"#,range_text(v.range()),xml_text(&list)?).unwrap();
        }
        xml.push_str("</dataValidations>");
    }
    super::annotations::write_links(xml, sheet)?;
    write_print(xml, sheet)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_xml;
    fn parse(options: &str) -> Result<Sheet> {
        let mut s = Sheet::default();
        read_options(
            &parse_xml(&format!("<worksheet>{options}</worksheet>"))?,
            &mut s,
            &[Some(0x112233)],
        )?;
        Ok(s)
    }
    #[test]
    fn invalid_or_complex_options_are_not_silently_discarded() {
        for options in [
            "<sheetViews><sheetView><pane state='split'/></sheetView></sheetViews>",
            "<cols><col min='1' max='1' width='5' outlineLevel='2'/></cols>",
            "<cols><col min='1' max='1' width='5' style='1'/></cols>",
            "<cols><col min='0' max='1' width='5'/></cols>",
            "<cols><col min='2' max='1' width='5'/></cols>",
            "<cols><col min='1' max='16385' width='5'/></cols>",
            "<cols><col min='1' max='1' width='NaN'/></cols>",
            "<cols><col min='1' max='1' width='256'/></cols>",
            "<autoFilter ref='A1:B4'><filterColumn/><filterColumn/></autoFilter>",
            "<autoFilter ref='A1:B4'><filterColumn><filters><filter val='a'/><filter val='b'/></filters></filterColumn></autoFilter>",
            "<autoFilter ref='A1:B4'><filterColumn><filters blank='1'><filter val='a'/></filters></filterColumn></autoFilter>",
            "<autoFilter ref='A1:B4'><filterColumn><filters/></filterColumn></autoFilter>",
            "<conditionalFormatting sqref='A1'><cfRule type='expression'/></conditionalFormatting>",
            "<dataValidations><dataValidation type='whole'/></dataValidations>",
            "<dataValidations><dataValidation type='list' sqref='A1'><formula1>B1:B2</formula1></dataValidation></dataValidations>",
        ] {
            assert!(parse(options).is_err(), "{options}");
        }
        assert!(
            parse("<autoFilter ref='A1:B4'/>")
                .unwrap()
                .filter()
                .is_none()
        );
        let s=parse("<autoFilter ref='A1:B4'><filterColumn><filters blank='1'/></filterColumn></autoFilter>").unwrap();
        assert_eq!(s.filter().unwrap().query(), "");
        let mut xml = String::new();
        write_after_data(&mut xml, &s, &Default::default()).unwrap();
        assert!(xml.contains("blank=\"1\""));
        for list in [
            vec!["a,b".to_owned()],
            vec!["a".repeat(128), "b".repeat(128)],
        ] {
            let mut sheet = Sheet::default();
            sheet
                .add_validation(
                    ValidationRule::new(
                        CellRange::new(Address::new(0, 0).unwrap(), Address::new(1, 0).unwrap()),
                        list,
                    )
                    .unwrap(),
                )
                .unwrap();
            assert_eq!(
                write_after_data(&mut String::new(), &sheet, &Default::default()),
                Err(XlsxError::Unsupported)
            );
        }
        let mut xml = String::new();
        let s=parse("<sheetViews><sheetView><pane state='frozenSplit' xSplit='2'/></sheetView></sheetViews>").unwrap();
        write_before_data(&mut xml, &s);
        assert!(xml.contains("topRight"));
    }
}

#[cfg(test)]
mod multiple_filter_tests {
    use super::*;
    #[test]
    fn advanced_filters_round_trip_and_unsupported_pairs_rejected() {
        let mut sheet = Sheet::default();
        let rule = FilterRule::advanced(
            range("A1:F4").unwrap(),
            vec![
                (0, 0, "west".into()),
                (1, 1, "3".into()),
                (2, 2, "3".into()),
                (3, 3, "3".into()),
                (4, 4, "3".into()),
                (5, 5, "3".into()),
            ],
        )
        .unwrap();
        sheet.set_filter(Some(rule.clone())).unwrap();
        let mut w = cellweave_core::Workbook::from_sheet(sheet);
        let encoded = crate::encode_xlsx(&w).unwrap();
        assert_eq!(
            crate::decode_xlsx(&encoded)
                .unwrap()
                .sheet(w.first_sheet())
                .unwrap()
                .filter(),
            Some(&rule)
        );
        w.filter(w.first_sheet(), None).unwrap();
        assert!(w.sheet(w.first_sheet()).unwrap().filter().is_none());
    }
}

#[cfg(test)]
mod print_layout_tests {
    use super::*;
    #[test]
    fn centered_header_subset_does_not_turn_formatting_into_text() {
        assert_eq!(centered_label(""), Some(String::new()));
        assert_eq!(centered_label("&C A && B "), Some(" A & B ".into()));
        assert!(centered_label("&C&Page").is_none());
        assert!(centered_label("&LLeft").is_none());
        let mut sheet = Sheet::default();
        let xml = crate::parse_xml("<worksheet><headerFooter><oddHeader>&amp;C&amp;G</oddHeader><oddFooter>&amp;RPage &amp;P of &amp;N</oddFooter></headerFooter></worksheet>").unwrap();
        read_options(&xml, &mut sheet, &[]).unwrap();
        let settings = sheet.print_settings().unwrap();
        assert!(settings.header.is_empty());
        assert!(settings.page_numbers);
        let xml = crate::parse_xml("<worksheet><pageMargins top=\"0.1\"/><headerFooter><oddHeader>&amp;CReport</oddHeader></headerFooter></worksheet>").unwrap();
        read_options(&xml, &mut sheet, &[]).unwrap();
        assert!(sheet.print_settings().unwrap().header.is_empty());
    }
    #[test]
    fn unsupported_print_variants_do_not_masquerade_as_supported_labels_or_fit() {
        for attr in ["differentFirst", "differentOddEven"] {
            let xml = crate::parse_xml(&format!(r#"<worksheet><pageMargins/><headerFooter {attr}="1"><oddHeader>&amp;CReport</oddHeader></headerFooter></worksheet>"#)).unwrap();
            let mut sheet = Sheet::default();
            read_options(&xml, &mut sheet, &[]).unwrap();
            assert!(sheet.print_settings().unwrap().header.is_empty());
        }
        for setup in [
            r#"fitToWidth="2" fitToHeight="0""#,
            r#"fitToWidth="1" fitToHeight="1""#,
        ] {
            let xml = crate::parse_xml(&format!(r#"<worksheet><sheetPr><pageSetUpPr fitToPage="true"/></sheetPr><pageSetup {setup}/></worksheet>"#)).unwrap();
            let mut sheet = Sheet::default();
            read_options(&xml, &mut sheet, &[]).unwrap();
            assert!(!sheet.print_settings().unwrap().fit_width);
        }
        let mut book = cellweave_core::Workbook::default();
        let id = book.first_sheet();
        for p in [
            cellweave_core::PrintSettings {
                header: "Header only".into(),
                ..Default::default()
            },
            cellweave_core::PrintSettings {
                footer: "Footer only".into(),
                ..Default::default()
            },
            cellweave_core::PrintSettings {
                page_numbers: true,
                ..Default::default()
            },
        ] {
            book.set_print_settings(id, Some(p.clone())).unwrap();
            let bytes = crate::encode_xlsx(&book).unwrap();
            assert_eq!(
                crate::decode_xlsx(&bytes)
                    .unwrap()
                    .sheet(id)
                    .unwrap()
                    .print_settings(),
                Some(&p)
            );
        }
    }
    #[test]
    fn standard_print_options_and_area_round_trip() {
        let mut book = cellweave_core::Workbook::default();
        let id = book.first_sheet();
        let p = cellweave_core::PrintSettings {
            area: Some(range("B2:D20").unwrap()),
            paper: 1,
            landscape: true,
            gridlines: false,
            margins: [230, 312, 441, 800],
            row_breaks: vec![8, 19],
            column_breaks: vec![3],
            scale: 75,
            fit_width: true,
            header: "Revenue & expenses | 2026".into(),
            footer: "Report <A>".into(),
            page_numbers: true,
            repeat_rows: Some((1, 2)),
        };
        book.rename_sheet(id, "O'Brien").unwrap();
        book.set_print_settings(id, Some(p.clone())).unwrap();
        let bytes = crate::encode_xlsx(&book).unwrap();
        let decoded = crate::decode_xlsx(&bytes).unwrap();
        assert_eq!(decoded.sheet(id).unwrap().print_settings(), Some(&p));
        assert_eq!(decoded.named_ranges().count(), 0);
        let mut sheet = Sheet::default();
        let xml=crate::parse_xml(r#"<worksheet><printOptions gridLines="1"/><pageMargins left="0.333"/><pageSetup paperSize="5" orientation="portrait"/><rowBreaks><brk id="20" man="0"/><brk id="8" man="true"/></rowBreaks></worksheet>"#).unwrap();
        read_options(&xml, &mut sheet, &[]).unwrap();
        assert_eq!(sheet.print_settings().unwrap().row_breaks, vec![8]);
        assert_eq!(sheet.print_settings().unwrap().paper, 2);
        for bad in [
            r#"<pageSetup paperSize="99"/>"#,
            r#"<pageSetup scale="0"/>"#,
            r#"<pageSetup scale="65536"/>"#,
            r#"<pageSetup scale="bad"/>"#,
            r#"<pageSetup orientation="diagonal"/>"#,
            r#"<pageMargins left="bad"/>"#,
            r#"<pageMargins left="-1"/>"#,
            r#"<rowBreaks><brk id="1" min="2" man="1"/></rowBreaks>"#,
            r#"<colBreaks><brk id="0" man="1"/></colBreaks>"#,
        ] {
            let xml = crate::parse_xml(&format!("<worksheet>{bad}</worksheet>")).unwrap();
            assert!(read_options(&xml, &mut sheet, &[]).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod print_filter_malformed_edges {
    use super::*;
    #[test]
    fn portrait_and_manual_only_print_settings_and_ambiguous_filter() {
        let mut sheet = Sheet::default();
        let options = crate::parse_xml(
            r#"<worksheet><rowBreaks><brk id="12" man="1"/></rowBreaks></worksheet>"#,
        )
        .unwrap();
        read_options(&options, &mut sheet, &[]).unwrap();
        let mut xml = String::new();
        write_after_data(&mut xml, &sheet, &Default::default()).unwrap();
        assert!(xml.contains("orientation=\"portrait\""));
        assert!(!xml.contains("<colBreaks"));
        for bad in [
            r#"<pageMargins left="NaN"/>"#,
            r#"<rowBreaks><brk id="1" max="10" man="1"/></rowBreaks>"#,
            r#"<autoFilter ref="A1:B4"><filterColumn><customFilters><customFilter operator="greaterThan" val="1"/><customFilter operator="lessThan" val="3"/></customFilters></filterColumn></autoFilter>"#,
        ] {
            let options = crate::parse_xml(&format!("<worksheet>{bad}</worksheet>")).unwrap();
            assert!(read_options(&options, &mut sheet, &[]).is_err());
        }
    }
}

#[cfg(test)]
mod axis_metadata_tests {
    use super::*;
    use crate::{Package, decode_xlsx, encode_xlsx, parse_xml};
    use cellweave_core::{Value, Workbook};
    #[test]
    fn row_heights_hidden_and_flat_outline_roundtrip() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        b.set(id, Address::new(0, 1).unwrap(), "20").unwrap();
        b.resize_rows(id, 1, 1, Some(61)).unwrap();
        b.hide_axis(id, Axis::Column, 1, 1, true).unwrap();
        b.hide_axis(id, Axis::Row, 3, 3, true).unwrap();
        b.set_axis_group(id, Axis::Row, 5, 7, Some(true)).unwrap();
        b.set_axis_group(id, Axis::Column, 3, 5, Some(false))
            .unwrap();
        let data = encode_xlsx(&b).unwrap();
        let p = Package::read(&data).unwrap();
        let xml = &p.parts["xl/worksheets/sheet1.xml"];
        assert!(xml.contains(r#"ht="45.7500" customHeight="1""#));
        assert!(xml.contains(r#"outlineLevel="1""#));
        assert!(xml.contains(r#"collapsed="1""#));
        let loaded = decode_xlsx(&data).unwrap();
        assert_eq!(
            loaded.value(id, Address::new(0, 1).unwrap()),
            Value::Number(20.)
        );
        for axis in [Axis::Row, Axis::Column] {
            let a = b.sheet(id).unwrap();
            let z = loaded.sheet(id).unwrap();
            assert_eq!(
                z.axis_groups(axis).collect::<Vec<_>>(),
                a.axis_groups(axis).collect::<Vec<_>>()
            );
            assert_eq!(z.hidden_axes(axis), a.hidden_axes(axis));
            assert_eq!(
                z.manual_hidden_axes(axis).collect::<Vec<_>>(),
                a.manual_hidden_axes(axis).collect::<Vec<_>>()
            );
            assert_eq!(
                z.explicit_row_heights().collect::<Vec<_>>(),
                a.explicit_row_heights().collect::<Vec<_>>()
            );
        }
    }
    #[test]
    fn invalid_axis_attributes_rejected_and_filtered_row_visibility_recalculated() {
        for xml in [
            "<worksheet><cols><col min='1' max='2' hidden='maybe'/></cols><sheetData/></worksheet>",
            "<worksheet><cols><col min='1' max='2'/><col min='2' max='3'/></cols><sheetData/></worksheet>",
            "<worksheet><sheetData><row r='0' ht='20'/></sheetData></worksheet>",
            "<worksheet><sheetData><row r='1' ht='NaN'/></sheetData></worksheet>",
            "<worksheet><sheetData><row r='1' ht='601'/></sheetData></worksheet>",
            "<worksheet><sheetData><row r='1' hidden='1'/><row r='1' hidden='1'/></sheetData></worksheet>",
            "<worksheet><sheetData><row r='1' outlineLevel='2'/></sheetData></worksheet>",
        ] {
            assert!(
                read_options(&parse_xml(xml).unwrap(), &mut Sheet::default(), &[]).is_err(),
                "{xml}"
            );
        }
        let mut sheet = Sheet::default();
        read_options(&parse_xml("<worksheet><sheetData><row r='2' hidden='true'/><row r='3' hidden='false'/><row r='6' hidden='1'/><row r='7' outlineLevel='1'/></sheetData><autoFilter ref='A1:B4'><filterColumn><filters><filter val='West'/></filters></filterColumn></autoFilter></worksheet>").unwrap(),&mut sheet,&[]).unwrap();
        assert_eq!(sheet.hidden_axes(Axis::Row), vec![5]);
    }
}

#[cfg(test)]
mod numeric_validation_tests {
    use super::*;
    use crate::{Package, decode_xlsx, encode_xlsx, parse_xml};
    use cellweave_core::Workbook;
    #[test]
    fn numeric_validations_roundtrip_standard_xlsx() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        for (i, min, max) in [(0, 1., 10.), (1, 0.5, 9.25), (2, 45292., 45657.)] {
            let r = CellRange::new(Address::new(0, i).unwrap(), Address::new(2, i).unwrap());
            b.add_validation(id, ValidationRule::numeric(r, i as u8, min, max).unwrap())
                .unwrap();
        }
        let data = encode_xlsx(&b).unwrap();
        let p = Package::read(&data).unwrap();
        let xml = &p.parts["xl/worksheets/sheet1.xml"];
        for kind in ["whole", "decimal", "date"] {
            assert!(xml.contains(&format!("type=\"{kind}\" operator=\"between\"")));
        }
        let z = decode_xlsx(&data).unwrap();
        assert_eq!(
            z.sheet(id).unwrap().validations().collect::<Vec<_>>(),
            b.sheet(id).unwrap().validations().collect::<Vec<_>>()
        );
        for xml in [
            "<dataValidation type='whole' operator='lessThan' sqref='A1'><formula1>1</formula1><formula2>2</formula2></dataValidation>",
            "<dataValidation type='decimal' sqref='A1'><formula1>A2</formula1><formula2>3</formula2></dataValidation>",
            "<dataValidation type='date' sqref='A1'><formula1>1</formula1><formula2>A2</formula2></dataValidation>",
            "<dataValidation type='whole' sqref='A1'><formula1>3</formula1><formula2>1</formula2></dataValidation>",
        ] {
            let root = parse_xml(&format!(
                "<worksheet><dataValidations>{xml}</dataValidations></worksheet>"
            ))
            .unwrap();
            assert!(read_options(&root, &mut Sheet::default(), &[]).is_err());
        }
    }
}

#[cfg(test)]
mod rich_interop_tests {
    use super::*;
    use crate::{Package, decode_xlsx, encode_xlsx, parse_xml};
    use cellweave_core::{Value, Workbook};
    #[test]
    fn explicit_rich_conditions_round_trip() {
        let mut b = Workbook::default();
        let id = b.first_sheet();
        let r = CellRange::new(Address::new(0, 0).unwrap(), Address::new(3, 0).unwrap());
        b.set(id, Address::new(0, 0).unwrap(), "50").unwrap();
        for (kind, text, min, max, low, high) in [
            (0, "x*\"&?", 0., 1., 0, 0xabffff),
            (1, "", 0., 1., 0, 0xee4422),
            (2, "", 0., 100., 0, 0xffffff),
            (3, "", 0., 100., 0, 0x006644),
        ] {
            b.rich_condition(
                id,
                RichCondition::new(r, kind, text.into(), min, max, low, high).unwrap(),
            )
            .unwrap();
        }
        let data = encode_xlsx(&b).unwrap();
        let package = Package::read(&data).unwrap();
        let xml = &package.parts["xl/worksheets/sheet1.xml"];
        for kind in ["containsText", "duplicateValues", "colorScale", "dataBar"] {
            assert!(xml.contains(&format!("type=\"{kind}\"")));
        }
        let z = decode_xlsx(&data).unwrap();
        assert_eq!(z.value(id, r.first()), Value::Number(50.));
        assert_eq!(z.data_bar(id, r.first()), Some((0x006644, 500)));
        assert_eq!(
            z.sheet(id).unwrap().rich_conditions().collect::<Vec<_>>(),
            b.sheet(id).unwrap().rich_conditions().collect::<Vec<_>>()
        );
    }
    #[test]
    fn unsupported_color_scales_and_bars_are_rejected() {
        for rule in [
            "<cfRule type='colorScale'><colorScale><cfvo type='min'/><cfvo type='max'/><color rgb='FF001122'/><color rgb='FF112233'/></colorScale></cfRule>",
            "<cfRule type='colorScale'><colorScale><cfvo type='num' val='0'/><cfvo type='num' val='1'/><color rgb='FF112233'/></colorScale></cfRule>",
            "<cfRule type='dataBar'><dataBar showValue='0'><cfvo type='num' val='0'/><cfvo type='num' val='1'/><color rgb='FF112233'/></dataBar></cfRule>",
            "<cfRule type='dataBar'><dataBar minLength='10'><cfvo type='num' val='0'/><cfvo type='num' val='1'/><color rgb='FF112233'/></dataBar></cfRule>",
            "<cfRule type='dataBar'><dataBar maxLength='50'><cfvo type='num' val='0'/><cfvo type='num' val='1'/><color rgb='FF112233'/></dataBar></cfRule>",
            "<cfRule type='dataBar'><dataBar><cfvo type='num' val='0'/><cfvo type='num' val='x'/><color rgb='FF112233'/></dataBar></cfRule>",
            "<cfRule type='colorScale'><colorScale><cfvo type='num' val='0'/><cfvo type='num' val='1'/><color rgb='bad'/><color rgb='FF112233'/></colorScale></cfRule>",
            "<cfRule type='containsText' operator='notContains' text='a' dxfId='0'/>",
        ] {
            let xml = format!(
                "<worksheet><conditionalFormatting sqref='A1:A3'>{rule}</conditionalFormatting></worksheet>"
            );
            assert!(
                read_options(
                    &parse_xml(&xml).unwrap(),
                    &mut Sheet::default(),
                    &[Some(0x112233)]
                )
                .is_err(),
                "{rule}"
            );
        }
    }
}
