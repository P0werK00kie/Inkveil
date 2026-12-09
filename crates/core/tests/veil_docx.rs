//! End-to-end tests for Veil on the samples in `testdata/`.

// Test helpers may panic: a failure here is a test failure.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use inkveil_core::branding;
use inkveil_core::veil::rng::SeededRandom;
use inkveil_core::veil::testing::reveal_docx;
use inkveil_core::veil::{
    self, inspect_docx, stored_text, veil_docx_with, BaseFamily, FontChoice, Style,
    SubstituteRange, VeilOptions, VeilStatus, Warning,
};
use inkveil_core::Error;

const SAMPLES: &[&str] = &[
    "basic.docx",
    "headers_footers.docx",
    "tables.docx",
    "notes_comments.docx",
    "textbox_math.docx",
    "unicode.docx",
];

fn testdata(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(name)
}

fn read_sample(name: &str) -> Vec<u8> {
    std::fs::read(testdata(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn veil_with(input: &[u8], opts: &VeilOptions, seed: u64) -> (Vec<u8>, veil::VeilReport) {
    veil_docx_with(input, opts, &mut SeededRandom::new(seed)).unwrap()
}

fn parts(docx: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        out.insert(name, data);
    }
    out
}

fn xml_parts(docx: &[u8]) -> BTreeMap<String, String> {
    parts(docx)
        .into_iter()
        .filter(|(n, _)| n.ends_with(".xml") || n.ends_with(".rels"))
        .map(|(n, d)| (n, String::from_utf8(d).unwrap()))
        .collect()
}

fn replace_part(docx: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, d) in parts(docx) {
        out.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(if n == name { data } else { &d }).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Remove the contents of `<w:t>`/`<w:delText>` elements, leaving the rest of
/// the XML (element names, attributes, field codes).
fn strip_run_text(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    loop {
        let next = ["<w:t>", "<w:t ", "<w:delText>", "<w:delText "]
            .iter()
            .filter_map(|tag| rest.find(tag).map(|i| (i, *tag)))
            .min();
        let Some((i, tag)) = next else {
            out.push_str(rest);
            return out;
        };
        // Keep the start tag (it may carry xml:space) and the end tag.
        let Some(gt) = rest[i..].find('>') else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..=i + gt]);
        let close = if tag.starts_with("<w:delText") {
            "</w:delText>"
        } else {
            "</w:t>"
        };
        match rest[i..].find(close) {
            Some(j) => {
                out.push_str(close);
                rest = &rest[i + j + close.len()..];
            }
            None => return out,
        }
    }
}

fn words(text: &str, family: BaseFamily) -> BTreeSet<String> {
    let cov = veil::font::coverage(family).unwrap();
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .filter(|w| w.chars().all(|c| cov.contains(&c)))
        .map(str::to_owned)
        .collect()
}

// (a) The veiled document's XML contains none of the original words.
#[test]
fn veiled_xml_contains_none_of_the_original_words() {
    for name in SAMPLES {
        let original = read_sample(name);
        let (veiled, report) = veil_with(&original, &VeilOptions::default(), 1);
        let original_xml = xml_parts(&original);
        let allowed: String = original_xml
            .values()
            .map(|x| strip_run_text(x))
            .collect::<Vec<_>>()
            .join("\n");
        let mut original_words = BTreeSet::new();
        for text in stored_text(&original).unwrap().values() {
            original_words.extend(words(text, report.base));
        }
        assert!(original_words.len() > 3, "{name}: too few words to test");
        for (part, xml) in xml_parts(&veiled) {
            for w in &original_words {
                if allowed.contains(w.as_str()) {
                    continue; // e.g. a word that is also a style name
                }
                assert!(
                    !xml.contains(w.as_str()),
                    "{name}: {part} still contains the word {w:?}"
                );
            }
        }
    }
}

// (b) + (d) Inverting the font's cmap recovers the exact original text, for
// every sample.
#[test]
fn every_sample_round_trips_through_the_cipher_font() {
    for name in SAMPLES {
        let original = read_sample(name);
        let expected = stored_text(&original).unwrap();
        for (seed, opts) in [
            (2, VeilOptions::default()),
            (
                3,
                VeilOptions {
                    zero_width_noise: true,
                    ..VeilOptions::default()
                },
            ),
            (
                4,
                VeilOptions {
                    range: SubstituteRange::Shuffle,
                    ..VeilOptions::default()
                },
            ),
        ] {
            let (veiled, _) = veil_with(&original, &opts, seed);
            let revealed = reveal_docx(&veiled).unwrap();
            assert_eq!(revealed, expected, "{name} with {opts:?}");
            let stored = stored_text(&veiled).unwrap();
            assert_ne!(stored, expected, "{name}: text unchanged");
        }
    }
}

#[test]
fn output_is_a_well_formed_package_with_embedded_fonts() {
    for name in SAMPLES {
        let (veiled, report) = veil_with(&read_sample(name), &VeilOptions::default(), 5);
        let xml = xml_parts(&veiled);
        let all = parts(&veiled);

        // Every XML part parses.
        for (part, text) in &xml {
            let mut reader = quick_xml::Reader::from_str(text);
            loop {
                match reader.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {part} is not well-formed: {e}"),
                }
            }
        }

        assert!(xml["[Content_Types].xml"].contains(r#"Extension="odttf""#));
        assert!(xml["word/settings.xml"].contains("<w:embedTrueTypeFonts/>"));
        let ft = &xml["word/fontTable.xml"];
        assert!(ft.contains(&format!(r#"w:name="{}""#, report.font_family)));
        assert!(ft.contains("<w:embedRegular "));
        let fonts: Vec<_> = all.keys().filter(|k| k.ends_with(".odttf")).collect();
        assert_eq!(fonts.len(), report.styles.len(), "{name}");
        assert!(xml["word/_rels/fontTable.xml.rels"].contains("fonts/inkveil1.odttf"));
        assert_eq!(
            inspect_docx(&veiled).unwrap(),
            VeilStatus::Veiled {
                font_family: report.font_family.clone(),
                base: report.base
            }
        );
        assert!(report.font_family.starts_with(branding::APP_NAME));
        assert!(report.characters_veiled > 0);
    }
}

#[test]
fn style_variants_follow_the_formatting_used() {
    let (_, r) = veil_with(&read_sample("basic.docx"), &VeilOptions::default(), 6);
    assert_eq!(
        r.styles,
        vec![
            Style::Regular,
            Style::Bold,
            Style::Italic,
            Style::BoldItalic
        ]
    );
    let (_, r) = veil_with(&read_sample("tables.docx"), &VeilOptions::default(), 6);
    assert_eq!(r.styles, vec![Style::Regular, Style::Bold]);
}

#[test]
fn field_codes_math_and_hyperlinks_keep_working() {
    let (veiled, r) = veil_with(
        &read_sample("headers_footers.docx"),
        &VeilOptions::default(),
        7,
    );
    let xml = xml_parts(&veiled);
    assert!(xml["word/footer1.xml"].contains("> PAGE </w:instrText>"));
    assert!(xml["word/document.xml"].contains(r#"<w:titlePg/>"#));
    assert_eq!(r.base, BaseFamily::Serif, "theme font Cambria is a serif");

    let (veiled, r) = veil_with(
        &read_sample("textbox_math.docx"),
        &VeilOptions::default(),
        7,
    );
    let doc = &xml_parts(&veiled)["word/document.xml"];
    assert!(doc.contains("<m:t>E=m</m:t>"));
    assert!(doc.contains(r#"<w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/>"#));
    assert!(doc.contains(r#"w:instr=" DATE \@ &quot;yyyy&quot; ""#));
    assert!(r.warnings.contains(&Warning::MathNotVeiled(1)));
    assert!(r.warnings.contains(&Warning::AltText(1)));

    let original = read_sample("basic.docx");
    let (veiled, r) = veil_with(&original, &VeilOptions::default(), 7);
    assert_eq!(r.base, BaseFamily::Sans);
    assert_eq!(
        xml_parts(&veiled)["word/_rels/document.xml.rels"],
        xml_parts(&original)["word/_rels/document.xml.rels"]
    );
}

#[test]
fn unsupported_characters_are_reported_and_left_alone() {
    let (veiled, r) = veil_with(&read_sample("unicode.docx"), &VeilOptions::default(), 8);
    let w = r
        .warnings
        .iter()
        .find_map(|w| match w {
            Warning::UnsupportedCharacters { sample, .. } => Some(sample.clone()),
            _ => None,
        })
        .expect("warning");
    assert!(w.contains('漢') && w.contains('😀'));
    assert!(xml_parts(&veiled)["word/document.xml"].contains("漢字"));
}

#[test]
fn metadata_is_cleared_by_default_and_kept_on_request() {
    let original = read_sample("basic.docx");
    let (veiled, r) = veil_with(&original, &VeilOptions::default(), 9);
    let xml = xml_parts(&veiled);
    for leaked in ["Zanzibar", "Marmalade", "pelican", "Synthetic sample"] {
        assert!(!xml["docProps/core.xml"].contains(leaked), "{leaked}");
        assert!(!xml["docProps/app.xml"].contains(leaked), "{leaked}");
    }
    assert!(xml["docProps/core.xml"].contains("Test Author"));
    assert_eq!(r.metadata_fields_cleared, 5);

    let keep = VeilOptions {
        strip_metadata: false,
        ..VeilOptions::default()
    };
    let (veiled, _) = veil_with(&original, &keep, 9);
    assert!(xml_parts(&veiled)["docProps/core.xml"].contains("Zanzibar"));
}

#[test]
fn notice_goes_into_existing_or_new_footers() {
    let notice = VeilOptions {
        ai_notice: true,
        ..VeilOptions::default()
    };
    // Has a default footer: the notice is appended to it.
    let (veiled, _) = veil_with(&read_sample("headers_footers.docx"), &notice, 10);
    let xml = xml_parts(&veiled);
    assert!(xml["word/footer1.xml"].contains(branding::AI_NOTICE));
    assert!(!xml.keys().any(|k| k.contains("footer-inkveil")));

    // No footer: a new one is created and referenced.
    let (veiled, _) = veil_with(&read_sample("basic.docx"), &notice, 10);
    let xml = xml_parts(&veiled);
    assert!(xml["word/footer-inkveil1.xml"].contains(branding::AI_NOTICE));
    assert!(xml["word/document.xml"].contains(r#"<w:footerReference w:type="default" r:id="#));
    assert!(xml["[Content_Types].xml"].contains("/word/footer-inkveil1.xml"));
    // The notice itself stays readable.
    let revealed = reveal_docx(&veiled).unwrap();
    assert!(revealed["word/footer-inkveil1.xml"].contains(branding::AI_NOTICE));
}

#[test]
fn font_choice_can_be_forced() {
    let opts = VeilOptions {
        font: FontChoice::Serif,
        ..VeilOptions::default()
    };
    let (veiled, r) = veil_with(&read_sample("basic.docx"), &opts, 11);
    assert_eq!(r.base, BaseFamily::Serif);
    assert!(r.font_family.contains("Serif"));
    assert_eq!(
        reveal_docx(&veiled).unwrap(),
        stored_text(&read_sample("basic.docx")).unwrap()
    );
}

#[test]
fn reveiling_keeps_old_substitutes_and_veils_new_text() {
    let original = read_sample("basic.docx");
    let (veiled, first) = veil_with(&original, &VeilOptions::default(), 12);
    let before = stored_text(&veiled).unwrap();

    // Simulate text typed in Word after veiling.
    let doc = &xml_parts(&veiled)["word/document.xml"];
    let edited = doc.replacen(
        "<w:sectPr>",
        "<w:p><w:r><w:t>Freshly typed xylophone quartz</w:t></w:r></w:p><w:sectPr>",
        1,
    );
    let edited = replace_part(&veiled, "word/document.xml", edited.as_bytes());
    assert!(stored_text(&edited).unwrap()["word/document.xml"].contains("xylophone"));

    let (reveiled, second) = veil_with(&edited, &VeilOptions::default(), 13);
    assert!(second.reveiled);
    assert_ne!(second.font_family, first.font_family);
    let after = stored_text(&reveiled).unwrap();
    assert!(!after["word/document.xml"].contains("xylophone"));
    // Previously veiled text keeps its substitutes.
    assert!(after["word/document.xml"].starts_with(before["word/document.xml"].as_str()));

    let revealed = reveal_docx(&reveiled).unwrap();
    let mut expected = stored_text(&original).unwrap();
    expected
        .get_mut("word/document.xml")
        .unwrap()
        .push_str("Freshly typed xylophone quartz\n");
    assert_eq!(revealed, expected);

    // Only one cipher font remains.
    let fonts = parts(&reveiled)
        .keys()
        .filter(|k| k.ends_with(".odttf"))
        .count();
    assert_eq!(fonts, second.styles.len());
    let ft = &xml_parts(&reveiled)["word/fontTable.xml"];
    assert_eq!(
        ft.matches(&veil::docx::embed::veil_font_prefix()).count(),
        1
    );
}

#[test]
fn shuffle_veiled_documents_cannot_be_reveiled() {
    let opts = VeilOptions {
        range: SubstituteRange::Shuffle,
        ..VeilOptions::default()
    };
    let (veiled, _) = veil_with(&read_sample("basic.docx"), &opts, 14);
    let err = veil_docx_with(&veiled, &VeilOptions::default(), &mut SeededRandom::new(15));
    assert!(matches!(err, Err(Error::Unsupported(_))));
}

#[test]
fn veil_file_never_touches_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("memo.docx");
    std::fs::copy(testdata("basic.docx"), &input).unwrap();
    let before = std::fs::read(&input).unwrap();

    let (out, _) = veil::veil_file(&input, None, &VeilOptions::default(), false).unwrap();
    assert_eq!(out, dir.path().join("memo.veiled.docx"));
    assert_eq!(std::fs::read(&input).unwrap(), before);
    assert!(inspect_docx(&std::fs::read(&out).unwrap()).is_ok());

    // Refuses to overwrite, and never writes over the input.
    assert!(matches!(
        veil::veil_file(&input, None, &VeilOptions::default(), false),
        Err(Error::OutputExists(_))
    ));
    assert!(matches!(
        veil::veil_file(&input, Some(&input), &VeilOptions::default(), true),
        Err(Error::OutputExists(_))
    ));
    assert_eq!(std::fs::read(&input).unwrap(), before);
}

#[test]
fn rejects_non_docx_input() {
    assert!(matches!(
        veil::veil_docx(b"plain text", &VeilOptions::default()),
        Err(Error::InvalidPackage(_))
    ));
}
