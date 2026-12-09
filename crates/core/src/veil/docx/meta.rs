//! Clearing document metadata that can leak content.

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};

use super::package::{resolve_target, ContentTypes, Package, ROOT_RELS};
use crate::{Error, Result};

const REL_THUMBNAIL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
const REL_CORE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const REL_APP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";

/// `docProps/core.xml` elements whose text is cleared.
const CORE_FIELDS: &[&str] = &[
    "title",
    "subject",
    "keywords",
    "description",
    "category",
    "contentStatus",
];
/// `docProps/app.xml` containers whose text is cleared.
const APP_FIELDS: &[&str] = &["TitlesOfParts", "Manager"];

/// What was removed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetadataCleared {
    /// Number of metadata fields that had text and were emptied.
    pub fields: usize,
    /// A thumbnail image of the first page was removed.
    pub thumbnail: bool,
}

/// Clear title, subject, keywords, description and similar fields, and
/// remove the package thumbnail (a picture of the first page).
pub fn clear(pkg: &mut Package, ct: &mut ContentTypes) -> Result<MetadataCleared> {
    let mut result = MetadataCleared::default();
    let mut root = pkg.rels_of("")?;

    for (rel_type, fields) in [(REL_CORE, CORE_FIELDS), (REL_APP, APP_FIELDS)] {
        if let Some(rel) = root.first_of_type(rel_type) {
            let part = resolve_target("", &rel.target);
            if let Some(data) = pkg.get(&part) {
                let (new, n) = clear_fields(&part, data, fields)?;
                result.fields += n;
                pkg.set(&part, new);
            }
        }
    }

    let thumbs: Vec<String> = root
        .items
        .iter()
        .filter(|r| r.rel_type == REL_THUMBNAIL)
        .map(|r| resolve_target("", &r.target))
        .collect();
    if !thumbs.is_empty() {
        root.items.retain(|r| r.rel_type != REL_THUMBNAIL);
        for part in &thumbs {
            pkg.remove(part);
            ct.remove_override(part);
        }
        let data = root.to_xml(ROOT_RELS)?;
        pkg.set(ROOT_RELS, data);
        result.thumbnail = true;
    }
    Ok(result)
}

/// Remove the text inside the named elements (matched by local name).
fn clear_fields(part: &str, data: &[u8], fields: &[&str]) -> Result<(Vec<u8>, usize)> {
    let mut reader = Reader::from_reader(data);
    let mut out = Writer::new(Vec::with_capacity(data.len()));
    let mut clearing = 0usize;
    let mut had_text = false;
    let mut cleared = 0usize;
    loop {
        let event = reader.read_event().map_err(|e| Error::xml(part, e))?;
        match event {
            Event::Eof => break,
            Event::Start(e) => {
                let local = super::xml::local(e.name().as_ref()).to_owned();
                if clearing > 0 {
                    clearing += 1;
                } else if fields.contains(&local.as_str()) {
                    clearing = 1;
                    had_text = false;
                }
                out.write_event(Event::Start(e))?;
            }
            Event::End(e) => {
                if clearing > 0 {
                    clearing -= 1;
                    if clearing == 0 && had_text {
                        cleared += 1;
                    }
                }
                out.write_event(Event::End(e))?;
            }
            Event::Text(t) if clearing > 0 => {
                if !t.xml10_content().trim().is_empty() {
                    had_text = true;
                }
            }
            Event::GeneralRef(_) | Event::CData(_) if clearing > 0 => had_text = true,
            other => out.write_event(other)?,
        }
    }
    Ok((out.into_inner(), cleared))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_core_fields() {
        let xml = br#"<cp:coreProperties xmlns:cp="c" xmlns:dc="d"><dc:title>Secret plan</dc:title><dc:creator>Me</dc:creator><cp:keywords>a &amp; b</cp:keywords><dc:subject/></cp:coreProperties>"#;
        let (out, n) = clear_fields("core", xml, CORE_FIELDS).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(n, 2);
        assert!(!out.contains("Secret"));
        assert!(out.contains("<dc:title></dc:title>"));
        assert!(out.contains("<dc:creator>Me</dc:creator>"));
    }

    #[test]
    fn clears_titles_of_parts() {
        let xml = br#"<Properties><TitlesOfParts><vt:vector size="1" baseType="lpstr"><vt:lpstr>Secret plan</vt:lpstr></vt:vector></TitlesOfParts><Company>X</Company></Properties>"#;
        let (out, n) = clear_fields("app", xml, APP_FIELDS).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(n, 1);
        assert!(!out.contains("Secret"));
        assert!(out.contains("<vt:lpstr></vt:lpstr>"));
    }
}
