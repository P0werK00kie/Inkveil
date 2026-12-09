//! Read-only view of a `.docx` held in memory.
//!
//! Used to show a sealed document without writing its plaintext to disk.
//! It is a simplified model for reading, not a layout engine: headings,
//! paragraphs, list items, bold/italic/underline, tables and text-box text.
//! Images, headers, footers, footnotes and comments are not shown; deleted
//! tracked changes are left out and insertions are shown as normal text.

use std::collections::HashMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::veil::docx::package::Package;
use crate::veil::docx::xml::{self, root_prefixes, Prefixes};
use crate::veil::{self, VeilStatus};
use crate::{Error, Result};

/// A document as a list of blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// Body content in order.
    pub blocks: Vec<Block>,
    /// The cipher font family if the document is veiled. Its text is then
    /// scrambled and only readable with that embedded font.
    pub veiled_font: Option<String>,
}

/// A paragraph or a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A paragraph.
    Paragraph(Paragraph),
    /// A table: rows of cells, each cell a list of blocks.
    Table(Vec<Vec<Vec<Block>>>),
}

/// What kind of paragraph this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphKind {
    /// Body text.
    Normal,
    /// The document title.
    Title,
    /// A heading of level 1 to 9.
    Heading(u8),
    /// A bulleted or numbered list item at a nesting level (0 = top).
    ListItem(u8),
}

/// A paragraph: its kind and formatted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    /// Heading, list item or body text.
    pub kind: ParagraphKind,
    /// Text with formatting.
    pub spans: Vec<Span>,
}

/// A stretch of text with one formatting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    /// The text. Tabs and line breaks appear as `\t` and `\n`.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
}

impl Paragraph {
    /// The paragraph's text without formatting.
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

impl Document {
    /// The document as Markdown-like text, for terminals.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            write_block(&mut out, block);
            out.push('\n');
        }
        out
    }
}

fn write_block(out: &mut String, block: &Block) {
    match block {
        Block::Paragraph(p) => {
            match p.kind {
                ParagraphKind::Normal => {}
                ParagraphKind::Title => out.push_str("# "),
                ParagraphKind::Heading(n) => {
                    out.push_str(&"#".repeat(usize::from(n.clamp(1, 6))));
                    out.push(' ');
                }
                ParagraphKind::ListItem(level) => {
                    out.push_str(&"  ".repeat(usize::from(level)));
                    out.push_str("- ");
                }
            }
            for s in &p.spans {
                let mark = match (s.bold, s.italic) {
                    (true, true) => "***",
                    (true, false) => "**",
                    (false, true) => "*",
                    (false, false) => "",
                };
                let text = s.text.trim_end_matches('\n');
                let (lead, rest) = split_space(text);
                out.push_str(lead);
                out.push_str(mark);
                out.push_str(rest.trim_end());
                out.push_str(mark);
                out.push_str(&rest[rest.trim_end().len()..]);
            }
            out.push('\n');
        }
        Block::Table(rows) => {
            for row in rows {
                out.push('|');
                for cell in row {
                    let mut text = String::new();
                    for b in cell {
                        let mut t = String::new();
                        write_block(&mut t, b);
                        if !text.is_empty() && !t.trim().is_empty() {
                            text.push_str(" / ");
                        }
                        text.push_str(t.trim());
                    }
                    out.push(' ');
                    out.push_str(&text.replace('\n', " / ").replace('|', "\\|"));
                    out.push_str(" |");
                }
                out.push('\n');
            }
        }
    }
}

/// Split leading whitespace off, so emphasis markers hug the words.
fn split_space(s: &str) -> (&str, &str) {
    let rest = s.trim_start();
    (&s[..s.len() - rest.len()], rest)
}

/// Build a read-only view of a `.docx` held in memory.
pub fn view_docx(bytes: &[u8]) -> Result<Document> {
    let pkg = Package::read(bytes)?;
    let ct = pkg.content_types()?;
    let layout = veil::docx::layout(&pkg, &ct)?;
    let styles = match &layout.styles {
        Some(part) => read_styles(part, pkg.require(part)?)?,
        None => Styles::default(),
    };
    let data = pkg.require(&layout.main)?;
    let prefixes = root_prefixes(&layout.main, data)?;
    let blocks = Walker::new(&layout.main, &prefixes, &styles).run(data)?;
    let veiled_font = match veil::inspect_docx(bytes)? {
        VeilStatus::Veiled { font_family, .. } => Some(font_family),
        _ => None,
    };
    Ok(Document {
        blocks,
        veiled_font,
    })
}

#[derive(Default)]
struct Styles {
    /// styleId -> (lower-case name, basedOn, outline level).
    by_id: HashMap<String, (String, Option<String>, Option<u8>)>,
}

impl Styles {
    fn kind_of(&self, id: &str) -> Option<ParagraphKind> {
        let mut id = id.to_owned();
        for _ in 0..10 {
            let (name, based_on, outline) = self.by_id.get(&id)?;
            if name == "title" {
                return Some(ParagraphKind::Title);
            }
            if let Some(n) = name
                .strip_prefix("heading ")
                .and_then(|n| n.parse::<u8>().ok())
            {
                return Some(ParagraphKind::Heading(n.clamp(1, 9)));
            }
            if let Some(level) = outline {
                return Some(ParagraphKind::Heading(level + 1));
            }
            id = based_on.clone()?;
        }
        None
    }
}

fn read_styles(part: &str, data: &[u8]) -> Result<Styles> {
    let p = root_prefixes(part, data)?;
    let (style, name, based_on, outline, val, id) = (
        p.w("style"),
        p.w("name"),
        p.w("basedOn"),
        p.w("outlineLvl"),
        p.w("val"),
        p.w("styleId"),
    );
    let mut styles = Styles::default();
    let mut current: Option<(String, String, Option<String>, Option<u8>)> = None;
    let mut reader = Reader::from_reader(data);
    loop {
        match reader.read_event().map_err(|e| Error::xml(part, e))? {
            Event::Start(e) | Event::Empty(e) => {
                let n = e.name();
                let n = n.as_ref();
                if n == style.as_str() {
                    let sid = xml::attr(part, &e, &id)?.unwrap_or_default();
                    current = Some((sid, String::new(), None, None));
                } else if let Some(cur) = current.as_mut() {
                    let v = xml::attr(part, &e, &val)?;
                    if n == name.as_str() {
                        cur.1 = v.unwrap_or_default().to_lowercase();
                    } else if n == based_on.as_str() {
                        cur.2 = v;
                    } else if n == outline.as_str() {
                        cur.3 = v.and_then(|v| v.parse::<u8>().ok()).filter(|l| *l < 9);
                    }
                }
            }
            Event::End(e) if e.name().as_ref() == style.as_str() => {
                if let Some((sid, n, b, o)) = current.take() {
                    styles.by_id.insert(sid, (n, b, o));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(styles)
}

struct ParaBuilder {
    style_kind: Option<ParagraphKind>,
    outline: Option<u8>,
    list_level: Option<u8>,
    spans: Vec<Span>,
}

struct TableBuilder {
    rows: Vec<Vec<Vec<Block>>>,
    row: Vec<Vec<Block>>,
}

struct Names {
    p: String,
    r: String,
    t: String,
    tab: String,
    br: String,
    cr: String,
    nb_hyphen: String,
    ppr: String,
    rpr: String,
    pstyle: String,
    num_pr: String,
    ilvl: String,
    outline: String,
    b: String,
    i: String,
    u: String,
    val: String,
    tbl: String,
    tr: String,
    tc: String,
    skip: Vec<String>,
    math_t: Option<String>,
}

struct Walker<'a> {
    part: &'a str,
    names: Names,
    styles: &'a Styles,
    /// Open element names, innermost last.
    path: Vec<String>,
    skip_depth: usize,
    blocks: Vec<Vec<Block>>,
    tables: Vec<TableBuilder>,
    paras: Vec<ParaBuilder>,
    /// Paragraphs from text boxes, emitted after the paragraph holding them.
    pending: Vec<Block>,
    run: Span,
}

impl<'a> Walker<'a> {
    fn new(part: &'a str, p: &Prefixes, styles: &'a Styles) -> Self {
        let names = Names {
            p: p.w("p"),
            r: p.w("r"),
            t: p.w("t"),
            tab: p.w("tab"),
            br: p.w("br"),
            cr: p.w("cr"),
            nb_hyphen: p.w("noBreakHyphen"),
            ppr: p.w("pPr"),
            rpr: p.w("rPr"),
            pstyle: p.w("pStyle"),
            num_pr: p.w("numPr"),
            ilvl: p.w("ilvl"),
            outline: p.w("outlineLvl"),
            b: p.w("b"),
            i: p.w("i"),
            u: p.w("u"),
            val: p.w("val"),
            tbl: p.w("tbl"),
            tr: p.w("tr"),
            tc: p.w("tc"),
            // Old formatting of tracked changes, moved-away text, and
            // field codes are not shown.
            skip: vec![
                p.w("rPrChange"),
                p.w("pPrChange"),
                p.w("moveFrom"),
                p.w("instrText"),
                p.w("delText"),
            ],
            math_t: p.m("t"),
        };
        Self {
            part,
            names,
            styles,
            path: Vec::new(),
            skip_depth: 0,
            blocks: vec![Vec::new()],
            tables: Vec::new(),
            paras: Vec::new(),
            pending: Vec::new(),
            run: Span::default(),
        }
    }

    fn run(mut self, data: &[u8]) -> Result<Vec<Block>> {
        let mut reader = Reader::from_reader(data);
        loop {
            match reader.read_event().map_err(|e| Error::xml(self.part, e))? {
                Event::Start(e) => self.open(&e, false)?,
                Event::Empty(e) => self.open(&e, true)?,
                Event::End(e) => {
                    let name = e.name().as_ref().to_owned();
                    self.close(&name);
                }
                Event::Text(t) if self.skip_depth == 0 && self.in_text() => {
                    let s = t.xml10_content().into_owned();
                    self.push_text(&s);
                }
                Event::GeneralRef(r) if self.skip_depth == 0 && self.in_text() => {
                    let c = xml::resolve_reference(self.part, &r)?;
                    self.push_text(&c.to_string());
                }
                Event::CData(c) if self.skip_depth == 0 && self.in_text() => {
                    let s = c.into_inner().into_owned();
                    self.push_text(&s);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if self.blocks.len() != 1 || !self.paras.is_empty() || !self.tables.is_empty() {
            return Err(Error::xml(self.part, "unbalanced elements"));
        }
        Ok(self.blocks.pop().unwrap_or_default())
    }

    fn in_text(&self) -> bool {
        self.path
            .last()
            .is_some_and(|n| *n == self.names.t || self.names.math_t.as_deref() == Some(n.as_str()))
    }

    fn parent_is(&self, name: &str) -> bool {
        self.path.last().is_some_and(|n| n == name)
    }

    fn on(&self, e: &BytesStart<'_>) -> Result<bool> {
        Ok(match xml::attr(self.part, e, &self.names.val)? {
            Some(v) => !matches!(v.as_str(), "0" | "false" | "off" | "none"),
            None => true,
        })
    }

    fn open(&mut self, e: &BytesStart<'_>, empty: bool) -> Result<()> {
        let name = e.name().as_ref().to_owned();
        if self.skip_depth > 0 {
            if !empty {
                self.skip_depth += 1;
            }
            return Ok(());
        }
        // mc:Fallback repeats mc:Choice content (e.g. VML text boxes).
        if self.names.skip.contains(&name) || xml::local(&name) == "Fallback" {
            if !empty {
                self.skip_depth = 1;
            }
            return Ok(());
        }

        let in_ppr = self.parent_is(&self.names.ppr);
        let in_rpr = self.parent_is(&self.names.rpr)
            && self
                .path
                .iter()
                .rev()
                .nth(1)
                .is_some_and(|n| *n == self.names.r);
        let in_num_pr = self.parent_is(&self.names.num_pr);
        let in_run = self.parent_is(&self.names.r);

        if name == self.names.p {
            self.paras.push(ParaBuilder {
                style_kind: None,
                outline: None,
                list_level: None,
                spans: Vec::new(),
            });
            if empty {
                self.close_paragraph();
            }
        } else if name == self.names.r {
            self.run = Span::default();
        } else if name == self.names.tbl && !empty {
            self.tables.push(TableBuilder {
                rows: Vec::new(),
                row: Vec::new(),
            });
        } else if name == self.names.tr && !empty {
            if let Some(t) = self.tables.last_mut() {
                t.row = Vec::new();
            }
        } else if name == self.names.tc {
            self.blocks.push(Vec::new());
            if empty {
                self.close_cell();
            }
        } else if in_ppr && name == self.names.pstyle {
            let id = xml::attr(self.part, e, &self.names.val)?.unwrap_or_default();
            let kind = self.styles.kind_of(&id);
            if let Some(p) = self.paras.last_mut() {
                p.style_kind = kind;
            }
        } else if in_ppr && name == self.names.outline {
            let level = xml::attr(self.part, e, &self.names.val)?
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|l| *l < 9);
            if let Some(p) = self.paras.last_mut() {
                p.outline = level;
            }
        } else if in_ppr && name == self.names.num_pr {
            if let Some(p) = self.paras.last_mut() {
                p.list_level.get_or_insert(0);
            }
        } else if in_num_pr && name == self.names.ilvl {
            let level = xml::attr(self.part, e, &self.names.val)?
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0);
            if let Some(p) = self.paras.last_mut() {
                p.list_level = Some(level.min(8));
            }
        } else if in_rpr && name == self.names.b {
            self.run.bold = self.on(e)?;
        } else if in_rpr && name == self.names.i {
            self.run.italic = self.on(e)?;
        } else if in_rpr && name == self.names.u {
            self.run.underline = self.on(e)?;
        } else if in_run && name == self.names.tab {
            self.push_text("\t");
        } else if in_run && (name == self.names.br || name == self.names.cr) {
            self.push_text("\n");
        } else if in_run && name == self.names.nb_hyphen {
            self.push_text("-");
        }

        if !empty {
            self.path.push(name);
        }
        Ok(())
    }

    fn close(&mut self, name: &str) {
        if self.skip_depth > 0 {
            self.skip_depth -= 1;
            return;
        }
        self.path.pop();
        if name == self.names.p {
            self.close_paragraph();
        } else if name == self.names.tc {
            self.close_cell();
        } else if name == self.names.tr {
            if let Some(t) = self.tables.last_mut() {
                let row = std::mem::take(&mut t.row);
                t.rows.push(row);
            }
        } else if name == self.names.tbl {
            if let Some(t) = self.tables.pop() {
                self.push_block(Block::Table(t.rows));
            }
        }
    }

    fn close_cell(&mut self) {
        if self.blocks.len() > 1 {
            let cell = self.blocks.pop().unwrap_or_default();
            if let Some(t) = self.tables.last_mut() {
                t.row.push(cell);
            }
        }
    }

    fn close_paragraph(&mut self) {
        let Some(p) = self.paras.pop() else { return };
        let kind = match (p.style_kind, p.outline, p.list_level) {
            (Some(k @ (ParagraphKind::Title | ParagraphKind::Heading(_))), _, _) => k,
            (_, Some(level), _) => ParagraphKind::Heading(level + 1),
            (_, _, Some(level)) => ParagraphKind::ListItem(level),
            (Some(k), _, _) => k,
            _ => ParagraphKind::Normal,
        };
        let block = Block::Paragraph(Paragraph {
            kind,
            spans: p.spans,
        });
        if self.paras.is_empty() {
            self.push_block(block);
            let pending = std::mem::take(&mut self.pending);
            for b in pending {
                self.push_block(b);
            }
        } else {
            // A paragraph inside a text box inside another paragraph.
            self.pending.push(block);
        }
    }

    fn push_block(&mut self, block: Block) {
        if self.paras.is_empty() {
            if let Some(list) = self.blocks.last_mut() {
                list.push(block);
            }
        } else {
            self.pending.push(block);
        }
    }

    fn push_text(&mut self, s: &str) {
        let Some(p) = self.paras.last_mut() else {
            return;
        };
        let fmt = (self.run.bold, self.run.italic, self.run.underline);
        match p.spans.last_mut() {
            Some(last) if (last.bold, last.italic, last.underline) == fmt => last.text.push_str(s),
            _ => p.spans.push(Span {
                text: s.to_owned(),
                bold: fmt.0,
                italic: fmt.1,
                underline: fmt.2,
            }),
        }
    }
}
