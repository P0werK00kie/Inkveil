//! Streaming pass over a WordprocessingML part.
//!
//! In collect mode it records the characters in run text (`w:t`,
//! `w:delText`) and other facts about the part. In rewrite mode it replaces
//! those characters with their substitutes and points every run-property
//! block (`w:rPr`) at the cipher font.
//!
//! Untouched on purpose: field codes (`w:instrText`), Office Math (`m:oMath`),
//! attributes (hyperlink targets live in relationships, not here), symbols
//! (`w:sym`) and everything that is not run text.

use std::collections::BTreeMap;

use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use super::xml::{self, Prefixes};
use crate::veil::mapping::CipherMap;
use crate::veil::rng::{RandomSource, SeededRandom};
use crate::{Error, Result};

/// The zero-width character used for optional noise (WORD JOINER: invisible
/// and, unlike U+200B, not a line-break opportunity).
pub const NOISE_CHAR: char = '\u{2060}';

/// Facts gathered in collect mode.
#[derive(Debug, Default, Clone)]
pub struct Collected {
    /// Every character in run text, with counts.
    pub chars: BTreeMap<char, usize>,
    /// Some run properties turn bold on.
    pub bold: bool,
    /// Some run properties turn italic on.
    pub italic: bool,
    /// Office Math blocks (left unveiled).
    pub math: usize,
    /// Drawings with alt text (`descr`/`title`), left as is.
    pub alt_text: usize,
    /// Content controls bound to custom XML data.
    pub data_bound: usize,
    /// Table-of-contents fields.
    pub toc_fields: usize,
    /// For each field in document order (by where it begins): is it a
    /// computed field (see [`COMPUTED_FIELDS`])?
    pub computed_fields: Vec<bool>,
}

/// Noise settings for rewrite mode. Placement only needs to look random,
/// so a fast generator seeded from the OS source is enough.
pub struct Noise {
    /// Random source for noise placement.
    pub rng: SeededRandom,
    /// Insert a noise character after roughly one in `one_in` veiled characters.
    pub one_in: u32,
}

enum Mode<'a> {
    Collect(Collected),
    /// Run text with, per character, whether it sits in a computed field.
    Extract(Vec<(char, bool)>),
    Rewrite {
        out: Writer<Vec<u8>>,
        map: &'a CipherMap,
        font: &'a str,
        field_font: &'a str,
        noise: Option<Noise>,
        veiled: usize,
    },
}

struct RprState {
    /// rFonts has not been written into this rPr yet.
    pending: bool,
    /// Depth of open child elements inside this rPr.
    child_depth: usize,
}

struct Names {
    r: String,
    rpr: String,
    rfonts: String,
    t: String,
    del_text: String,
    instr_text: String,
    before_rfonts: [String; 5],
    bold: [String; 2],
    italic: [String; 2],
    val: String,
    data_binding: String,
    fld_simple: String,
    instr: String,
    fld_char: String,
    fld_char_type: String,
    math: Vec<String>,
    font_attrs: [String; 4],
}

impl Names {
    fn new(p: &Prefixes) -> Self {
        Self {
            r: p.w("r"),
            rpr: p.w("rPr"),
            rfonts: p.w("rFonts"),
            t: p.w("t"),
            del_text: p.w("delText"),
            instr_text: p.w("instrText"),
            before_rfonts: [
                p.w("rStyle"),
                p.w("ins"),
                p.w("del"),
                p.w("moveFrom"),
                p.w("moveTo"),
            ],
            bold: [p.w("b"), p.w("bCs")],
            italic: [p.w("i"), p.w("iCs")],
            val: p.w("val"),
            data_binding: p.w("dataBinding"),
            fld_simple: p.w("fldSimple"),
            instr: p.w("instr"),
            fld_char: p.w("fldChar"),
            fld_char_type: p.w("fldCharType"),
            math: ["oMath", "oMathPara"]
                .iter()
                .filter_map(|l| p.m(l))
                .collect(),
            font_attrs: [p.w("ascii"), p.w("hAnsi"), p.w("eastAsia"), p.w("cs")],
        }
    }
}

struct Walker<'a> {
    part: &'a str,
    names: Names,
    mode: Mode<'a>,
    math_depth: usize,
    skip_depth: usize,
    in_text: bool,
    in_instr: bool,
    fields: Vec<Field>,
    /// Fields seen so far, to index `known_fields`.
    field_count: usize,
    /// Rewrite mode: which fields are computed, from the collect pass.
    known_fields: Vec<bool>,
    runs: Vec<bool>,
    rprs: Vec<RprState>,
}

/// An open field: complex (`w:fldChar` begin … end) or simple (`w:fldSimple`).
struct Field {
    simple: bool,
    /// Index in document order.
    index: usize,
    instr: String,
    /// Known in rewrite mode from the collect pass.
    computed: bool,
}

/// Fields whose result Word computes from page layout, dates or counters,
/// never from document text. Runs inside them keep their text and use the
/// document's original font, so Word can redraw the result (the cipher
/// font has no real digits or letters). Word formats a recomputed result
/// like the field code, which is why the whole field is affected.
const COMPUTED_FIELDS: &[&str] = &[
    "PAGE",
    "NUMPAGES",
    "SECTIONPAGES",
    "SECTION",
    "PAGEREF",
    "SEQ",
    "DATE",
    "TIME",
    "PRINTDATE",
    "SAVEDATE",
    "CREATEDATE",
    "EDITTIME",
    "NUMWORDS",
    "NUMCHARS",
    "REVNUM",
    "LISTNUM",
    "AUTONUM",
    "AUTONUMLGL",
    "AUTONUMOUT",
];

fn is_computed_field(instr: &str) -> bool {
    let first = instr.split_whitespace().next().unwrap_or("");
    COMPUTED_FIELDS
        .iter()
        .any(|f| f.eq_ignore_ascii_case(first))
}

/// Collect characters and facts from a part.
pub fn collect(part: &str, xml: &[u8], prefixes: &Prefixes) -> Result<Collected> {
    let mut w = Walker::new(part, prefixes, Mode::Collect(Collected::default()));
    w.run(xml)?;
    match w.mode {
        Mode::Collect(c) => Ok(c),
        _ => Err(Error::Internal("walker mode changed")),
    }
}

/// Run text of a part, one `w:t`/`w:delText` per line, with each character
/// flagged `true` if it is inside a computed field (and so never veiled).
pub fn extract_marked(part: &str, xml: &[u8], prefixes: &Prefixes) -> Result<Vec<(char, bool)>> {
    let known_fields = collect(part, xml, prefixes)?.computed_fields;
    let mut w = Walker::new(part, prefixes, Mode::Extract(Vec::new()));
    w.known_fields = known_fields;
    w.run(xml)?;
    match w.mode {
        Mode::Extract(v) => Ok(v),
        _ => Err(Error::Internal("walker mode changed")),
    }
}

/// Rewrite a part: substitute run text and set every rPr's fonts to `font`.
/// Runs inside computed fields (page numbers, dates) get `field_font` and
/// keep their text. Returns the new XML and the number of characters
/// substituted.
pub fn rewrite(
    part: &str,
    xml: &[u8],
    prefixes: &Prefixes,
    map: &CipherMap,
    font: &str,
    field_font: &str,
    noise: Option<Noise>,
) -> Result<(Vec<u8>, usize)> {
    let known_fields = collect(part, xml, prefixes)?.computed_fields;
    let mode = Mode::Rewrite {
        out: Writer::new(Vec::with_capacity(xml.len() + xml.len() / 4)),
        map,
        font,
        field_font,
        noise,
        veiled: 0,
    };
    let mut w = Walker::new(part, prefixes, mode);
    w.known_fields = known_fields;
    w.run(xml)?;
    match w.mode {
        Mode::Rewrite { out, veiled, .. } => Ok((out.into_inner(), veiled)),
        _ => Err(Error::Internal("walker mode changed")),
    }
}

/// The concatenated run text of a part, one line per `w:t` or `w:delText`. Used by tests and inspection.
pub fn extract_text(part: &str, xml: &[u8], prefixes: &Prefixes) -> Result<String> {
    let names = [prefixes.w("t"), prefixes.w("delText")];
    let is_text = |n: &str| names.iter().any(|t| t == n);
    let mut reader = Reader::from_reader(xml);
    let mut out = String::new();
    let mut in_t = false;
    loop {
        match reader.read_event().map_err(|e| Error::xml(part, e))? {
            Event::Start(e) if is_text(e.name().as_ref()) => in_t = true,
            Event::End(e) if is_text(e.name().as_ref()) => {
                in_t = false;
                out.push('\n');
            }
            Event::Text(e) if in_t => out.push_str(&e.xml10_content()),
            Event::GeneralRef(r) if in_t => out.push(xml::resolve_reference(part, &r)?),
            Event::CData(c) if in_t => out.push_str(&c.into_inner()),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn is_false(v: &str) -> bool {
    matches!(v, "0" | "false" | "off")
}

impl<'a> Walker<'a> {
    fn new(part: &'a str, prefixes: &Prefixes, mode: Mode<'a>) -> Self {
        Self {
            part,
            names: Names::new(prefixes),
            mode,
            math_depth: 0,
            skip_depth: 0,
            in_text: false,
            in_instr: false,
            fields: Vec::new(),
            field_count: 0,
            known_fields: Vec::new(),
            runs: Vec::new(),
            rprs: Vec::new(),
        }
    }

    fn run(&mut self, xml: &[u8]) -> Result<()> {
        let mut reader = Reader::from_reader(xml);
        loop {
            let event = reader.read_event().map_err(|e| Error::xml(self.part, e))?;
            match event {
                Event::Start(e) => self.open(e, false)?,
                Event::Empty(e) => self.open(e, true)?,
                Event::End(e) => self.close(e)?,
                Event::Text(t) => {
                    if self.skip_depth > 0 {
                        continue;
                    }
                    if self.in_text && self.math_depth == 0 {
                        let s = t.xml10_content().into_owned();
                        self.text(&s)?;
                    } else {
                        if self.in_instr {
                            if let Some(f) = self.fields.iter_mut().rev().find(|f| !f.simple) {
                                f.instr.push_str(&t.xml10_content());
                            }
                        }
                        self.write(Event::Text(t))?;
                    }
                }
                Event::GeneralRef(r) => {
                    if self.skip_depth > 0 {
                        continue;
                    }
                    if self.in_text && self.math_depth == 0 {
                        let c = xml::resolve_reference(self.part, &r)?;
                        self.text(&c.to_string())?;
                    } else {
                        self.write(Event::GeneralRef(r))?;
                    }
                }
                Event::CData(c) => {
                    if self.skip_depth > 0 {
                        continue;
                    }
                    if self.in_text && self.math_depth == 0 {
                        let s = c.into_inner().into_owned();
                        self.text(&s)?;
                    } else {
                        self.write(Event::CData(c))?;
                    }
                }
                Event::Eof => break,
                other => {
                    if self.skip_depth == 0 {
                        self.write(other)?;
                    }
                }
            }
        }
        if !self.runs.is_empty() || !self.rprs.is_empty() || self.math_depth != 0 {
            return Err(Error::xml(self.part, "unbalanced elements"));
        }
        Ok(())
    }

    fn write(&mut self, event: Event<'_>) -> Result<()> {
        if let Mode::Rewrite { out, .. } = &mut self.mode {
            out.write_event(event)?;
        }
        Ok(())
    }

    fn write_rfonts(&mut self) -> Result<()> {
        let plain = self.plain();
        if let Mode::Rewrite {
            out,
            font,
            field_font,
            ..
        } = &mut self.mode
        {
            let font = if plain { *field_font } else { *font };
            let attrs: Vec<(String, &str)> = self
                .names
                .font_attrs
                .iter()
                .map(|k| (k.clone(), font))
                .collect();
            xml::write_empty(out, &self.names.rfonts, &attrs)?;
        }
        Ok(())
    }

    fn write_rpr_block(&mut self) -> Result<()> {
        if let Mode::Rewrite { out, .. } = &mut self.mode {
            xml::write_start(out, &self.names.rpr, &[])?;
        }
        self.write_rfonts()?;
        if let Mode::Rewrite { out, .. } = &mut self.mode {
            xml::write_end(out, &self.names.rpr)?;
        }
        Ok(())
    }

    /// Inside a computed field: keep text, use the field font.
    fn plain(&self) -> bool {
        self.fields.iter().any(|f| f.computed)
    }

    /// Start tracking a field; returns its index in document order.
    fn open_field(&mut self, simple: bool, instr: String) -> usize {
        let index = self.field_count;
        self.field_count += 1;
        let computed = match &mut self.mode {
            Mode::Collect(c) => {
                let computed = simple && is_computed_field(&instr);
                c.computed_fields.push(computed);
                computed
            }
            _ => self.known_fields.get(index).copied().unwrap_or(false),
        };
        self.fields.push(Field {
            simple,
            index,
            instr,
            computed,
        });
        index
    }

    /// Collect mode: the field code of a complex field is complete.
    fn field_code_done(&mut self) {
        let Mode::Collect(c) = &mut self.mode else {
            return;
        };
        let Some(f) = self.fields.iter_mut().rev().find(|f| !f.simple) else {
            return;
        };
        f.computed = is_computed_field(&f.instr);
        if let Some(slot) = c.computed_fields.get_mut(f.index) {
            *slot = f.computed;
        }
    }

    fn field_event(&mut self, e: &BytesStart<'_>, name: &str, empty: bool) -> Result<()> {
        if name == self.names.fld_char {
            let kind = xml::attr(self.part, e, &self.names.fld_char_type)?.unwrap_or_default();
            match kind.as_str() {
                "begin" => {
                    self.open_field(false, String::new());
                }
                "separate" => {
                    self.field_code_done();
                    let toc = self
                        .fields
                        .iter()
                        .rev()
                        .find(|f| !f.simple)
                        .is_some_and(|f| f.instr.trim_start().starts_with("TOC"));
                    if let (true, Mode::Collect(c)) = (toc, &mut self.mode) {
                        c.toc_fields += 1;
                    }
                }
                "end" => {
                    self.field_code_done();
                    if let Some(i) = self.fields.iter().rposition(|f| !f.simple) {
                        self.fields.remove(i);
                    }
                }
                _ => {}
            }
        } else if name == self.names.fld_simple && !empty {
            let instr = xml::attr(self.part, e, &self.names.instr)?.unwrap_or_default();
            self.open_field(true, instr);
        }
        Ok(())
    }

    fn is_math(&self, name: &str) -> bool {
        self.names.math.iter().any(|m| m == name)
    }

    fn note_facts(&mut self, e: &BytesStart<'_>, name: &str) -> Result<()> {
        let Mode::Collect(c) = &mut self.mode else {
            return Ok(());
        };
        if !self.rprs.is_empty() {
            let bold = self.names.bold.iter().any(|n| n == name);
            let italic = self.names.italic.iter().any(|n| n == name);
            if bold || italic {
                let on = match xml::attr(self.part, e, &self.names.val)? {
                    Some(v) => !is_false(&v),
                    None => true,
                };
                if on {
                    c.bold |= bold;
                    c.italic |= italic;
                }
            }
        }
        if xml::local(name) == "docPr" {
            let descr = xml::attr(self.part, e, "descr")?.unwrap_or_default();
            let title = xml::attr(self.part, e, "title")?.unwrap_or_default();
            if !descr.trim().is_empty() || !title.trim().is_empty() {
                c.alt_text += 1;
            }
        }
        if name == self.names.data_binding {
            c.data_bound += 1;
        }
        if name == self.names.fld_simple {
            if let Some(instr) = xml::attr(self.part, e, &self.names.instr)? {
                if instr.trim_start().starts_with("TOC") {
                    c.toc_fields += 1;
                }
            }
        }
        Ok(())
    }

    fn open(&mut self, e: BytesStart<'_>, empty: bool) -> Result<()> {
        let name = e.name().as_ref().to_owned();

        if self.skip_depth > 0 {
            if !empty {
                self.skip_depth += 1;
            }
            return Ok(());
        }

        if self.math_depth > 0 {
            if !empty && self.is_math(&name) {
                self.math_depth += 1;
            }
            return self.write(if empty {
                Event::Empty(e)
            } else {
                Event::Start(e)
            });
        }
        if self.is_math(&name) {
            if let Mode::Collect(c) = &mut self.mode {
                c.math += 1;
            }
            if !empty {
                self.math_depth = 1;
            }
            return self.write(if empty {
                Event::Empty(e)
            } else {
                Event::Start(e)
            });
        }

        self.note_facts(&e, &name)?;
        // A run's first child: make sure the run has an rPr.
        if let Some(awaiting) = self.runs.last_mut() {
            if *awaiting {
                *awaiting = false;
                if name != self.names.rpr {
                    self.write_rpr_block()?;
                }
            }
        }

        if name == self.names.rpr {
            if empty {
                self.write(Event::Start(e.borrow()))?;
                self.write_rfonts()?;
                return self.write(Event::End(e.to_end().into_owned()));
            }
            self.rprs.push(RprState {
                pending: true,
                child_depth: 0,
            });
            return self.write(Event::Start(e));
        }

        // Direct children of an rPr: put rFonts in its schema position,
        // replacing any existing rFonts (including theme font attributes).
        let mut emit_rfonts = false;
        if let Some(top) = self.rprs.last_mut() {
            if top.child_depth == 0 {
                if name == self.names.rfonts {
                    let write_ours = top.pending;
                    top.pending = false;
                    if !empty {
                        self.skip_depth = 1;
                    }
                    if write_ours {
                        self.write_rfonts()?;
                    }
                    return Ok(());
                }
                if top.pending && !self.names.before_rfonts.contains(&name) {
                    top.pending = false;
                    emit_rfonts = true;
                }
            }
            if !empty {
                top.child_depth += 1;
            }
        }
        if emit_rfonts {
            self.write_rfonts()?;
        }

        self.field_event(&e, &name, empty)?;
        if !empty {
            if name == self.names.r {
                self.runs.push(true);
            } else if name == self.names.t || name == self.names.del_text {
                self.in_text = true;
            } else if name == self.names.instr_text {
                self.in_instr = true;
            }
        }
        self.write(if empty {
            Event::Empty(e)
        } else {
            Event::Start(e)
        })
    }

    fn close(&mut self, e: BytesEnd<'_>) -> Result<()> {
        let name = e.name().as_ref().to_owned();
        if self.skip_depth > 0 {
            self.skip_depth -= 1;
            return Ok(());
        }
        if self.math_depth > 0 {
            if self.is_math(&name) {
                self.math_depth -= 1;
            }
            return self.write(Event::End(e));
        }
        if let Some(top) = self.rprs.last_mut() {
            if top.child_depth == 0 && name == self.names.rpr {
                let pending = top.pending;
                self.rprs.pop();
                if pending {
                    self.write_rfonts()?;
                }
                return self.write(Event::End(e));
            }
            top.child_depth = top.child_depth.saturating_sub(1);
        }
        if name == self.names.r {
            self.runs.pop();
        } else if name == self.names.t || name == self.names.del_text {
            self.in_text = false;
            if let Mode::Extract(v) = &mut self.mode {
                v.push(('\n', true));
            }
        } else if name == self.names.instr_text {
            self.in_instr = false;
        } else if name == self.names.fld_simple {
            if let Some(i) = self.fields.iter().rposition(|f| f.simple) {
                self.fields.remove(i);
            }
        }
        self.write(Event::End(e))
    }

    fn text(&mut self, s: &str) -> Result<()> {
        let plain = self.plain();
        if let Mode::Extract(v) = &mut self.mode {
            v.extend(s.chars().map(|c| (c, plain)));
            return Ok(());
        }
        if plain {
            return match &mut self.mode {
                Mode::Collect(_) | Mode::Extract(_) => Ok(()),
                Mode::Rewrite { out, .. } => {
                    out.write_event(Event::Text(BytesText::new(s)))?;
                    Ok(())
                }
            };
        }
        match &mut self.mode {
            Mode::Extract(_) => Ok(()),
            Mode::Collect(c) => {
                for ch in s.chars() {
                    *c.chars.entry(ch).or_insert(0) += 1;
                }
                Ok(())
            }
            Mode::Rewrite {
                out,
                map,
                noise,
                veiled,
                ..
            } => {
                let mut mapped = String::with_capacity(s.len() * 2);
                for ch in s.chars() {
                    match map.get(ch) {
                        Some(sub) => {
                            mapped.push(sub);
                            *veiled += 1;
                            if let Some(n) = noise.as_mut() {
                                if n.rng.below(n.one_in)? == 0 {
                                    mapped.push(NOISE_CHAR);
                                }
                            }
                        }
                        None => mapped.push(ch),
                    }
                }
                out.write_event(Event::Text(BytesText::new(&mapped)))?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::veil::docx::xml::root_prefixes;
    use crate::veil::rng::SeededRandom;
    use std::collections::BTreeSet;

    const HEAD: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>"#;
    const TAIL: &str = "</w:body></w:document>";

    fn doc(body: &str) -> Vec<u8> {
        format!("{HEAD}{body}{TAIL}").into_bytes()
    }

    fn map_for(s: &str) -> CipherMap {
        let set: BTreeSet<char> = s
            .chars()
            .filter(|c| crate::veil::mapping::is_veilable(*c))
            .collect();
        CipherMap::build(&set, Default::default(), None, &mut SeededRandom::new(1)).unwrap()
    }

    fn rewrite_body(body: &str, map: &CipherMap) -> String {
        let xml = doc(body);
        let p = root_prefixes("d", &xml).unwrap();
        let (out, _) = rewrite("d", &xml, &p, map, "F", "G", None).unwrap();
        String::from_utf8(out).unwrap()
    }

    const RF: &str = r#"<w:rFonts w:ascii="F" w:hAnsi="F" w:eastAsia="F" w:cs="F"/>"#;

    #[test]
    fn collects_run_text_and_formatting() {
        let xml = doc(
            r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Hi &amp; bye</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:rPr><w:i w:val="0"/></w:rPr><w:instrText>TOC \o</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></w:p>"#,
        );
        let p = root_prefixes("d", &xml).unwrap();
        let c = collect("d", &xml, &p).unwrap();
        let chars: String = c.chars.keys().collect();
        assert_eq!(chars, " &Hbeiy");
        assert!(c.bold);
        assert!(!c.italic);
        assert_eq!(c.math, 1);
        assert_eq!(c.toc_fields, 1);
    }

    #[test]
    fn rewrites_text_and_inserts_rfonts() {
        let map = map_for("Hello");
        let out = rewrite_body(r#"<w:p><w:r><w:t>Hello</w:t></w:r></w:p>"#, &map);
        let sub: String = "Hello".chars().map(|c| map.get(c).unwrap()).collect();
        assert_eq!(
            out,
            format!("{HEAD}<w:p><w:r><w:rPr>{RF}</w:rPr><w:t>{sub}</w:t></w:r></w:p>{TAIL}")
        );
    }

    #[test]
    fn replaces_existing_rfonts_after_rstyle() {
        let map = map_for("a");
        let out = rewrite_body(
            r#"<w:p><w:r><w:rPr><w:rStyle w:val="S"/><w:rFonts w:asciiTheme="minorHAnsi" w:ascii="Calibri"/><w:b/></w:rPr><w:t>a</w:t></w:r></w:p>"#,
            &map,
        );
        assert!(
            out.contains(&format!(r#"<w:rStyle w:val="S"/>{RF}<w:b/>"#)),
            "{out}"
        );
        assert!(!out.contains("Calibri"));
        assert!(!out.contains("asciiTheme"));
    }

    #[test]
    fn handles_empty_rpr_and_paragraph_marks() {
        let map = map_for("a");
        let out = rewrite_body(
            r#"<w:p><w:pPr><w:rPr><w:ins w:id="1" w:author="x" w:date="2020-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:rPr/><w:t>a</w:t></w:r></w:p>"#,
            &map,
        );
        assert!(
            out.contains(&format!(
                r#"w:date="2020-01-01T00:00:00Z"/>{RF}</w:rPr></w:pPr>"#
            )),
            "{out}"
        );
        assert!(out.contains(&format!("<w:rPr>{RF}</w:rPr><w:t>")), "{out}");
    }

    #[test]
    fn leaves_field_codes_and_math_alone() {
        let map = map_for("PAGEx1");
        let body = r#"<w:p><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><m:oMath><m:r><w:rPr><w:rFonts w:ascii="Cambria Math"/></w:rPr><m:t>x</m:t></m:r></m:oMath></w:p>"#;
        let out = rewrite_body(body, &map);
        assert!(out.contains(" PAGE </w:instrText>"));
        assert!(out.contains(r#"<w:rFonts w:ascii="Cambria Math"/>"#));
        assert!(out.contains("<m:t>x</m:t>"));
    }

    #[test]
    fn veils_deleted_text_and_text_boxes() {
        let map = map_for("ab");
        let body = r#"<w:p><w:del w:id="1" w:author="x"><w:r><w:delText>a</w:delText></w:r></w:del><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>b</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:p>"#;
        let out = rewrite_body(body, &map);
        assert!(!out.contains(">a<"));
        assert!(!out.contains(">b<"));
        assert_eq!(out.matches("<w:rPr>").count(), 3, "{out}");
    }

    #[test]
    fn computed_field_results_keep_their_font_and_text() {
        let map = map_for("Page12xyz");
        let body = r#"<w:p><w:r><w:t>Page</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:rFonts w:ascii="Arial"/></w:rPr><w:t>12</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>2</w:t></w:r></w:fldSimple><w:fldSimple w:instr=" TITLE "><w:r><w:t>xyz</w:t></w:r></w:fldSimple></w:p>"#;
        let out = rewrite_body(body, &map);
        const RG: &str = r#"<w:rFonts w:ascii="G" w:hAnsi="G" w:eastAsia="G" w:cs="G"/>"#;
        // Field code, result and end of a computed field use the field font.
        assert!(
            out.contains(&format!(
                r#"<w:rPr>{RG}</w:rPr><w:instrText xml:space="preserve"> PAGE </w:instrText>"#
            )),
            "{out}"
        );
        assert!(
            out.contains(&format!(r#"<w:rPr>{RG}</w:rPr><w:t>12</w:t>"#)),
            "{out}"
        );
        assert!(
            out.contains(&format!(
                r#"<w:rPr>{RG}</w:rPr><w:fldChar w:fldCharType="end"/>"#
            )),
            "{out}"
        );
        assert!(
            out.contains(&format!(
                r#"<w:fldSimple w:instr=" NUMPAGES "><w:r><w:rPr>{RG}</w:rPr><w:t>2</w:t></w:r>"#
            )),
            "{out}"
        );
        assert!(!out.contains("Arial"));
        // Content fields (TITLE) and ordinary text are still veiled.
        assert!(!out.contains(">xyz<"));
        assert!(!out.contains(">Page<"));
        assert!(is_computed_field(" page \\* MERGEFORMAT"));
        assert!(!is_computed_field(" TOC \\o"));
    }

    #[test]
    fn noise_inserts_word_joiners() {
        let map = map_for("aaaaaaaaaa");
        let xml = doc(
            r#"<w:p><w:r><w:t>aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa</w:t></w:r></w:p>"#,
        );
        let p = root_prefixes("d", &xml).unwrap();
        let noise = Noise {
            rng: SeededRandom::new(5),
            one_in: 3,
        };
        let (out, n) = rewrite("d", &xml, &p, &map, "F", "G", Some(noise)).unwrap();
        assert_eq!(n, 68);
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains(NOISE_CHAR));
    }

    #[test]
    fn escapes_rewritten_text() {
        let map = map_for("x");
        let out = rewrite_body(r#"<w:p><w:r><w:t>x &lt; &amp;</w:t></w:r></w:p>"#, &map);
        assert!(out.contains("&lt;"));
        assert!(out.contains("&amp;"));
    }
}
