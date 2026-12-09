//! Typed errors for the core library.

/// Errors returned by `inkveil-core`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The requested feature belongs to a later development phase.
    #[error("{0} is not implemented yet")]
    NotImplemented(&'static str),

    /// An I/O error while reading or writing a file.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The input is not a readable ZIP/OOXML package.
    #[error("not a valid .docx package: {0}")]
    InvalidPackage(String),

    /// A required part is missing from the package.
    #[error("the document is missing the required part {0}")]
    MissingPart(String),

    /// An XML part could not be parsed or written.
    #[error("XML error in {part}: {message}")]
    Xml {
        /// The package part that failed.
        part: String,
        /// What went wrong.
        message: String,
    },

    /// The document uses a feature Inkveil refuses to process.
    #[error("unsupported document: {0}")]
    Unsupported(String),

    /// The configured substitute range is too small or invalid.
    #[error("invalid substitute range: {0}")]
    InvalidRange(String),

    /// Building or reading a font failed.
    #[error("font error: {0}")]
    Font(String),

    /// The operating system's random number generator failed.
    #[error("random number generator failed: {0}")]
    Random(String),

    /// The output file already exists and overwriting was not requested.
    #[error("output file already exists: {0}")]
    OutputExists(std::path::PathBuf),

    /// A bug: an internal invariant did not hold.
    #[error("internal error: {0}")]
    Internal(&'static str),
}

impl Error {
    pub(crate) fn xml(part: &str, message: impl std::fmt::Display) -> Self {
        Error::Xml {
            part: part.to_owned(),
            message: message.to_string(),
        }
    }
}

/// Convenience alias for results from this crate.
pub type Result<T> = std::result::Result<T, Error>;
