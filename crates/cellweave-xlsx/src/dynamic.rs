//! OOXML dynamic array metadata and explicit cached spill rectangles.
//! Based on MS-XLSX section 2.2.4.4 and 2.4.87:
//! https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/0f724492-11ea-437f-ac2b-cc097b255da1
use super::{Address, Node, Result, XlsxError};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const METADATA: &str = r#"<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{BDBB8CDC-FA1E-496E-A857-3C3F30C029C3}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#;

fn descendant<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.name == name {
        return Some(node);
    }
    node.children.iter().find_map(|n| descendant(n, name))
}
pub(super) fn recognized(root: &Node) -> bool {
    if root.name != "metadata" {
        return false;
    }
    let Some(types) = root.child("metadataTypes") else {
        return false;
    };
    let Some(type_index) = types
        .named("metadataType")
        .position(|n| n.attr("name") == Some("XLDAPR"))
    else {
        return false;
    };
    let Some(future) = root
        .named("futureMetadata")
        .find(|n| n.attr("name") == Some("XLDAPR"))
    else {
        return false;
    };
    if !descendant(future, "dynamicArrayProperties")
        .is_some_and(|n| matches!(n.attr("fDynamic"), Some("1" | "true")))
    {
        return false;
    }
    // This supported subset uses cell metadata block 1 referencing the first
    // future dynamic-array record. Other metadata architectures fail closed.
    root.child("cellMetadata")
        .and_then(|n| n.child("bk"))
        .and_then(|n| n.child("rc"))
        .is_some_and(|n| {
            n.attr("t").and_then(|s| s.parse::<usize>().ok()) == Some(type_index + 1)
                && n.attr("v") == Some("0")
        })
}
pub(super) fn formula_may_spill(formula: &str) -> bool {
    formula
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| {
            [
                "FILTER",
                "SORT",
                "UNIQUE",
                "SEQUENCE",
                "ANCHORARRAY",
                "LET",
                "TAKE",
                "DROP",
                "SORTBY",
            ]
            .iter()
            .any(|f| w.eq_ignore_ascii_case(f))
                || ["_xlfn", "_xlws"].iter().any(|p| {
                    w.starts_with(p)
                        && [
                            "FILTER",
                            "SORT",
                            "UNIQUE",
                            "SEQUENCE",
                            "ANCHORARRAY",
                            "LET",
                            "TAKE",
                            "DROP",
                            "SORTBY",
                        ]
                        .iter()
                        .any(|f| w.ends_with(f))
                })
        })
        || formula
            .as_bytes()
            .windows(2)
            .any(|w| w[0].is_ascii_digit() && w[1] == b'#')
}
/// Preflight before reading any cached values; remove only cells that were
/// declared as children of a verified dynamic array formula.
type CachedSpills = (BTreeSet<Address>, BTreeMap<Address, (Address, Address)>);
pub(super) fn cached_children(sheet_data: &Node, metadata: bool) -> Result<CachedSpills> {
    let mut children = BTreeSet::new();
    let mut anchors = BTreeMap::new();
    for row in sheet_data.named("row") {
        for cell in row.named("c") {
            let Some(f) = cell.child("f") else {
                continue;
            };
            if f.attr("t") != Some("array") {
                continue;
            }
            if !metadata || cell.attr("cm") != Some("1") || !formula_may_spill(&f.text) {
                return Err(XlsxError::Unsupported);
            }
            let anchor =
                Address::parse(cell.attr("r").ok_or(XlsxError::Xml)?).ok_or(XlsxError::Workbook)?;
            let reference = f.attr("ref").ok_or(XlsxError::Xml)?;
            let (first, last) = reference.split_once(':').unwrap_or((reference, reference));
            let first = Address::parse(first).ok_or(XlsxError::Workbook)?;
            let last = Address::parse(last).ok_or(XlsxError::Workbook)?;
            if first != anchor || last.row() < first.row() || last.col() < first.col() {
                return Err(XlsxError::Workbook);
            }
            let area =
                u64::from(last.row() - first.row() + 1) * u64::from(last.col() - first.col() + 1);
            if area > cellweave_core::MAX_ARRAY_CELLS as u64
                || children.len() + area as usize > cellweave_core::MAX_BOOK_CELLS
            {
                return Err(XlsxError::Limit);
            }
            if anchors.insert(anchor, (first, last)).is_some() || children.contains(&anchor) {
                return Err(XlsxError::Workbook);
            }
            for r in first.row()..=last.row() {
                for c in first.col()..=last.col() {
                    let a = Address::new(r, c).unwrap();
                    if a != anchor && (!children.insert(a) || anchors.contains_key(&a)) {
                        return Err(XlsxError::Workbook);
                    }
                }
            }
        }
    }
    Ok((children, anchors))
}
/// Convert the spill suffix to its OOXML future-function equivalent without
/// touching quoted string literals, structured headers, or broken refs.
pub(super) fn export_hash_refs(formula: &str) -> String {
    let mut out = String::new();
    let bytes = formula.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < bytes.len() {
                if bytes[i] == q {
                    i += 1;
                    if bytes.get(i) == Some(&q) {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if q == b'"' || bytes.get(i) != Some(&b'!') {
                out.push_str(&formula[start..i]);
                continue;
            }
            i += 1;
        } else if bytes[i].is_ascii_alphabetic() || bytes[i] == b'$' || bytes[i] == b'_' {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'$' | b'_'))
            {
                i += 1;
            }
            if bytes.get(i) == Some(&b'!') {
                i += 1;
            } else if bytes.get(i) == Some(&b'[') {
                let mut depth = 0;
                while i < bytes.len() {
                    if bytes[i] == b'[' {
                        depth += 1;
                    } else if bytes[i] == b']' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    i += 1;
                }
                out.push_str(&formula[start..i]);
                continue;
            } else {
                if bytes.get(i) == Some(&b'#')
                    && Address::parse(&formula[start..i].replace('$', "")).is_some()
                {
                    out.push_str("_xlfn.ANCHORARRAY(");
                    out.push_str(&formula[start..i]);
                    out.push(')');
                    i += 1;
                } else {
                    out.push_str(&formula[start..i]);
                }
                continue;
            }
        } else {
            let ch = formula[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let address_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'$') {
            i += 1;
        }
        if bytes.get(i) == Some(&b'#')
            && Address::parse(&formula[address_start..i].replace('$', "")).is_some()
        {
            out.push_str("_xlfn.ANCHORARRAY(");
            out.push_str(&formula[start..i]);
            out.push(')');
            i += 1;
        } else {
            out.push_str(&formula[start..i]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Package, decode_xlsx, encode_xlsx, parse_xml};
    use cellweave_core::{CellError, Value, Workbook};
    #[test]
    fn dynamic_metadata_and_spill_cache_roundtrip() {
        let mut b = Workbook::default();
        let s = b.first_sheet();
        let a = |v| Address::parse(v).unwrap();
        b.set(s, a("A1"), "=SEQUENCE(3,2,10,2)").unwrap();
        b.set(s, a("D1"), "=SUM(A1#)").unwrap();
        b.set(s, a("D2"), "=FILTER(A1:B3,B1:B3>13)").unwrap();
        b.set(s, a("G2"), "blocker").unwrap();
        b.set(s, a("G1"), "=SEQUENCE(2)").unwrap();
        let bytes = encode_xlsx(&b).unwrap();
        let pkg = Package::read(&bytes).unwrap();
        assert!(recognized(&pkg.xml("xl/metadata.xml").unwrap()));
        let xml = pkg.xml("xl/worksheets/sheet1.xml").unwrap();
        let data = xml.child("sheetData").unwrap();
        let (children, anchors) = cached_children(data, true).unwrap();
        assert!(children.contains(&a("B3")));
        assert_eq!(anchors[&a("A1")], (a("A1"), a("B3")));
        assert_eq!(anchors[&a("G1")], (a("G1"), a("G1")));
        assert!(cached_children(data, false).is_err());
        let w = decode_xlsx(&bytes).unwrap();
        let id = w.first_sheet();
        assert_eq!(w.value(id, a("B3")), Value::Number(20.));
        assert_eq!(w.input(id, a("B3")), "");
        assert_eq!(w.value(id, a("D1")), Value::Number(90.));
        assert_eq!(w.value(id, a("E3")), Value::Number(20.));
        assert_eq!(w.value(id, a("G1")), Value::Error(CellError::Spill));
        assert_eq!(w.value(id, a("G2")), Value::Text("blocker".into()));
    }
    #[test]
    fn metadata_and_hash_refs_are_bounded() {
        let f = r#"'Revenue 2026'!$A$1#+Sheet2!B2#+SUM(A1#)+LET(x,"A1#",x)+Sales[Q1#]"#;
        assert_eq!(
            export_hash_refs(f),
            r#"_xlfn.ANCHORARRAY('Revenue 2026'!$A$1)+_xlfn.ANCHORARRAY(Sheet2!B2)+SUM(_xlfn.ANCHORARRAY(A1))+LET(x,"A1#",x)+Sales[Q1#]"#
        );
        assert!(!recognized(&parse_xml("<bad/>").unwrap()));
        assert!(!recognized(&parse_xml("<metadata/>").unwrap()));
        assert!(recognized(&parse_xml(METADATA).unwrap()));
        for bad in [
            r#"<sheetData><row><c r="A1"><f t="array" ref="A1:B2">SEQUENCE(2,2)</f></c></row></sheetData>"#,
            r#"<sheetData><row><c r="A1" cm="1"><f t="array" ref="A1:B2">A2</f></c></row></sheetData>"#,
            r#"<sheetData><row><c r="A1" cm="1"><f t="array" ref="B1:B2">SEQUENCE(2)</f></c></row></sheetData>"#,
            r#"<sheetData><row><c r="A1" cm="1"><f t="array" ref="A1:XFD1048576">SEQUENCE(2)</f></c></row></sheetData>"#,
            r#"<sheetData><row><c r="A1" cm="1"><f t="array" ref="A1:B2">SEQUENCE(2)</f></c><c r="B1" cm="1"><f t="array" ref="B1:B3">SEQUENCE(3)</f></c></row></sheetData>"#,
        ] {
            assert!(
                cached_children(&parse_xml(bad).unwrap(), true).is_err(),
                "{bad}"
            );
        }
    }
}

#[cfg(test)]
mod malformed_dynamic_tests {
    use super::*;
    use crate::parse_xml;
    #[test]
    fn dynamic_metadata_requires_the_specific_verified_record() {
        for xml in [
            METADATA.replace("XLDAPR", "other"),
            METADATA.replace(
                "<futureMetadata name=\"XLDAPR\"",
                "<futureMetadata name=\"other\"",
            ),
            METADATA.replace("fDynamic=\"1\"", "fDynamic=\"0\""),
            METADATA.replace("t=\"1\" v=\"0\"", "t=\"2\" v=\"0\""),
            METADATA.replace("t=\"1\" v=\"0\"", "t=\"1\" v=\"1\""),
        ] {
            assert!(!recognized(&parse_xml(&xml).unwrap()));
        }
        assert!(recognized(
            &parse_xml(&METADATA.replace("fDynamic=\"1\"", "fDynamic=\"true\"")).unwrap()
        ));
    }
    #[test]
    fn invalid_cached_spill_rectangles_cannot_discard_unrelated_cells() {
        let anchor = |cell: &str, range: &str| {
            format!(r#"<c r="{cell}" cm="1"><f t="array" ref="{range}">SEQUENCE(2)</f></c>"#)
        };
        for body in [
            anchor("A2", "A2:A1"),
            anchor("B1", "B1:A1"),
            format!("{}{}", anchor("A1", "A1:A1"), anchor("A1", "A1:A1")),
            format!("{}{}", anchor("B1", "B1:B3"), anchor("A2", "A2:C2")),
            format!("{}{}", anchor("B2", "B2:B2"), anchor("A1", "A1:B2")),
        ] {
            let node = parse_xml(&format!("<sheetData><row>{body}</row></sheetData>")).unwrap();
            assert_eq!(cached_children(&node, true), Err(XlsxError::Workbook));
        }
        let body = (b'A'..=b'M')
            .map(|col| {
                anchor(
                    &format!("{}1", col as char),
                    &format!("{}1:{}8192", col as char, col as char),
                )
            })
            .collect::<String>();
        let node = parse_xml(&format!("<sheetData><row>{body}</row></sheetData>")).unwrap();
        assert_eq!(cached_children(&node, true), Err(XlsxError::Limit));
        assert_eq!(
            export_hash_refs("Missing#+Sheet1!NoCell#+Table[[#Data],[A1#]]"),
            "Missing#+Sheet1!NoCell#+Table[[#Data],[A1#]]"
        );
    }
}

#[cfg(test)]
mod named_let_interchange {
    use super::*;
    use cellweave_core::{CellRange, Value, Workbook};
    #[test]
    fn let_bound_named_range_spills_after_xlsx_roundtrip() {
        let a = |s| Address::parse(s).unwrap();
        let mut w = Workbook::default();
        let id = w.first_sheet();
        w.set(id, a("A1"), "1").unwrap();
        w.set(id, a("A2"), "7").unwrap();
        w.define_name("Numbers", None, id, CellRange::new(a("A1"), a("A2")))
            .unwrap();
        w.set(id, a("B1"), "=LET(values,Numbers,values)").unwrap();
        assert_eq!(w.value(id, a("B2")), Value::Number(7.));
        let bytes = crate::encode_xlsx(&w).unwrap();
        let loaded = crate::decode_xlsx(&bytes).unwrap();
        assert_eq!(loaded.value(id, a("B2")), Value::Number(7.));
        assert_eq!(loaded.input(id, a("B2")), "");
    }
}
