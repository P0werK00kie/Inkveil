//! Reading and writing OOXML packages: ZIP entries, `[Content_Types].xml`
//! and `.rels` relationship parts.

use std::io::{Cursor, Read, Write};

use quick_xml::events::{BytesDecl, BytesStart, Event};
use quick_xml::{Reader, Writer};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{Error, Result};

/// Refuse single parts larger than this when decompressed (zip-bomb guard).
const MAX_PART_SIZE: u64 = 512 * 1024 * 1024;
/// Refuse packages larger than this in total when decompressed.
const MAX_TOTAL_SIZE: u64 = 2 * 1024 * 1024 * 1024;

pub const CONTENT_TYPES: &str = "[Content_Types].xml";
pub const ROOT_RELS: &str = "_rels/.rels";

/// An in-memory OOXML package. Entry order is preserved.
#[derive(Debug, Clone, Default)]
pub struct Package {
    entries: Vec<(String, Vec<u8>)>,
}

impl Package {
    /// Read a package from ZIP bytes.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| Error::InvalidPackage(e.to_string()))?;
        let mut entries = Vec::with_capacity(archive.len());
        let mut total = 0u64;
        for i in 0..archive.len() {
            let file = archive
                .by_index(i)
                .map_err(|e| Error::InvalidPackage(e.to_string()))?;
            if file.is_dir() {
                continue;
            }
            let name = file
                .name()
                .map_err(|e| Error::InvalidPackage(e.to_string()))?
                .into_owned();
            let mut data = Vec::new();
            let read = file
                .take(MAX_PART_SIZE + 1)
                .read_to_end(&mut data)
                .map_err(|e| Error::InvalidPackage(format!("{name}: {e}")))?;
            let read = read as u64;
            if read > MAX_PART_SIZE {
                return Err(Error::InvalidPackage(format!("{name} is too large")));
            }
            total += read;
            if total > MAX_TOTAL_SIZE {
                return Err(Error::InvalidPackage("package is too large".into()));
            }
            entries.push((name, data));
        }
        if !entries.iter().any(|(n, _)| n == CONTENT_TYPES) {
            return Err(Error::MissingPart(CONTENT_TYPES.into()));
        }
        Ok(Self { entries })
    }

    /// Write the package as ZIP bytes, `[Content_Types].xml` first.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let ordered = self
            .entries
            .iter()
            .filter(|(n, _)| n == CONTENT_TYPES)
            .chain(self.entries.iter().filter(|(n, _)| n != CONTENT_TYPES));
        for (name, data) in ordered {
            zip.start_file(name.as_str(), options)
                .map_err(|e| Error::InvalidPackage(e.to_string()))?;
            zip.write_all(data)?;
        }
        let cursor = zip
            .finish()
            .map_err(|e| Error::InvalidPackage(e.to_string()))?;
        Ok(cursor.into_inner())
    }

    /// The bytes of a part, if present.
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice())
    }

    /// The bytes of a required part.
    pub fn require(&self, name: &str) -> Result<&[u8]> {
        self.get(name)
            .ok_or_else(|| Error::MissingPart(name.into()))
    }

    /// Insert or replace a part.
    pub fn set(&mut self, name: &str, data: Vec<u8>) {
        if let Some(entry) = self.entries.iter_mut().find(|(n, _)| n == name) {
            entry.1 = data;
        } else {
            self.entries.push((name.to_owned(), data));
        }
    }

    /// Remove a part if present.
    pub fn remove(&mut self, name: &str) {
        self.entries.retain(|(n, _)| n != name);
    }

    /// All part names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(n, _)| n.as_str())
    }

    /// The parsed `[Content_Types].xml`.
    pub fn content_types(&self) -> Result<ContentTypes> {
        ContentTypes::parse(self.require(CONTENT_TYPES)?)
    }

    /// The relationships of `part` (empty if it has none).
    pub fn rels_of(&self, part: &str) -> Result<Relationships> {
        let rels = rels_path(part);
        match self.get(&rels) {
            Some(data) => Relationships::parse(&rels, data),
            None => Ok(Relationships::default()),
        }
    }

    /// Store the relationships of `part`.
    pub fn set_rels_of(&mut self, part: &str, rels: &Relationships) -> Result<()> {
        let path = rels_path(part);
        let data = rels.to_xml(&path)?;
        self.set(&path, data);
        Ok(())
    }
}

/// The `.rels` part for a source part: `word/document.xml` ->
/// `word/_rels/document.xml.rels`. The package root (`""`) -> `_rels/.rels`.
pub fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None if part.is_empty() => ROOT_RELS.to_owned(),
        None => format!("_rels/{part}.rels"),
    }
}

/// Resolve a relationship target relative to its source part.
pub fn resolve_target(source_part: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_owned();
    }
    let mut segments: Vec<&str> = match source_part.rsplit_once('/') {
        Some((dir, _)) => dir.split('/').collect(),
        None => Vec::new(),
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            s => segments.push(s),
        }
    }
    segments.join("/")
}

fn attr_value(e: &BytesStart<'_>, key: &str, part: &str) -> Result<Option<String>> {
    for attr in e.attributes() {
        let attr = attr.map_err(|err| Error::xml(part, err))?;
        if attr.key.as_ref() == key {
            let v = attr
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|err| Error::xml(part, err))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

fn local_name(e: &BytesStart<'_>) -> String {
    super::xml::local(e.name().as_ref()).to_owned()
}

fn xml_writer() -> Result<Writer<Vec<u8>>> {
    let mut w = Writer::new(Vec::new());
    w.write_event(Event::Decl(BytesDecl::new(
        "1.0",
        Some("UTF-8"),
        Some("yes"),
    )))?;
    Ok(w)
}

/// `[Content_Types].xml`.
#[derive(Debug, Clone, Default)]
pub struct ContentTypes {
    defaults: Vec<(String, String)>,
    overrides: Vec<(String, String)>,
}

const CT_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

impl ContentTypes {
    fn parse(data: &[u8]) -> Result<Self> {
        let mut reader = Reader::from_reader(data);
        let mut ct = ContentTypes::default();
        loop {
            match reader
                .read_event()
                .map_err(|e| Error::xml(CONTENT_TYPES, e))?
            {
                Event::Start(e) | Event::Empty(e) => match local_name(&e).as_str() {
                    "Default" => {
                        if let (Some(ext), Some(t)) = (
                            attr_value(&e, "Extension", CONTENT_TYPES)?,
                            attr_value(&e, "ContentType", CONTENT_TYPES)?,
                        ) {
                            ct.defaults.push((ext, t));
                        }
                    }
                    "Override" => {
                        if let (Some(p), Some(t)) = (
                            attr_value(&e, "PartName", CONTENT_TYPES)?,
                            attr_value(&e, "ContentType", CONTENT_TYPES)?,
                        ) {
                            ct.overrides.push((p, t));
                        }
                    }
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(ct)
    }

    /// The content type of a part (`word/document.xml`, no leading slash).
    pub fn of(&self, part: &str) -> Option<&str> {
        let slashed = format!("/{part}");
        if let Some((_, t)) = self
            .overrides
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(&slashed))
        {
            return Some(t);
        }
        let ext = part.rsplit_once('.').map(|(_, e)| e)?;
        self.defaults
            .iter()
            .find(|(e, _)| e.eq_ignore_ascii_case(ext))
            .map(|(_, t)| t.as_str())
    }

    /// Ensure a `Default` exists for an extension.
    pub fn ensure_default(&mut self, ext: &str, content_type: &str) {
        if !self
            .defaults
            .iter()
            .any(|(e, _)| e.eq_ignore_ascii_case(ext))
        {
            self.defaults
                .push((ext.to_owned(), content_type.to_owned()));
        }
    }

    /// Set the override for a part.
    pub fn set_override(&mut self, part: &str, content_type: &str) {
        let slashed = format!("/{part}");
        self.overrides
            .retain(|(p, _)| !p.eq_ignore_ascii_case(&slashed));
        self.overrides.push((slashed, content_type.to_owned()));
    }

    /// Remove the override for a part.
    pub fn remove_override(&mut self, part: &str) {
        let slashed = format!("/{part}");
        self.overrides
            .retain(|(p, _)| !p.eq_ignore_ascii_case(&slashed));
    }

    /// Serialize.
    pub fn to_xml(&self) -> Result<Vec<u8>> {
        let mut w = xml_writer()?;
        w.write_event(Event::Start(
            BytesStart::new("Types").with_attributes([("xmlns", CT_NS)]),
        ))?;
        for (ext, t) in &self.defaults {
            w.write_event(Event::Empty(BytesStart::new("Default").with_attributes([
                ("Extension", ext.as_str()),
                ("ContentType", t.as_str()),
            ])))?;
        }
        for (p, t) in &self.overrides {
            w.write_event(Event::Empty(BytesStart::new("Override").with_attributes([
                ("PartName", p.as_str()),
                ("ContentType", t.as_str()),
            ])))?;
        }
        w.write_event(Event::End(quick_xml::events::BytesEnd::new("Types")))?;
        Ok(w.into_inner())
    }
}

/// One relationship.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    /// `Id`, e.g. `rId3`.
    pub id: String,
    /// `Type` URI.
    pub rel_type: String,
    /// `Target`, relative to the source part's directory.
    pub target: String,
    /// `TargetMode`, e.g. `External`.
    pub target_mode: Option<String>,
}

/// A `.rels` part.
#[derive(Debug, Clone, Default)]
pub struct Relationships {
    /// All relationships, in document order.
    pub items: Vec<Relationship>,
}

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

impl Relationships {
    fn parse(part: &str, data: &[u8]) -> Result<Self> {
        let mut reader = Reader::from_reader(data);
        let mut rels = Relationships::default();
        loop {
            match reader.read_event().map_err(|e| Error::xml(part, e))? {
                Event::Start(e) | Event::Empty(e) if local_name(&e) == "Relationship" => {
                    let id = attr_value(&e, "Id", part)?;
                    let rel_type = attr_value(&e, "Type", part)?;
                    let target = attr_value(&e, "Target", part)?;
                    if let (Some(id), Some(rel_type), Some(target)) = (id, rel_type, target) {
                        rels.items.push(Relationship {
                            id,
                            rel_type,
                            target,
                            target_mode: attr_value(&e, "TargetMode", part)?,
                        });
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(rels)
    }

    /// The first relationship of a type.
    pub fn first_of_type(&self, rel_type: &str) -> Option<&Relationship> {
        self.items.iter().find(|r| r.rel_type == rel_type)
    }

    /// Look up a relationship by id.
    pub fn by_id(&self, id: &str) -> Option<&Relationship> {
        self.items.iter().find(|r| r.id == id)
    }

    /// Add an internal relationship with a fresh id and return the id.
    pub fn add(&mut self, rel_type: &str, target: &str) -> String {
        let mut n = self.items.len() + 1;
        let id = loop {
            let candidate = format!("rIdIv{n}");
            if self.by_id(&candidate).is_none() {
                break candidate;
            }
            n += 1;
        };
        self.items.push(Relationship {
            id: id.clone(),
            rel_type: rel_type.to_owned(),
            target: target.to_owned(),
            target_mode: None,
        });
        id
    }

    /// Serialize.
    pub fn to_xml(&self, part: &str) -> Result<Vec<u8>> {
        let mut w = xml_writer().map_err(|e| Error::xml(part, e))?;
        w.write_event(Event::Start(
            BytesStart::new("Relationships").with_attributes([("xmlns", RELS_NS)]),
        ))?;
        for r in &self.items {
            let mut e = BytesStart::new("Relationship").with_attributes([
                ("Id", r.id.as_str()),
                ("Type", r.rel_type.as_str()),
                ("Target", r.target.as_str()),
            ]);
            if let Some(mode) = &r.target_mode {
                e.push_attribute(("TargetMode", mode.as_str()));
            }
            w.write_event(Event::Empty(e))?;
        }
        w.write_event(Event::End(quick_xml::events::BytesEnd::new(
            "Relationships",
        )))?;
        Ok(w.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rels_paths() {
        assert_eq!(
            rels_path("word/document.xml"),
            "word/_rels/document.xml.rels"
        );
        assert_eq!(rels_path(""), "_rels/.rels");
    }

    #[test]
    fn targets_resolve_relative_to_source() {
        assert_eq!(
            resolve_target("word/document.xml", "header1.xml"),
            "word/header1.xml"
        );
        assert_eq!(
            resolve_target("word/fontTable.xml", "fonts/font1.odttf"),
            "word/fonts/font1.odttf"
        );
        assert_eq!(resolve_target("", "word/document.xml"), "word/document.xml");
        assert_eq!(
            resolve_target("word/document.xml", "../docProps/core.xml"),
            "docProps/core.xml"
        );
        assert_eq!(
            resolve_target("word/document.xml", "/word/media/a.png"),
            "word/media/a.png"
        );
    }

    #[test]
    fn content_types_round_trip() {
        let xml = br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="main"/></Types>"#;
        let mut ct = ContentTypes::parse(xml).unwrap();
        assert_eq!(ct.of("word/document.xml"), Some("main"));
        assert_eq!(ct.of("word/other.xml"), Some("application/xml"));
        ct.ensure_default("odttf", "font");
        ct.set_override("word/footer9.xml", "footer");
        let again = ContentTypes::parse(&ct.to_xml().unwrap()).unwrap();
        assert_eq!(again.of("x/y.odttf"), Some("font"));
        assert_eq!(again.of("word/footer9.xml"), Some("footer"));
    }

    #[test]
    fn rels_add_unique_ids() {
        let mut r = Relationships::default();
        let a = r.add("t", "a.xml");
        let b = r.add("t", "b.xml");
        assert_ne!(a, b);
        let parsed = Relationships::parse("x", &r.to_xml("x").unwrap()).unwrap();
        assert_eq!(parsed.items, r.items);
    }

    #[test]
    fn garbage_is_not_a_package() {
        assert!(matches!(
            Package::read(b"not a zip"),
            Err(Error::InvalidPackage(_))
        ));
    }
}
