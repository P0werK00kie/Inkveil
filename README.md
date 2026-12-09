# Inkveil

> "Inkveil" is a placeholder name. See [Renaming the project](#renaming-the-project).

Inkveil is a free, open-source, **fully offline** desktop app and command-line tool
for making Microsoft Word (`.docx`) documents harder for AI tools to read.

Nothing is ever uploaded. Inkveil makes no network requests: no telemetry, no update
checks, no remote fonts or scripts.

**Status: early development.** Veil and Seal work from the command line and in the
desktop app. Releases are not code-signed yet (see [Installing](#installing)).

## The two modes

Inkveil is not "AI-proof", and nothing is. Here is exactly what each mode does and
does not do.

### Seal: real encryption

Seal encrypts the whole file into `name.docx.sealed` using the
[age](https://age-encryption.org) format, with a passphrase or with the public keys
of one or more recipients.

- **Protects against:** anyone (person or AI tool) who gets the file but not the
  passphrase or a matching private key. Cloud storage, email, backups and search
  indexers see only ciphertext.
- **Does not protect against:** anyone who can open it. Once someone unseals the
  file, or views it in Inkveil, they can read it, screenshot it, retype it or paste
  it into any tool. While a document is unsealed for editing, a plaintext copy
  exists in a temporary file; Inkveil overwrites and deletes it afterwards, but
  secure deletion is best-effort, especially on SSDs.

#### Using the desktop app

- **Keys:** make a key (optionally protected with a passphrase) or add an existing
  age key file, and make or add recipients files. Share your public key with
  **Save as file…**.
- **Seal:** choose a file, then a recipients file or a passphrase.
- **Open:** choose a `.sealed` file to read it in a read-only viewer, edit it in
  Word (it is resealed when you click **Done**), or save a decrypted copy.
- **Veil:** choose a `.docx` and save a veiled copy.

You can also drop a file on the window. The app remembers which key and recipients
files you added, but never keys, passphrases or documents.

#### Using Seal from the command line

Seal with a passphrase (asked for twice):

```bash
inkveil seal report.docx               # writes report.docx.sealed
inkveil unseal report.docx.sealed      # writes report.docx
```

Or with keys. Each person makes a key pair once and shares the public key:

```bash
inkveil keygen -o ~/inkveil-key.txt --protect   # prints your public key
```

Put everyone's public keys in a recipients file (one per line, `#` comments), then:

```bash
inkveil seal report.docx -R team.txt
inkveil unseal report.docx.sealed -i ~/inkveil-key.txt
inkveil view report.docx.sealed -i ~/inkveil-key.txt    # read without writing plaintext to disk
inkveil edit report.docx.sealed -i ~/inkveil-key.txt -R team.txt
```

`edit` unseals to a private temporary folder, opens the document in your default
app, and reseals it when you press Enter after saving and closing it. age does not
record who a file is sealed to, so `edit` needs the recipients again; it refuses to
reseal without your own key among them.

Keys from `inkveil keygen` are post-quantum hybrid keys (`age1pq1...`, about 2,000
characters, so share them as a file). Existing X25519 age keys (`age1...`) also
work, but the two kinds cannot be mixed in one file. Sealed files and key files are
standard age files: `age -d -i key.txt report.docx.sealed > report.docx` opens them
too (post-quantum keys need a version of age that supports them).

### Veil: AI friction

Veil writes `name.veiled.docx`, a normal Word document that looks right to a person
in desktop Word, while the text stored inside the file is scrambled. It does this
with a per-document "cipher font": the characters in the file are swapped for other
codepoints, and an embedded font draws each substitute as the original letter.

- **Protects against:** casual and automated text extraction, such as copy and
  paste, search indexers, AI assistants that read the document's text, and
  uploading the file to a chatbot. They get gibberish.
- **Does not protect against:** OCR or a screenshot (the rendered page is readable),
  anyone who reverses the embedded font's character mapping, which is possible
  because the font has to be inside the file, and viewers that ignore embedded
  fonts (those show gibberish to people too). It is friction, not encryption.
- **Left readable on purpose:** equations (Office Math), computed field results such
  as page numbers and dates, alt text, charts, diagrams, embedded objects and
  custom document properties. `inkveil veil` lists what it found.
- **Viewer support:** desktop Word on Windows, and Word for Mac 16.17 or later,
  draw the text. Word's comments pane ignores embedded fonts, so comments show as
  boxes there. Word on the web, mobile Word, Google Docs and Apple Pages show
  gibberish.
- **Side effects:** the document is re-fonted to the bundled Noto Sans or Noto
  Serif, so it will look different from the original. Title, subject, keywords,
  description and the thumbnail are cleared unless you pass `--keep-metadata`. The
  original file is never modified.

#### Using Veil

```bash
inkveil veil report.docx            # writes report.veiled.docx
inkveil veil report.docx --notice   # also adds a footer notice: not licensed for AI processing
inkveil inspect report.veiled.docx  # is this file veiled, and with which font?
```

Other options: `--font sans|serif` (default: match the document), `--noise`
(invisible zero-width characters between letters), `--range E000-EFFF` (which
Private Use Area block to use), `--shuffle` (substitute letters with other letters
instead, for software that mishandles the Private Use Area; such files cannot be
re-veiled), `-o` and `--force`. See `inkveil veil --help`.

You can edit a veiled document in desktop Word and save it. Text you type is
stored normally, so run `inkveil veil` on the saved file again: it detects the
earlier veil, keeps the existing substitutions and veils the new text.

## Installing

Download the app or the command-line tool from the
[Releases](../../releases) page. Each release has a `SHA256SUMS` file: check your
download against it before opening it.

```bash
shasum -a 256 -c SHA256SUMS --ignore-missing
```

On Windows, compare the output of `Get-FileHash .\<file>` in PowerShell with the
line for that file.

### Opening unsigned builds

Releases are not code-signed yet, so your system will warn you the first time:

- **Windows:** SmartScreen shows "Windows protected your PC". Click **More info**,
  then **Run anyway**.
- **macOS:** Gatekeeper says the app cannot be opened or is damaged. Right-click (or
  Control-click) Inkveil in Finder, choose **Open**, then **Open** again. If that does
  not work, remove the quarantine flag in Terminal:

  ```bash
  xattr -dr com.apple.quarantine /Applications/Inkveil.app
  ```

  On recent macOS versions you may instead need **System Settings → Privacy &
  Security → Open Anyway**. The CLI may need the same `xattr` command on the
  `inkveil` binary.
- **Linux:** make the AppImage executable (`chmod +x Inkveil_*.AppImage`), or install
  the `.deb` or `.rpm` with your package manager.

Only do this for files whose checksum matches `SHA256SUMS`.

## Building from source

You need Rust (stable, see `rust-toolchain.toml`) and, for the GUI, Node.js 20+ and
the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your
platform (on Linux: WebKitGTK 4.1 and friends).

Nothing is downloaded at run time. Building does fetch Rust crates and npm packages.

### CLI

```bash
cargo build --release
```

The binary is `target/release/inkveil` (`inkveil.exe` on Windows).

### Desktop app

```bash
cd app
npm ci
npm run tauri build
```

Installers end up under `target/release/bundle/`. Without installers,
`npm run build` in `app/` followed by `cargo build --release -p inkveil-app` gives
`target/release/inkveil-app`. For development with live reload, run `npm run app:dev`
from `app/`.

### Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`--workspace` includes the GUI crate, which needs the frontend built first
(`npm ci && npm run build` in `app/`).

More checks that are not part of `cargo test`:

- `tools/check_libreoffice.sh` veils every sample, renders it with headless
  LibreOffice and checks the PDF (needs LibreOffice and poppler-utils). CI runs it
  as an optional job.
- `tools/check_age_interop.sh` checks that sealed files and key files work with the
  reference `age` and `age-keygen` tools in both directions (needs them on `PATH`).
  CI runs it as an optional job.
- Desktop Word is checked by hand: see
  [docs/manual-word-check.md](docs/manual-word-check.md).

### Releases

Pushing a `v*` tag builds every installer, the CLI binaries and `SHA256SUMS`, and
attaches them to a draft GitHub Release. See [docs/releasing.md](docs/releasing.md).

## Project layout

```
crates/core   Seal and Veil logic, no UI, unit-tested
crates/cli    `inkveil` command-line tool (clap)
app/          Tauri v2 desktop app; vanilla TypeScript + Vite frontend
fonts/        Bundled OFL fonts and their licenses
testdata/     Sample .docx files used by the tests
tools/        Test-data generator, the LibreOffice check and the age interop check
docs/         Manual test procedures
```

The crypto layer is format-agnostic, and each document format has its own Veil
module, so `.xlsx` and `.pptx` can be added later.

## Renaming the project

User-visible names in the CLI and GUI come from `inkveil_core::branding::APP_NAME`.
A few places cannot read a Rust constant and must be changed by hand:

- crate and binary names in `Cargo.toml`, `crates/*/Cargo.toml`, `app/src-tauri/Cargo.toml`
- `productName`, `identifier` and window `title` in `app/src-tauri/tauri.conf.json`
- `<title>` in `app/index.html` and `name` in `app/package.json`
- this README and `SECURITY.md`

## Security

See [SECURITY.md](SECURITY.md) for the threat model and how to report a vulnerability.

## License

GPL-3.0-only. See [LICENSE](LICENSE). Bundled fonts are under the SIL Open Font
License; their license files sit next to them in `fonts/`.
