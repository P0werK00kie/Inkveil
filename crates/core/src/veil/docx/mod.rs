//! Veil for Word documents (.docx).

pub mod embed;
pub mod meta;
pub mod notice;
pub mod package;
pub mod text;
pub mod xml;

use std::collections::{BTreeMap, BTreeSet};

use quick_xml::events::Event;
use quick_xml::Reader;

use self::embed::{ExistingVeil, REL_FONT_TABLE, REL_SETTINGS};
use self::package::{resolve_target, ContentTypes, Package};
use self::xml::root_prefixes;
use super::font::{self, BaseFamily, CipherFontSpec, Style};
use super::mapping::{is_veilable, CipherMap, SubstituteRange};
use super::rng::{RandomSource, SeededRandom};
use super::{FontChoice, VeilOptions, VeilReport, VeilStatus, Warning};
use crate::{Error, Result};

const REL_OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_THEME: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";

const CT_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const CT_TEXT_PARTS: &[&str] = &[
    CT_MAIN,
    "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml",
    notice::CT_FOOTER,
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml",
];
const CT_GLOSSARY: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";

/// Insert a noise character after roughly one in this many veiled characters.
const NOISE_ONE_IN: u32 = 4;

/// The parts of a .docx that Veil works with.
pub(crate) struct Layout {
    pub main: String,
    pub text_parts: Vec<String>,
    pub styles: Option<String>,
    pub theme: Option<String>,
    pub font_table: Option<String>,
    pub settings: Option<String>,
}

pub(crate) fn layout(pkg: &Package, ct: &ContentTypes) -> Result<Layout> {
    let root = pkg.rels_of("")?;
    let main = root
        .first_of_type(REL_OFFICE_DOCUMENT)
        .map(|r| resolve_target("", &r.target))
        .ok_or_else(|| {
            Error::Unsupported(
                "this is not a Word document, or it is saved as Strict Open XML (not supported)"
                    .into(),
            )
        })?;
    match ct.of(&main) {
        Some(CT_MAIN) => {}
        Some(other) => {
            return Err(Error::Unsupported(format!(
                "only Word documents (.docx) are supported, not templates or macro-enabled files ({other})"
            )))
        }
        None => return Err(Error::MissingPart(main)),
    }
    pkg.require(&main)?;
    let rels = pkg.rels_of(&main)?;
    let find = |t: &str| {
        rels.first_of_type(t)
            .map(|r| resolve_target(&main, &r.target))
            .filter(|p| pkg.get(p).is_some())
    };
    let mut text_parts: Vec<String> = pkg
        .names()
        .filter(|n| ct.of(n).is_some_and(|t| CT_TEXT_PARTS.contains(&t)))
        .map(str::to_owned)
        .collect();
    text_parts.sort();
    Ok(Layout {
        styles: find(REL_STYLES),
        theme: find(REL_THEME),
        font_table: rels
            .first_of_type(REL_FONT_TABLE)
            .map(|r| resolve_target(&main, &r.target))
            .filter(|p| pkg.get(p).is_some()),
        settings: find(REL_SETTINGS),
        main,
        text_parts,
    })
}

/// Is this document already veiled?
pub(crate) fn inspect(input: &[u8]) -> Result<VeilStatus> {
    let pkg = Package::read(input)?;
    let ct = pkg.content_types()?;
    let layout = layout(&pkg, &ct)?;
    Ok(
        match embed::find_existing(&pkg, layout.font_table.as_deref())? {
            Some(existing) => VeilStatus::Veiled {
                font_family: existing.family_name,
                base: existing.base,
            },
            None => VeilStatus::NotVeiled,
        },
    )
}

pub(crate) fn veil(
    input: &[u8],
    opts: &VeilOptions,
    rng: &mut dyn RandomSource,
) -> Result<(Vec<u8>, VeilReport)> {
    let mut pkg = Package::read(input)?;
    let mut ct = pkg.content_types()?;
    let layout = layout(&pkg, &ct)?;
    let existing = embed::find_existing(&pkg, layout.font_table.as_deref())?;

    // Pass 1: collect characters and formatting facts.
    let mut chars: BTreeMap<char, usize> = BTreeMap::new();
    let mut bold = false;
    let mut italic = false;
    let mut facts = text::Collected::default();
    let mut prefixes = BTreeMap::new();
    let mut walk_parts = layout.text_parts.clone();
    walk_parts.extend(layout.styles.iter().cloned());
    for part in &walk_parts {
        let data = pkg.require(part)?;
        let p = root_prefixes(part, data)?;
        let c = text::collect(part, data, &p)?;
        for (ch, n) in c.chars {
            *chars.entry(ch).or_insert(0) += n;
        }
        bold |= c.bold;
        italic |= c.italic;
        facts.math += c.math;
        facts.alt_text += c.alt_text;
        facts.data_bound += c.data_bound;
        facts.toc_fields += c.toc_fields;
        prefixes.insert(part.clone(), p);
    }

    // Choose the base family.
    // A cipher font from an earlier veil is not the document's own font.
    let original_font =
        detect_font(&pkg, &layout)?.filter(|name| !name.starts_with(&embed::veil_font_prefix()));
    let base = match (&existing, opts.font) {
        (Some(e), _) => e.base,
        (None, FontChoice::Sans) => BaseFamily::Sans,
        (None, FontChoice::Serif) => BaseFamily::Serif,
        (None, FontChoice::Auto) => match &original_font {
            Some(name) if looks_serif(name) => BaseFamily::Serif,
            _ => BaseFamily::Sans,
        },
    };

    // Computed fields (page numbers, dates) keep a real font so Word can
    // redraw them: the document's own font, or a common one in its style.
    let field_font = match &original_font {
        Some(name) => name.clone(),
        _ => match base {
            BaseFamily::Sans => "Arial".to_owned(),
            BaseFamily::Serif => "Times New Roman".to_owned(),
        },
    };

    // Decide what gets substituted.
    let coverage = font::coverage(base)?;
    let already: BTreeSet<char> = existing
        .as_ref()
        .map(|e| e.map.iter().map(|(_, s)| s).collect())
        .unwrap_or_default();
    let mut to_map = BTreeSet::new();
    let mut unsupported = BTreeSet::new();
    let mut passthrough: BTreeSet<char> = [' '].into();
    for &ch in chars.keys() {
        if already.contains(&ch) {
            continue;
        }
        if is_veilable(ch) {
            if coverage.contains(&ch) {
                to_map.insert(ch);
            } else {
                unsupported.insert(ch);
            }
        } else if coverage.contains(&ch) {
            passthrough.insert(ch);
        }
    }
    if opts.zero_width_noise {
        passthrough.insert(text::NOISE_CHAR);
    }

    let range = match (&existing, opts.range) {
        (Some(e), _) if !e.map.is_private_use() => {
            return Err(Error::Unsupported(
                "this document was veiled with the shuffle fallback and cannot be re-veiled; veil the original again".into(),
            ))
        }
        (Some(_), SubstituteRange::Shuffle) => SubstituteRange::default(),
        (_, r) => r,
    };
    let map = CipherMap::build(&to_map, range, existing.as_ref().map(|e| &e.map), rng)?;

    // Build the cipher fonts.
    let family_name = new_family_name(base, existing.as_ref(), rng)?;
    let mut styles = vec![Style::Regular];
    if bold {
        styles.push(Style::Bold);
    }
    if italic {
        styles.push(Style::Italic);
    }
    if bold && italic {
        styles.push(Style::BoldItalic);
    }
    let mut fonts = Vec::new();
    for &style in &styles {
        let spec = CipherFontSpec {
            family: base,
            style,
            family_name: &family_name,
            map: &map,
            passthrough: &passthrough,
        };
        fonts.push((style, font::build_cipher_font(&spec)?));
    }

    // Pass 2: rewrite text parts and styles.
    let mut characters_veiled = 0;
    for part in &walk_parts {
        let p = prefixes
            .get(part)
            .ok_or(Error::Internal("missing prefixes"))?;
        let data = pkg.require(part)?;
        let noise = if opts.zero_width_noise {
            let mut seed = [0u8; 8];
            rng.fill(&mut seed)?;
            Some(text::Noise {
                rng: SeededRandom::new(u64::from_le_bytes(seed)),
                one_in: NOISE_ONE_IN,
            })
        } else {
            None
        };
        let (new, n) = text::rewrite(part, data, p, &map, &family_name, &field_font, noise)?;
        characters_veiled += n;
        pkg.set(part, new);
    }

    embed::embed_fonts(
        &mut pkg,
        &mut ct,
        &layout.main,
        layout.font_table.clone(),
        layout.settings.clone(),
        &fonts,
        &family_name,
        base,
        existing.as_ref(),
        rng,
    )?;

    let cleared = if opts.strip_metadata {
        meta::clear(&mut pkg, &mut ct)?
    } else {
        meta::MetadataCleared::default()
    };

    if opts.ai_notice {
        notice::add_notice(&mut pkg, &mut ct, &layout.main)?;
    }

    pkg.set(package::CONTENT_TYPES, ct.to_xml()?);
    let output = pkg.write()?;

    let warnings = warnings(&pkg, &ct, &facts, &unsupported, &chars);
    let report = VeilReport {
        font_family: family_name,
        base,
        original_font,
        styles,
        characters_veiled,
        distinct_characters: map.len(),
        reveiled: existing.is_some(),
        metadata_fields_cleared: cleared.fields,
        thumbnail_removed: cleared.thumbnail,
        warnings,
    };
    Ok((output, report))
}

fn new_family_name(
    base: BaseFamily,
    existing: Option<&ExistingVeil>,
    rng: &mut dyn RandomSource,
) -> Result<String> {
    loop {
        let mut b = [0u8; 3];
        rng.fill(&mut b)?;
        let name = format!(
            "{}{} {:02X}{:02X}{:02X}",
            embed::veil_font_prefix(),
            base.label(),
            b[0],
            b[1],
            b[2]
        );
        if existing.is_none_or(|e| e.family_name != name) {
            return Ok(name);
        }
    }
}

fn warnings(
    pkg: &Package,
    ct: &ContentTypes,
    facts: &text::Collected,
    unsupported: &BTreeSet<char>,
    chars: &BTreeMap<char, usize>,
) -> Vec<Warning> {
    let mut w = Vec::new();
    if !chars.keys().any(|c| is_veilable(*c)) {
        w.push(Warning::NoText);
    }
    if !unsupported.is_empty() {
        w.push(Warning::UnsupportedCharacters {
            count: unsupported.len(),
            sample: unsupported.iter().take(20).collect(),
        });
    }
    if facts.math > 0 {
        w.push(Warning::MathNotVeiled(facts.math));
    }
    if facts.alt_text > 0 {
        w.push(Warning::AltText(facts.alt_text));
    }
    if facts.data_bound > 0 {
        w.push(Warning::DataBoundControls(facts.data_bound));
    }
    if facts.toc_fields > 0 {
        w.push(Warning::TableOfContents);
    }
    let count = |pred: &dyn Fn(&str) -> bool| pkg.names().filter(|n| pred(n)).count();
    let images = count(&|n| n.contains("/media/"));
    if images > 0 {
        w.push(Warning::Images(images));
    }
    let charts = count(&|n| {
        ct.of(n).is_some_and(|t| {
            t.contains("drawingml.chart+xml") || t.contains("drawingml.diagramData+xml")
        })
    });
    if charts > 0 {
        w.push(Warning::ChartsOrDiagrams(charts));
    }
    let objects = count(&|n| n.contains("/embeddings/"));
    if objects > 0 {
        w.push(Warning::EmbeddedObjects(objects));
    }
    if pkg.names().any(|n| ct.of(n) == Some(CT_GLOSSARY)) {
        w.push(Warning::GlossaryNotVeiled);
    }
    let comments_ct = "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
    if pkg.names().any(|n| ct.of(n) == Some(comments_ct)) {
        w.push(Warning::CommentsPane);
    }
    if pkg.get("docProps/custom.xml").is_some() {
        w.push(Warning::CustomProperties);
    }
    w
}

/// The document's default body font, from `styles.xml` (or the theme).
fn detect_font(pkg: &Package, layout: &Layout) -> Result<Option<String>> {
    let Some(styles) = &layout.styles else {
        return Ok(None);
    };
    let data = pkg.require(styles)?;
    let p = root_prefixes(styles, data)?;
    let rpr_default = p.w("rPrDefault");
    let rfonts = p.w("rFonts");
    let mut reader = Reader::from_reader(data);
    let mut in_default = false;
    loop {
        match reader.read_event().map_err(|e| Error::xml(styles, e))? {
            Event::Start(e) if e.name().as_ref() == rpr_default.as_str() => in_default = true,
            Event::End(e) if e.name().as_ref() == rpr_default.as_str() => break,
            Event::Empty(e) | Event::Start(e)
                if in_default && e.name().as_ref() == rfonts.as_str() =>
            {
                if let Some(name) = xml::attr(styles, &e, &p.w("ascii"))? {
                    return Ok(Some(name));
                }
                if let Some(theme) = xml::attr(styles, &e, &p.w("asciiTheme"))? {
                    return theme_font(pkg, layout, theme.starts_with("major"));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(None)
}

fn theme_font(pkg: &Package, layout: &Layout, major: bool) -> Result<Option<String>> {
    let Some(theme) = &layout.theme else {
        return Ok(None);
    };
    let data = pkg.require(theme)?;
    let want = if major { "majorFont" } else { "minorFont" };
    let mut reader = Reader::from_reader(data);
    let mut inside = false;
    loop {
        match reader.read_event().map_err(|e| Error::xml(theme, e))? {
            Event::Start(e) if xml::local(e.name().as_ref()) == want => inside = true,
            Event::End(e) if xml::local(e.name().as_ref()) == want => inside = false,
            Event::Empty(e) | Event::Start(e)
                if inside && xml::local(e.name().as_ref()) == "latin" =>
            {
                return xml::attr(theme, &e, "typeface");
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

fn looks_serif(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    if f.contains("sans") {
        return false;
    }
    [
        "serif",
        "times",
        "cambria",
        "georgia",
        "garamond",
        "book antiqua",
        "palatino",
        "baskerville",
        "constantia",
        "minion",
        "charter",
        "century",
        "bookman",
        "didot",
        "bodoni",
        "caslon",
        "sabon",
        "perpetua",
        "rockwell",
        "liberation serif",
        "dejavu serif",
    ]
    .iter()
    .any(|s| f.contains(s))
}

/// Test support: read the cipher font back and invert it.
#[cfg(any(test, feature = "test-util"))]
pub(crate) fn reveal(input: &[u8]) -> Result<BTreeMap<String, String>> {
    let pkg = Package::read(input)?;
    let ct = pkg.content_types()?;
    let layout = layout(&pkg, &ct)?;
    let existing = embed::find_existing(&pkg, layout.font_table.as_deref())?
        .ok_or(Error::Unsupported("the document is not veiled".into()))?;
    let inverse: BTreeMap<char, char> = existing.map.iter().map(|(o, s)| (s, o)).collect();
    let mut out = BTreeMap::new();
    for part in &layout.text_parts {
        let data = pkg.require(part)?;
        let p = root_prefixes(part, data)?;
        // Computed field results (page numbers) were never veiled.
        let revealed: String = text::extract_marked(part, data, &p)?
            .into_iter()
            .filter(|(c, _)| *c != text::NOISE_CHAR)
            .map(|(c, plain)| match plain {
                true => c,
                false => inverse.get(&c).copied().unwrap_or(c),
            })
            .collect();
        out.insert(part.clone(), revealed);
    }
    Ok(out)
}

/// The run text of every text part as stored in the XML.
pub(crate) fn stored_text(input: &[u8]) -> Result<BTreeMap<String, String>> {
    let pkg = Package::read(input)?;
    let ct = pkg.content_types()?;
    let layout = layout(&pkg, &ct)?;
    let mut out = BTreeMap::new();
    for part in &layout.text_parts {
        let data = pkg.require(part)?;
        let p = root_prefixes(part, data)?;
        out.insert(part.clone(), text::extract_text(part, data, &p)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branding;

    #[test]
    fn serif_detection() {
        for f in [
            "Times New Roman",
            "Cambria",
            "Georgia",
            "EB Garamond",
            "Noto Serif",
        ] {
            assert!(looks_serif(f), "{f}");
        }
        for f in [
            "Calibri",
            "Arial",
            "Aptos",
            "Noto Sans",
            "PT Sans",
            "Helvetica",
        ] {
            assert!(!looks_serif(f), "{f}");
        }
    }

    #[test]
    fn veil_font_prefix_uses_branding() {
        assert!(embed::veil_font_prefix().starts_with(branding::APP_NAME));
    }
}
