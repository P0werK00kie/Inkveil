//! Unseal → edit → reseal.
//!
//! [`open_for_edit`] decrypts a sealed file into a fresh private temporary
//! directory, under its original name so the editing app shows a sensible
//! title. The caller opens it in an app and waits for the user. Then
//! [`EditSession::finish`] reseals it over the sealed file, or leaves the
//! sealed file alone if nothing changed. If resealing fails, the session is
//! still there, so the edits can be saved with
//! [`EditSession::save_sealed_copy`]. Closing or dropping the session
//! overwrites every file in the temporary directory with zeros and deletes
//! the directory.
//!
//! Wiping is best-effort: SSDs, filesystem snapshots, backups, swap and the
//! editing app's own autosave and recovery files can keep copies. SECURITY.md
//! says so.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::{
    default_unsealed_path, is_armored, seal, seal_kind, unseal, SealKind, SealTo, UnsealWith,
};
use crate::{fsutil, Error, Result};

/// What [`EditSession::finish`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOutcome {
    /// The document was not changed; the sealed file was left as it was.
    Unchanged,
    /// The edited document was sealed over the original sealed file.
    Resealed,
}

/// An unsealed copy of a sealed file, being edited.
pub struct EditSession {
    dir: Option<tempfile::TempDir>,
    path: PathBuf,
    sealed_path: PathBuf,
    sealed_bytes: Vec<u8>,
    original: Zeroizing<Vec<u8>>,
    armor: bool,
    kind: SealKind,
}

/// Unseal `sealed_path` into a private temporary directory for editing.
pub fn open_for_edit(sealed_path: &Path, with: &UnsealWith) -> Result<EditSession> {
    let sealed_bytes = fs::read(sealed_path)?;
    let kind = seal_kind(&sealed_bytes)?;
    let armor = is_armored(&sealed_bytes);
    let original = unseal(&sealed_bytes, with)?;

    let dir = tempfile::Builder::new().prefix("inkveil-edit-").tempdir()?;
    // Make the directory private before any plaintext goes into it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    }
    let name = sealed_path
        .file_name()
        .map(|n| default_unsealed_path(Path::new(n)))
        .unwrap_or_else(|| PathBuf::from("document"));
    let path = dir.path().join(name);
    write_private(&path, &original)?;

    Ok(EditSession {
        dir: Some(dir),
        path,
        sealed_path: sealed_path.to_path_buf(),
        sealed_bytes,
        original,
        armor,
        kind,
    })
}

impl EditSession {
    /// The unsealed copy to open in an editor.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How the file was sealed, which decides what to reseal it to.
    pub fn kind(&self) -> SealKind {
        self.kind
    }

    /// Whether an editor still has the document open, judged by the lock
    /// files Word (`~$…`) and LibreOffice (`.~lock.…#`) leave next to it.
    pub fn is_open_elsewhere(&self) -> bool {
        let Some(dir) = &self.dir else {
            return false;
        };
        fs::read_dir(dir.path())
            .map(|entries| {
                entries.flatten().any(|e| {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("~$") || name.starts_with(".~lock.")
                })
            })
            .unwrap_or(false)
    }

    /// Whether the unsealed copy differs from what was unsealed.
    pub fn has_changes(&self) -> Result<bool> {
        Ok(*self.read_current()? != *self.original)
    }

    /// Reseal the edited copy over the sealed file, unless nothing changed.
    /// The temporary copy stays until the session is closed or dropped.
    pub fn finish(&self, to: &SealTo) -> Result<EditOutcome> {
        let current = self.read_current()?;
        if *current == *self.original {
            return Ok(EditOutcome::Unchanged);
        }
        // Do not overwrite a sealed file that changed in the meantime (for
        // example, a colleague synced a new version).
        let on_disk = fs::read(&self.sealed_path).unwrap_or_default();
        if on_disk != self.sealed_bytes {
            return Err(Error::SealedFileChanged(self.sealed_path.clone()));
        }
        let sealed = seal(&current, to, self.armor)?;
        fsutil::write_atomic(&self.sealed_path, &sealed, true)?;
        Ok(EditOutcome::Resealed)
    }

    /// Seal the edited copy to a new file, for when [`finish`](Self::finish)
    /// cannot overwrite the original. Never replaces an existing file.
    pub fn save_sealed_copy(&self, output: &Path, to: &SealTo) -> Result<()> {
        let current = self.read_current()?;
        let sealed = seal(&current, to, self.armor)?;
        fsutil::write_atomic(output, &sealed, false)
    }

    /// Wipe and delete the temporary copy (also done on drop).
    pub fn close(self) {}

    fn read_current(&self) -> Result<Zeroizing<Vec<u8>>> {
        match fs::read(&self.path) {
            Ok(b) => Ok(Zeroizing::new(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(Error::EditedFileMissing(self.path.clone()))
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for EditSession {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.take() {
            wipe_dir(dir.path());
            // Removing the directory is best-effort too.
            let _ = dir.close();
        }
    }
}

/// Create `path` (which must not exist) readable by its owner only, and
/// write `data` to it.
fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

/// Overwrite every regular file under `dir` with zeros (best-effort).
fn wipe_dir(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ty) = entry.file_type() else { continue };
        let path = entry.path();
        if ty.is_dir() {
            wipe_dir(&path);
        } else if ty.is_file() {
            wipe_file(&path);
        }
    }
}

fn wipe_file(path: &Path) {
    let Ok(len) = fs::metadata(path).map(|m| m.len()) else {
        return;
    };
    let Ok(mut f) = fs::OpenOptions::new().write(true).open(path) else {
        return;
    };
    let zeros = [0u8; 64 * 1024];
    let mut left = len;
    while left > 0 {
        let n = left.min(zeros.len() as u64) as usize;
        if f.write_all(&zeros[..n]).is_err() {
            return;
        }
        left -= n as u64;
    }
    let _ = f.sync_all();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seal::{generate_key, Identities};
    use age::secrecy::ExposeSecret;

    struct Fixture {
        _dir: tempfile::TempDir,
        sealed: PathBuf,
        key: crate::seal::GeneratedKey,
    }

    impl Fixture {
        fn new(content: &[u8]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let sealed = dir.path().join("report.docx.sealed");
            let key = generate_key();
            let bytes = seal(content, &self_to(&key), false).unwrap();
            fs::write(&sealed, bytes).unwrap();
            Self {
                _dir: dir,
                sealed,
                key,
            }
        }
        fn with(&self) -> UnsealWith {
            UnsealWith::Identities(
                Identities::parse(self.key.identity_text().expose_secret()).unwrap(),
            )
        }
        fn to(&self) -> SealTo {
            self_to(&self.key)
        }
    }

    fn self_to(key: &crate::seal::GeneratedKey) -> SealTo {
        SealTo::Recipients(vec![key.public().clone()])
    }

    #[test]
    fn unchanged_edit_leaves_the_sealed_file_alone() {
        let fx = Fixture::new(b"original");
        let before = fs::read(&fx.sealed).unwrap();
        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        assert_eq!(session.path().file_name().unwrap(), "report.docx");
        assert_eq!(fs::read(session.path()).unwrap(), b"original");
        assert_eq!(session.kind(), SealKind::Keys);
        let tmp = session.path().parent().unwrap().to_path_buf();
        assert_eq!(session.finish(&fx.to()).unwrap(), EditOutcome::Unchanged);
        session.close();
        assert_eq!(fs::read(&fx.sealed).unwrap(), before);
        assert!(!tmp.exists(), "temporary directory was not removed");
    }

    #[test]
    fn changed_edit_is_resealed_and_the_copy_wiped() {
        let fx = Fixture::new(b"original");
        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        fs::write(session.path(), b"edited text").unwrap();
        // Simulate an editor's lock file, which must be wiped too.
        let lock = session.path().with_file_name("~$port.docx");
        fs::write(&lock, b"lock").unwrap();
        assert!(session.is_open_elsewhere());
        assert!(session.has_changes().unwrap());
        let tmp = session.path().parent().unwrap().to_path_buf();
        assert_eq!(session.finish(&fx.to()).unwrap(), EditOutcome::Resealed);
        assert!(
            tmp.exists(),
            "copy wiped before the caller closed the session"
        );
        session.close();
        assert!(!tmp.exists());
        let sealed = fs::read(&fx.sealed).unwrap();
        assert_eq!(
            unseal(&sealed, &fx.with()).unwrap().as_slice(),
            b"edited text"
        );
    }

    #[test]
    fn missing_copy_or_changed_sealed_file_is_refused() {
        let fx = Fixture::new(b"original");
        let before = fs::read(&fx.sealed).unwrap();

        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        fs::remove_file(session.path()).unwrap();
        assert!(matches!(
            session.finish(&fx.to()),
            Err(Error::EditedFileMissing(_))
        ));
        assert_eq!(fs::read(&fx.sealed).unwrap(), before);

        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        fs::write(session.path(), b"mine").unwrap();
        fs::write(&fx.sealed, b"someone else's version").unwrap();
        assert!(matches!(
            session.finish(&fx.to()),
            Err(Error::SealedFileChanged(_))
        ));
        assert_eq!(fs::read(&fx.sealed).unwrap(), b"someone else's version");
        // The edits survive and can be sealed elsewhere.
        let copy = fx.sealed.with_file_name("report.edited.docx.sealed");
        session.save_sealed_copy(&copy, &fx.to()).unwrap();
        let bytes = fs::read(&copy).unwrap();
        assert_eq!(unseal(&bytes, &fx.with()).unwrap().as_slice(), b"mine");
    }

    #[test]
    fn discard_wipes_without_resealing() {
        let fx = Fixture::new(b"original");
        let before = fs::read(&fx.sealed).unwrap();
        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        fs::write(session.path(), b"changed").unwrap();
        let tmp = session.path().parent().unwrap().to_path_buf();
        session.close();
        assert!(!tmp.exists());
        assert_eq!(fs::read(&fx.sealed).unwrap(), before);
    }

    #[test]
    fn armor_is_kept_when_resealing() {
        let dir = tempfile::tempdir().unwrap();
        let sealed_path = dir.path().join("notes.txt.sealed");
        let key = generate_key();
        fs::write(&sealed_path, seal(b"a", &self_to(&key), true).unwrap()).unwrap();
        let with = || {
            UnsealWith::Identities(Identities::parse(key.identity_text().expose_secret()).unwrap())
        };
        let session = open_for_edit(&sealed_path, &with()).unwrap();
        fs::write(session.path(), b"b").unwrap();
        session.finish(&self_to(&key)).unwrap();
        let bytes = fs::read(&sealed_path).unwrap();
        assert!(is_armored(&bytes));
        assert_eq!(unseal(&bytes, &with()).unwrap().as_slice(), b"b");
    }

    #[cfg(unix)]
    #[test]
    fn unsealed_copy_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fixture::new(b"original");
        let session = open_for_edit(&fx.sealed, &fx.with()).unwrap();
        let mode = fs::metadata(session.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let dir_mode = fs::metadata(session.path().parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o077, 0);
    }
}
