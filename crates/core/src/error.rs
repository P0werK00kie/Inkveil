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

    /// The input is not a sealed (age-encrypted) file.
    #[error("not a sealed file")]
    NotSealed,

    /// The file is sealed with a passphrase, but keys were given.
    #[error("this file is sealed with a passphrase, not with keys")]
    NeedsPassphrase,

    /// The file is sealed to keys, but a passphrase was given.
    #[error("this file is sealed to keys, not with a passphrase")]
    NeedsKeys,

    /// The passphrase does not open the file.
    #[error("wrong passphrase")]
    WrongPassphrase,

    /// None of the given private keys can open the file.
    #[error("none of the given keys can open this file")]
    NoMatchingKey,

    /// The sealed file is damaged, truncated or was altered.
    #[error("the sealed file is damaged or was altered: {0}")]
    Corrupt(String),

    /// The file asks for an unusually expensive passphrase check, which can
    /// be a denial-of-service attempt.
    #[error(
        "this file's passphrase check would take far longer than usual \
         (work factor {required}, expected at most {target}); refusing to try"
    )]
    ExcessiveWork {
        /// The work factor the file asks for.
        required: u8,
        /// The highest work factor accepted on this device.
        target: u8,
    },

    /// A public key (recipient) could not be parsed or is not supported.
    #[error("invalid recipient {value:?}: {reason}")]
    InvalidRecipient {
        /// The recipient as given, abbreviated if long.
        value: String,
        /// Why it was rejected.
        reason: String,
    },

    /// A private key file could not be parsed. Never contains key material.
    #[error("invalid key file: {0}")]
    InvalidIdentity(String),

    /// Post-quantum and X25519 recipients cannot share one file.
    #[error(
        "cannot seal to post-quantum (age1pq1...) and X25519 (age1...) keys in the \
         same file; use one kind for every recipient"
    )]
    IncompatibleRecipients,

    /// Encryption failed for another reason.
    #[error("encryption failed: {0}")]
    Encrypt(String),

    /// The file being edited disappeared before it could be resealed.
    #[error(
        "the unsealed copy at {0} is gone (was it moved or saved elsewhere?); \
         the sealed file was not changed"
    )]
    EditedFileMissing(std::path::PathBuf),

    /// The sealed file changed on disk while its unsealed copy was being edited.
    #[error(
        "{0} changed while you were editing it; not overwriting it. \
         Your edited copy was not resealed."
    )]
    SealedFileChanged(std::path::PathBuf),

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
