//! Shared worksheet metadata mapped to standard OOXML worksheet elements.
use super::{Address, Node, Result, XlsxError, xml_text};
use cellweave_core::{COLS, CellRange, ConditionalRule, FilterRule, Sheet, ValidationRule};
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
    p.row_breaks = print_breaks(root, "rowBreaks", cellweave_core::COLS - 1)?;
    p.column_breaks = print_breaks(root, "colBreaks", cellweave_core::ROWS - 1)?;
    if present || !p.row_breaks.is_empty() || !p.column_breaks.is_empty() {
        sheet
            .set_print_settings(Some(p))
            .map_err(|_| XlsxError::Workbook)?;
    }
    Ok(())
}
fn write_print(xml: &mut String, sheet: &Sheet) {
    if let Some(p) = sheet.print_settings() {
        let [l, r, t, b] = p.margins.map(|m| f64::from(m) / 1000.);
        let paper = [1, 9, 5][p.paper as usize];
        let orientation = if p.landscape { "landscape" } else { "portrait" };
        write!(xml,r#"<printOptions gridLines="{}"/><pageMargins left="{l:.3}" right="{r:.3}" top="{t:.3}" bottom="{b:.3}" header="0.25" footer="0.25"/><pageSetup paperSize="{paper}" orientation="{orientation}"/>"#,u8::from(p.gridlines)).unwrap();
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
    if let Some(cols) = root.child("cols") {
        for c in cols.named("col") {
            if c.attr("hidden") == Some("1") || c.attr("style").is_some_and(|s| s != "0") {
                return Err(XlsxError::Unsupported);
            }
            let a = number(c, "min", "0")?;
            let b = number(c, "max", "0")?;
            let width = c
                .attr("width")
                .ok_or(XlsxError::Xml)?
                .parse::<f64>()
                .map_err(|_| XlsxError::Xml)?;
            if a == 0 || a > b || b > COLS || !width.is_finite() || !(0. ..=255.).contains(&width) {
                return Err(XlsxError::Workbook);
            }
            // Excel stores character widths, Cellweave pixels. Use standard
            // seven-pixel digit advance + margin, clamped to the editor limits.
            let pixels = (width * 7. + 5.).round().clamp(40., 800.) as u16;
            for i in a - 1..b {
                workbook(sheet.set_column_width(i, pixels))?;
            }
        }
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
    for group in root.named("conditionalFormatting") {
        let r = range(group.attr("sqref").ok_or(XlsxError::Xml)?)?;
        for node in group.named("cfRule") {
            if node.attr("type") != Some("cellIs") {
                return Err(XlsxError::Unsupported);
            }
            let op = OPERATORS
                .iter()
                .position(|s| Some(*s) == node.attr("operator"))
                .ok_or(XlsxError::Unsupported)? as u8;
            let threshold = node
                .require("formula")?
                .text
                .parse()
                .map_err(|_| XlsxError::Unsupported)?;
            let color = dxfs
                .get(number(node, "dxfId", "0")? as usize)
                .copied()
                .flatten()
                .ok_or(XlsxError::Unsupported)?;
            let rule = ConditionalRule::new(r.first(), r.last(), op, threshold, color)
                .ok_or(XlsxError::Workbook)?;
            conditions.push((number(node, "priority", "1")?, rule));
        }
    }
    conditions.sort_by_key(|(p, _)| std::cmp::Reverse(*p));
    for (_, rule) in conditions {
        workbook(sheet.add_conditional_rule(rule))?;
    }
    if let Some(rules) = root.child("dataValidations") {
        for node in rules.named("dataValidation") {
            if node.attr("type") != Some("list") {
                return Err(XlsxError::Unsupported);
            }
            let r = range(node.attr("sqref").ok_or(XlsxError::Xml)?)?;
            let formula = &node.require("formula1")?.text;
            let list = formula
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .ok_or(XlsxError::Unsupported)?;
            let rule = ValidationRule::new(r, list.split(',').map(str::to_owned).collect())
                .ok_or(XlsxError::Workbook)?;
            workbook(sheet.add_validation(rule))?;
        }
    }
    read_print(root, sheet)?;
    Ok(())
}
pub(super) fn write_before_data(xml: &mut String, sheet: &Sheet) {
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
    if sheet.column_widths().next().is_some() {
        xml.push_str("<cols>");
        for (col, px) in sheet.column_widths() {
            let c = col + 1;
            let width = (f64::from(px) - 5.) / 7.;
            write!(
                xml,
                r#"<col min="{c}" max="{c}" width="{width:.8}" customWidth="1"/>"#
            )
            .unwrap();
        }
        xml.push_str("</cols>");
    }
}
pub(super) fn write_after_data(
    xml: &mut String,
    sheet: &Sheet,
    colors: &std::collections::BTreeMap<u32, usize>,
) -> Result<()> {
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
        write!(xml,r#"<conditionalFormatting sqref="{a}:{b}"><cfRule type="cellIs" dxfId="{dxf}" priority="{priority}" operator="{}" stopIfTrue="1"><formula>{threshold}</formula></cfRule></conditionalFormatting>"#,OPERATORS[op as usize]).unwrap();
    }
    let count = sheet.validations().count();
    if count > 0 {
        write!(xml, r#"<dataValidations count="{count}">"#).unwrap();
        for v in sheet.validations() {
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
    write_print(xml, sheet);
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
            "<cols><col min='1' max='1' width='5' hidden='1'/></cols>",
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
