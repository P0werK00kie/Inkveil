//! Embedded-font obfuscation for OOXML (`.odttf` parts).
//!
//! ECMA-376 Part 1, §17.8.1: the first 32 bytes of the font are XORed with a
//! 16-byte key derived from the GUID in `w:fontKey`. This is not encryption;
//! it only marks the font as embedded.

use super::rng::RandomSource;
use crate::{Error, Result};

/// A font key, stored as a GUID string such as
/// `{01234567-89AB-CDEF-0123-456789ABCDEF}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontKey {
    guid: String,
    key: [u8; 16],
}

impl FontKey {
    /// A new random key.
    pub fn random(rng: &mut dyn RandomSource) -> Result<Self> {
        let mut bytes = [0u8; 16];
        rng.fill(&mut bytes)?;
        let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
        let guid = format!(
            "{{{}-{}-{}-{}-{}}}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        );
        Self::parse(&guid)
    }

    /// Parse a `w:fontKey` value.
    pub fn parse(guid: &str) -> Result<Self> {
        let hex: Vec<u8> = guid
            .bytes()
            .filter(|b| !matches!(b, b'{' | b'}' | b'-'))
            .collect();
        if hex.len() != 32 || !hex.iter().all(u8::is_ascii_hexdigit) {
            return Err(Error::InvalidPackage(format!("invalid font key {guid:?}")));
        }
        let mut digits = [0u8; 16];
        for (i, pair) in hex.chunks(2).enumerate() {
            let s = std::str::from_utf8(pair).map_err(|_| Error::Internal("font key utf8"))?;
            digits[i] =
                u8::from_str_radix(s, 16).map_err(|_| Error::Internal("font key hex digit"))?;
        }
        // The key is the GUID's hex digits read from the end.
        let mut key = [0u8; 16];
        for (i, k) in key.iter_mut().enumerate() {
            *k = digits[15 - i];
        }
        Ok(Self {
            guid: guid.to_ascii_uppercase(),
            key,
        })
    }

    /// The GUID string for `w:fontKey`.
    pub fn guid(&self) -> &str {
        &self.guid
    }

    /// Obfuscate or de-obfuscate `data` in place (the operation is its own
    /// inverse).
    pub fn apply(&self, data: &mut [u8]) {
        for (i, byte) in data.iter_mut().take(32).enumerate() {
            *byte ^= self.key[i % 16];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::veil::rng::SeededRandom;

    #[test]
    fn key_matches_the_ecma_byte_order() {
        let k = FontKey::parse("{01234567-89AB-CDEF-0123-456789ABCDEF}").unwrap();
        assert_eq!(
            k.key,
            [
                0xEF, 0xCD, 0xAB, 0x89, 0x67, 0x45, 0x23, 0x01, 0xEF, 0xCD, 0xAB, 0x89, 0x67, 0x45,
                0x23, 0x01
            ]
        );
    }

    #[test]
    fn apply_is_an_involution_on_the_first_32_bytes() {
        let k = FontKey::random(&mut SeededRandom::new(3)).unwrap();
        assert_eq!(k.guid().len(), 38);
        let original: Vec<u8> = (0..64).collect();
        let mut data = original.clone();
        k.apply(&mut data);
        assert_ne!(data[..32], original[..32]);
        assert_eq!(data[32..], original[32..]);
        k.apply(&mut data);
        assert_eq!(data, original);
    }

    #[test]
    fn bad_keys_are_rejected() {
        assert!(FontKey::parse("{nope}").is_err());
        assert!(FontKey::parse("{0123456789ABCDEF0123456789ABCDEZ}").is_err());
    }
}
