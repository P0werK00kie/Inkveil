//! Randomness for Veil: the OS random source in production, a seedable
//! generator in tests.

use crate::{Error, Result};

/// A source of random bytes.
pub trait RandomSource {
    /// Fill `buf` with random bytes.
    fn fill(&mut self, buf: &mut [u8]) -> Result<()>;

    /// A uniformly random integer in `0..bound`. `bound` must be non-zero.
    fn below(&mut self, bound: u32) -> Result<u32> {
        if bound == 0 {
            return Err(Error::Internal("random bound of zero"));
        }
        // Rejection sampling avoids modulo bias.
        let zone = u32::MAX - (u32::MAX % bound);
        loop {
            let mut b = [0u8; 4];
            self.fill(&mut b)?;
            let v = u32::from_le_bytes(b);
            if v < zone {
                return Ok(v % bound);
            }
        }
    }
}

fn bound_u32(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| Error::Internal("collection too large to shuffle"))
}

/// Shuffle `items` in place (Fisher–Yates).
pub fn shuffle<T>(rng: &mut dyn RandomSource, items: &mut [T]) -> Result<()> {
    for i in (1..items.len()).rev() {
        let j = rng.below(bound_u32(i + 1)?)? as usize;
        items.swap(i, j);
    }
    Ok(())
}

/// Shuffle `items` into a single random cycle (Sattolo's algorithm), so no
/// element stays in its original position when there are two or more.
pub fn cyclic_shuffle<T>(rng: &mut dyn RandomSource, items: &mut [T]) -> Result<()> {
    for i in (1..items.len()).rev() {
        let j = rng.below(bound_u32(i)?)? as usize;
        items.swap(i, j);
    }
    Ok(())
}

/// The operating system's cryptographically secure random source.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<()> {
        getrandom::fill(buf).map_err(|e| Error::Random(e.to_string()))
    }
}

/// A small deterministic generator (SplitMix64). Used for reproducible tests
/// and, seeded from [`OsRandom`], for non-secret choices such as where to
/// place zero-width noise. Never used for keys or the character mapping.
#[derive(Debug, Clone)]
pub struct SeededRandom(u64);

impl SeededRandom {
    /// Create a generator from a seed.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl RandomSource for SeededRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<()> {
        for chunk in buf.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_stays_in_range() {
        let mut r = SeededRandom::new(1);
        for bound in [1, 2, 3, 7, 1000] {
            for _ in 0..200 {
                assert!(r.below(bound).unwrap() < bound);
            }
        }
        assert!(r.below(0).is_err());
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut r = SeededRandom::new(42);
        let mut v: Vec<u32> = (0..100).collect();
        shuffle(&mut r, &mut v).unwrap();
        let mut sorted = v.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..100).collect::<Vec<_>>());
        assert_ne!(v, sorted);
    }

    #[test]
    fn cyclic_shuffle_has_no_fixed_points() {
        let mut r = SeededRandom::new(7);
        for n in 2..30 {
            let mut v: Vec<usize> = (0..n).collect();
            cyclic_shuffle(&mut r, &mut v).unwrap();
            assert!(v.iter().enumerate().all(|(i, x)| i != *x));
        }
    }

    #[test]
    fn os_random_fills() {
        let mut buf = [0u8; 32];
        OsRandom.fill(&mut buf).unwrap();
        assert!(buf.iter().any(|b| *b != 0));
    }
}
