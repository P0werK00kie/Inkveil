//! Namespace and element-name helpers for WordprocessingML parts.

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::{Error, Result};

pub const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const W_STRICT_NS: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
pub const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// The prefixes a part's root element binds to the namespaces we care about.
#[derive(Debug, Clone)]
pub struct Prefixes {
    /// WordprocessingML main namespace (usually `w`; empty for a default namespace).
    pub w: String,
    /// Relationships namespace (usually `r`), if declared.
    pub r: Option<String>,
    /// Office Math namespace (usually `m`), if declared.
    pub m: Option<String>,
}

impl Prefixes {
    /// A qualified WordprocessingML name, e.g. `w:t`.
    pub fn w(&self, local: &str) -> String {
        qualify(&self.w, local)
    }

    /// A qualified Office Math name, if math is declared.
    pub fn m(&self, local: &str) -> Option<String> {
        self.m.as_deref().map(|p| qualify(p, local))
    }
}

pub fn qualify(prefix: &str, local: &str) -> String {
    if prefix.is_empty() {
        local.to_owned()
    } else {
        format!("{prefix}:{local}")
    }
}

/// Read the namespace declarations on a part's root element.
pub fn root_prefixes(part: &str, xml: &[u8]) -> Result<Prefixes> {
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event().map_err(|e| Error::xml(part, e))? {
            Event::Start(e) | Event::Empty(e) => {
                let mut w = None;
                let mut r = None;
                let mut m = None;
                for attr in e.attributes() {
                    let attr = attr.map_err(|err| Error::xml(part, err))?;
                    let key = attr.key.as_ref();
                    let prefix = if key == "xmlns" {
                        String::new()
                    } else if let Some(p) = key.strip_prefix("xmlns:") {
                        p.to_owned()
                    } else {
                        continue;
                    };
                    let value = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|err| Error::xml(part, err))?;
                    match value.as_ref() {
                        W_NS => w = Some(prefix),
                        W_STRICT_NS => {
                            return Err(Error::Unsupported(
                                "Strict Open XML documents are not supported; save the file as a regular Word Document (.docx) and try again".into(),
                            ))
                        }
                        R_NS => r = Some(prefix),
                        M_NS => m = Some(prefix),
                        _ => {}
                    }
                }
                let w = w.ok_or_else(|| {
                    Error::Unsupported(format!("{part} is not a WordprocessingML part"))
                })?;
                return Ok(Prefixes { w, r, m });
            }
            Event::Eof => return Err(Error::xml(part, "empty document")),
            _ => {}
        }
    }
}

/// The local part of a qualified name.
pub fn local(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// The unescaped value of an attribute by qualified name.
pub fn attr(part: &str, e: &BytesStart<'_>, key: &str) -> Result<Option<String>> {
    for a in e.attributes() {
        let a = a.map_err(|err| Error::xml(part, err))?;
        if a.key.as_ref() == key {
            let v = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|err| Error::xml(part, err))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

/// Build an element with string attributes.
pub fn element(name: &str, attrs: &[(String, &str)]) -> BytesStart<'static> {
    let mut e = BytesStart::new(name.to_owned());
    for (k, v) in attrs {
        e.push_attribute((k.as_str(), *v));
    }
    e
}

/// Write `<name/>`.
pub fn write_empty(w: &mut Writer<Vec<u8>>, name: &str, attrs: &[(String, &str)]) -> Result<()> {
    w.write_event(Event::Empty(element(name, attrs)))?;
    Ok(())
}

/// Write `<name>` (open tag).
pub fn write_start(w: &mut Writer<Vec<u8>>, name: &str, attrs: &[(String, &str)]) -> Result<()> {
    w.write_event(Event::Start(element(name, attrs)))?;
    Ok(())
}

/// Write `</name>`.
pub fn write_end(w: &mut Writer<Vec<u8>>, name: &str) -> Result<()> {
    w.write_event(Event::End(BytesEnd::new(name)))?;
    Ok(())
}

/// Resolve an entity or character reference (`&amp;`, `&#x41;`) to text.
pub fn resolve_reference(part: &str, r: &quick_xml::events::BytesRef<'_>) -> Result<char> {
    if let Some(c) = r.resolve_char_ref().map_err(|e| Error::xml(part, e))? {
        return Ok(c);
    }
    let name = r.xml10_content();
    match name.as_ref() {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "quot" => Ok('"'),
        "apos" => Ok('\''),
        other => Err(Error::xml(part, format!("unknown entity &{other};"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_prefixes() {
        let xml = br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/>"#;
        let p = root_prefixes("d", xml).unwrap();
        assert_eq!(p.w, "w");
        assert_eq!(p.r.as_deref(), Some("r"));
        assert_eq!(p.m("oMath").unwrap(), "m:oMath");
        assert_eq!(p.w("t"), "w:t");
    }

    #[test]
    fn default_namespace_and_strict() {
        let xml =
            br#"<document xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#;
        assert_eq!(root_prefixes("d", xml).unwrap().w(""), "");
        let strict = br#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"/>"#;
        assert!(matches!(
            root_prefixes("d", strict),
            Err(Error::Unsupported(_))
        ));
    }
}
