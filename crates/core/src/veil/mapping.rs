//! The per-document character substitution.
//!
//! Every veilable character used in the document is assigned a substitute
//! codepoint. The only persistent record of this mapping is the cmap of the
//! generated cipher font.

use std::collections::{BTreeMap, BTreeSet};

use super::rng::{cyclic_shuffle, RandomSource};
use crate::{Error, Result};

/// Where substitute codepoints come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubstituteRange {
    /// Random codepoints from a Unicode Private Use Area range (inclusive).
    /// The default is `U+E000..=U+EFFF`. `U+F000..=U+F0FF` is always skipped
    /// because Word treats it as the legacy symbol-font range.
    PrivateUse {
        /// First codepoint of the range.
        start: u32,
        /// Last codepoint of the range (inclusive).
        end: u32,
    },
    /// Fallback for viewers that mishandle the Private Use Area: substitutes
    /// are a random permutation of the document's own characters.
    /// Documents veiled this way cannot be re-veiled.
    Shuffle,
}

impl Default for SubstituteRange {
    fn default() -> Self {
        SubstituteRange::PrivateUse {
            start: 0xE000,
            end: 0xEFFF,
        }
    }
}

/// Word's symbol-font range, never used for substitutes.
const SYMBOL_RANGE: std::ops::RangeInclusive<u32> = 0xF000..=0xF0FF;

/// Is `cp` in one of Unicode's Private Use Areas?
pub fn is_private_use(cp: u32) -> bool {
    (0xE000..=0xF8FF).contains(&cp)
        || (0xF_0000..=0xF_FFFD).contains(&cp)
        || (0x10_0000..=0x10_FFFD).contains(&cp)
}

/// Characters that are never substituted: whitespace, controls, and
/// invisible formatting characters. They carry no readable content.
pub fn is_veilable(c: char) -> bool {
    !(c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        )
        || is_private_use(c as u32))
}

/// A mapping from original characters to their substitutes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CipherMap {
    forward: BTreeMap<char, char>,
}

impl CipherMap {
    /// Build a mapping for `chars`, keeping every entry of `existing` (used
    /// when re-veiling) and assigning fresh substitutes to new characters.
    pub fn build(
        chars: &BTreeSet<char>,
        range: SubstituteRange,
        existing: Option<&CipherMap>,
        rng: &mut dyn RandomSource,
    ) -> Result<Self> {
        let mut forward = existing.map(|m| m.forward.clone()).unwrap_or_default();
        let new_chars: Vec<char> = chars
            .iter()
            .copied()
            .filter(|c| !forward.contains_key(c))
            .collect();

        match range {
            SubstituteRange::PrivateUse { start, end } => {
                let used: BTreeSet<u32> = forward.values().map(|c| *c as u32).collect();
                let mut candidates = private_use_candidates(start, end)?;
                candidates.retain(|cp| !used.contains(cp));
                if candidates.len() < new_chars.len() {
                    return Err(Error::InvalidRange(format!(
                        "the document uses {} distinct characters but the range U+{start:04X}..U+{end:04X} only has {} free codepoints",
                        new_chars.len(),
                        candidates.len()
                    )));
                }
                // Partial Fisher–Yates: pick a random distinct codepoint per char.
                for (i, c) in new_chars.iter().enumerate() {
                    let remaining = u32::try_from(candidates.len() - i)
                        .map_err(|_| Error::Internal("range too large"))?;
                    let j = i + rng.below(remaining)? as usize;
                    candidates.swap(i, j);
                    let sub = char::from_u32(candidates[i])
                        .ok_or(Error::Internal("invalid substitute codepoint"))?;
                    forward.insert(*c, sub);
                }
            }
            SubstituteRange::Shuffle => {
                if existing.is_some_and(|m| !m.forward.is_empty()) {
                    return Err(Error::Unsupported(
                        "documents veiled with the shuffle fallback cannot be re-veiled; veil the original again".into(),
                    ));
                }
                let mut targets = new_chars.clone();
                cyclic_shuffle(rng, &mut targets)?;
                forward.extend(new_chars.iter().copied().zip(targets));
            }
        }
        Ok(Self { forward })
    }

    /// Rebuild a mapping from `(substitute, original)` pairs, as recovered
    /// from an existing cipher font.
    pub fn from_substitutions(pairs: impl IntoIterator<Item = (char, char)>) -> Self {
        Self {
            forward: pairs.into_iter().map(|(sub, orig)| (orig, sub)).collect(),
        }
    }

    /// The substitute for `c`, if it is mapped.
    pub fn get(&self, c: char) -> Option<char> {
        self.forward.get(&c).copied()
    }

    /// `(original, substitute)` pairs in original-character order.
    pub fn iter(&self) -> impl Iterator<Item = (char, char)> + '_ {
        self.forward.iter().map(|(o, s)| (*o, *s))
    }

    /// Number of mapped characters.
    pub fn len(&self) -> usize {
        self.forward.len()
    }

    /// Whether nothing is mapped.
    pub fn is_empty(&self) -> bool {
        self.forward.is_empty()
    }

    /// Whether every substitute is a Private Use Area codepoint.
    pub fn is_private_use(&self) -> bool {
        self.forward.values().all(|c| is_private_use(*c as u32))
    }
}

fn private_use_candidates(start: u32, end: u32) -> Result<Vec<u32>> {
    if start > end {
        return Err(Error::InvalidRange(format!(
            "start U+{start:04X} is after end U+{end:04X}"
        )));
    }
    if !is_private_use(start) || !is_private_use(end) {
        return Err(Error::InvalidRange(
            "both ends must be Private Use Area codepoints (U+E000–U+F8FF, U+F0000–U+FFFFD or U+100000–U+10FFFD)".into(),
        ));
    }
    let candidates: Vec<u32> = (start..=end)
        .filter(|cp| is_private_use(*cp) && !SYMBOL_RANGE.contains(cp))
        .collect();
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::veil::rng::SeededRandom;

    fn chars(s: &str) -> BTreeSet<char> {
        s.chars().filter(|c| is_veilable(*c)).collect()
    }

    #[test]
    fn pua_mapping_is_injective_and_in_range() {
        let mut rng = SeededRandom::new(1);
        let set = chars("The quick brown fox jumps over the lazy dog 0123456789");
        let map = CipherMap::build(&set, SubstituteRange::default(), None, &mut rng).unwrap();
        assert_eq!(map.len(), set.len());
        let subs: BTreeSet<char> = map.iter().map(|(_, s)| s).collect();
        assert_eq!(subs.len(), set.len());
        assert!(subs
            .iter()
            .all(|c| (0xE000..=0xEFFF).contains(&(*c as u32))));
        assert!(map.is_private_use());
    }

    #[test]
    fn symbol_range_is_skipped() {
        let mut rng = SeededRandom::new(2);
        let set = chars("abcdefghij");
        let range = SubstituteRange::PrivateUse {
            start: 0xF000,
            end: 0xF109,
        };
        let map = CipherMap::build(&set, range, None, &mut rng).unwrap();
        assert!(map.iter().all(|(_, s)| (s as u32) > 0xF0FF));
    }

    #[test]
    fn too_small_range_is_an_error() {
        let mut rng = SeededRandom::new(3);
        let range = SubstituteRange::PrivateUse {
            start: 0xE000,
            end: 0xE002,
        };
        let err = CipherMap::build(&chars("abcd"), range, None, &mut rng);
        assert!(matches!(err, Err(Error::InvalidRange(_))));
        let bad = SubstituteRange::PrivateUse {
            start: 0x41,
            end: 0x5A,
        };
        assert!(CipherMap::build(&chars("a"), bad, None, &mut rng).is_err());
    }

    #[test]
    fn existing_entries_are_kept() {
        let mut rng = SeededRandom::new(4);
        let first =
            CipherMap::build(&chars("abc"), SubstituteRange::default(), None, &mut rng).unwrap();
        let second = CipherMap::build(
            &chars("abcxyz"),
            SubstituteRange::default(),
            Some(&first),
            &mut rng,
        )
        .unwrap();
        for (o, s) in first.iter() {
            assert_eq!(second.get(o), Some(s));
        }
        assert_eq!(second.len(), 6);
        let subs: BTreeSet<char> = second.iter().map(|(_, s)| s).collect();
        assert_eq!(subs.len(), 6);
    }

    #[test]
    fn shuffle_is_a_derangement_of_the_document_characters() {
        let mut rng = SeededRandom::new(5);
        let set = chars("hello world");
        let map = CipherMap::build(&set, SubstituteRange::Shuffle, None, &mut rng).unwrap();
        let subs: BTreeSet<char> = map.iter().map(|(_, s)| s).collect();
        assert_eq!(subs, set);
        assert!(map.iter().all(|(o, s)| o != s));
        assert!(!map.is_private_use());
    }

    #[test]
    fn whitespace_and_invisibles_are_not_veilable() {
        for c in [' ', '\t', '\u{00A0}', '\u{200B}', '\u{2060}', '\u{E000}'] {
            assert!(!is_veilable(c), "{c:?}");
        }
        for c in ['a', 'Z', '0', 'é', 'Ω', 'ж', '—', '“', '中'] {
            assert!(is_veilable(c), "{c:?}");
        }
    }
}
