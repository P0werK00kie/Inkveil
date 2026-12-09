//! Public keys (recipients) and private keys (identities) for Seal.
//!
//! Key files use age's own text format, so they work with the `age` tools:
//!
//! ```text
//! # created: 2026-12-09T13:00:00Z
//! # public key: age1pq1...
//! AGE-SECRET-KEY-PQ-1...
//! ```
//!
//! A key file can be protected with a passphrase, in which case it is itself
//! an armored age file (the same as `age-keygen | age -p -a`).

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use age::secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroizing;

use super::{clone_secret, is_sealed, seal, unseal, SealTo, UnsealWith};
use crate::{fsutil, Error, Result};

/// The kind of a key pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyKind {
    /// Hybrid post-quantum (ML-KEM-768 + X25519): `age1pq1...`. The default
    /// for new keys.
    PostQuantum,
    /// Classic X25519: `age1...`. Still supported for existing keys; age
    /// deprecates encrypting to it.
    X25519,
}

/// A public key that files can be sealed to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicKey {
    kind: KeyKind,
    encoded: String,
}

impl PublicKey {
    /// The kind of key.
    pub fn kind(&self) -> KeyKind {
        self.kind
    }

    /// A short form for display: the start and end of the key.
    pub fn short(&self) -> String {
        abbreviate(&self.encoded)
    }

    // X25519 is deprecated by age for new files but kept on purpose so that
    // existing age keys keep working.
    #[allow(deprecated)]
    pub(crate) fn to_age(&self) -> Result<Box<dyn age::Recipient + Send>> {
        let invalid = |reason: &str| Error::InvalidRecipient {
            value: self.short(),
            reason: reason.to_owned(),
        };
        Ok(match self.kind {
            KeyKind::PostQuantum => {
                Box::new(age::pq::Recipient::from_str(&self.encoded).map_err(&invalid)?)
            }
            KeyKind::X25519 => {
                Box::new(age::x25519::Recipient::from_str(&self.encoded).map_err(&invalid)?)
            }
        })
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encoded)
    }
}

impl FromStr for PublicKey {
    type Err = Error;

    // X25519 is deprecated by age for new files but kept on purpose so that
    // existing age keys keep working.
    #[allow(deprecated)]
    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        let invalid = |reason: &str| Error::InvalidRecipient {
            value: abbreviate(s),
            reason: reason.to_owned(),
        };
        if s.starts_with("AGE-SECRET-KEY-") || s.starts_with("AGE-PLUGIN-") {
            // Never echo a private key back.
            return Err(Error::InvalidRecipient {
                value: "(a private key)".into(),
                reason: "this is a private key; give the public key (age1...) instead".into(),
            });
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("age1pq1") {
            age::pq::Recipient::from_str(s).map_err(&invalid)?;
            return Ok(Self {
                kind: KeyKind::PostQuantum,
                encoded: s.to_owned(),
            });
        }
        if lower.starts_with("age1tag") {
            return Err(invalid("hardware-token (tag) keys are not supported"));
        }
        if s.starts_with("ssh-") || s.starts_with("ecdsa-") {
            return Err(invalid("SSH keys are not supported; use an age key"));
        }
        if lower.starts_with("age1") {
            if let Ok(r) = age::x25519::Recipient::from_str(s) {
                return Ok(Self {
                    kind: KeyKind::X25519,
                    encoded: r.to_string(),
                });
            }
            return Err(invalid(
                "not a valid age public key (plugin keys are not supported)",
            ));
        }
        Err(invalid(
            "not an age public key (expected age1pq1... or age1...)",
        ))
    }
}

/// Parse a recipients file: one public key per line; blank lines and lines
/// starting with `#` are ignored.
pub fn parse_recipients(text: &str) -> Result<Vec<PublicKey>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PublicKey::from_str)
        .collect()
}

enum SecretKey {
    PostQuantum(age::pq::Identity),
    X25519(age::x25519::Identity),
}

/// Private keys loaded from one or more key files.
#[derive(Default)]
pub struct Identities {
    keys: Vec<SecretKey>,
}

impl Identities {
    /// Parse the text of an unprotected key file. Error messages never
    /// contain key material.
    pub fn parse(text: &str) -> Result<Self> {
        let mut keys = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad =
                || Error::InvalidIdentity(format!("line {} is not a valid age private key", i + 1));
            if line.starts_with("AGE-PLUGIN-") {
                return Err(Error::InvalidIdentity(format!(
                    "line {}: plugin keys (hardware tokens) are not supported",
                    i + 1
                )));
            }
            if line.starts_with("AGE-SECRET-KEY-PQ-1") {
                keys.push(SecretKey::PostQuantum(
                    age::pq::Identity::from_str(line).map_err(|_| bad())?,
                ));
            } else if line.starts_with("AGE-SECRET-KEY-1") {
                keys.push(SecretKey::X25519(
                    age::x25519::Identity::from_str(line).map_err(|_| bad())?,
                ));
            } else {
                return Err(bad());
            }
        }
        if keys.is_empty() {
            return Err(Error::InvalidIdentity("no private keys found".into()));
        }
        Ok(Self { keys })
    }

    /// Load a key file's bytes. If the file is protected with a passphrase,
    /// `passphrase` is called once to get it.
    pub fn from_bytes(
        bytes: &[u8],
        passphrase: impl FnOnce() -> Result<SecretString>,
    ) -> Result<Self> {
        if is_sealed(bytes) {
            let p = passphrase()?;
            let text = unseal(bytes, &UnsealWith::Passphrase(p))?;
            let text = std::str::from_utf8(&text)
                .map_err(|_| Error::InvalidIdentity("the key file is not text".into()))?;
            return Self::parse(text);
        }
        let text = Zeroizing::new(
            std::str::from_utf8(bytes)
                .map_err(|_| Error::InvalidIdentity("the key file is not text".into()))?
                .to_owned(),
        );
        Self::parse(&text)
    }

    /// Whether a key file's bytes are protected with a passphrase.
    pub fn is_protected(bytes: &[u8]) -> bool {
        is_sealed(bytes)
    }

    /// Add the keys of another set.
    pub fn extend(&mut self, other: Identities) {
        self.keys.extend(other.keys);
    }

    /// Number of private keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether there are no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The public key of every private key.
    pub fn public_keys(&self) -> Vec<PublicKey> {
        self.keys
            .iter()
            .map(|k| match k {
                SecretKey::PostQuantum(id) => PublicKey {
                    kind: KeyKind::PostQuantum,
                    encoded: id.to_public().to_string(),
                },
                SecretKey::X25519(id) => PublicKey {
                    kind: KeyKind::X25519,
                    encoded: id.to_public().to_string(),
                },
            })
            .collect()
    }

    pub(crate) fn as_age(&self) -> Vec<&dyn age::Identity> {
        self.keys
            .iter()
            .map(|k| match k {
                SecretKey::PostQuantum(id) => id as &dyn age::Identity,
                SecretKey::X25519(id) => id as &dyn age::Identity,
            })
            .collect()
    }
}

/// A newly generated post-quantum key pair.
pub struct GeneratedKey {
    identity: age::pq::Identity,
    public: PublicKey,
    created: String,
}

/// Generate a new post-quantum key pair.
pub fn generate_key() -> GeneratedKey {
    let identity = age::pq::Identity::generate();
    let public = PublicKey {
        kind: KeyKind::PostQuantum,
        encoded: identity.to_public().to_string(),
    };
    GeneratedKey {
        identity,
        public,
        created: utc_timestamp(SystemTime::now()),
    }
}

impl GeneratedKey {
    /// The public key, to share with people who will seal files to you.
    pub fn public(&self) -> &PublicKey {
        &self.public
    }

    /// The key file text (unprotected).
    pub fn identity_text(&self) -> SecretString {
        let secret = self.identity.to_string();
        SecretString::from(format!(
            "# created: {}\n# public key: {}\n{}\n",
            self.created,
            self.public,
            secret.expose_secret()
        ))
    }

    /// Write the key file to `path`, readable by its owner only on Unix.
    /// Refuses to replace an existing file unless `overwrite` is set.
    pub fn write_file(
        &self,
        path: &std::path::Path,
        protect: Option<&SecretString>,
        overwrite: bool,
    ) -> Result<()> {
        let bytes = self.file_bytes(protect)?;
        fsutil::write_atomic(path, &bytes, overwrite)
    }

    /// The key file's bytes. With a passphrase, the file is protected: an
    /// armored age file that `age -d` can also open.
    pub fn file_bytes(&self, protect: Option<&SecretString>) -> Result<Zeroizing<Vec<u8>>> {
        let text = self.identity_text();
        match protect {
            None => Ok(Zeroizing::new(text.expose_secret().as_bytes().to_vec())),
            Some(p) => Ok(Zeroizing::new(seal(
                text.expose_secret().as_bytes(),
                &SealTo::Passphrase(clone_secret(p)),
                true,
            )?)),
        }
    }
}

/// `abcdefghij…uvwxyz` for long strings.
fn abbreviate(s: &str) -> String {
    let n = s.chars().count();
    if n <= 40 {
        return s.to_owned();
    }
    let head: String = s.chars().take(20).collect();
    let tail: String = s.chars().skip(n - 10).collect();
    format!("{head}…{tail}")
}

/// RFC 3339 UTC timestamp, without pulling in a date crate.
fn utc_timestamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seal::seal_with_work_factor;
    use std::time::Duration;

    #[test]
    fn generated_key_round_trips_through_its_file() {
        let key = generate_key();
        assert!(key.public().to_string().starts_with("age1pq1"));
        let text = key.identity_text();
        assert!(text.expose_secret().contains("AGE-SECRET-KEY-PQ-1"));
        assert!(text
            .expose_secret()
            .contains(&format!("# public key: {}", key.public())));
        let ids = Identities::parse(text.expose_secret()).unwrap();
        assert_eq!(ids.public_keys(), vec![key.public().clone()]);
    }

    #[test]
    fn multiple_recipients_can_each_open_the_file() {
        let (a, b, c) = (generate_key(), generate_key(), generate_key());
        let to = SealTo::Recipients(vec![a.public().clone(), b.public().clone()]);
        let sealed = seal(b"shared", &to, false).unwrap();
        for k in [&a, &b] {
            let ids = Identities::parse(k.identity_text().expose_secret()).unwrap();
            let out = unseal(&sealed, &UnsealWith::Identities(ids)).unwrap();
            assert_eq!(out.as_slice(), b"shared");
        }
        let other = Identities::parse(c.identity_text().expose_secret()).unwrap();
        assert!(matches!(
            unseal(&sealed, &UnsealWith::Identities(other)),
            Err(Error::NoMatchingKey)
        ));
    }

    #[test]
    #[allow(deprecated)]
    fn x25519_keys_work_but_do_not_mix_with_post_quantum() {
        let classic = age::x25519::Identity::generate();
        let public: PublicKey = classic.to_public().to_string().parse().unwrap();
        assert_eq!(public.kind(), KeyKind::X25519);
        let sealed = seal(b"old key", &SealTo::Recipients(vec![public.clone()]), false).unwrap();
        let ids = Identities::parse(classic.to_string().expose_secret()).unwrap();
        assert_eq!(ids.public_keys(), vec![public.clone()]);
        let out = unseal(&sealed, &UnsealWith::Identities(ids)).unwrap();
        assert_eq!(out.as_slice(), b"old key");

        let pq = generate_key();
        assert!(matches!(
            seal(
                b"x",
                &SealTo::Recipients(vec![public, pq.public().clone()]),
                false
            ),
            Err(Error::IncompatibleRecipients)
        ));
    }

    #[test]
    fn protected_key_file_needs_its_passphrase() {
        let key = generate_key();
        let p = SecretString::from("key passphrase".to_owned());
        // Same as file_bytes(Some(..)), with a fast work factor.
        let bytes = seal_with_work_factor(
            key.identity_text().expose_secret().as_bytes(),
            &SealTo::Passphrase(clone_secret(&p)),
            true,
            Some(10),
        )
        .unwrap();
        assert!(Identities::is_protected(&bytes));
        assert!(!bytes.windows(14).any(|w| w == b"AGE-SECRET-KEY"));
        let ids = Identities::from_bytes(&bytes, || Ok(clone_secret(&p))).unwrap();
        assert_eq!(ids.public_keys(), vec![key.public().clone()]);
        let wrong = Identities::from_bytes(&bytes, || Ok(SecretString::from("nope".to_owned())));
        assert!(matches!(wrong, Err(Error::WrongPassphrase)));
        // Unprotected files never ask for a passphrase.
        let plain = key.file_bytes(None).unwrap();
        let ids = Identities::from_bytes(&plain, || Err(Error::Internal("asked"))).unwrap();
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn bad_key_files_never_echo_secrets() {
        let key = generate_key();
        let secret = key.identity_text();
        let line = secret.expose_secret().lines().last().unwrap().to_owned();
        let damaged = format!("{}X", &line[..line.len() - 1]);
        let err = Identities::parse(&damaged).err().unwrap().to_string();
        assert!(!err.contains(&line[20..40]), "{err}");
        assert!(matches!(
            Identities::parse("# only a comment\n"),
            Err(Error::InvalidIdentity(_))
        ));
        let err = PublicKey::from_str(&line).err().unwrap().to_string();
        assert!(!err.contains(&line[20..40]), "{err}");
        assert!(err.contains("private key"));
    }

    #[test]
    fn recipients_file_and_bad_recipients() {
        let (a, b) = (generate_key(), generate_key());
        let text = format!("# team\n\n{}\n  {}  \n", a.public(), b.public());
        assert_eq!(
            parse_recipients(&text).unwrap(),
            vec![a.public().clone(), b.public().clone()]
        );
        for bad in ["hello", "age1notakey", "ssh-ed25519 AAAA", "age1tag1qqqq"] {
            assert!(
                matches!(
                    PublicKey::from_str(bad),
                    Err(Error::InvalidRecipient { .. })
                ),
                "{bad}"
            );
        }
        // Long keys are abbreviated in errors.
        let long = format!("{}x", a.public());
        let err = PublicKey::from_str(&long).err().unwrap().to_string();
        assert!(err.len() < 200, "{err}");
    }

    #[test]
    fn key_files_are_private_and_never_clobbered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key.txt");
        let key = generate_key();
        key.write_file(&path, None, false).unwrap();
        let ids = Identities::from_bytes(&std::fs::read(&path).unwrap(), || {
            Err(Error::Internal("asked"))
        })
        .unwrap();
        assert_eq!(ids.public_keys(), vec![key.public().clone()]);
        assert!(matches!(
            generate_key().write_file(&path, None, false),
            Err(Error::OutputExists(_))
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn timestamps_are_rfc3339() {
        assert_eq!(utc_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_796_839_041);
        assert_eq!(utc_timestamp(t), "2026-12-09T17:57:21Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400); // 2000-02-29
        assert_eq!(utc_timestamp(leap), "2000-02-29T00:00:00Z");
    }
}
