//! The optional visible "not licensed for AI processing" footer notice.
//!
//! The notice is added after veiling and is left as plain text, so both
//! people and machines can read it.

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};

use super::package::{resolve_target, ContentTypes, Package};
use super::xml::{self, qualify, root_prefixes, Prefixes, R_NS, W_NS};
use crate::branding;
use crate::{Error, Result};

pub const CT_FOOTER: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";
const REL_FOOTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";

fn write_notice_paragraph(out: &mut Writer<Vec<u8>>, p: &Prefixes) -> Result<()> {
    xml::write_start(out, &p.w("p"), &[])?;
    xml::write_start(out, &p.w("pPr"), &[])?;
    xml::write_empty(out, &p.w("jc"), &[(p.w("val"), "center")])?;
    xml::write_end(out, &p.w("pPr"))?;
    xml::write_start(out, &p.w("r"), &[])?;
    xml::write_start(out, &p.w("rPr"), &[])?;
    xml::write_empty(
        out,
        &p.w("rFonts"),
        &[
            (p.w("ascii"), "Arial"),
            (p.w("hAnsi"), "Arial"),
            (p.w("eastAsia"), "Arial"),
            (p.w("cs"), "Arial"),
        ],
    )?;
    xml::write_empty(out, &p.w("sz"), &[(p.w("val"), "16")])?;
    xml::write_end(out, &p.w("rPr"))?;
    xml::write_start(out, &p.w("t"), &[])?;
    out.write_event(Event::Text(quick_xml::events::BytesText::new(
        branding::AI_NOTICE,
    )))?;
    xml::write_end(out, &p.w("t"))?;
    xml::write_end(out, &p.w("r"))?;
    xml::write_end(out, &p.w("p"))
}

/// Append the notice paragraph to the end of a footer part.
fn append_to_footer(part: &str, data: &[u8]) -> Result<Vec<u8>> {
    let p = root_prefixes(part, data)?;
    let mut reader = Reader::from_reader(data);
    let mut out = Writer::new(Vec::with_capacity(data.len() + 512));
    let mut depth = 0usize;
    loop {
        let event = reader.read_event().map_err(|e| Error::xml(part, e))?;
        match event {
            Event::Eof => break,
            Event::Start(e) => {
                depth += 1;
                out.write_event(Event::Start(e))?;
            }
            Event::Empty(e) if depth == 0 => {
                out.write_event(Event::Start(e.borrow()))?;
                write_notice_paragraph(&mut out, &p)?;
                out.write_event(Event::End(e.to_end().into_owned()))?;
            }
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    write_notice_paragraph(&mut out, &p)?;
                }
                out.write_event(Event::End(e))?;
            }
            other => out.write_event(other)?,
        }
    }
    Ok(out.into_inner())
}

/// Add the notice to every footer, and give sections without a default
/// footer a new footer that holds it.
pub fn add_notice(pkg: &mut Package, ct: &mut ContentTypes, main_part: &str) -> Result<()> {
    // Existing footers.
    let footers: Vec<String> = pkg
        .names()
        .filter(|n| ct.of(n) == Some(CT_FOOTER))
        .map(str::to_owned)
        .collect();
    for f in &footers {
        let data = pkg.require(f)?.to_vec();
        let new = append_to_footer(f, &data)?;
        pkg.set(f, new);
    }

    // Sections without a default footer.
    let main = pkg.require(main_part)?.to_vec();
    let p = root_prefixes(main_part, &main)?;
    let mut rels = pkg.rels_of(main_part)?;
    let mut n = 1;
    let (target, part) = loop {
        let target = format!("footer-inkveil{n}.xml");
        let part = resolve_target(main_part, &target);
        if pkg.get(&part).is_none() {
            break (target, part);
        }
        n += 1;
    };
    let rid = rels.add(REL_FOOTER, &target);
    let (new_main, used) = add_footer_references(main_part, &main, &p, &rid)?;
    if used {
        let mut footer = Writer::new(Vec::new());
        footer.write_event(Event::Decl(quick_xml::events::BytesDecl::new(
            "1.0",
            Some("UTF-8"),
            Some("yes"),
        )))?;
        let fp = Prefixes {
            w: "w".into(),
            r: None,
            m: None,
        };
        xml::write_start(&mut footer, "w:ftr", &[("xmlns:w".to_owned(), W_NS)])?;
        write_notice_paragraph(&mut footer, &fp)?;
        xml::write_end(&mut footer, "w:ftr")?;
        pkg.set(&part, footer.into_inner());
        ct.set_override(&part, CT_FOOTER);
        pkg.set_rels_of(main_part, &rels)?;
        pkg.set(main_part, new_main);
    }
    Ok(())
}

/// Add `<w:footerReference w:type="default" r:id=…/>` to every top-level
/// `w:sectPr` that lacks a default footer. Returns whether any was added.
fn add_footer_references(
    part: &str,
    data: &[u8],
    p: &Prefixes,
    rid: &str,
) -> Result<(Vec<u8>, bool)> {
    let sect = p.w("sectPr");
    let header_ref = p.w("headerReference");
    let footer_ref = p.w("footerReference");
    let type_attr = p.w("type");
    let (r_prefix, declare_r) = match &p.r {
        Some(r) => (r.clone(), false),
        None => ("r".to_owned(), true),
    };

    let mut reader = Reader::from_reader(data);
    let mut out = Writer::new(Vec::with_capacity(data.len() + 256));
    // (sectPr depth counter, has default footer, references done)
    let mut sect_depth = 0usize;
    let mut has_default = false;
    let mut refs_done = false;
    let mut used = false;

    let mut insert = |out: &mut Writer<Vec<u8>>| -> Result<()> {
        let mut attrs: Vec<(String, &str)> =
            vec![(p.w("type"), "default"), (qualify(&r_prefix, "id"), rid)];
        if declare_r {
            attrs.push((qualify("xmlns", &r_prefix), R_NS));
        }
        xml::write_empty(out, &footer_ref, &attrs)?;
        used = true;
        Ok(())
    };

    loop {
        let event = reader.read_event().map_err(|e| Error::xml(part, e))?;
        match event {
            Event::Eof => break,
            Event::Start(e) => {
                let name = e.name().as_ref().to_owned();
                if sect_depth == 1 && !refs_done {
                    if name == header_ref || name == footer_ref {
                        if name == footer_ref
                            && xml::attr(part, &e, &type_attr)?.as_deref() == Some("default")
                        {
                            has_default = true;
                        }
                    } else {
                        refs_done = true;
                        if !has_default {
                            insert(&mut out)?;
                        }
                    }
                }
                if name == sect {
                    sect_depth += 1;
                    if sect_depth == 1 {
                        has_default = false;
                        refs_done = false;
                    }
                } else if sect_depth > 0 {
                    sect_depth += 1;
                }
                out.write_event(Event::Start(e))?;
            }
            Event::Empty(e) => {
                let name = e.name().as_ref().to_owned();
                if name == sect && sect_depth == 0 {
                    out.write_event(Event::Start(e.borrow()))?;
                    insert(&mut out)?;
                    out.write_event(Event::End(e.to_end().into_owned()))?;
                    continue;
                }
                if sect_depth == 1 && !refs_done {
                    if name == header_ref || name == footer_ref {
                        if name == footer_ref
                            && xml::attr(part, &e, &type_attr)?.as_deref() == Some("default")
                        {
                            has_default = true;
                        }
                    } else {
                        refs_done = true;
                        if !has_default {
                            insert(&mut out)?;
                        }
                    }
                }
                out.write_event(Event::Empty(e))?;
            }
            Event::End(e) => {
                if sect_depth == 1 && e.name().as_ref() == sect.as_str() && !refs_done {
                    refs_done = true;
                    if !has_default {
                        insert(&mut out)?;
                    }
                }
                sect_depth = sect_depth.saturating_sub(1);
                out.write_event(Event::End(e))?;
            }
            other => out.write_event(other)?,
        }
    }
    Ok((out.into_inner(), used))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

    fn refs(body: &str) -> (String, bool) {
        let xml = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
        let p = root_prefixes("d", xml.as_bytes()).unwrap();
        let (out, used) = add_footer_references("d", xml.as_bytes(), &p, "rIdX").unwrap();
        (String::from_utf8(out).unwrap(), used)
    }

    #[test]
    fn adds_reference_after_existing_references() {
        let (out, used) = refs(
            r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:pgSz w:w="12240"/></w:sectPr>"#,
        );
        assert!(used);
        assert!(out.contains(r#"<w:headerReference w:type="default" r:id="rId1"/><w:footerReference w:type="default" r:id="rIdX"/><w:pgSz"#), "{out}");
    }

    #[test]
    fn keeps_sections_that_have_a_default_footer() {
        let (out, used) = refs(
            r#"<w:sectPr><w:footerReference w:type="default" r:id="rId1"/><w:pgSz w:w="12240"/></w:sectPr>"#,
        );
        assert!(!used);
        assert!(!out.contains("rIdX"));
    }

    #[test]
    fn handles_empty_and_nested_sections() {
        let (out, _) = refs(r#"<w:sectPr/>"#);
        assert!(out
            .contains(r#"<w:sectPr><w:footerReference w:type="default" r:id="rIdX"/></w:sectPr>"#));
        let (out, _) = refs(
            r#"<w:sectPr><w:pgSz/><w:sectPrChange w:id="1"><w:sectPr><w:pgSz/></w:sectPr></w:sectPrChange></w:sectPr>"#,
        );
        assert_eq!(out.matches("rIdX").count(), 1, "{out}");
    }

    #[test]
    fn appends_to_footers() {
        let xml = format!(r#"<w:ftr {W}><w:p/></w:ftr>"#);
        let out = String::from_utf8(append_to_footer("f", xml.as_bytes()).unwrap()).unwrap();
        assert!(out.contains(branding::AI_NOTICE));
        assert!(out.ends_with("</w:p></w:ftr>"));
    }
}
