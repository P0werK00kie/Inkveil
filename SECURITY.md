# Security policy

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub's
**Security → Report a vulnerability** form on this repository, not in a public issue.
Include steps to reproduce and the version or commit you tested. We aim to
acknowledge reports within a week.

Inkveil is pre-release software. Only the latest commit on `main` is supported.

## Threat model

### What Inkveil is for

Keeping the contents of Word documents away from AI tools and automated readers that
get hold of the file: cloud-drive assistants, search indexers, email scanners, and
people pasting or uploading the file into a chatbot.

### Assets

- The text and metadata of the user's documents.
- The user's age private keys (identities) and passphrases.

### Trust assumptions

- The user's own computer, operating system and Inkveil binary are not compromised.
  Malware running as the user can read documents and keys; Inkveil cannot stop it.
- Inkveil is built from this repository by GitHub Actions
  (`.github/workflows/release.yml`). Release builds are currently **unsigned**, so
  your operating system cannot confirm who built them; verify your download
  against `SHA256SUMS` on the release page. A checksum catches corrupted downloads and
  files swapped on a mirror, but not a tampered release: anyone who can change the
  release page can change `SHA256SUMS` too. Code signing (planned) addresses that.
- The `age` crate and the operating system's random-number generator are sound.
  Inkveil implements no cryptography of its own.

### Seal (age encryption)

| Adversary | Protected? |
| --- | --- |
| Someone, or an AI service, holding only the `.sealed` file | Yes: confidentiality and integrity come from age. Tampering and truncation are detected on decryption. They can see that the file is sealed and roughly how big it is, but not who it is sealed to. |
| Someone who records sealed files now and decrypts them with a future quantum computer | New keys from `inkveil keygen` are post-quantum hybrid keys (ML-KEM-768 + X25519), designed to resist this. Files sealed to classic X25519 keys (`age1...`) are not. |
| A weak passphrase under offline guessing | Partly: age uses scrypt, but a guessable passphrase can still be guessed. |
| A recipient who can decrypt | No: they can read, copy, screenshot or forward the plaintext. |
| Other users on the same computer while a document is open for editing | Yes on macOS and Linux: the temporary copy sits in a new directory only its owner can open. On Windows it relies on the per-user temp folder's permissions. |
| Forensic recovery of the temporary plaintext used while editing | Best-effort only. Every file in the temporary directory (including the editor's lock and temp files) is overwritten with zeros and deleted, but SSD wear-levelling, filesystem journals, snapshots, backups, swap and the editing app's own autosave/recovery files may keep copies. |
| A plaintext copy made with `inkveil unseal` | No. It is an ordinary file; delete it yourself. |
| Theft of a private key file | Only if it was protected with a passphrase (`keygen --protect`). Unprotected key files are plain text, readable by their owner only on macOS and Linux. |
| Screenshots or screen recording of the read-only viewer | No. The app's viewer turns off text selection, copying and the context menu, which is friction only. The CLI `view` prints plaintext to the terminal, which may keep it in its scrollback. |
| Passphrases typed into the desktop app | Partly. They pass through the app's web view as JavaScript strings, which cannot be reliably wiped; the Rust side wipes its copies after use. The app never stores passphrases. |

Sensitive buffers are zeroed after use (`zeroize`), which narrows but does not
eliminate exposure in memory.

### Veil (cipher font)

Veil is **obfuscation, not encryption**. The key (the character mapping) is inside the
embedded font, because Word needs it to draw the text.

| Adversary | Protected? |
| --- | --- |
| Tools that extract text from the XML (python-docx, indexers, AI assistants, copy-paste) | Yes, they see substituted characters. |
| OCR, or a vision model reading a screenshot or rendered PDF | No. |
| Someone who extracts the embedded font and inverts its cmap | No. This is straightforward for a motivated person. The cipher fonts are built from public Noto fonts and keep their glyph IDs, so matching glyphs against Noto also recovers the mapping. |
| Frequency analysis of the substituted text | No: each document uses one fixed substitution, so long documents leak statistics. |
| Document metadata (title, subject, keywords, description) | Cleared by default. |
| Text Veil leaves as it is: equations, page-number and date field results, alt text, charts, diagrams, embedded objects, custom properties | No. The CLI warns when the document has any of these. |

The mapping is never written anywhere except inside the generated font. Veil does not
touch the original file.

### Offline guarantee

Inkveil makes no network connections. The desktop app is built with Tauri v2 and
all frontend assets are bundled into the binary. Its web view is locked down:

- A strict Content Security Policy: only the app's own scripts and styles, no
  remote connections, frames, workers or form submissions.
- Only the app's own commands are allowed, each listed explicitly in
  `app/src-tauri/capabilities/default.json`, plus listening for its own events.
  The web view has no filesystem, shell, dialog, clipboard-read or HTTP permissions.
  File access, the native open and save dialogs, and opening documents in Word
  all happen in Rust.
- Document text in the viewer is set as plain text, never parsed as HTML.

The app remembers the paths of key and recipients files you add (in
`settings.json` in the app's configuration folder). It never stores keys,
passphrases or document content.

A bug that causes any network access is a security bug; please report it.

### Out of scope

- Compromised operating systems, malicious browser or Word add-ins, keyloggers.
- Physical access to an unlocked machine.
- Anyone with legitimate access to the plaintext choosing to share it.
