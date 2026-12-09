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
}

/// Convenience alias for results from this crate.
pub type Result<T> = std::result::Result<T, Error>;
