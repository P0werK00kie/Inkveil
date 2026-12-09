//! Seal: whole-file encryption with the `age` format (Phase 2).
//!
//! This module is format-agnostic: it encrypts bytes, not documents.
//! Inkveil never implements its own cryptography; everything here will
//! delegate to the `age` crate.
