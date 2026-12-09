//! Seal and the read-only viewer, end to end on the samples in `testdata/`.

// Test helpers may panic: a failure here is a test failure.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use inkveil_core::seal::secrecy::ExposeSecret;
use inkveil_core::seal::{self, edit, generate_key, Identities, SealTo, UnsealWith};
use inkveil_core::veil::{veil_docx, VeilOptions};
use inkveil_core::view::{view_docx, Block, Document, ParagraphKind, Span};
use inkveil_core::Error;

fn sample(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn paragraphs(doc: &Document) -> Vec<(ParagraphKind, String)> {
    fn walk(blocks: &[Block], out: &mut Vec<(ParagraphKind, String)>) {
        for b in blocks {
            match b {
                Block::Paragraph(p) => out.push((p.kind, p.text())),
                Block::Table(rows) => {
                    for cell in rows.iter().flatten() {
                        walk(cell, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&doc.blocks, &mut out);
    out
}

fn texts(doc: &Document) -> Vec<String> {
    paragraphs(doc).into_iter().map(|(_, t)| t).collect()
}

#[test]
fn every_sample_seals_and_unseals_byte_for_byte() {
    let key = generate_key();
    let ids =
        || UnsealWith::Identities(Identities::parse(key.identity_text().expose_secret()).unwrap());
    for name in [
        "basic.docx",
        "headers_footers.docx",
        "tables.docx",
        "notes_comments.docx",
        "textbox_math.docx",
        "unicode.docx",
    ] {
        let original = sample(name);
        let sealed = seal::seal(
            &original,
            &SealTo::Recipients(vec![key.public().clone()]),
            false,
        )
        .unwrap();
        assert!(
            !sealed.windows(4).any(|w| w == b"PK\x03\x04"),
            "{name}: zip visible in sealed file"
        );
        assert_eq!(
            seal::unseal(&sealed, &ids()).unwrap().as_slice(),
            &original[..],
            "{name}"
        );
    }
}

#[test]
fn viewer_shows_headings_lists_formatting_and_links() {
    let doc = view_docx(&sample("basic.docx")).unwrap();
    let paras = paragraphs(&doc);
    assert_eq!(
        paras[0],
        (ParagraphKind::Heading(1), "Zanzibar Orchard Memo".into())
    );
    assert!(paras.contains(&(ParagraphKind::ListItem(0), "Buy apricots".into())));
    assert!(paras.contains(&(ParagraphKind::ListItem(0), "Second numbered step".into())));
    assert!(texts(&doc).iter().any(|t| t == "Visit the harbour website"));
    assert!(texts(&doc)
        .iter()
        .any(|t| t.contains("Ampersands & angle brackets <like this>")));
    let spans: Vec<&Span> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.spans.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(spans
        .iter()
        .any(|s| s.text == "bold" && s.bold && !s.italic));
    assert!(spans
        .iter()
        .any(|s| s.text == "italic" && s.italic && !s.bold));
    assert!(spans
        .iter()
        .any(|s| s.text == "both at once" && s.bold && s.italic));
    assert_eq!(doc.veiled_font, None);
    let md = doc.to_markdown();
    assert!(md.starts_with("# Zanzibar Orchard Memo\n"), "{md}");
    assert!(md.contains("are **bold**,"), "{md}");
    assert!(md.contains("- Buy apricots"), "{md}");
}

#[test]
fn viewer_shows_tables_including_nested_ones() {
    let doc = view_docx(&sample("tables.docx")).unwrap();
    let Some(Block::Table(rows)) = doc.blocks.iter().find(|b| matches!(b, Block::Table(_))) else {
        panic!("no table");
    };
    assert_eq!(rows.len(), 3);
    let t = texts(&doc);
    for want in [
        "Mango",
        "Ripe by Thursday",
        "Nested kiwi",
        "Nested fig",
        "Text after the table.",
    ] {
        assert!(t.iter().any(|x| x == want), "missing {want}: {t:?}");
    }
    let md = doc.to_markdown();
    assert!(
        md.contains("| **Fruit** | **Quantity** | **Notes** |"),
        "{md}"
    );
}

#[test]
fn viewer_hides_deletions_and_shows_text_boxes_once() {
    let doc = view_docx(&sample("notes_comments.docx")).unwrap();
    let all = texts(&doc).join("\n");
    assert!(all.contains("inserted heron sighting"), "{all}");
    assert!(!all.contains("stork"), "{all}");

    let doc = view_docx(&sample("textbox_math.docx")).unwrap();
    let all = texts(&doc).join("\n");
    assert_eq!(
        all.matches("Text inside a floating box about comets.")
            .count(),
        1,
        "{all}"
    );
    assert!(
        all.contains("Body text next to the box mentions nebulae."),
        "{all}"
    );
    assert!(!all.contains("DATE"), "field codes leaked: {all}");
}

#[test]
fn viewer_keeps_unicode() {
    let doc = view_docx(&sample("unicode.docx")).unwrap();
    let all = texts(&doc).join("\n");
    for want in ["Café", "Καλημέρα", "Привет", "漢字", "Tab\tseparated"] {
        assert!(all.contains(want), "missing {want}: {all}");
    }
}

#[test]
fn viewer_flags_veiled_documents() {
    let (veiled, report) = veil_docx(&sample("basic.docx"), &VeilOptions::default()).unwrap();
    let doc = view_docx(&veiled).unwrap();
    assert_eq!(
        doc.veiled_font.as_deref(),
        Some(report.font_family.as_str())
    );
    assert!(!texts(&doc).join(" ").contains("Zanzibar"));
}

#[test]
fn sealed_document_can_be_viewed_in_memory() {
    let key = generate_key();
    let sealed = seal::seal(
        &sample("basic.docx"),
        &SealTo::Recipients(vec![key.public().clone()]),
        true,
    )
    .unwrap();
    let ids = Identities::parse(key.identity_text().expose_secret()).unwrap();
    let plaintext = seal::unseal(&sealed, &UnsealWith::Identities(ids)).unwrap();
    let doc = view_docx(&plaintext).unwrap();
    assert_eq!(paragraphs(&doc)[0].1, "Zanzibar Orchard Memo");
}

#[test]
fn files_seal_to_disk_and_edit_sessions_reseal() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("memo.docx");
    std::fs::write(&input, sample("basic.docx")).unwrap();
    let sealed_path = seal::default_sealed_path(&input);
    let key = generate_key();
    let to = || SealTo::Recipients(vec![key.public().clone()]);
    let with =
        || UnsealWith::Identities(Identities::parse(key.identity_text().expose_secret()).unwrap());

    seal::seal_file(&input, &sealed_path, &to(), false, false).unwrap();
    assert!(matches!(
        seal::seal_file(&input, &sealed_path, &to(), false, false),
        Err(Error::OutputExists(_))
    ));
    assert_eq!(
        std::fs::read(&input).unwrap(),
        sample("basic.docx"),
        "input modified"
    );

    // Edit: replace the document with another sample, as if edited in Word.
    let session = edit::open_for_edit(&sealed_path, &with()).unwrap();
    assert_eq!(session.path().file_name().unwrap(), "memo.docx");
    std::fs::write(session.path(), sample("tables.docx")).unwrap();
    assert_eq!(session.finish(&to()).unwrap(), edit::EditOutcome::Resealed);
    session.close();

    let out = dir.path().join("memo.unsealed.docx");
    seal::unseal_file(&sealed_path, &out, &with(), false).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), sample("tables.docx"));
}
