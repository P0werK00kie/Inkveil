//! Types exchanged with the frontend. The core library stays free of serde;
//! these mirror its types for IPC.

use serde::{Deserialize, Serialize};

use inkveil_core::veil::{self, FontChoice, SubstituteRange, VeilOptions, VeilReport};
use inkveil_core::view::{Block, Document, ParagraphKind};
use inkveil_core::Error;

/// An error the frontend can act on: a stable `code` and a message for people.
#[derive(Debug, Serialize)]
pub struct ErrorDto {
    pub code: &'static str,
    pub message: String,
    /// The file the error is about, when there is one (for example the key
    /// file that needs a passphrase).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl ErrorDto {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: None,
        }
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

impl From<Error> for ErrorDto {
    fn from(e: Error) -> Self {
        let code = match &e {
            Error::WrongPassphrase => "wrong_passphrase",
            Error::NoMatchingKey => "no_matching_key",
            Error::NeedsPassphrase => "needs_passphrase",
            Error::NeedsKeys => "needs_keys",
            Error::OutputExists(_) => "output_exists",
            Error::NotSealed => "not_sealed",
            Error::Corrupt(_) => "corrupt",
            Error::InvalidRecipient { .. } => "invalid_recipient",
            Error::InvalidIdentity(_) => "invalid_key_file",
            Error::IncompatibleRecipients => "incompatible_recipients",
            Error::EditedFileMissing(_) => "edited_file_missing",
            Error::SealedFileChanged(_) => "sealed_file_changed",
            Error::InvalidPackage(_) | Error::MissingPart(_) | Error::Xml { .. } => "not_a_docx",
            Error::Unsupported(_) => "unsupported",
            _ => "error",
        };
        let path = match &e {
            Error::OutputExists(p) | Error::EditedFileMissing(p) | Error::SealedFileChanged(p) => {
                Some(p.display().to_string())
            }
            _ => None,
        };
        Self {
            code,
            message: e.to_string(),
            path,
        }
    }
}

impl From<std::io::Error> for ErrorDto {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e).into()
    }
}

pub type CmdResult<T> = Result<T, ErrorDto>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VeilOptionsDto {
    /// "auto", "sans" or "serif".
    pub font: String,
    pub shuffle: bool,
    pub noise: bool,
    pub notice: bool,
    pub keep_metadata: bool,
}

impl VeilOptionsDto {
    pub fn to_options(&self) -> CmdResult<VeilOptions> {
        let font = match self.font.as_str() {
            "auto" => FontChoice::Auto,
            "sans" => FontChoice::Sans,
            "serif" => FontChoice::Serif,
            other => return Err(ErrorDto::new("error", format!("unknown font {other:?}"))),
        };
        Ok(VeilOptions {
            font,
            range: if self.shuffle {
                SubstituteRange::Shuffle
            } else {
                SubstituteRange::default()
            },
            zero_width_noise: self.noise,
            ai_notice: self.notice,
            strip_metadata: !self.keep_metadata,
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VeilReportDto {
    pub output: String,
    pub reveiled: bool,
    pub font_family: String,
    pub base_font: &'static str,
    pub original_font: Option<String>,
    pub styles: Vec<&'static str>,
    pub characters_veiled: usize,
    pub distinct_characters: usize,
    pub metadata_fields_cleared: usize,
    pub thumbnail_removed: bool,
    pub warnings: Vec<String>,
}

impl VeilReportDto {
    pub fn new(output: String, r: &VeilReport) -> Self {
        Self {
            output,
            reveiled: r.reveiled,
            font_family: r.font_family.clone(),
            base_font: r.base.display_name(),
            original_font: r.original_font.clone(),
            styles: r.styles.iter().map(|s| s.subfamily()).collect(),
            characters_veiled: r.characters_veiled,
            distinct_characters: r.distinct_characters,
            metadata_fields_cleared: r.metadata_fields_cleared,
            thumbnail_removed: r.thumbnail_removed,
            warnings: r.warnings.iter().map(ToString::to_string).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub name: String,
    /// "docx", "sealed" or "other".
    pub kind: &'static str,
    /// For sealed files: "passphrase" or "keys".
    pub seal_kind: Option<&'static str>,
    /// For .docx files: the cipher font, if veiled.
    pub veiled_font: Option<String>,
    /// Where Veil or Seal would write by default.
    pub default_veil_output: Option<String>,
    pub default_seal_output: Option<String>,
    pub default_unseal_output: Option<String>,
}

impl FileInfo {
    pub fn veil_status(bytes: &[u8]) -> Option<String> {
        match veil::inspect_docx(bytes) {
            Ok(veil::VeilStatus::Veiled { font_family, .. }) => Some(font_family),
            _ => None,
        }
    }
}

/// Secrets needed to open a sealed file.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockDto {
    /// For passphrase-sealed files.
    pub passphrase: Option<String>,
    /// For key-sealed files.
    #[serde(default)]
    pub key_files: Vec<KeyFileDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFileDto {
    pub path: String,
    /// Only for passphrase-protected key files.
    pub passphrase: Option<String>,
}

/// Who to seal to.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealToDto {
    pub passphrase: Option<String>,
    #[serde(default)]
    pub recipient_files: Vec<String>,
    #[serde(default)]
    pub recipients: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub path: String,
    pub protected: bool,
    /// Empty when the file is protected and no passphrase was given.
    pub public_keys: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipientsInfo {
    pub path: String,
    pub count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditStarted {
    pub temp_path: String,
    pub sealed_path: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditStatus {
    pub open_elsewhere: bool,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum EditFinished {
    Unchanged,
    Resealed {
        path: String,
    },
    /// The sealed file changed meanwhile; edits went to a new sealed file.
    SavedCopy {
        path: String,
        original: String,
    },
}

// ----- Viewer -----

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDto {
    pub blocks: Vec<BlockDto>,
    pub veiled_font: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum BlockDto {
    Paragraph {
        /// "normal", "title", "heading" or "list".
        kind: &'static str,
        /// Heading level (1-9) or list nesting level (0-8).
        level: u8,
        spans: Vec<SpanDto>,
    },
    Table {
        rows: Vec<Vec<Vec<BlockDto>>>,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanDto {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl From<&Document> for DocumentDto {
    fn from(d: &Document) -> Self {
        Self {
            blocks: d.blocks.iter().map(BlockDto::from).collect(),
            veiled_font: d.veiled_font.clone(),
        }
    }
}

impl From<&Block> for BlockDto {
    fn from(b: &Block) -> Self {
        match b {
            Block::Paragraph(p) => {
                let (kind, level) = match p.kind {
                    ParagraphKind::Normal => ("normal", 0),
                    ParagraphKind::Title => ("title", 0),
                    ParagraphKind::Heading(n) => ("heading", n),
                    ParagraphKind::ListItem(n) => ("list", n),
                };
                BlockDto::Paragraph {
                    kind,
                    level,
                    spans: p
                        .spans
                        .iter()
                        .map(|s| SpanDto {
                            text: s.text.clone(),
                            bold: s.bold,
                            italic: s.italic,
                            underline: s.underline,
                        })
                        .collect(),
                }
            }
            Block::Table(rows) => BlockDto::Table {
                rows: rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|cell| cell.iter().map(BlockDto::from).collect())
                            .collect()
                    })
                    .collect(),
            },
        }
    }
}
