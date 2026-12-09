//! Seal: whole-file encryption with the [age](https://age-encryption.org) format.
//!
//! This module is format-agnostic: it encrypts bytes, not documents. All
//! cryptography is done by the `age` crate; Inkveil only chooses recipients
//! and maps errors. Sealed files are standard age files, so the `age`
//! command-line tool can open them too:
//!
//! ```text
//! age -d -i key.txt report.docx.sealed > report.docx
//! ```
//!
//! Two ways to seal:
//! - a passphrase (age's scrypt recipient), which cannot be combined with keys;
//! - one or more public keys. New keys are post-quantum hybrid keys
//!   (`age1pq1...`); existing X25519 keys (`age1...`) also work, but age
//!   cannot mix the two kinds in one file.

pub mod edit;
pub mod keys;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use age::armor::{ArmoredReader, ArmoredWriter, Format};
use age::secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroizing;

pub use age::secrecy;
pub use keys::{generate_key, GeneratedKey, Identities, KeyKind, PublicKey};

use crate::{branding, fsutil, Error, Result};

/// The binary age header that starts every sealed file.
const AGE_MAGIC: &[u8] = b"age-encryption.org/";
/// The first line of an ASCII-armored sealed file.
const ARMOR_BEGIN: &[u8] = b"-----BEGIN AGE ENCRYPTED FILE-----";

/// Who can open a sealed file.
pub enum SealTo {
    /// Anyone with this passphrase.
    Passphrase(SecretString),
    /// Anyone with the private key for one of these public keys.
    Recipients(Vec<PublicKey>),
}

/// What to open a sealed file with.
pub enum UnsealWith {
    /// The passphrase it was sealed with.
    Passphrase(SecretString),
    /// Private keys; any one that matches will do.
    Identities(Identities),
}

/// How a sealed file was sealed, readable without any secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealKind {
    /// With a passphrase.
    Passphrase,
    /// To one or more public keys.
    Keys,
}

/// Whether `bytes` look like an age file (binary or ASCII-armored).
pub fn is_sealed(bytes: &[u8]) -> bool {
    let start = bytes.trim_ascii_start();
    bytes.starts_with(AGE_MAGIC) || start.starts_with(ARMOR_BEGIN)
}

/// Whether a sealed file is ASCII-armored (text) rather than binary.
pub fn is_armored(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(ARMOR_BEGIN)
}

/// How `sealed` was sealed: with a passphrase or to keys.
pub fn seal_kind(sealed: &[u8]) -> Result<SealKind> {
    let d = decryptor(sealed)?;
    Ok(if d.is_scrypt() {
        SealKind::Passphrase
    } else {
        SealKind::Keys
    })
}

/// Encrypt `plaintext`. With `armor`, the output is ASCII text (safe to paste
/// into an email) instead of binary.
pub fn seal(plaintext: &[u8], to: &SealTo, armor: bool) -> Result<Vec<u8>> {
    seal_with_work_factor(plaintext, to, armor, None)
}

/// [`seal`] with an explicit scrypt work factor for passphrases (log2 of N).
/// `None` uses age's default, tuned to about one second on this device.
/// Tests use a small factor to stay fast.
pub(crate) fn seal_with_work_factor(
    plaintext: &[u8],
    to: &SealTo,
    armor: bool,
    work_factor: Option<u8>,
) -> Result<Vec<u8>> {
    let encryptor = match to {
        SealTo::Passphrase(p) => {
            if p.expose_secret().is_empty() {
                return Err(Error::Encrypt("the passphrase is empty".into()));
            }
            match work_factor {
                None => age::Encryptor::with_user_passphrase(clone_secret(p)),
                Some(n) => {
                    let mut r = age::scrypt::Recipient::new(clone_secret(p));
                    r.set_work_factor(n);
                    age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient))
                        .map_err(map_encrypt_error)?
                }
            }
        }
        SealTo::Recipients(keys) => {
            let mut keys = keys.clone();
            keys.sort();
            keys.dedup();
            let Some(first) = keys.first() else {
                return Err(Error::Encrypt("no recipients given".into()));
            };
            if keys.iter().any(|k| k.kind() != first.kind()) {
                return Err(Error::IncompatibleRecipients);
            }
            let boxed = keys
                .iter()
                .map(PublicKey::to_age)
                .collect::<Result<Vec<_>>>()?;
            age::Encryptor::with_recipients(boxed.iter().map(|b| b.as_ref() as &dyn age::Recipient))
                .map_err(map_encrypt_error)?
        }
    };

    let mut out = Vec::with_capacity(plaintext.len() + 2048);
    if armor {
        let armored = ArmoredWriter::wrap_output(&mut out, Format::AsciiArmor)?;
        let mut w = encryptor.wrap_output(armored)?;
        w.write_all(plaintext)?;
        w.finish()?.finish()?;
    } else {
        let mut w = encryptor.wrap_output(&mut out)?;
        w.write_all(plaintext)?;
        w.finish()?;
    }
    Ok(out)
}

/// Decrypt `sealed`. The plaintext is wiped from memory when dropped
/// (best-effort: copies made by the caller are the caller's to wipe).
pub fn unseal(sealed: &[u8], with: &UnsealWith) -> Result<Zeroizing<Vec<u8>>> {
    let d = decryptor(sealed)?;
    let passphrase_file = d.is_scrypt();
    let reader = match with {
        UnsealWith::Passphrase(p) => {
            if !passphrase_file {
                return Err(Error::NeedsKeys);
            }
            let id = age::scrypt::Identity::new(clone_secret(p));
            d.decrypt(std::iter::once(&id as &dyn age::Identity))
        }
        UnsealWith::Identities(ids) => {
            if passphrase_file {
                return Err(Error::NeedsPassphrase);
            }
            d.decrypt(ids.as_age().into_iter())
        }
    };
    let mut reader = reader.map_err(|e| map_decrypt_error(e, passphrase_file))?;
    // Reserve up front so the buffer is not reallocated (which would leave
    // unwiped copies of the plaintext behind).
    let mut out = Zeroizing::new(Vec::with_capacity(sealed.len()));
    reader
        .read_to_end(&mut out)
        .map_err(|e| Error::Corrupt(e.to_string()))?;
    Ok(out)
}

/// Read `input`, seal it and write the result to `output` atomically.
pub fn seal_file(
    input: &Path,
    output: &Path,
    to: &SealTo,
    armor: bool,
    overwrite: bool,
) -> Result<()> {
    if same_file(input, output) {
        return Err(Error::OutputExists(output.to_path_buf()));
    }
    let plaintext = Zeroizing::new(std::fs::read(input)?);
    let sealed = seal(&plaintext, to, armor)?;
    fsutil::write_atomic(output, &sealed, overwrite)
}

/// Read `input`, unseal it and write the plaintext to `output` atomically.
/// On Unix the plaintext file is readable by its owner only.
pub fn unseal_file(input: &Path, output: &Path, with: &UnsealWith, overwrite: bool) -> Result<()> {
    if same_file(input, output) {
        return Err(Error::OutputExists(output.to_path_buf()));
    }
    let sealed = std::fs::read(input)?;
    let plaintext = unseal(&sealed, with)?;
    fsutil::write_atomic(output, &plaintext, overwrite)
}

/// `report.docx` -> `report.docx.sealed`.
pub fn default_sealed_path(input: &Path) -> PathBuf {
    let mut s = input.as_os_str().to_owned();
    s.push(branding::SEALED_SUFFIX);
    PathBuf::from(s)
}

/// `report.docx.sealed` -> `report.docx`; anything else gets `.unsealed`
/// appended so the input is never the output.
pub fn default_unsealed_path(input: &Path) -> PathBuf {
    let s = input.to_string_lossy();
    match s.strip_suffix(branding::SEALED_SUFFIX) {
        Some(stem) if !stem.is_empty() && !stem.ends_with(['/', '\\']) => PathBuf::from(stem),
        _ => {
            let mut s = input.as_os_str().to_owned();
            s.push(".unsealed");
            PathBuf::from(s)
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn decryptor(sealed: &[u8]) -> Result<age::Decryptor<ArmoredReader<std::io::BufReader<&[u8]>>>> {
    if !is_sealed(sealed) {
        return Err(Error::NotSealed);
    }
    age::Decryptor::new(ArmoredReader::new(sealed)).map_err(|e| match e {
        age::DecryptError::UnknownFormat => Error::NotSealed,
        other => Error::Corrupt(other.to_string()),
    })
}

pub(crate) fn clone_secret(s: &SecretString) -> SecretString {
    SecretString::from(s.expose_secret().to_owned())
}

fn map_decrypt_error(e: age::DecryptError, passphrase_file: bool) -> Error {
    use age::DecryptError as D;
    match e {
        D::ExcessiveWork { required, target } => Error::ExcessiveWork { required, target },
        D::DecryptionFailed | D::NoMatchingKeys | D::KeyDecryptionFailed if passphrase_file => {
            Error::WrongPassphrase
        }
        D::NoMatchingKeys => Error::NoMatchingKey,
        D::UnknownFormat => Error::NotSealed,
        other => Error::Corrupt(other.to_string()),
    }
}

fn map_encrypt_error(e: age::EncryptError) -> Error {
    match e {
        age::EncryptError::IncompatibleRecipients { .. } => Error::IncompatibleRecipients,
        age::EncryptError::Io(io) => Error::Io(io),
        other => Error::Encrypt(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small scrypt work factor so passphrase tests stay fast.
    const FAST: Option<u8> = Some(10);

    fn pass(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    fn seal_pass(plaintext: &[u8], p: &str, armor: bool) -> Vec<u8> {
        seal_with_work_factor(plaintext, &SealTo::Passphrase(pass(p)), armor, FAST).unwrap()
    }

    #[test]
    fn passphrase_round_trip() {
        let sealed = seal_pass(b"secret words", "correct horse", false);
        assert!(sealed.starts_with(b"age-encryption.org/v1\n"));
        assert_eq!(seal_kind(&sealed).unwrap(), SealKind::Passphrase);
        let out = unseal(&sealed, &UnsealWith::Passphrase(pass("correct horse"))).unwrap();
        assert_eq!(out.as_slice(), b"secret words");
    }

    #[test]
    fn wrong_passphrase_is_reported_as_such() {
        let sealed = seal_pass(b"x", "right", false);
        assert!(matches!(
            unseal(&sealed, &UnsealWith::Passphrase(pass("wrong"))),
            Err(Error::WrongPassphrase)
        ));
    }

    #[test]
    fn passphrase_file_refuses_keys_and_vice_versa() {
        let sealed = seal_pass(b"x", "pw", false);
        let key = generate_key();
        let ids = Identities::parse(key.identity_text().expose_secret()).unwrap();
        assert!(matches!(
            unseal(&sealed, &UnsealWith::Identities(ids)),
            Err(Error::NeedsPassphrase)
        ));
        let keyed = seal(b"x", &SealTo::Recipients(vec![key.public().clone()]), false).unwrap();
        assert!(matches!(
            unseal(&keyed, &UnsealWith::Passphrase(pass("pw"))),
            Err(Error::NeedsKeys)
        ));
    }

    #[test]
    fn empty_passphrase_and_no_recipients_are_refused() {
        assert!(matches!(
            seal(b"x", &SealTo::Passphrase(pass("")), false),
            Err(Error::Encrypt(_))
        ));
        assert!(matches!(
            seal(b"x", &SealTo::Recipients(vec![]), false),
            Err(Error::Encrypt(_))
        ));
    }

    #[test]
    fn armored_round_trip() {
        let sealed = seal_pass(b"armored", "pw", true);
        assert!(is_armored(&sealed));
        assert!(std::str::from_utf8(&sealed).is_ok());
        let out = unseal(&sealed, &UnsealWith::Passphrase(pass("pw"))).unwrap();
        assert_eq!(out.as_slice(), b"armored");
    }

    #[test]
    fn tampering_and_truncation_are_detected() {
        let key = generate_key();
        let ids = || {
            UnsealWith::Identities(Identities::parse(key.identity_text().expose_secret()).unwrap())
        };
        let plaintext = vec![7u8; 200_000];
        let sealed = seal(
            &plaintext,
            &SealTo::Recipients(vec![key.public().clone()]),
            false,
        )
        .unwrap();
        let mut flipped = sealed.clone();
        let n = flipped.len() - 100;
        flipped[n] ^= 1;
        assert!(matches!(unseal(&flipped, &ids()), Err(Error::Corrupt(_))));
        let truncated = &sealed[..sealed.len() - 5000];
        assert!(matches!(unseal(truncated, &ids()), Err(Error::Corrupt(_))));
        assert_eq!(unseal(&sealed, &ids()).unwrap().as_slice(), &plaintext[..]);
    }

    #[test]
    fn non_sealed_input_is_rejected() {
        assert!(!is_sealed(b"PK\x03\x04 a zip file"));
        assert!(matches!(seal_kind(b"PK\x03\x04"), Err(Error::NotSealed)));
        assert!(matches!(
            unseal(b"hello", &UnsealWith::Passphrase(pass("x"))),
            Err(Error::NotSealed)
        ));
    }

    #[test]
    fn default_paths() {
        assert_eq!(
            default_sealed_path(Path::new("a/report.docx")),
            PathBuf::from("a/report.docx.sealed")
        );
        assert_eq!(
            default_unsealed_path(Path::new("a/report.docx.sealed")),
            PathBuf::from("a/report.docx")
        );
        assert_eq!(
            default_unsealed_path(Path::new("a/report.age")),
            PathBuf::from("a/report.age.unsealed")
        );
        assert_eq!(
            default_unsealed_path(Path::new(".sealed")),
            PathBuf::from(".sealed.unsealed")
        );
    }
}
