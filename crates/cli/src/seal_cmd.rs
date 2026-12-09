//! `seal`, `unseal`, `keygen`, `pubkey`, `edit` and `view`.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context};
use inkveil_core::seal::edit::{self, EditOutcome};
use inkveil_core::seal::keys::parse_recipients;
use inkveil_core::seal::secrecy::{ExposeSecret, SecretString};
use inkveil_core::seal::{self, Identities, KeyKind, PublicKey, SealKind, SealTo, UnsealWith};
use inkveil_core::{view, Error};

/// Passphrases shorter than this get a warning.
const SHORT_PASSPHRASE: usize = 12;

#[derive(Debug, clap::Args)]
pub struct RecipientArgs {
    /// Seal to this public key (age1pq1... or age1...). Repeatable.
    #[arg(short = 'r', long = "recipient", value_name = "PUBLIC_KEY")]
    recipients: Vec<String>,

    /// Seal to every public key in this file (one per line, # comments).
    /// Repeatable.
    #[arg(short = 'R', long = "recipients-file", value_name = "FILE")]
    recipient_files: Vec<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub struct IdentityArgs {
    /// Your private key file (from `inkveil keygen` or `age-keygen`).
    /// Repeatable. Not needed for files sealed with a passphrase.
    #[arg(short = 'i', long = "identity", value_name = "KEY_FILE")]
    identities: Vec<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub struct SealArgs {
    /// The file to seal. It is not modified or deleted.
    input: PathBuf,

    /// Where to write the sealed file [default: <input>.sealed].
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Replace the output file if it exists.
    #[arg(short, long)]
    force: bool,

    #[command(flatten)]
    to: RecipientArgs,

    /// Write ASCII text instead of binary (for pasting into email).
    #[arg(short, long)]
    armor: bool,
}

#[derive(Debug, clap::Args)]
pub struct UnsealArgs {
    /// The sealed file.
    input: PathBuf,

    /// Where to write the plaintext [default: the input without `.sealed`].
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Replace the output file if it exists.
    #[arg(short, long)]
    force: bool,

    #[command(flatten)]
    keys: IdentityArgs,
}

#[derive(Debug, clap::Args)]
pub struct KeygenArgs {
    /// Where to write the new private key file.
    #[arg(short, long)]
    output: PathBuf,

    /// Protect the key file with a passphrase (asked for twice).
    #[arg(short, long)]
    protect: bool,

    /// Replace the key file if it exists. The old key is lost for good.
    #[arg(short, long)]
    force: bool,
}

#[derive(Debug, clap::Args)]
pub struct EditArgs {
    /// The sealed file to edit.
    input: PathBuf,

    #[command(flatten)]
    keys: IdentityArgs,

    /// Who to reseal to. Required for files sealed to keys: age does not
    /// record recipients, so give the same ones as when sealing.
    #[command(flatten)]
    to: RecipientArgs,

    /// Do not open the document; just print where it is.
    #[arg(long)]
    no_open: bool,
}

#[derive(Debug, clap::Args)]
pub struct ViewArgs {
    /// A sealed file, or a plain .docx.
    input: PathBuf,

    #[command(flatten)]
    keys: IdentityArgs,
}

pub fn seal_cmd(args: SealArgs) -> anyhow::Result<()> {
    let data = std::fs::read(&args.input)
        .with_context(|| format!("could not read {}", args.input.display()))?;
    if seal::is_sealed(&data) {
        bail!("{} is already sealed", args.input.display());
    }
    drop(data);
    let recipients = read_recipients(&args.to)?;
    let to = if recipients.is_empty() {
        SealTo::Passphrase(new_passphrase("Passphrase to seal with")?)
    } else {
        warn_x25519(&recipients);
        SealTo::Recipients(recipients)
    };
    let output = args
        .output
        .unwrap_or_else(|| seal::default_sealed_path(&args.input));
    seal::seal_file(&args.input, &output, &to, args.armor, args.force)
        .with_context(|| format!("could not seal {}", args.input.display()))?;
    println!("Sealed {}", output.display());
    match &to {
        SealTo::Passphrase(_) => println!("  with a passphrase"),
        SealTo::Recipients(r) => println!("  to {} public key(s)", r.len()),
    }
    println!(
        "  The original {} is unchanged; delete it yourself if you no longer need it.",
        args.input.display()
    );
    Ok(())
}

pub fn unseal_cmd(args: UnsealArgs) -> anyhow::Result<()> {
    let sealed = std::fs::read(&args.input)
        .with_context(|| format!("could not read {}", args.input.display()))?;
    let with = unseal_with(&sealed, &args.keys)?;
    let output = args
        .output
        .unwrap_or_else(|| seal::default_unsealed_path(&args.input));
    seal::unseal_file(&args.input, &output, &with, args.force)
        .with_context(|| format!("could not unseal {}", args.input.display()))?;
    println!("Unsealed to {}", output.display());
    println!("  This copy is not protected. Delete it when you are done.");
    Ok(())
}

pub fn keygen_cmd(args: KeygenArgs) -> anyhow::Result<()> {
    let key = seal::generate_key();
    let protect = if args.protect {
        Some(new_passphrase("Passphrase for the key file")?)
    } else {
        None
    };
    key.write_file(&args.output, protect.as_ref(), args.force)
        .with_context(|| format!("could not write {}", args.output.display()))?;
    println!("Wrote private key to {}", args.output.display());
    if protect.is_none() {
        println!("  It is not passphrase-protected (use --protect for that).");
    }
    println!("  Keep it secret and back it up: without it, files sealed to it cannot be opened.");
    println!();
    println!("Public key (share this; others seal files to you with -r):");
    println!("{}", key.public());
    Ok(())
}

pub fn pubkey_cmd(key_file: &Path) -> anyhow::Result<()> {
    let ids = load_identities(&[key_file.to_path_buf()])?;
    for k in ids.public_keys() {
        println!("{k}");
    }
    Ok(())
}

pub fn edit_cmd(args: EditArgs) -> anyhow::Result<()> {
    let sealed = std::fs::read(&args.input)
        .with_context(|| format!("could not read {}", args.input.display()))?;
    let (with, to) = match seal::seal_kind(&sealed)? {
        SealKind::Passphrase => {
            if !args.to.recipients.is_empty() || !args.to.recipient_files.is_empty() {
                bail!("this file is sealed with a passphrase; -r/-R do not apply");
            }
            let p = prompt_secret("Passphrase: ")?;
            let again = SecretString::from(p.expose_secret().to_owned());
            (UnsealWith::Passphrase(p), SealTo::Passphrase(again))
        }
        SealKind::Keys => {
            let recipients = read_recipients(&args.to)?;
            if recipients.is_empty() {
                bail!(
                    "this file is sealed to keys, and age does not record who they are. \
                     Give everyone who should keep access with -r or -R (for example the \
                     recipients file you sealed with), including yourself"
                );
            }
            let ids = require_identities(&args.keys)?;
            if !ids.public_keys().iter().any(|k| recipients.contains(k)) {
                bail!(
                    "none of your keys (-i) is among the recipients (-r/-R), so you could \
                     not open the file after resealing; add your own public key"
                );
            }
            warn_x25519(&recipients);
            (UnsealWith::Identities(ids), SealTo::Recipients(recipients))
        }
    };

    let session = edit::open_for_edit(&args.input, &with)
        .with_context(|| format!("could not unseal {}", args.input.display()))?;
    println!("Unsealed a temporary copy to {}", session.path().display());
    if args.no_open {
        println!("  Open it, edit, save and close it.");
    } else {
        open_in_default_app(session.path())?;
        println!("  Opened it in your default app. Edit, save and close it.");
    }

    let stdin = std::io::stdin();
    loop {
        print!("Press Enter to reseal, or type d and Enter to discard your changes: ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            bail!("input closed; the temporary copy was wiped and the sealed file left as it was");
        }
        match line.trim() {
            "d" | "D" => {
                session.close();
                println!("Discarded. The sealed file was left as it was.");
                return Ok(());
            }
            "" if session.is_open_elsewhere() => {
                println!(
                    "The document still looks open (its lock file is there). Close it first, \
                     or type r and Enter to reseal anyway."
                );
                continue;
            }
            "" | "r" | "R" => {}
            _ => continue,
        }
        match session.finish(&to) {
            Ok(EditOutcome::Unchanged) => {
                println!("No changes. The sealed file was left as it was.");
            }
            Ok(EditOutcome::Resealed) => println!("Resealed {}", args.input.display()),
            Err(Error::SealedFileChanged(path)) => {
                let copy = conflict_path(&path);
                session
                    .save_sealed_copy(&copy, &to)
                    .with_context(|| format!("could not save your edits to {}", copy.display()))?;
                println!(
                    "{} changed while you were editing, so it was not overwritten.\n\
                     Your edits are sealed in {}",
                    path.display(),
                    copy.display()
                );
            }
            Err(e) => return Err(e.into()),
        }
        session.close();
        println!("The temporary copy was wiped (best-effort; see SECURITY.md).");
        return Ok(());
    }
}

pub fn view_cmd(args: ViewArgs) -> anyhow::Result<()> {
    let data = std::fs::read(&args.input)
        .with_context(|| format!("could not read {}", args.input.display()))?;
    let doc = if seal::is_sealed(&data) {
        let with = unseal_with(&data, &args.keys)?;
        let plaintext = seal::unseal(&data, &with)?;
        view::view_docx(&plaintext)
    } else {
        view::view_docx(&data)
    }
    .with_context(|| format!("could not show {}", args.input.display()))?;
    if let Some(font) = &doc.veiled_font {
        eprintln!(
            "note: this document is veiled ({font}); its text is scrambled outside desktop Word"
        );
    }
    print!("{}", doc.to_markdown());
    Ok(())
}

fn read_recipients(args: &RecipientArgs) -> anyhow::Result<Vec<PublicKey>> {
    let mut out = Vec::new();
    for r in &args.recipients {
        out.push(r.parse::<PublicKey>()?);
    }
    for f in &args.recipient_files {
        let text = std::fs::read_to_string(f)
            .with_context(|| format!("could not read recipients file {}", f.display()))?;
        out.extend(
            parse_recipients(&text)
                .with_context(|| format!("in recipients file {}", f.display()))?,
        );
    }
    Ok(out)
}

fn warn_x25519(recipients: &[PublicKey]) {
    if recipients.iter().any(|k| k.kind() == KeyKind::X25519) {
        eprintln!(
            "note: sealing to classic X25519 keys (age1...). They work, but age recommends \
             post-quantum keys (age1pq1...) for new files: see `inkveil keygen`"
        );
    }
}

fn unseal_with(sealed: &[u8], keys: &IdentityArgs) -> anyhow::Result<UnsealWith> {
    Ok(match seal::seal_kind(sealed)? {
        SealKind::Passphrase => UnsealWith::Passphrase(prompt_secret("Passphrase: ")?),
        SealKind::Keys => UnsealWith::Identities(require_identities(keys)?),
    })
}

fn require_identities(keys: &IdentityArgs) -> anyhow::Result<Identities> {
    if keys.identities.is_empty() {
        bail!("this file is sealed to keys; give your private key file with -i");
    }
    load_identities(&keys.identities)
}

fn load_identities(files: &[PathBuf]) -> anyhow::Result<Identities> {
    let mut all = Identities::default();
    for f in files {
        let bytes =
            std::fs::read(f).with_context(|| format!("could not read key file {}", f.display()))?;
        let ids = Identities::from_bytes(&bytes, || {
            prompt_secret(&format!("Passphrase for key file {}: ", f.display()))
                .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
        })
        .with_context(|| format!("could not load key file {}", f.display()))?;
        all.extend(ids);
    }
    Ok(all)
}

fn prompt_secret(prompt: &str) -> anyhow::Result<SecretString> {
    let s = rpassword::prompt_password(prompt).context("could not read the passphrase")?;
    Ok(SecretString::from(s))
}

fn new_passphrase(what: &str) -> anyhow::Result<SecretString> {
    let p = prompt_secret(&format!("{what}: "))?;
    if p.expose_secret().is_empty() {
        bail!("the passphrase is empty");
    }
    let again = prompt_secret("Repeat it: ")?;
    if p.expose_secret() != again.expose_secret() {
        bail!("the passphrases do not match");
    }
    if p.expose_secret().chars().count() < SHORT_PASSPHRASE {
        eprintln!(
            "warning: short passphrases can be guessed. Several random words are much stronger."
        );
    }
    Ok(p)
}

/// `report.docx.sealed` -> `report.docx.edited.sealed` (or `-2`, `-3`, ...).
fn conflict_path(sealed: &Path) -> PathBuf {
    let stem = seal::default_unsealed_path(sealed);
    for n in 1.. {
        let mut s = stem.as_os_str().to_owned();
        if n == 1 {
            s.push(".edited.sealed");
        } else {
            s.push(format!(".edited-{n}.sealed"));
        }
        let p = PathBuf::from(s);
        if !p.exists() {
            return p;
        }
    }
    stem
}

/// Open `path` with the system's default app for its type. Uses the
/// platform's own launcher; no shell is involved, so file names are passed
/// through unchanged.
fn open_in_default_app(path: &Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(windows)]
    let mut cmd = Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(path)
        .spawn()
        .with_context(|| format!("could not open {}", path.display()))?;
    Ok(())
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
}
