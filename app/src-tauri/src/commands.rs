//! IPC commands. All file access, dialogs and app launching happen here, in
//! Rust; the webview has no filesystem, dialog or shell permissions.
//!
//! Secrets (passphrases) arrive as JavaScript strings, which cannot be wiped
//! from the webview's memory; on the Rust side they go straight into
//! `SecretString`s, which are wiped when dropped.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use inkveil_core::seal::edit::{self, EditOutcome, EditSession};
use inkveil_core::seal::keys::parse_recipients;
use inkveil_core::seal::secrecy::SecretString;
use inkveil_core::seal::{self, generate_key, Identities, PublicKey, SealKind, SealTo, UnsealWith};
use inkveil_core::{branding, veil, view, Error};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::dto::*;
use crate::platform;
use crate::settings::{self, Settings};

/// The edit session in progress, if any, and who to reseal it to.
#[derive(Default)]
pub struct EditState(pub Mutex<Option<ActiveEdit>>);

pub struct ActiveEdit {
    session: EditSession,
    reseal_to: SealTo,
    sealed_path: PathBuf,
}

impl EditState {
    pub fn is_active(&self) -> bool {
        self.0.lock().map(|g| g.is_some()).unwrap_or(false)
    }
}

/// Run blocking work (file I/O, scrypt, font building) off the main thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| ErrorDto::new("error", format!("background task failed: {e}")))?
}

fn secret(s: String) -> SecretString {
    SecretString::from(s)
}

fn display(p: &Path) -> String {
    p.display().to_string()
}

#[derive(serde::Serialize)]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: branding::APP_NAME,
        version: inkveil_core::VERSION,
    }
}

// ----- Dialogs -----

fn filter_for(kind: &str) -> Option<(&'static str, &'static [&'static str])> {
    match kind {
        "docx" => Some(("Word documents", &["docx"])),
        "sealed" => Some(("Sealed files", &["sealed"])),
        "text" => Some(("Text files", &["txt"])),
        _ => None,
    }
}

/// Native "open file" dialog. `kind` is "docx", "sealed", "text" or "any".
#[tauri::command]
pub async fn pick_file(app: AppHandle, kind: String, title: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let mut d = app.dialog().file().set_title(title);
        if let Some((name, ext)) = filter_for(&kind) {
            d = d.add_filter(name, ext);
        }
        Ok(d.blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| display(&p)))
    })
    .await
}

/// Native "save file" dialog, starting at `suggested`.
#[tauri::command]
pub async fn pick_save(
    app: AppHandle,
    suggested: String,
    title: String,
) -> CmdResult<Option<String>> {
    blocking(move || {
        let suggested = PathBuf::from(suggested);
        let mut d = app.dialog().file().set_title(title);
        if let Some(dir) = suggested.parent().filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        if let Some(name) = suggested.file_name() {
            d = d.set_file_name(name.to_string_lossy());
        }
        Ok(d.blocking_save_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| display(&p)))
    })
    .await
}

#[tauri::command]
pub fn reveal_in_folder(path: String) -> CmdResult<()> {
    Ok(platform::reveal_in_folder(Path::new(&path))?)
}

// ----- Files -----

#[tauri::command]
pub async fn file_info(path: String) -> CmdResult<FileInfo> {
    blocking(move || {
        let p = PathBuf::from(&path);
        let bytes = std::fs::read(&p)?;
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut info = FileInfo {
            path: path.clone(),
            name,
            kind: "other",
            seal_kind: None,
            veiled_font: None,
            default_veil_output: None,
            default_seal_output: Some(display(&seal::default_sealed_path(&p))),
            default_unseal_output: None,
        };
        if seal::is_sealed(&bytes) {
            info.kind = "sealed";
            info.default_seal_output = None;
            info.seal_kind = Some(match seal::seal_kind(&bytes)? {
                SealKind::Passphrase => "passphrase",
                SealKind::Keys => "keys",
            });
            info.default_unseal_output = Some(display(&seal::default_unsealed_path(&p)));
        } else if bytes.starts_with(b"PK\x03\x04") {
            info.kind = "docx";
            info.veiled_font = FileInfo::veil_status(&bytes);
            info.default_veil_output = Some(display(&veil::default_output_path(&p)));
        }
        Ok(info)
    })
    .await
}

// ----- Veil -----

#[tauri::command]
pub async fn veil_file(
    input: String,
    output: String,
    options: VeilOptionsDto,
    overwrite: bool,
) -> CmdResult<VeilReportDto> {
    blocking(move || {
        let opts = options.to_options()?;
        let output = PathBuf::from(output);
        let (out, report) = veil::veil_file(Path::new(&input), Some(&output), &opts, overwrite)?;
        Ok(VeilReportDto::new(display(&out), &report))
    })
    .await
}

// ----- Keys -----

fn load_key_files(files: Vec<KeyFileDto>) -> CmdResult<Identities> {
    let mut all = Identities::default();
    for f in files {
        let bytes =
            std::fs::read(&f.path).map_err(|e| ErrorDto::from(e).with_path(f.path.clone()))?;
        let path = f.path.clone();
        let pass = f.passphrase;
        let ids = Identities::from_bytes(&bytes, move || {
            pass.map(secret).ok_or(Error::NeedsPassphrase)
        })
        .map_err(|e| match e {
            Error::NeedsPassphrase => ErrorDto::new(
                "key_passphrase_needed",
                "This key file is protected with a passphrase.",
            )
            .with_path(path.clone()),
            Error::WrongPassphrase => ErrorDto::new(
                "wrong_key_passphrase",
                "Wrong passphrase for this key file.",
            )
            .with_path(path.clone()),
            other => ErrorDto::from(other).with_path(path.clone()),
        })?;
        all.extend(ids);
    }
    Ok(all)
}

fn unlock_for(sealed: &[u8], unlock: UnlockDto) -> CmdResult<UnsealWith> {
    match seal::seal_kind(sealed)? {
        SealKind::Passphrase => match unlock.passphrase {
            Some(p) if !p.is_empty() => Ok(UnsealWith::Passphrase(secret(p))),
            _ => Err(ErrorDto::new("passphrase_needed", "Enter the passphrase.")),
        },
        SealKind::Keys => {
            if unlock.key_files.is_empty() {
                return Err(ErrorDto::new(
                    "key_needed",
                    "This file is sealed to keys. Choose your private key file.",
                ));
            }
            Ok(UnsealWith::Identities(load_key_files(unlock.key_files)?))
        }
    }
}

fn recipients_from(files: &[String], keys: &[String]) -> CmdResult<Vec<PublicKey>> {
    let mut out = Vec::new();
    for f in files {
        let text =
            std::fs::read_to_string(f).map_err(|e| ErrorDto::from(e).with_path(f.clone()))?;
        out.extend(parse_recipients(&text).map_err(|e| ErrorDto::from(e).with_path(f.clone()))?);
    }
    for k in keys.iter().filter(|k| !k.trim().is_empty()) {
        out.push(k.parse()?);
    }
    Ok(out)
}

fn seal_to(to: SealToDto) -> CmdResult<SealTo> {
    if let Some(p) = to.passphrase {
        if p.is_empty() {
            return Err(ErrorDto::new("passphrase_needed", "Enter a passphrase."));
        }
        return Ok(SealTo::Passphrase(secret(p)));
    }
    let recipients = recipients_from(&to.recipient_files, &to.recipients)?;
    if recipients.is_empty() {
        return Err(ErrorDto::new(
            "recipients_needed",
            "Choose at least one recipients file or public key.",
        ));
    }
    Ok(SealTo::Recipients(recipients))
}

#[tauri::command]
pub async fn generate_key_file(path: String, passphrase: Option<String>) -> CmdResult<String> {
    blocking(move || {
        let key = generate_key();
        let protect = passphrase.filter(|p| !p.is_empty()).map(secret);
        // Never replace an existing key file: that key would be lost.
        key.write_file(Path::new(&path), protect.as_ref(), false)?;
        Ok(key.public().to_string())
    })
    .await
}

#[tauri::command]
pub async fn key_info(path: String, passphrase: Option<String>) -> CmdResult<KeyInfo> {
    blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| ErrorDto::from(e).with_path(path.clone()))?;
        let protected = Identities::is_protected(&bytes);
        if protected && passphrase.is_none() {
            return Ok(KeyInfo {
                path,
                protected,
                public_keys: vec![],
            });
        }
        let ids = load_key_files(vec![KeyFileDto {
            path: path.clone(),
            passphrase,
        }])?;
        Ok(KeyInfo {
            path,
            protected,
            public_keys: ids.public_keys().iter().map(ToString::to_string).collect(),
        })
    })
    .await
}

#[tauri::command]
pub async fn recipients_info(path: String) -> CmdResult<RecipientsInfo> {
    blocking(move || {
        let keys = recipients_from(std::slice::from_ref(&path), &[])?;
        Ok(RecipientsInfo {
            path,
            count: keys.len(),
        })
    })
    .await
}

/// Write a recipients file from public keys (each one validated).
#[tauri::command]
pub async fn save_recipients_file(path: String, keys: Vec<String>) -> CmdResult<usize> {
    blocking(move || {
        let keys = recipients_from(&[], &keys)?;
        if keys.is_empty() {
            return Err(ErrorDto::new(
                "recipients_needed",
                "Add at least one public key.",
            ));
        }
        let mut text = format!(
            "# {} recipients: one public key per line\n",
            branding::APP_NAME
        );
        for k in &keys {
            text.push_str(&k.to_string());
            text.push('\n');
        }
        std::fs::write(&path, text)?;
        Ok(keys.len())
    })
    .await
}

// ----- Seal -----

#[tauri::command]
pub async fn seal_file(
    input: String,
    output: String,
    to: SealToDto,
    armor: bool,
    overwrite: bool,
) -> CmdResult<String> {
    blocking(move || {
        let data = std::fs::read(&input)?;
        if seal::is_sealed(&data) {
            return Err(ErrorDto::new(
                "already_sealed",
                "This file is already sealed.",
            ));
        }
        drop(data);
        let to = seal_to(to)?;
        seal::seal_file(Path::new(&input), Path::new(&output), &to, armor, overwrite)?;
        Ok(output)
    })
    .await
}

#[tauri::command]
pub async fn unseal_file(
    input: String,
    output: String,
    unlock: UnlockDto,
    overwrite: bool,
) -> CmdResult<String> {
    blocking(move || {
        let sealed = std::fs::read(&input)?;
        let with = unlock_for(&sealed, unlock)?;
        seal::unseal_file(Path::new(&input), Path::new(&output), &with, overwrite)?;
        Ok(output)
    })
    .await
}

// ----- Viewer -----

#[tauri::command]
pub async fn view_file(path: String, unlock: UnlockDto) -> CmdResult<DocumentDto> {
    blocking(move || {
        let bytes = std::fs::read(&path)?;
        let doc = if seal::is_sealed(&bytes) {
            let with = unlock_for(&bytes, unlock)?;
            let plaintext = seal::unseal(&bytes, &with)?;
            view::view_docx(&plaintext)?
        } else {
            view::view_docx(&bytes)?
        };
        Ok(DocumentDto::from(&doc))
    })
    .await
}

// ----- Edit -----

#[tauri::command]
pub async fn edit_start(
    state: State<'_, EditState>,
    path: String,
    unlock: UnlockDto,
    reseal_to: SealToDto,
) -> CmdResult<EditStarted> {
    if state.is_active() {
        return Err(ErrorDto::new(
            "edit_in_progress",
            "Another document is being edited. Finish or discard it first.",
        ));
    }
    let active = blocking(move || {
        let sealed_path = PathBuf::from(&path);
        let bytes = std::fs::read(&sealed_path)?;
        let (with, to) = match seal::seal_kind(&bytes)? {
            SealKind::Passphrase => {
                let p = unlock
                    .passphrase
                    .clone()
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| ErrorDto::new("passphrase_needed", "Enter the passphrase."))?;
                (
                    UnsealWith::Passphrase(secret(p.clone())),
                    SealTo::Passphrase(secret(p)),
                )
            }
            SealKind::Keys => {
                let recipients =
                    recipients_from(&reseal_to.recipient_files, &reseal_to.recipients)?;
                if recipients.is_empty() {
                    return Err(ErrorDto::new(
                        "recipients_needed",
                        "Choose who can open the file after editing (age does not record \
                         recipients): the same recipients file you sealed it with.",
                    ));
                }
                let UnsealWith::Identities(ids) = unlock_for(&bytes, unlock)? else {
                    return Err(ErrorDto::new("error", "unexpected unlock kind"));
                };
                if !ids.public_keys().iter().any(|k| recipients.contains(k)) {
                    return Err(ErrorDto::new(
                        "lockout",
                        "Your key is not among the recipients, so you could not open the \
                         file after editing. Add your own public key to the list.",
                    ));
                }
                (UnsealWith::Identities(ids), SealTo::Recipients(recipients))
            }
        };
        let session = edit::open_for_edit(&sealed_path, &with)?;
        platform::open_in_default_app(session.path())?;
        Ok(ActiveEdit {
            session,
            reseal_to: to,
            sealed_path,
        })
    })
    .await?;
    let started = EditStarted {
        temp_path: display(active.session.path()),
        sealed_path: display(&active.sealed_path),
    };
    let mut guard = state
        .0
        .lock()
        .map_err(|_| ErrorDto::new("error", "edit state is unavailable"))?;
    *guard = Some(active);
    Ok(started)
}

#[tauri::command]
pub fn edit_status(state: State<'_, EditState>) -> CmdResult<Option<EditStatus>> {
    let guard = state
        .0
        .lock()
        .map_err(|_| ErrorDto::new("error", "edit state is unavailable"))?;
    let Some(active) = guard.as_ref() else {
        return Ok(None);
    };
    Ok(Some(EditStatus {
        open_elsewhere: active.session.is_open_elsewhere(),
        changed: active.session.has_changes().unwrap_or(true),
    }))
}

/// Reseal (if changed) and wipe the temporary copy. With `force`, reseal
/// even though the editor's lock file is still there.
#[tauri::command]
pub fn edit_finish(state: State<'_, EditState>, force: bool) -> CmdResult<EditFinished> {
    let mut guard = state
        .0
        .lock()
        .map_err(|_| ErrorDto::new("error", "edit state is unavailable"))?;
    let Some(active) = guard.as_ref() else {
        return Err(ErrorDto::new("no_edit", "No document is being edited."));
    };
    if !force && active.session.is_open_elsewhere() {
        return Err(ErrorDto::new(
            "still_open",
            "The document still looks open. Save and close it in Word first.",
        ));
    }
    let result = match active.session.finish(&active.reseal_to) {
        Ok(EditOutcome::Unchanged) => EditFinished::Unchanged,
        Ok(EditOutcome::Resealed) => EditFinished::Resealed {
            path: display(&active.sealed_path),
        },
        Err(Error::SealedFileChanged(original)) => {
            let copy = conflict_path(&original);
            active.session.save_sealed_copy(&copy, &active.reseal_to)?;
            EditFinished::SavedCopy {
                path: display(&copy),
                original: display(&original),
            }
        }
        // Keep the session (and the user's edits) on any other error.
        Err(e) => return Err(e.into()),
    };
    if let Some(active) = guard.take() {
        active.session.close();
    }
    Ok(result)
}

#[tauri::command]
pub fn edit_discard(state: State<'_, EditState>) -> CmdResult<()> {
    let mut guard = state
        .0
        .lock()
        .map_err(|_| ErrorDto::new("error", "edit state is unavailable"))?;
    if let Some(active) = guard.take() {
        active.session.close();
    }
    Ok(())
}

/// `report.docx.sealed` -> `report.docx.edited.sealed` (or `-2`, ...).
fn conflict_path(sealed: &Path) -> PathBuf {
    let stem = seal::default_unsealed_path(sealed);
    let mut n = 1u32;
    loop {
        let mut s = stem.as_os_str().to_owned();
        if n == 1 {
            s.push(".edited.sealed");
        } else {
            s.push(format!(".edited-{n}.sealed"));
        }
        let p = PathBuf::from(s);
        if !p.exists() || n > 999 {
            return p;
        }
        n += 1;
    }
}

// ----- Settings -----

fn config_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    app.path()
        .app_config_dir()
        .map_err(|e| ErrorDto::new("error", format!("no settings folder: {e}")))
}

#[tauri::command]
pub fn settings_get(app: AppHandle) -> CmdResult<Settings> {
    Ok(settings::load(&config_dir(&app)?))
}

#[tauri::command]
pub fn settings_set(app: AppHandle, settings: Settings) -> CmdResult<()> {
    Ok(settings::save(&config_dir(&app)?, &settings)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_paths_do_not_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let sealed = dir.path().join("a.docx.sealed");
        let first = conflict_path(&sealed);
        assert_eq!(first, dir.path().join("a.docx.edited.sealed"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(
            conflict_path(&sealed),
            dir.path().join("a.docx.edited-2.sealed")
        );
    }

    #[test]
    fn seal_to_needs_a_passphrase_or_recipients() {
        assert_eq!(
            seal_to(SealToDto::default()).err().unwrap().code,
            "recipients_needed"
        );
        let empty = SealToDto {
            passphrase: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(seal_to(empty).err().unwrap().code, "passphrase_needed");
        let key = generate_key();
        let ok = SealToDto {
            recipients: vec![key.public().to_string()],
            ..Default::default()
        };
        assert!(matches!(seal_to(ok), Ok(SealTo::Recipients(r)) if r.len() == 1));
    }

    #[test]
    fn protected_key_files_ask_for_their_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.txt");
        let key = generate_key();
        let p = secret("a long key passphrase".into());
        key.write_file(&path, Some(&p), false).unwrap();
        let path_s = display(&path);
        let err = load_key_files(vec![KeyFileDto {
            path: path_s.clone(),
            passphrase: None,
        }])
        .err()
        .unwrap();
        assert_eq!(err.code, "key_passphrase_needed");
        assert_eq!(err.path.as_deref(), Some(path_s.as_str()));
        let err = load_key_files(vec![KeyFileDto {
            path: path_s.clone(),
            passphrase: Some("wrong".into()),
        }])
        .err()
        .unwrap();
        assert_eq!(err.code, "wrong_key_passphrase");
        let ids = load_key_files(vec![KeyFileDto {
            path: path_s,
            passphrase: Some("a long key passphrase".into()),
        }])
        .unwrap();
        assert_eq!(ids.public_keys(), vec![key.public().clone()]);
    }
}
