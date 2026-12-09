//! Product name and output-file naming.
//!
//! "Inkveil" is a placeholder name. User-visible strings in the CLI and GUI
//! read from here; see "Renaming the project" in the README for the few
//! places (crate names, bundle identifier) that cannot read a constant.

/// Human-readable product name.
pub const APP_NAME: &str = "Inkveil";

/// Suffix appended to a sealed file: `report.docx` -> `report.docx.sealed`.
pub const SEALED_SUFFIX: &str = ".sealed";

/// Infix inserted before the extension of a veiled file:
/// `report.docx` -> `report.veiled.docx`.
pub const VEILED_INFIX: &str = ".veiled";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffixes_start_with_a_dot() {
        assert!(SEALED_SUFFIX.starts_with('.'));
        assert!(VEILED_INFIX.starts_with('.'));
        assert!(!APP_NAME.is_empty());
    }
}
