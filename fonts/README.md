# Bundled fonts

Veil builds every cipher font from these files, never from fonts installed on
the user's system, so the license of every embedded font is known. They are
compiled into the binary with `include_bytes!`.

| Files | Font | Version | License |
| --- | --- | --- | --- |
| `NotoSans-{Regular,Bold,Italic,BoldItalic}.ttf` | Noto Sans | 2.015 | SIL OFL 1.1 |
| `NotoSerif-{Regular,Bold,Italic,BoldItalic}.ttf` | Noto Serif | 2.015 | SIL OFL 1.1 |

Source: static hinted TTFs from the Noto Project
(<https://github.com/notofonts/latin-greek-cyrillic>). Copyright 2022 The Noto
Project Authors. The license text is in [OFL.txt](OFL.txt).

## How Veil uses them

The OFL allows modifying and redistributing the fonts, including embedding them in
documents, provided that:

- modified versions do not use a Reserved Font Name. Noto declares none.
  Cipher fonts are renamed anyway (`Inkveil Sans 1A2B3C`), so they cannot be
  mistaken for Noto;
- the fonts are not sold on their own. Inkveil is free software;
- the license stays with the fonts. It ships next to them here and with every
  release. Each cipher font keeps the original copyright and license entries
  (name IDs 0, 13 and 14).

Each cipher font is a subset of one of these files: only the glyphs the document
needs, with a new character map. The embedding permission (`fsType`) of the
originals is 0, "installable", so Word may embed them.

## Updating

Replace the files with newer static TTFs from the same source, keep the file names,
and run `cargo test`. Check the manual Word steps in
[docs/manual-word-check.md](../docs/manual-word-check.md).
