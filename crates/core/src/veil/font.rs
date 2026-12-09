//! Cipher-font construction from the bundled Noto fonts.
//!
//! A cipher font is a subset of a bundled base font whose cmap maps each
//! substitute codepoint to the glyph of the original character. Glyph IDs
//! are retained from the base font, which keeps the four style variants
//! consistent and lets Inkveil re-veil a document later.
//!
//! The user's own fonts are never used or modified.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use read_fonts::collections::IntSet;
use read_fonts::types::{GlyphId, NameId, Tag};
use read_fonts::{FontRef, TableProvider};
use skera::{subset_font, Plan, SubsetFlags};
use skrifa::MetadataProvider;
use write_fonts::from_obj::ToOwnedTable;
use write_fonts::tables::cmap::Cmap;
use write_fonts::tables::os2::Os2;
use write_fonts::FontBuilder;

use super::mapping::CipherMap;
use crate::{Error, Result};

/// The bundled base font family a cipher font is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseFamily {
    /// Noto Sans.
    Sans,
    /// Noto Serif.
    Serif,
}

impl BaseFamily {
    /// The word used in generated font names ("Sans" / "Serif").
    pub fn label(self) -> &'static str {
        match self {
            BaseFamily::Sans => "Sans",
            BaseFamily::Serif => "Serif",
        }
    }

    /// The display name of the bundled font.
    pub fn display_name(self) -> &'static str {
        match self {
            BaseFamily::Sans => "Noto Sans",
            BaseFamily::Serif => "Noto Serif",
        }
    }

    /// The `w:family` value for `fontTable.xml`.
    pub(crate) fn ooxml_family(self) -> &'static str {
        match self {
            BaseFamily::Sans => "swiss",
            BaseFamily::Serif => "roman",
        }
    }
}

/// A style variant of a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Style {
    /// Regular (upright, normal weight).
    Regular,
    /// Bold.
    Bold,
    /// Italic.
    Italic,
    /// Bold italic.
    BoldItalic,
}

impl Style {
    /// All four styles.
    pub const ALL: [Style; 4] = [
        Style::Regular,
        Style::Bold,
        Style::Italic,
        Style::BoldItalic,
    ];

    /// The name-table subfamily ("Bold Italic").
    pub fn subfamily(self) -> &'static str {
        match self {
            Style::Regular => "Regular",
            Style::Bold => "Bold",
            Style::Italic => "Italic",
            Style::BoldItalic => "Bold Italic",
        }
    }

    /// The `fontTable.xml` element that embeds this style.
    pub(crate) fn embed_element(self) -> &'static str {
        match self {
            Style::Regular => "embedRegular",
            Style::Bold => "embedBold",
            Style::Italic => "embedItalic",
            Style::BoldItalic => "embedBoldItalic",
        }
    }
}

/// The bundled font file for a family and style (SIL Open Font License).
pub fn base_font(family: BaseFamily, style: Style) -> &'static [u8] {
    match (family, style) {
        (BaseFamily::Sans, Style::Regular) => {
            include_bytes!("../../../../fonts/NotoSans-Regular.ttf")
        }
        (BaseFamily::Sans, Style::Bold) => include_bytes!("../../../../fonts/NotoSans-Bold.ttf"),
        (BaseFamily::Sans, Style::Italic) => {
            include_bytes!("../../../../fonts/NotoSans-Italic.ttf")
        }
        (BaseFamily::Sans, Style::BoldItalic) => {
            include_bytes!("../../../../fonts/NotoSans-BoldItalic.ttf")
        }
        (BaseFamily::Serif, Style::Regular) => {
            include_bytes!("../../../../fonts/NotoSerif-Regular.ttf")
        }
        (BaseFamily::Serif, Style::Bold) => {
            include_bytes!("../../../../fonts/NotoSerif-Bold.ttf")
        }
        (BaseFamily::Serif, Style::Italic) => {
            include_bytes!("../../../../fonts/NotoSerif-Italic.ttf")
        }
        (BaseFamily::Serif, Style::BoldItalic) => {
            include_bytes!("../../../../fonts/NotoSerif-BoldItalic.ttf")
        }
    }
}

fn font_err(context: &str, e: impl std::fmt::Display) -> Error {
    Error::Font(format!("{context}: {e}"))
}

fn parse(data: &[u8]) -> Result<FontRef<'_>> {
    FontRef::new(data).map_err(|e| font_err("cannot parse font", e))
}

/// The set of characters the bundled family can draw (same for all styles).
pub fn coverage(family: BaseFamily) -> Result<BTreeSet<char>> {
    let font = parse(base_font(family, Style::Regular))?;
    Ok(font
        .charmap()
        .mappings()
        .filter_map(|(cp, _)| char::from_u32(cp))
        .collect())
}

/// Everything needed to build one style of a cipher font.
pub struct CipherFontSpec<'a> {
    /// Bundled base family.
    pub family: BaseFamily,
    /// Which style variant to build.
    pub style: Style,
    /// Family name written into the font, e.g. "Inkveil Sans 7F3A2C".
    pub family_name: &'a str,
    /// Original-to-substitute mapping.
    pub map: &'a CipherMap,
    /// Characters drawn as themselves (spaces and other unveiled characters
    /// that the base font supports).
    pub passthrough: &'a BTreeSet<char>,
}

/// Build one cipher font (TrueType bytes, not yet obfuscated).
pub fn build_cipher_font(spec: &CipherFontSpec<'_>) -> Result<Vec<u8>> {
    let base = parse(base_font(spec.family, spec.style))?;
    let charmap = base.charmap();

    // Original codepoints whose glyphs we need.
    let mut unicodes = IntSet::<u32>::empty();
    let mut entries: Vec<(char, GlyphId)> = Vec::new();
    for (orig, sub) in spec.map.iter() {
        let gid = charmap.map(orig).ok_or_else(|| {
            Error::Font(format!(
                "{} {} has no glyph for U+{:04X}",
                spec.family.display_name(),
                spec.style.subfamily(),
                orig as u32
            ))
        })?;
        unicodes.insert(orig as u32);
        entries.push((sub, gid));
    }
    for c in spec.passthrough {
        if let Some(gid) = charmap.map(*c) {
            unicodes.insert(*c as u32);
            entries.push((*c, gid));
        }
    }

    let mut name_ids = IntSet::<NameId>::empty();
    name_ids.insert_range(NameId::new(0)..=NameId::new(6));
    // Keep the OFL license description and URL.
    name_ids.insert(NameId::new(13));
    name_ids.insert(NameId::new(14));
    let mut languages = IntSet::<u16>::empty();
    languages.insert(0x0409);
    let mut drop_tables = IntSet::<Tag>::empty();
    for t in [
        b"kern", b"morx", b"mort", b"kerx", b"JSTF", b"DSIG", b"EBDT", b"EBLC", b"EBSC", b"SVG ",
        b"PCLT", b"LTSH",
    ] {
        drop_tables.insert(Tag::new(t));
    }
    let mut scripts = IntSet::<Tag>::empty();
    scripts.invert();
    let features: IntSet<Tag> = skera::DEFAULT_LAYOUT_FEATURES.iter().copied().collect();

    // Glyph names are not kept (the default), because they would reveal
    // which character each glyph is.
    let mut plan = Plan::new(
        &IntSet::empty(),
        &unicodes,
        &base,
        SubsetFlags::SUBSET_FLAGS_RETAIN_GIDS,
        &drop_tables,
        &scripts,
        &features,
        &name_ids,
        &languages,
    );

    let full_name = format!("{} {}", spec.family_name, spec.style.subfamily());
    let ps_name = format!(
        "{}-{}",
        spec.family_name.replace(' ', ""),
        spec.style.subfamily().replace(' ', "")
    );
    for (id, text) in [
        (1, spec.family_name),
        (2, spec.style.subfamily()),
        (3, full_name.as_str()),
        (4, full_name.as_str()),
        (6, ps_name.as_str()),
    ] {
        for (platform, encoding, language) in [(3, 1, 0x0409), (1, 0, 0)] {
            plan.override_name_table(NameId::new(id), platform, encoding, language, Some(text))
                .map_err(|e| font_err("cannot rename font", e))?;
        }
    }

    let subset = subset_font(&base, &plan).map_err(|e| font_err("subsetting failed", e))?;
    let subset_font_ref = parse(&subset)?;

    // Replace the cmap: substitutes (and passthrough characters) only.
    // The original characters are no longer mapped.
    let cmap = Cmap::from_mappings(entries.iter().copied())
        .map_err(|e| font_err("cannot build cmap", format!("{e:?}")))?;

    let mut os2: Os2 = subset_font_ref
        .os2()
        .map_err(|e| font_err("missing OS/2 table", e))?
        .to_owned_table();
    if spec.map.is_private_use() && !spec.map.is_empty() {
        // ulUnicodeRange bit 60: Private Use Area.
        os2.ul_unicode_range_2 |= 1 << (60 - 32);
    }
    let first = entries.iter().map(|(c, _)| *c as u32).min().unwrap_or(0x20);
    let last = entries.iter().map(|(c, _)| *c as u32).max().unwrap_or(0x20);
    os2.us_first_char_index = u16::try_from(first).unwrap_or(u16::MAX);
    os2.us_last_char_index = u16::try_from(last).unwrap_or(u16::MAX);

    let mut builder = FontBuilder::new();
    builder
        .add_table(&cmap)
        .map_err(|e| font_err("cannot write cmap", e))?;
    builder
        .add_table(&os2)
        .map_err(|e| font_err("cannot write OS/2", e))?;
    builder.copy_missing_tables(subset_font_ref);
    Ok(builder.build())
}

/// The family name stored in a font's name table.
pub fn family_name(font_data: &[u8]) -> Result<String> {
    let font = parse(font_data)?;
    font.localized_strings(skrifa::string::StringId::FAMILY_NAME)
        .english_or_first()
        .map(|s| s.to_string())
        .ok_or_else(|| Error::Font("font has no family name".into()))
}

/// Recover the `(substitute, original)` pairs of a cipher font by mapping its
/// cmap back through the base font's cmap (glyph IDs are retained). Characters
/// that map to themselves (passthrough) are skipped.
pub fn recover_substitutions(
    cipher_font: &[u8],
    family: BaseFamily,
) -> Result<BTreeMap<char, char>> {
    let base = parse(base_font(family, Style::Regular))?;
    let mut by_glyph: HashMap<GlyphId, char> = HashMap::new();
    for (cp, gid) in base.charmap().mappings() {
        if let Some(c) = char::from_u32(cp) {
            by_glyph.entry(gid).or_insert(c);
        }
    }
    let cipher = parse(cipher_font)?;
    // Cipher fonts keep the base font's glyph IDs. Another program could
    // renumber them when it re-saves the font; then the recovered mapping
    // would be wrong, so check every advance width against the base font.
    let size = skrifa::instance::Size::unscaled();
    let location = skrifa::instance::LocationRef::default();
    let base_metrics = base.glyph_metrics(size, location);
    let cipher_metrics = cipher.glyph_metrics(size, location);
    let mut out = BTreeMap::new();
    for (cp, gid) in cipher.charmap().mappings() {
        let Some(sub) = char::from_u32(cp) else {
            continue;
        };
        if base_metrics.advance_width(gid) != cipher_metrics.advance_width(gid) {
            return Err(Error::Unsupported(
                "the embedded cipher font was re-encoded by another program, so its \
                 mapping cannot be recovered; veil the original document instead"
                    .into(),
            ));
        }
        if let Some(orig) = by_glyph.get(&gid) {
            if *orig != sub {
                out.insert(sub, *orig);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::veil::mapping::{is_veilable, SubstituteRange};
    use crate::veil::rng::SeededRandom;

    fn sample_map(text: &str) -> CipherMap {
        let set: BTreeSet<char> = text.chars().filter(|c| is_veilable(*c)).collect();
        CipherMap::build(
            &set,
            SubstituteRange::default(),
            None,
            &mut SeededRandom::new(9),
        )
        .unwrap()
    }

    #[test]
    fn cipher_font_maps_substitutes_to_original_glyphs() {
        let map = sample_map("Hello, World! Ünïcödé — ΑΒΓ абв 0123");
        let passthrough: BTreeSet<char> = [' '].into();
        for family in [BaseFamily::Sans, BaseFamily::Serif] {
            for style in Style::ALL {
                let spec = CipherFontSpec {
                    family,
                    style,
                    family_name: "Inkveil Test 000000",
                    map: &map,
                    passthrough: &passthrough,
                };
                let data = build_cipher_font(&spec).unwrap();
                let font = FontRef::new(&data).unwrap();
                let base = FontRef::new(base_font(family, style)).unwrap();
                let cm = font.charmap();
                for (orig, sub) in map.iter() {
                    assert_eq!(cm.map(orig), None, "original {orig:?} still mapped");
                    assert_eq!(cm.map(sub), base.charmap().map(orig));
                }
                assert_eq!(cm.map(' '), base.charmap().map(' '));
                assert_eq!(family_name(&data).unwrap(), "Inkveil Test 000000");
                // No glyph names (they would reveal the mapping).
                let post = font.post().unwrap();
                assert_eq!(
                    post.version(),
                    read_fonts::types::Version16Dot16::VERSION_3_0
                );
                assert!(data.len() < 120_000, "subset too large: {}", data.len());
            }
        }
    }

    #[test]
    fn substitutions_round_trip_through_the_font() {
        let map = sample_map("The quick brown fox jumps over the lazy dog.");
        let spec = CipherFontSpec {
            family: BaseFamily::Serif,
            style: Style::Regular,
            family_name: "Inkveil Serif ABCDEF",
            map: &map,
            passthrough: &BTreeSet::new(),
        };
        let data = build_cipher_font(&spec).unwrap();
        let recovered = recover_substitutions(&data, BaseFamily::Serif).unwrap();
        assert_eq!(CipherMap::from_substitutions(recovered), map);
    }

    #[test]
    fn families_cover_latin_greek_cyrillic() {
        for family in [BaseFamily::Sans, BaseFamily::Serif] {
            let cov = coverage(family).unwrap();
            for c in ['a', 'Z', 'é', 'Ω', 'ж', '€', '“'] {
                assert!(cov.contains(&c));
            }
            assert!(!cov.contains(&'中'));
        }
    }
}
