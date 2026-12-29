//! Original OOXML support for ordinary notes and explicit hyperlinks.
//! External hyperlink destinations are data only, never fetched.
use super::{
    Address, NS, Node, Package, REL, Result, XlsxError, add_part, charts, rich_text, xml_text,
};
use cellweave_core::{CellAnnotation, Sheet};
use std::io::Cursor;
use std::{collections::BTreeSet, fmt::Write as _};
use zip::ZipWriter;

pub(super) fn read(
    package: &Package,
    path: &str,
    root: &Node,
    name: &str,
    sheet: &mut Sheet,
) -> Result<()> {
    let (base, file) = path.rsplit_once('/').unwrap_or(("", path));
    let rel_path = if base.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{base}/_rels/{file}.rels")
    };
    let rels = if package.parts.contains_key(&rel_path) {
        charts::rels(path, package)?
    } else {
        Default::default()
    };
    let mut seen = BTreeSet::new();
    if let Some(links) = root.child("hyperlinks") {
        for link in links.named("hyperlink") {
            let a = Address::parse(link.attr("ref").ok_or(XlsxError::Xml)?)
                .ok_or(XlsxError::Unsupported)?;
            if !seen.insert(a) {
                return Err(XlsxError::Workbook);
            }
            let destination = if let Some(id) = link.attr("r:id") {
                let (kind, url) = rels.get(id).ok_or(XlsxError::Package)?;
                if kind != &format!("{REL}/hyperlink") || link.attr("location").is_some() {
                    return Err(XlsxError::Unsupported);
                }
                url.clone()
            } else {
                let location = link.attr("location").ok_or(XlsxError::Unsupported)?;
                let prefix = format!("'{}'!", name.replace('\'', "''"));
                let local = location
                    .strip_prefix(&prefix)
                    .or_else(|| location.strip_prefix(&format!("{name}!")))
                    .unwrap_or(location);
                let local = local.replace('$', "");
                format!("#{local}")
            };
            let value = CellAnnotation::new("", &destination).ok_or(XlsxError::Unsupported)?;
            sheet.annotate(a, value).map_err(|_| XlsxError::Limit)?;
        }
    }
    let mut comments = rels
        .values()
        .filter(|(kind, _)| kind == &format!("{REL}/comments"));
    if let Some((_, target)) = comments.next() {
        if comments.next().is_some() {
            return Err(XlsxError::Unsupported);
        }
        let doc = package.xml(target)?;
        if doc.name != "comments" {
            return Err(XlsxError::Xml);
        }
        let authors = doc.require("authors")?.named("author").count();
        seen.clear();
        for comment in doc.require("commentList")?.named("comment") {
            let a = Address::parse(comment.attr("ref").ok_or(XlsxError::Xml)?)
                .ok_or(XlsxError::Workbook)?;
            let author = comment
                .attr("authorId")
                .ok_or(XlsxError::Xml)?
                .parse::<usize>()
                .map_err(|_| XlsxError::Xml)?;
            if !seen.insert(a) || author >= authors {
                return Err(XlsxError::Workbook);
            }
            let text = rich_text(comment.require("text")?);
            let link = sheet.annotation(a).map_or("", CellAnnotation::link);
            let value = CellAnnotation::new(&text, link).ok_or(XlsxError::Unsupported)?;
            sheet.annotate(a, value).map_err(|_| XlsxError::Limit)?;
        }
    }
    if let Some(protection) = root.child("sheetProtection") {
        // Never strip password/hashed protection from a foreign file.
        if [
            "password",
            "algorithmName",
            "hashValue",
            "saltValue",
            "spinCount",
        ]
        .iter()
        .any(|a| protection.attr(a).is_some())
        {
            return Err(XlsxError::Unsupported);
        }
        match protection.attr("sheet").unwrap_or("0") {
            "1" | "true" => sheet.set_protected(true),
            "0" | "false" => {}
            _ => return Err(XlsxError::Xml),
        }
    }
    Ok(())
}

pub(super) fn write_links(xml: &mut String, sheet: &Sheet) -> Result<()> {
    if sheet.annotations().any(|(_, n)| !n.link().is_empty()) {
        xml.push_str("<hyperlinks>");
        for (i, (a, n)) in sheet
            .annotations()
            .enumerate()
            .filter(|(_, (_, n))| !n.link().is_empty())
        {
            if let Some(location) = n.link().strip_prefix('#') {
                write!(
                    xml,
                    r#"<hyperlink ref="{a}" location="{}"/>"#,
                    xml_text(location)?
                )
                .unwrap();
            } else {
                write!(xml, r#"<hyperlink ref="{a}" r:id="cwLink{i}"/>"#).unwrap();
            }
        }
        xml.push_str("</hyperlinks>");
    }
    Ok(())
}
pub(super) fn write_parts(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    total: &mut usize,
    types: &mut String,
    sheet: &Sheet,
    n: usize,
    rels: &mut String,
    xml: &mut String,
) -> Result<()> {
    for (i, (_, note)) in sheet
        .annotations()
        .enumerate()
        .filter(|(_, (_, a))| !a.link().is_empty() && !a.link().starts_with('#'))
    {
        write!(rels,r#"<Relationship Id="cwLink{i}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,xml_text(note.link())?).unwrap();
    }
    if !sheet.annotations().any(|(_, a)| !a.note().is_empty()) {
        return Ok(());
    }
    let mut comments = format!(
        r#"<comments xmlns="{NS}"><authors><author>Cellweave</author></authors><commentList>"#
    );
    for (a, note) in sheet.annotations().filter(|(_, a)| !a.note().is_empty()) {
        write!(comments,r#"<comment ref="{a}" authorId="0"><text><t xml:space="preserve">{}</t></text></comment>"#,xml_text(note.note())?).unwrap();
    }
    comments.push_str("</commentList></comments>");
    add_part(zip, &format!("xl/comments{n}.xml"), &comments, total)?;
    write!(types,r#"<Override PartName="/xl/comments{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>"#).unwrap();
    write!(
        rels,
        r#"<Relationship Id="cwNotes" Type="{REL}/comments" Target="../comments{n}.xml"/>"#
    )
    .unwrap();
    // Legacy VML note containers are declarative geometry only.
    let mut vml=r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>"#.to_string();
    for (i, (a, _)) in sheet
        .annotations()
        .filter(|(_, a)| !a.note().is_empty())
        .enumerate()
    {
        write!(vml,r##"<v:shape id="_x0000_s{}" type="#_x0000_t202" style="position:absolute;width:160pt;height:70pt;visibility:hidden" fillcolor="#ffffe1"><v:textbox/><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:AutoFill>False</x:AutoFill><x:Row>{}</x:Row><x:Column>{}</x:Column></x:ClientData></v:shape>"##,1025+i,a.row(),a.col()).unwrap();
    }
    vml.push_str("</xml>");
    add_part(zip, &format!("xl/drawings/notes{n}.vml"), &vml, total)?;
    write!(types,r#"<Override PartName="/xl/drawings/notes{n}.vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#).unwrap();
    write!(rels,r#"<Relationship Id="cwNoteDrawing" Type="{REL}/vmlDrawing" Target="../drawings/notes{n}.vml"/>"#).unwrap();
    xml.push_str(r#"<legacyDrawing r:id="cwNoteDrawing"/>"#);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cellweave_core::Workbook;
    #[test]
    fn notes_links_and_sheet_protection_roundtrip() {
        let mut book = Workbook::default();
        let id = book.first_sheet();
        let a = Address::parse("A1").unwrap();
        let b = Address::parse("B2").unwrap();
        book.set(id, a, "Website").unwrap();
        let note =
            CellAnnotation::new("Line 1\nLine 2 & <3", "https://example.org/?q=a&b=2").unwrap();
        book.annotate(id, a, note.clone()).unwrap();
        book.annotate(id, b, CellAnnotation::new("Internal", "#A1").unwrap())
            .unwrap();
        book.protect_sheet(id, true).unwrap();
        let encoded = super::super::encode_xlsx(&book).unwrap();
        let decoded = super::super::decode_xlsx(&encoded).unwrap();
        let result = decoded.sheet(decoded.first_sheet()).unwrap();
        assert!(result.protected());
        assert_eq!(result.annotation(a), Some(&note));
        assert_eq!(result.annotation(b).unwrap().link(), "#A1");
        assert_eq!(result.annotation(b).unwrap().note(), "Internal");
    }
    #[test]
    fn unsupported_protection_and_link_types_are_rejected() {
        let package = Package {
            parts: Default::default(),
        };
        for xml in [
            r#"<worksheet><sheetProtection sheet="1" password="FFFF"/></worksheet>"#,
            r#"<worksheet><sheetProtection sheet="invalid"/></worksheet>"#,
            r#"<worksheet><hyperlinks><hyperlink ref="A1" location="Other!A1"/></hyperlinks></worksheet>"#,
            r#"<worksheet><hyperlinks><hyperlink ref="A1" location="A1"/><hyperlink ref="A1" location="B1"/></hyperlinks></worksheet>"#,
        ] {
            assert!(
                read(
                    &package,
                    "xl/worksheets/sheet1.xml",
                    &super::super::parse_xml(xml).unwrap(),
                    "Sheet1",
                    &mut Sheet::default()
                )
                .is_err()
            );
        }
    }
    #[test]
    fn malformed_comments_and_link_relationships() {
        let root=super::super::parse_xml(r#"<worksheet><hyperlinks><hyperlink ref="A1" r:id="link" location="A2"/></hyperlinks></worksheet>"#).unwrap();
        let rels = format!(
            r#"<Relationships><Relationship Id="link" Type="{REL}/hyperlink" Target="https://example.org" TargetMode="External"/></Relationships>"#
        );
        let package = Package {
            parts: std::collections::BTreeMap::from([("_rels/custom.xml.rels".into(), rels)]),
        };
        assert!(
            read(
                &package,
                "custom.xml",
                &root,
                "Sheet1",
                &mut Sheet::default()
            )
            .is_err()
        );
        let root =
            super::super::parse_xml(r#"<worksheet><sheetProtection sheet="0"/></worksheet>"#)
                .unwrap();
        let rels = format!(
            r#"<Relationships><Relationship Id="note" Type="{REL}/comments" Target="notes.xml"/></Relationships>"#
        );
        for note in [
            "<bad/>",
            "<comments><authors><author>One</author></authors><commentList><comment ref='A1' authorId='1'><text><t>note</t></text></comment></commentList></comments>",
            "<comments><authors><author>One</author></authors><commentList><comment ref='A1' authorId='0'><text><t>one</t></text></comment><comment ref='A1' authorId='0'><text><t>two</t></text></comment></commentList></comments>",
        ] {
            let package = Package {
                parts: std::collections::BTreeMap::from([
                    ("_rels/custom.xml.rels".into(), rels.clone()),
                    ("notes.xml".into(), note.into()),
                ]),
            };
            assert!(
                read(
                    &package,
                    "custom.xml",
                    &root,
                    "Sheet1",
                    &mut Sheet::default()
                )
                .is_err()
            );
        }
        let package = Package {
            parts: Default::default(),
        };
        let mut sheet = Sheet::default();
        read(&package, "custom.xml", &root, "Sheet1", &mut sheet).unwrap();
        assert!(!sheet.protected());
    }
}
