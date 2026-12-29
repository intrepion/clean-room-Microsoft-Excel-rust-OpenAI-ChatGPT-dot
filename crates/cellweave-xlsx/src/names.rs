//! OOXML workbook-level and local defined names for rectangular absolute ranges.
use super::{Address, Node, Result, Sheet, Workbook, XlsxError, xml_text};
use cellweave_core::{CellRange, MAX_NAMES, NamedRange, SheetId};
use std::fmt::Write;

fn absolute_address(text: &str) -> Option<Address> {
    let (col, row) = text.strip_prefix('$')?.split_once('$')?;
    Address::parse(&format!("{col}{row}"))
}
fn qualified_range(
    text: &str,
    sheets: &[(SheetId, String, Sheet)],
) -> Result<(SheetId, CellRange)> {
    let (sheet, range) = text.trim().rsplit_once('!').ok_or(XlsxError::Unsupported)?;
    let name = if let Some(quoted) = sheet.strip_prefix('\'') {
        let inner = quoted.strip_suffix('\'').ok_or(XlsxError::Unsupported)?;
        let decoded = inner.replace("''", "'");
        if decoded.replace('\'', "''") != inner {
            return Err(XlsxError::Unsupported);
        }
        decoded
    } else {
        sheet.to_owned()
    };
    let (id, _, _) = sheets
        .iter()
        .find(|(_, s, _)| s.eq_ignore_ascii_case(&name))
        .ok_or(XlsxError::Workbook)?;
    let (first, last) = range.split_once(':').unwrap_or((range, range));
    let first = absolute_address(first).ok_or(XlsxError::Unsupported)?;
    let last = absolute_address(last).ok_or(XlsxError::Unsupported)?;
    Ok((*id, CellRange::new(first, last)))
}

pub(super) fn read(
    workbook: &Node,
    sheets: &[(SheetId, String, Sheet)],
) -> Result<Vec<NamedRange>> {
    let mut names = Vec::new();
    if let Some(container) = workbook.child("definedNames") {
        for item in container.named("definedName") {
            let name = item.attr("name").ok_or(XlsxError::Xml)?;
            // Built-in print/filter names have dedicated sheet options and are
            // not exposed as ordinary formula names.
            if name.starts_with("_xlnm.") {
                continue;
            }
            if names.len() >= MAX_NAMES {
                return Err(XlsxError::Limit);
            }
            let scope = item
                .attr("localSheetId")
                .map(|s| {
                    let index = s.parse::<usize>().map_err(|_| XlsxError::Xml)?;
                    sheets
                        .get(index)
                        .map(|(id, _, _)| *id)
                        .ok_or(XlsxError::Workbook)
                })
                .transpose()?;
            let (sheet, range) = qualified_range(&item.text, sheets)?;
            names.push(NamedRange {
                name: name.to_owned(),
                scope,
                sheet,
                range,
            });
        }
    }
    Ok(names)
}
pub(super) fn read_print_areas(
    workbook: &Node,
    sheets: &mut [(SheetId, String, Sheet)],
) -> Result<()> {
    if let Some(container) = workbook.child("definedNames") {
        let mut seen = std::collections::BTreeSet::new();
        for item in container
            .named("definedName")
            .filter(|n| n.attr("name") == Some("_xlnm.Print_Area"))
        {
            let index = item
                .attr("localSheetId")
                .ok_or(XlsxError::Unsupported)?
                .parse::<usize>()
                .map_err(|_| XlsxError::Xml)?;
            let (id, range) = qualified_range(&item.text, sheets)?;
            let (sheet_id, _, sheet) = sheets.get_mut(index).ok_or(XlsxError::Workbook)?;
            if *sheet_id != id || !seen.insert(id) {
                return Err(XlsxError::Unsupported);
            }
            let mut p = sheet.print_settings().cloned().unwrap_or_default();
            p.area = Some(range);
            sheet
                .set_print_settings(Some(p))
                .map_err(|_| XlsxError::Workbook)?;
        }
    }
    Ok(())
}
/// Restore only a contiguous row-title range starting at the explicit print area.
fn title_range(text: &str, sheets: &[(SheetId, String, Sheet)]) -> Option<(SheetId, u32, u32)> {
    let (sheet, rows) = text.trim().rsplit_once('!')?;
    let (first, last) = rows.split_once(':')?;
    let (first, last) = (first.strip_prefix('$')?, last.strip_prefix('$')?);
    let first_row = first.parse::<u32>().ok()?;
    let last_row = last.parse::<u32>().ok()?;
    if first_row == 0 || last_row < first_row || last_row > cellweave_core::ROWS {
        return None;
    }
    let (id, range) =
        qualified_range(&format!("{sheet}!$A${first_row}:$A${last_row}"), sheets).ok()?;
    Some((id, range.first().row(), range.last().row()))
}
pub(super) fn read_print_titles(
    workbook: &Node,
    sheets: &mut [(SheetId, String, Sheet)],
) -> Result<()> {
    if let Some(container) = workbook.child("definedNames") {
        let mut candidates = std::collections::BTreeMap::new();
        for item in container
            .named("definedName")
            .filter(|n| n.attr("name") == Some("_xlnm.Print_Titles"))
        {
            let Some(index) = item
                .attr("localSheetId")
                .and_then(|v| v.parse::<usize>().ok())
            else {
                continue;
            };
            let candidate = title_range(&item.text, sheets);
            candidates
                .entry(index)
                .and_modify(|value| *value = None)
                .or_insert(candidate);
        }
        for (index, candidate) in candidates {
            let Some((id, first, last)) = candidate else {
                continue;
            };
            let Some((sheet_id, _, sheet)) = sheets.get_mut(index) else {
                continue;
            };
            if *sheet_id != id {
                continue;
            }
            let mut p = sheet.print_settings().cloned().unwrap_or_default();
            p.repeat_rows = Some((first, last));
            if p.validate().is_ok() {
                sheet
                    .set_print_settings(Some(p))
                    .map_err(|_| XlsxError::Workbook)?;
            }
        }
    }
    Ok(())
}
fn absolute(a: Address) -> String {
    let text = a.to_string();
    let split = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    format!("${}${}", &text[..split], &text[split..])
}
pub(super) fn write(xml: &mut String, book: &Workbook) -> Result<()> {
    if book.named_ranges().next().is_none()
        && !book
            .sheets()
            .any(|(_, _, s)| s.print_settings().is_some_and(|p| p.area.is_some()))
    {
        return Ok(());
    }
    xml.push_str("<definedNames>");
    for name in book.named_ranges() {
        write!(xml, r#"<definedName name="{}""#, xml_text(&name.name)?).unwrap();
        if let Some(scope) = name.scope {
            let index = book
                .sheets()
                .position(|(id, _, _)| id == scope)
                .expect("validated scope");
            write!(xml, r#" localSheetId="{index}""#).unwrap();
        }
        let (_, sheet, _) = book
            .sheets()
            .find(|(id, _, _)| *id == name.sheet)
            .expect("validated name target");
        let mut reference = format!(
            "'{}'!{}",
            sheet.replace('\'', "''"),
            absolute(name.range.first())
        );
        if name.range.first() != name.range.last() {
            write!(reference, ":{}", absolute(name.range.last())).unwrap();
        }
        write!(xml, ">{}</definedName>", xml_text(&reference)?).unwrap();
    }
    for (index, (_, name, sheet)) in book.sheets().enumerate() {
        if let Some(area) = sheet.print_settings().and_then(|p| p.area) {
            let reference = format!(
                "'{}'!{}:{}",
                name.replace('\'', "''"),
                absolute(area.first()),
                absolute(area.last())
            );
            write!(
                xml,
                r#"<definedName name="_xlnm.Print_Area" localSheetId="{index}">{}</definedName>"#,
                xml_text(&reference)?
            )
            .unwrap();
        }
        if let Some((first, last)) = sheet.print_settings().and_then(|p| p.repeat_rows) {
            let reference = format!(
                "'{}'!${}:${}",
                name.replace('\'', "''"),
                first + 1,
                last + 1
            );
            write!(
                xml,
                r#"<definedName name="_xlnm.Print_Titles" localSheetId="{index}">{}</definedName>"#,
                xml_text(&reference)?
            )
            .unwrap();
        }
    }
    xml.push_str("</definedNames>");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_xlsx, encode_xlsx, parse_xml};
    #[test]
    fn names_are_independently_parseable_and_preserve_scope() {
        let mut book = Workbook::default();
        let first = book.first_sheet();
        let target = book.add_sheet("O'Brien").unwrap();
        let a = |s| Address::parse(s).unwrap();
        book.set(target, a("B2"), "5").unwrap();
        book.set(target, a("B3"), "7").unwrap();
        book.define_name("Revenue", None, target, CellRange::new(a("B2"), a("B3")))
            .unwrap();
        book.define_name(
            "Revenue",
            Some(target),
            target,
            CellRange::new(a("B2"), a("B2")),
        )
        .unwrap();
        book.set(first, a("A1"), "=SUM(Revenue)").unwrap();
        book.set(target, a("A1"), "=Revenue").unwrap();
        let bytes = encode_xlsx(&book).unwrap();
        let reopened = decode_xlsx(&bytes).unwrap();
        assert_eq!(reopened.named_ranges().count(), 2);
        assert_eq!(reopened.value(first, a("A1")).to_string(), "12");
        assert_eq!(reopened.value(target, a("A1")).to_string(), "5");
        let sheets = vec![(target, "O'Brien".into(), Sheet::default())];
        let (id, range) = qualified_range("'O''Brien'!$B$2:$B$3", &sheets).unwrap();
        assert_eq!(id, target);
        assert_eq!(range, CellRange::new(a("B2"), a("B3")));
        for (text, expected) in [
            ("SUM(A1:A2)", XlsxError::Unsupported),
            ("'O''Brien!$A$1", XlsxError::Unsupported),
            ("'O'Brien'!$A$1", XlsxError::Unsupported),
            ("Other!$A$1", XlsxError::Workbook),
            ("'O''Brien'!A1", XlsxError::Unsupported),
            ("'O''Brien'!$A$1:B2", XlsxError::Unsupported),
        ] {
            assert_eq!(
                qualified_range(text, &sheets).err(),
                Some(expected),
                "{text}"
            );
        }
        for (xml, expected) in [
            (
                r#"<workbook><definedNames><definedName>bad</definedName></definedNames></workbook>"#,
                XlsxError::Xml,
            ),
            (
                r#"<workbook><definedNames><definedName name="x" localSheetId="bad">x</definedName></definedNames></workbook>"#,
                XlsxError::Xml,
            ),
            (
                r#"<workbook><definedNames><definedName name="x" localSheetId="1">x</definedName></definedNames></workbook>"#,
                XlsxError::Workbook,
            ),
        ] {
            assert_eq!(
                read(&parse_xml(xml).unwrap(), &sheets).err(),
                Some(expected)
            );
        }
        let builtins=parse_xml(r#"<workbook><definedNames><definedName name="_xlnm._FilterDatabase">x</definedName></definedNames></workbook>"#).unwrap();
        assert!(read(&builtins, &sheets).unwrap().is_empty());
        let mut xml = String::from("<workbook><definedNames>");
        for _ in 0..=MAX_NAMES {
            xml.push_str(r#"<definedName name="x">'O''Brien'!$A$1</definedName>"#);
        }
        xml.push_str("</definedNames></workbook>");
        assert_eq!(
            read(&parse_xml(&xml).unwrap(), &sheets).err(),
            Some(XlsxError::Limit)
        );
        assert!(
            read(&parse_xml("<workbook/>").unwrap(), &sheets)
                .unwrap()
                .is_empty()
        );
    }
}

#[cfg(test)]
mod print_area_errors {
    use super::*;
    use crate::parse_xml;
    #[test]
    fn print_titles_support_only_single_scoped_absolute_row_range() {
        let area =
            r#"<definedName name="_xlnm.Print_Area" localSheetId="0">One!$A$1:$B$9</definedName>"#;
        let title =
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">One!$1:$2</definedName>"#;
        for (titles, expected) in [
            (title.to_string(), Some((0, 1))),
            (format!("{title}{title}"), None),
            (title.replace("One!$1:$2", "One!$A:$B"), None),
            (title.replace("One!$1:$2", "One!$1:$2,One!$A:$B"), None),
            (title.replace("One!$1:$2", "One!$2:$1"), None),
            (title.replace("One!$1:$2", "One!$0:$1"), None),
            (title.replace("One!$1:$2", "One!$1:$1048577"), None),
            (title.replace("One!$1:$2", "One!$2:$3"), None),
            (title.replace("One!$1:$2", "Two!$1:$2"), None),
            (
                title.replace(r#"localSheetId="0""#, r#"localSheetId="2""#),
                None,
            ),
            (title.replace(r#"localSheetId="0""#, ""), None),
            (title.replace("One!$1:$2", "One!1:2"), None),
            (title.replace("One!$1:$2", "$1:$2"), None),
        ] {
            let mut sheets = vec![
                (1, "One".into(), Sheet::default()),
                (2, "Two".into(), Sheet::default()),
            ];
            let root = parse_xml(&format!(
                "<workbook><definedNames>{area}{titles}</definedNames></workbook>"
            ))
            .unwrap();
            read_print_areas(&root, &mut sheets).unwrap();
            read_print_titles(&root, &mut sheets).unwrap();
            assert_eq!(
                sheets[0].2.print_settings().unwrap().repeat_rows,
                expected,
                "{titles}"
            );
            assert!(sheets[1].2.print_settings().is_none());
        }
    }
    #[test]
    fn multi_area_duplicate_and_wrong_scope_print_names_are_rejected() {
        let mut sheets = vec![
            (1, "One".into(), Sheet::default()),
            (2, "Two".into(), Sheet::default()),
        ];
        let a =
            r#"<definedName name="_xlnm.Print_Area" localSheetId="0">One!$A$1:$B$9</definedName>"#;
        for items in [
            format!("{a}{a}"),
            a.replace("localSheetId=\"0\"", "localSheetId=\"1\""),
            a.replace("One!$A$1:$B$9", "One!$A$1,One!$C$2"),
            a.replace("localSheetId=\"0\"", "localSheetId=\"2\""),
        ] {
            let root = parse_xml(&format!(
                "<workbook><definedNames>{items}</definedNames></workbook>"
            ))
            .unwrap();
            assert!(read_print_areas(&root, &mut sheets).is_err());
        }
    }
}
