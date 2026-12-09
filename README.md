<div align="center">

<img src="app/src-tauri/icons/128x128@2x.png" alt="Inkveil icon" width="112" height="112">

# Inkveil

**Keep your Word documents away from AI tools, without uploading them anywhere.**

A free, open-source desktop app and command-line tool for Windows, macOS and Linux.

[![Release](https://img.shields.io/github/v/release/P0werK00kie/Inkveil?include_prereleases&color=8650f5&label=release)](../../releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-8650f5)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-9b6dff)
![Offline](https://img.shields.io/badge/network-none-2ea043)
![Built with Rust and Tauri](https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-555)

[**Download**](../../releases) · [Seal](#seal) · [Veil](#veil) · [Install help](#installing) · [Build from source](#building-from-source) · [Security](SECURITY.md)

<br>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/app-light.jpg">
  <img src="docs/images/app-dark.jpg" alt="The Inkveil app: choose a file, choose Seal, Veil or Read, set options, done." width="820">
</picture>

</div>

> [!NOTE]
> **Early development.** Seal and Veil work in the app and from the command line.
> Releases are not code-signed yet, so your system will warn you the first time
> you open one ([here's how to get past it](#opening-unsigned-builds)).
> "Inkveil" is a placeholder name ([renaming](#renaming-the-project)).

## ✨ Why Inkveil

- 🔒 **Fully offline.** No uploads, telemetry, update checks, remote fonts or scripts.
- 🧭 **Step by step.** Drop a file, pick what to do, done. The app only offers what fits the file.
- 🧾 **Honest about limits.** Every screen says what it protects against *and what it doesn't*.
- 🗝️ **Standard encryption.** Sealed files are plain [age](https://age-encryption.org) files that other age tools can open.
- 📄 **Your original stays untouched.** Inkveil always writes a new file.
- 🌗 **Light and dark mode.** Dark by default.

## 🧩 Two modes, at a glance

Inkveil is **not** "AI-proof", and nothing is. Pick the mode that fits what you need.

| | 🔐 **Seal** | 🎭 **Veil** |
|---|---|---|
| **What it does** | Encrypts the whole file | Makes a copy whose stored text is scrambled, but which still looks normal in desktop Word |
| **Output** | `name.docx.sealed` | `name.veiled.docx` |
| **Who can read it** | Only people with the passphrase or a matching key | Anyone who opens it in desktop Word |
| **Stops** | Anyone who gets the file without the key: people, cloud drives, email scanners, AI tools | Copy-paste, search indexers and AI tools that read the document's text |
| **Does not stop** | Someone who *can* open it from reading, screenshotting or forwarding it | OCR or screenshots, someone reversing the embedded font, viewers that ignore embedded fonts |
| **Strength** | Real encryption | Friction, not encryption |

---

<a id="seal"></a>

## 🔐 Seal: real encryption

Seal encrypts the whole file into `name.docx.sealed` using the
[age](https://age-encryption.org) format, with a passphrase or with the public keys
of one or more recipients.

> [!TIP]
> **Protects against** anyone (person or AI tool) who gets the file but not the
> passphrase or a matching private key. Cloud storage, email, backups and search
> indexers see only ciphertext.

> [!WARNING]
> **Does not protect against** anyone who can open it. Once someone unseals the
> file, or views it in Inkveil, they can read it, screenshot it, retype it or paste
> it into any tool. While a document is unsealed for editing, a plaintext copy
> exists in a temporary file; Inkveil overwrites and deletes it afterwards, but
> secure deletion is best-effort, especially on SSDs.

### In the desktop app

1. **Choose a file:** drop it on the window or click to browse.
2. **Choose what to do:**
   - A Word document: **Seal**, **Veil** or **Read**.
   - A `.sealed` file: **Read** it in a read-only viewer, **Edit in Word** (it is sealed again when you click **Done**), or **Decrypt** to save an ordinary copy.
3. **Set the options:** a passphrase, or a recipients file of people's public keys.
4. **Done:** show the new file in its folder, or start over.

On the **Keys** page you make a key (optionally protected with a passphrase) or add
an existing age key file, and make or add recipients files. Share your public key
with **Save as file…**. The app remembers which key and recipients files you added,
but never keys, passphrases or documents.

<details>
<summary><b>From the command line</b></summary>

<br>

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

</details>

<details>
<summary><b>About the keys</b></summary>

<br>

Keys from `inkveil keygen` are post-quantum hybrid keys (`age1pq1...`, about 2,000
characters, so share them as a file). Existing X25519 age keys (`age1...`) also
work, but the two kinds cannot be mixed in one file. Sealed files and key files are
standard age files: `age -d -i key.txt report.docx.sealed > report.docx` opens them
too (post-quantum keys need a version of age that supports them).

</details>

---

<a id="veil"></a>

## 🎭 Veil: AI friction

Veil writes `name.veiled.docx`, a normal Word document that looks right to a person
in desktop Word, while the text stored inside the file is scrambled. It does this
with a per-document "cipher font": the characters in the file are swapped for other
codepoints, and an embedded font draws each substitute as the original letter.

> [!TIP]
> **Protects against** casual and automated text extraction, such as copy and
> paste, search indexers, AI assistants that read the document's text, and
> uploading the file to a chatbot. They get gibberish.

> [!WARNING]
> **Does not protect against** OCR or a screenshot (the rendered page is readable),
> anyone who reverses the embedded font's character mapping, which is possible
> because the font has to be inside the file, and viewers that ignore embedded
> fonts (those show gibberish to people too). It is friction, not encryption.

- **Left readable on purpose:** equations (Office Math), computed field results such
  as page numbers and dates, alt text, charts, diagrams, embedded objects and
  custom document properties. `inkveil veil` lists what it found.
- **Where it looks right:** desktop Word on Windows, and Word for Mac 16.17 or
  later. Word's comments pane ignores embedded fonts, so comments show as boxes
  there. Word on the web, mobile Word, Google Docs and Apple Pages show gibberish.
- **Side effects:** the document is re-fonted to the bundled Noto Sans or Noto
  Serif, so it will look different from the original. Title, subject, keywords,
  description and the thumbnail are cleared unless you pass `--keep-metadata`. The
  original file is never modified.

<details>
<summary><b>From the command line</b></summary>

<br>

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

</details>

---

<a id="installing"></a>

## 📦 Installing

Grab the file for your system from the [**Releases**](../../releases) page:

| System | Desktop app | Command-line tool |
|---|---|---|
| 🪟 **Windows** (64-bit) | `.exe` installer or `.msi` | `inkveil-…-x86_64-pc-windows-msvc.zip` |
| 🍎 **macOS** (Apple Silicon and Intel) | `.dmg` | `inkveil-…-universal-apple-darwin.tar.gz` |
| 🐧 **Linux** (64-bit) | `.AppImage`, `.deb` or `.rpm` | `inkveil-…-x86_64-unknown-linux-gnu.tar.gz` |

Each release has a `SHA256SUMS` file. Check your download against it before opening it:

```bash
shasum -a 256 -c SHA256SUMS --ignore-missing
```

On Windows, compare the output of `Get-FileHash .\<file>` in PowerShell with the
line for that file.

### Opening unsigned builds

Releases are not code-signed yet, so your system will warn you the first time.
Only do this for files whose checksum matches `SHA256SUMS`.

<details>
<summary><b>🪟 Windows</b></summary>

<br>

SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**.

</details>

<details>
<summary><b>🍎 macOS</b></summary>

<br>

Gatekeeper says the app cannot be opened or is damaged. Right-click (or
Control-click) Inkveil in Finder, choose **Open**, then **Open** again. If that does
not work, remove the quarantine flag in Terminal:

```bash
xattr -dr com.apple.quarantine /Applications/Inkveil.app
```

On recent macOS versions you may instead need **System Settings → Privacy &
Security → Open Anyway**. The CLI may need the same `xattr` command on the
`inkveil` binary.

</details>

<details>
<summary><b>🐧 Linux</b></summary>

<br>

Make the AppImage executable (`chmod +x Inkveil_*.AppImage`), or install the `.deb`
or `.rpm` with your package manager.

</details>

---

<a id="building-from-source"></a>

## 🛠️ Building from source

You need Rust (stable, see `rust-toolchain.toml`) and, for the GUI, Node.js 20+ and
the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your
platform (on Linux: WebKitGTK 4.1 and friends).

Nothing is downloaded at run time. Building does fetch Rust crates and npm packages.

**CLI**

```bash
cargo build --release
```

The binary is `target/release/inkveil` (`inkveil.exe` on Windows).

**Desktop app**

```bash
cd app
npm ci
npm run tauri build
```

Installers end up under `target/release/bundle/`. Without installers,
`npm run build` in `app/` followed by `cargo build --release -p inkveil-app` gives
`target/release/inkveil-app`. For development with live reload, run `npm run app:dev`
from `app/`.

<details>
<summary><b>Checks</b></summary>

<br>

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

</details>

<details>
<summary><b>Releases</b></summary>

<br>

Pushing a `v*` tag builds every installer, the CLI binaries and `SHA256SUMS`, and
attaches them to a draft GitHub Release. See [docs/releasing.md](docs/releasing.md).

</details>

<details>
<summary><b>Project layout</b></summary>

<br>

```
crates/core   Seal and Veil logic, no UI, unit-tested
crates/cli    `inkveil` command-line tool (clap)
app/          Tauri v2 desktop app; vanilla TypeScript + Vite frontend
fonts/        Bundled OFL fonts and their licenses
testdata/     Sample .docx files used by the tests
tools/        Test-data generator, the LibreOffice check and the age interop check
docs/         Manual test procedures, release steps and README images
```

The crypto layer is format-agnostic, and each document format has its own Veil
module, so `.xlsx` and `.pptx` can be added later.

</details>

<a id="renaming-the-project"></a>
<details>
<summary><b>Renaming the project</b></summary>

<br>

User-visible names in the CLI and GUI come from `inkveil_core::branding::APP_NAME`.
A few places cannot read a Rust constant and must be changed by hand:

- crate and binary names in `Cargo.toml`, `crates/*/Cargo.toml`, `app/src-tauri/Cargo.toml`
- `productName`, `identifier` and window `title` in `app/src-tauri/tauri.conf.json`
- `<title>` in `app/index.html` and `name` in `app/package.json`
- this README and `SECURITY.md`

</details>

---

## 🛡️ Security

See [SECURITY.md](SECURITY.md) for the threat model and how to report a vulnerability.

## 📄 License

GPL-3.0-only. See [LICENSE](LICENSE). Bundled fonts are under the SIL Open Font
License; their license files sit next to them in `fonts/`.
