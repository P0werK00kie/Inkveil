//! Veil: cipher-font "AI friction" for documents.
//!
//! A veiled document still opens and looks right in desktop Word, but the
//! characters stored in it are substitutes. An embedded, per-document font
//! draws each substitute as the original letter. Text extraction (copy and
//! paste, indexers, AI assistants) sees gibberish; OCR and anyone who reverses
//! the embedded font do not. This is friction, not encryption.
//!
//! Only `.docx` is supported for now. The font and mapping code is
//! format-agnostic so other formats can be added as sibling modules.

pub mod docx;
pub mod font;
pub mod mapping;
pub mod odttf;
pub mod rng;

use std::fmt;
use std::path::{Path, PathBuf};

pub use font::{BaseFamily, Style};
pub use mapping::SubstituteRange;
use rng::{OsRandom, RandomSource};

use crate::{branding, Error, Result};

/// Which bundled font family the veiled document uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontChoice {
    /// Noto Serif if the document's body font looks like a serif, else Noto Sans.
    #[default]
    Auto,
    /// Noto Sans.
    Sans,
    /// Noto Serif.
    Serif,
}

/// Options for veiling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VeilOptions {
    /// Bundled font family to re-font the document with.
    pub font: FontChoice,
    /// Where substitute codepoints come from.
    pub range: SubstituteRange,
    /// Sprinkle invisible zero-width characters (U+2060) through the text.
    pub zero_width_noise: bool,
    /// Add a visible "not licensed for AI processing" notice to the footer.
    pub ai_notice: bool,
    /// Clear title, subject, keywords, description and the thumbnail.
    pub strip_metadata: bool,
}

impl Default for VeilOptions {
    fn default() -> Self {
        Self {
            font: FontChoice::Auto,
            range: SubstituteRange::default(),
            zero_width_noise: false,
            ai_notice: false,
            strip_metadata: true,
        }
    }
}

/// Something the user should know about the veiled document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Warning {
    /// The document has no text to veil.
    NoText,
    /// Characters the bundled font cannot draw were left as they are.
    UnsupportedCharacters {
        /// Number of distinct characters.
        count: usize,
        /// Up to 20 of them.
        sample: String,
    },
    /// Equations were left unveiled.
    MathNotVeiled(usize),
    /// Pictures or shapes have alt text, which was left as is.
    AltText(usize),
    /// Content controls are bound to custom XML data that holds plain text.
    DataBoundControls(usize),
    /// Updating the table of contents in Word mixes in unveiled text.
    TableOfContents,
    /// Images are not veiled.
    Images(usize),
    /// Charts or SmartArt diagrams are not veiled.
    ChartsOrDiagrams(usize),
    /// Embedded objects (spreadsheets, other documents) are not veiled.
    EmbeddedObjects(usize),
    /// The building-blocks (glossary) part is not veiled.
    GlossaryNotVeiled,
    /// Custom document properties were left as they are.
    CustomProperties,
    /// Comments are veiled, but Word's comments pane ignores embedded fonts
    /// and shows them as boxes.
    CommentsPane,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::NoText => write!(f, "The document has no text to veil."),
            Warning::UnsupportedCharacters { count, sample } => write!(
                f,
                "{count} kind(s) of character are not in the bundled font and were left readable: {sample}"
            ),
            Warning::MathNotVeiled(n) => write!(f, "{n} equation(s) were left unveiled."),
            Warning::AltText(n) => write!(
                f,
                "{n} picture(s) or shape(s) have alt text, which is still readable."
            ),
            Warning::DataBoundControls(n) => write!(
                f,
                "{n} content control(s) are bound to custom XML data, which still holds readable text."
            ),
            Warning::TableOfContents => write!(
                f,
                "The document has a table of contents. If Word updates it, re-veil the document."
            ),
            Warning::Images(n) => write!(
                f,
                "{n} image(s) are not veiled; any text in them is still readable."
            ),
            Warning::ChartsOrDiagrams(n) => write!(
                f,
                "{n} chart(s) or SmartArt diagram(s) are not veiled."
            ),
            Warning::EmbeddedObjects(n) => write!(f, "{n} embedded object(s) are not veiled."),
            Warning::GlossaryNotVeiled => write!(
                f,
                "Building blocks / AutoText stored in the document are not veiled."
            ),
            Warning::CommentsPane => write!(
                f,
                "Comments are veiled, but Word's comments pane does not use embedded fonts, so they show as boxes there."
            ),
            Warning::CustomProperties => write!(
                f,
                "Custom document properties were left as they are and may contain text."
            ),
        }
    }
}

/// What veiling did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VeilReport {
    /// Name of the generated font family.
    pub font_family: String,
    /// Bundled family used.
    pub base: BaseFamily,
    /// The document's original body font, if known.
    pub original_font: Option<String>,
    /// Style variants embedded.
    pub styles: Vec<Style>,
    /// Characters substituted in the text.
    pub characters_veiled: usize,
    /// Distinct characters in the mapping.
    pub distinct_characters: usize,
    /// The input was already veiled and was re-veiled.
    pub reveiled: bool,
    /// Metadata fields that were emptied.
    pub metadata_fields_cleared: usize,
    /// A first-page thumbnail was removed.
    pub thumbnail_removed: bool,
    /// Things left unveiled or worth knowing.
    pub warnings: Vec<Warning>,
}

/// Whether a document was veiled by this tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VeilStatus {
    /// No cipher font found.
    NotVeiled,
    /// Veiled with this font.
    Veiled {
        /// The generated font family.
        font_family: String,
        /// Bundled family it was built from.
        base: BaseFamily,
    },
}

/// Veil a .docx held in memory.
pub fn veil_docx(input: &[u8], opts: &VeilOptions) -> Result<(Vec<u8>, VeilReport)> {
    docx::veil(input, opts, &mut OsRandom)
}

/// Veil with a caller-supplied random source (for reproducible tests).
pub fn veil_docx_with(
    input: &[u8],
    opts: &VeilOptions,
    rng: &mut dyn RandomSource,
) -> Result<(Vec<u8>, VeilReport)> {
    docx::veil(input, opts, rng)
}

/// Check whether a .docx is already veiled.
pub fn inspect_docx(input: &[u8]) -> Result<VeilStatus> {
    docx::inspect(input)
}

/// The run text of every text part, exactly as stored (what text
/// extraction tools see). Keyed by part name.
pub fn stored_text(input: &[u8]) -> Result<std::collections::BTreeMap<String, String>> {
    docx::stored_text(input)
}

/// Default output path: `report.docx` -> `report.veiled.docx`, and
/// `report.veiled.docx` -> `report.reveiled.docx`.
pub fn default_output_path(input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    let name = match stem.strip_suffix(branding::VEILED_INFIX) {
        Some(base) => format!("{base}.re{}.docx", &branding::VEILED_INFIX[1..]),
        None => format!("{stem}{}.docx", branding::VEILED_INFIX),
    };
    input.with_file_name(name)
}

/// Veil a file. The input is never modified. Returns the output path.
pub fn veil_file(
    input: &Path,
    output: Option<&Path>,
    opts: &VeilOptions,
    overwrite: bool,
) -> Result<(PathBuf, VeilReport)> {
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(input));
    if same_file(input, &output) {
        return Err(Error::OutputExists(output));
    }
    if output.exists() && !overwrite {
        return Err(Error::OutputExists(output));
    }
    let data = std::fs::read(input)?;
    let (veiled, report) = veil_docx(&data, opts)?;
    crate::fsutil::write_atomic(&output, &veiled, overwrite)?;
    Ok((output, report))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Test-only helpers. Enabled for this crate's tests via the `test-util`
/// feature; never used by the CLI or GUI.
#[cfg(any(test, feature = "test-util"))]
pub mod testing {
    use std::collections::BTreeMap;

    use crate::Result;

    /// Invert the embedded cipher font's cmap and apply it to the stored run
    /// text of every text part. Keyed by part name.
    pub fn reveal_docx(input: &[u8]) -> Result<BTreeMap<String, String>> {
        super::docx::reveal(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_paths() {
        assert_eq!(
            default_output_path(Path::new("/a/report.docx")),
            Path::new("/a/report.veiled.docx")
        );
        assert_eq!(
            default_output_path(Path::new("/a/report.veiled.docx")),
            Path::new("/a/report.reveiled.docx")
        );
    }
}
