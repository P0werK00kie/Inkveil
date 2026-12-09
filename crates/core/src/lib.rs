//! Core logic for Inkveil: no UI, no network, fully unit-tested.
//!
//! Layout:
//! - [`seal`]: format-agnostic encryption of whole files with `age`, key
//!   files, and the unseal → edit → reseal session.
//! - [`view`]: a read-only model of a `.docx`, for showing sealed documents
//!   without writing their plaintext to disk.
//! - [`veil`]: per-format "AI friction" transforms. Each document format
//!   (currently only `.docx`) is its own module behind a common interface.
//! - [`branding`]: the product name and file-naming conventions, kept in one
//!   place so the placeholder name is easy to change.

pub mod branding;
pub mod error;
mod fsutil;
pub mod seal;
pub mod veil;
pub mod view;

pub use error::{Error, Result};

/// The version of this crate, shared by the CLI and GUI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
