# Inkveil

> "Inkveil" is a placeholder name. See [Renaming the project](#renaming-the-project).

Inkveil is a free, open-source, **fully offline** desktop app and command-line tool
for making Microsoft Word (`.docx`) documents harder for AI tools to read.

Nothing is ever uploaded. Inkveil makes no network requests: no telemetry, no update
checks, no remote fonts or scripts.

**Status: early development (Phase 0, scaffold).** Neither mode works yet. The
descriptions below say what each mode is designed to do.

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
- **Side effects:** the document is re-fonted to the bundled Noto Sans or Noto
  Serif, so it will look different from the original. The original file is never
  modified.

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

Installers end up under `target/release/bundle/`. For development, run
`npm run tauri dev` from `app/`.

### Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`--workspace` includes the GUI crate, which needs the frontend built first
(`npm ci && npm run build` in `app/`).

## Project layout

```
crates/core   Seal and Veil logic, no UI, unit-tested
crates/cli    `inkveil` command-line tool (clap)
app/          Tauri v2 desktop app; vanilla TypeScript + Vite frontend
fonts/        Bundled OFL fonts and their licenses
testdata/     Sample .docx files used by the tests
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
