//! Embedding cipher fonts into a .docx (ECMA-376 Part 1, §17.8).
//!
//! - font parts: `word/fonts/*.odttf`, obfuscated with a per-font GUID key
//! - `word/fontTable.xml`: a `w:font` with `w:embedRegular` (etc.) entries
//! - `word/_rels/fontTable.xml.rels`: font relationships
//! - `word/settings.xml`: `w:embedTrueTypeFonts`
//! - `[Content_Types].xml`: the `odttf` default

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};

use super::package::{resolve_target, ContentTypes, Package};
use super::xml::{self, qualify, root_prefixes, Prefixes, R_NS, W_NS};
use crate::branding;
use crate::veil::font::{self, BaseFamily, Style};
use crate::veil::mapping::CipherMap;
use crate::veil::odttf::FontKey;
use crate::veil::rng::RandomSource;
use crate::{Error, Result};

pub const REL_FONT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/font";
pub const REL_FONT_TABLE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable";
pub const REL_SETTINGS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings";
const CT_OBFUSCATED_FONT: &str = "application/vnd.openxmlformats-officedocument.obfuscatedFont";
const CT_FONT_TABLE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml";
const CT_SETTINGS: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";

/// `settings.xml` children that must come before `w:embedTrueTypeFonts`.
const SETTINGS_BEFORE_EMBED: &[&str] = &[
    "writeProtection",
    "view",
    "zoom",
    "removePersonalInformation",
    "removeDateAndTime",
    "doNotDisplayPageBoundaries",
    "displayBackgroundShape",
    "printPostScriptOverText",
    "printFractionalCharacterWidth",
    "printFormsData",
];

/// Prefix of every font name Inkveil generates, e.g. "Inkveil Sans 7F3A2C".
pub fn veil_font_prefix() -> String {
    format!("{} ", branding::APP_NAME)
}

/// A cipher font already present in a document (it was veiled before).
#[derive(Debug, Clone)]
pub struct ExistingVeil {
    /// Its family name.
    pub family_name: String,
    /// The bundled family it was built from.
    pub base: BaseFamily,
    /// The mapping recovered from its cmap.
    pub map: CipherMap,
    /// Its font parts, to be removed when re-veiling.
    pub font_parts: Vec<String>,
    /// Its relationship ids in the font table's rels.
    pub rel_ids: Vec<String>,
}

struct FontEntry {
    name: String,
    embeds: Vec<(String, Option<String>, Option<String>)>, // (element local, r:id, fontKey)
}

fn read_font_entries(part: &str, xml_data: &[u8], p: &Prefixes) -> Result<Vec<FontEntry>> {
    let font_el = p.w("font");
    let name_attr = p.w("name");
    let key_attr = p.w("fontKey");
    let rid_attr = qualify(p.r.as_deref().unwrap_or("r"), "id");
    let mut reader = Reader::from_reader(xml_data);
    let mut entries = Vec::new();
    let mut current: Option<FontEntry> = None;
    loop {
        match reader.read_event().map_err(|e| Error::xml(part, e))? {
            Event::Start(e) if e.name().as_ref() == font_el.as_str() => {
                current = Some(FontEntry {
                    name: xml::attr(part, &e, &name_attr)?.unwrap_or_default(),
                    embeds: Vec::new(),
                });
            }
            Event::Empty(e) | Event::Start(e)
                if current.is_some() && xml::local(e.name().as_ref()).starts_with("embed") =>
            {
                let local = xml::local(e.name().as_ref()).to_owned();
                let rid = xml::attr(part, &e, &rid_attr)?;
                let key = xml::attr(part, &e, &key_attr)?;
                if let Some(cur) = current.as_mut() {
                    cur.embeds.push((local, rid, key));
                }
            }
            Event::End(e) if e.name().as_ref() == font_el.as_str() => {
                if let Some(cur) = current.take() {
                    entries.push(cur);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(entries)
}

/// Find a cipher font from a previous veil, if any.
pub fn find_existing(pkg: &Package, font_table: Option<&str>) -> Result<Option<ExistingVeil>> {
    let Some(ft) = font_table else {
        return Ok(None);
    };
    let Some(data) = pkg.get(ft) else {
        return Ok(None);
    };
    let p = root_prefixes(ft, data)?;
    let prefix = veil_font_prefix();
    let rels = pkg.rels_of(ft)?;
    for entry in read_font_entries(ft, data, &p)? {
        let Some(rest) = entry.name.strip_prefix(&prefix) else {
            continue;
        };
        let base = if rest.starts_with(BaseFamily::Serif.label()) {
            BaseFamily::Serif
        } else if rest.starts_with(BaseFamily::Sans.label()) {
            BaseFamily::Sans
        } else {
            continue;
        };
        let mut font_parts = Vec::new();
        let mut rel_ids = Vec::new();
        let mut map = None;
        for (local, rid, key) in &entry.embeds {
            let Some(rid) = rid else { continue };
            let Some(rel) = rels.by_id(rid) else { continue };
            let part = resolve_target(ft, &rel.target);
            rel_ids.push(rid.clone());
            if local == "embedRegular" {
                if let (Some(bytes), Some(key)) = (pkg.get(&part), key) {
                    let mut font_data = bytes.to_vec();
                    FontKey::parse(key)?.apply(&mut font_data);
                    let embedded = font::family_name(&font_data)?;
                    if embedded != entry.name && !is_word_subset_name(&embedded) {
                        return Err(Error::Unsupported(format!(
                            "the embedded font {:?} does not match its font table entry",
                            entry.name
                        )));
                    }
                    let subs = font::recover_substitutions(&font_data, base)?;
                    map = Some(CipherMap::from_substitutions(subs));
                }
            }
            font_parts.push(part);
        }
        let map = map.ok_or_else(|| {
            Error::Unsupported(format!(
                "the document was veiled before, but its font {:?} is missing or damaged",
                entry.name
            ))
        })?;
        return Ok(Some(ExistingVeil {
            family_name: entry.name,
            base,
            map,
            font_parts,
            rel_ids,
        }));
    }
    Ok(None)
}

/// Word renames an embedded font to `___WRD_EMBED_SUB_<n>` when it saves a
/// subset of it ("embed only characters used"); glyph IDs and the cmap stay.
fn is_word_subset_name(name: &str) -> bool {
    name.strip_prefix("___WRD_EMBED_SUB_")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Embed `fonts` (one per style, plain TrueType) under `family_name`,
/// removing any earlier cipher font.
#[allow(clippy::too_many_arguments)]
pub fn embed_fonts(
    pkg: &mut Package,
    ct: &mut ContentTypes,
    main_part: &str,
    font_table: Option<String>,
    settings: Option<String>,
    fonts: &[(Style, Vec<u8>)],
    family_name: &str,
    base: BaseFamily,
    existing: Option<&ExistingVeil>,
    rng: &mut dyn RandomSource,
) -> Result<()> {
    // Font table part (create if missing).
    let ft = match font_table {
        Some(ft) => ft,
        None => {
            let ft = resolve_target(main_part, "fontTable.xml");
            pkg.set(
                &ft,
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:fonts xmlns:w="{W_NS}" xmlns:r="{R_NS}"></w:fonts>"#
                )
                .into_bytes(),
            );
            let mut rels = pkg.rels_of(main_part)?;
            rels.add(REL_FONT_TABLE, "fontTable.xml");
            pkg.set_rels_of(main_part, &rels)?;
            ct.set_override(&ft, CT_FONT_TABLE);
            ft
        }
    };

    let mut rels = pkg.rels_of(&ft)?;
    if let Some(old) = existing {
        rels.items.retain(|r| !old.rel_ids.contains(&r.id));
        for part in &old.font_parts {
            pkg.remove(part);
            ct.remove_override(part);
        }
    }

    // Font parts and relationships.
    let mut embeds: Vec<(Style, String, String)> = Vec::new();
    for (style, data) in fonts {
        let key = FontKey::random(rng)?;
        let mut obfuscated = data.clone();
        key.apply(&mut obfuscated);
        let mut n = 1;
        let (target, part) = loop {
            let target = format!("fonts/inkveil{n}.odttf");
            let part = resolve_target(&ft, &target);
            if pkg.get(&part).is_none() {
                break (target, part);
            }
            n += 1;
        };
        pkg.set(&part, obfuscated);
        let id = rels.add(REL_FONT, &target);
        embeds.push((*style, id, key.guid().to_owned()));
    }
    pkg.set_rels_of(&ft, &rels)?;
    ct.ensure_default("odttf", CT_OBFUSCATED_FONT);

    // fontTable.xml entry.
    let ft_xml = pkg.require(&ft)?.to_vec();
    let new_ft = rewrite_font_table(&ft, &ft_xml, family_name, base, &embeds)?;
    pkg.set(&ft, new_ft);

    // settings.xml: w:embedTrueTypeFonts.
    match settings {
        Some(s) => {
            let data = pkg.require(&s)?.to_vec();
            let new_settings = ensure_embed_setting(&s, &data)?;
            pkg.set(&s, new_settings);
        }
        None => {
            let s = resolve_target(main_part, "settings.xml");
            pkg.set(
                &s,
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings xmlns:w="{W_NS}"><w:embedTrueTypeFonts/></w:settings>"#
                )
                .into_bytes(),
            );
            let mut main_rels = pkg.rels_of(main_part)?;
            main_rels.add(REL_SETTINGS, "settings.xml");
            pkg.set_rels_of(main_part, &main_rels)?;
            ct.set_override(&s, CT_SETTINGS);
        }
    }
    Ok(())
}

fn rewrite_font_table(
    part: &str,
    data: &[u8],
    family_name: &str,
    base: BaseFamily,
    embeds: &[(Style, String, String)],
) -> Result<Vec<u8>> {
    let p = root_prefixes(part, data)?;
    let font_el = p.w("font");
    let name_attr = p.w("name");
    let prefix = veil_font_prefix();
    let (r_prefix, declare_r) = match &p.r {
        Some(r) => (r.clone(), false),
        None => ("r".to_owned(), true),
    };

    let mut reader = Reader::from_reader(data);
    let mut out = Writer::new(Vec::with_capacity(data.len() + 1024));
    let mut depth = 0usize;
    let mut skip = 0usize;
    loop {
        let event = reader.read_event().map_err(|e| Error::xml(part, e))?;
        match event {
            Event::Eof => break,
            _ if skip > 0 => match event {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            },
            Event::Start(e) => {
                if depth == 1 && e.name().as_ref() == font_el.as_str() {
                    let name = xml::attr(part, &e, &name_attr)?.unwrap_or_default();
                    if name.starts_with(&prefix) {
                        skip = 1;
                        continue;
                    }
                }
                depth += 1;
                out.write_event(Event::Start(e))?;
            }
            Event::Empty(e) => {
                if depth == 1 && e.name().as_ref() == font_el.as_str() {
                    let name = xml::attr(part, &e, &name_attr)?.unwrap_or_default();
                    if name.starts_with(&prefix) {
                        continue;
                    }
                }
                if depth == 0 {
                    // Self-closing root: expand it so we can add our entry.
                    out.write_event(Event::Start(e.borrow()))?;
                    write_font_entry(
                        &mut out,
                        &p,
                        &r_prefix,
                        declare_r,
                        family_name,
                        base,
                        embeds,
                    )?;
                    out.write_event(Event::End(e.to_end().into_owned()))?;
                } else {
                    out.write_event(Event::Empty(e))?;
                }
            }
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    write_font_entry(
                        &mut out,
                        &p,
                        &r_prefix,
                        declare_r,
                        family_name,
                        base,
                        embeds,
                    )?;
                }
                out.write_event(Event::End(e))?;
            }
            other => out.write_event(other)?,
        }
    }
    Ok(out.into_inner())
}

fn write_font_entry(
    out: &mut Writer<Vec<u8>>,
    p: &Prefixes,
    r_prefix: &str,
    declare_r: bool,
    family_name: &str,
    base: BaseFamily,
    embeds: &[(Style, String, String)],
) -> Result<()> {
    let mut attrs: Vec<(String, &str)> = vec![(p.w("name"), family_name)];
    if declare_r {
        attrs.push((qualify("xmlns", r_prefix), R_NS));
    }
    xml::write_start(out, &p.w("font"), &attrs)?;
    xml::write_empty(out, &p.w("charset"), &[(p.w("val"), "00")])?;
    xml::write_empty(out, &p.w("family"), &[(p.w("val"), base.ooxml_family())])?;
    xml::write_empty(out, &p.w("pitch"), &[(p.w("val"), "variable")])?;
    for style in Style::ALL {
        if let Some((_, id, key)) = embeds.iter().find(|(s, _, _)| *s == style) {
            xml::write_empty(
                out,
                &p.w(style.embed_element()),
                &[(qualify(r_prefix, "id"), id), (p.w("fontKey"), key)],
            )?;
        }
    }
    xml::write_end(out, &p.w("font"))
}

/// Make sure `settings.xml` turns on `w:embedTrueTypeFonts`, in schema order.
pub fn ensure_embed_setting(part: &str, data: &[u8]) -> Result<Vec<u8>> {
    let p = root_prefixes(part, data)?;
    let embed = p.w("embedTrueTypeFonts");
    let ours = || xml::element(&embed, &[]);
    let mut reader = Reader::from_reader(data);
    let mut out = Writer::new(Vec::with_capacity(data.len() + 64));
    let mut depth = 0usize;
    let mut skip = 0usize;
    let mut done = false;

    // Before a root child: insert ours if this child must come after it.
    let before_child = |out: &mut Writer<Vec<u8>>, name: &str, done: &mut bool| -> Result<bool> {
        if *done {
            return Ok(false);
        }
        if name == embed {
            // Replace an existing setting (it may say w:val="0").
            out.write_event(Event::Empty(ours()))?;
            *done = true;
            return Ok(true);
        }
        if !SETTINGS_BEFORE_EMBED.contains(&xml::local(name)) {
            out.write_event(Event::Empty(ours()))?;
            *done = true;
        }
        Ok(false)
    };

    loop {
        let event = reader.read_event().map_err(|e| Error::xml(part, e))?;
        match event {
            Event::Eof => break,
            _ if skip > 0 => match event {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            },
            Event::Start(e) => {
                if depth == 1 && before_child(&mut out, e.name().as_ref(), &mut done)? {
                    skip = 1;
                    continue;
                }
                depth += 1;
                out.write_event(Event::Start(e))?;
            }
            Event::Empty(e) => {
                if depth == 1 && before_child(&mut out, e.name().as_ref(), &mut done)? {
                    continue;
                }
                out.write_event(Event::Empty(e))?;
            }
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                if depth == 0 && !done {
                    out.write_event(Event::Empty(ours()))?;
                    done = true;
                }
                out.write_event(Event::End(e))?;
            }
            other => out.write_event(other)?,
        }
    }
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    fn settings(body: &str) -> String {
        let xml = format!("<w:settings {W}>{body}</w:settings>");
        String::from_utf8(ensure_embed_setting("s", xml.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn embed_setting_goes_in_schema_order() {
        assert_eq!(
            settings(r#"<w:zoom w:percent="100"/><w:defaultTabStop w:val="720"/>"#),
            format!(
                r#"<w:settings {W}><w:zoom w:percent="100"/><w:embedTrueTypeFonts/><w:defaultTabStop w:val="720"/></w:settings>"#
            )
        );
        assert_eq!(
            settings(""),
            format!("<w:settings {W}><w:embedTrueTypeFonts/></w:settings>")
        );
        assert_eq!(
            settings(r#"<w:embedTrueTypeFonts w:val="0"/><w:x/>"#),
            format!("<w:settings {W}><w:embedTrueTypeFonts/><w:x/></w:settings>")
        );
    }

    #[test]
    fn font_table_entry_replaces_old_veil_fonts() {
        let xml = format!(
            r#"<w:fonts {W} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:font w:name="Calibri"/><w:font w:name="Inkveil Sans 000001"><w:embedRegular r:id="rId1" w:fontKey="{{00000000-0000-0000-0000-000000000000}}"/></w:font></w:fonts>"#
        );
        let embeds = vec![(Style::Regular, "rIdIv1".to_owned(), "{K}".to_owned())];
        let out = rewrite_font_table(
            "f",
            xml.as_bytes(),
            "Inkveil Sans ABCDEF",
            BaseFamily::Sans,
            &embeds,
        )
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains(r#"<w:font w:name="Calibri"/>"#));
        assert!(!out.contains("000001"));
        assert!(out.contains(r#"<w:font w:name="Inkveil Sans ABCDEF"><w:charset w:val="00"/><w:family w:val="swiss"/><w:pitch w:val="variable"/><w:embedRegular r:id="rIdIv1" w:fontKey="{K}"/></w:font></w:fonts>"#), "{out}");
    }

    #[test]
    fn recognises_word_subset_names() {
        assert!(is_word_subset_name("___WRD_EMBED_SUB_55"));
        assert!(!is_word_subset_name("___WRD_EMBED_SUB_"));
        assert!(!is_word_subset_name("Calibri"));
    }
}
