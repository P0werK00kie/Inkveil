# Manual check in desktop Word

The automated tests prove that the stored text is scrambled and that the embedded
font maps it back exactly. They cannot prove that **Word** draws it correctly.
Do this check by hand on Windows and on macOS before each release, and after any
change to `crates/core/src/veil/`.

You need desktop Word: Word for Windows (2010 or later), or Word for Mac 16.17 or
later (older Mac versions ignore embedded fonts). Word on the web and the mobile
apps do not use embedded fonts; there the text shows as boxes or gibberish, which
is expected.

## Prepare

```bash
cargo build --release
mkdir -p target/word-check
cp testdata/*.docx target/word-check/
for f in target/word-check/*.docx; do target/release/inkveil veil "$f" --notice --force; done
```

On Windows (PowerShell):

```powershell
cargo build --release
New-Item -ItemType Directory -Force target\word-check | Out-Null
Copy-Item testdata\*.docx target\word-check\
Get-ChildItem target\word-check\*.docx | Where-Object { $_.Name -notlike '*.veiled.docx' } |
  ForEach-Object { target\release\inkveil.exe veil $_.FullName --notice --force }
```

Open each original and its `.veiled.docx` side by side.

## Checklist

For every sample:

- [ ] Opens with no "unreadable content" or repair prompt.
- [ ] Text reads exactly like the original: no boxes, no gibberish, no missing
      characters. Spacing and line breaks may differ a little (the font changed).
- [ ] The font box on the Home tab shows `Inkveil Sans …` or `Inkveil Serif …`,
      not a substituted font.

Per sample:

- [ ] `basic`: **bold**, *italic* and ***bold italic*** look like real bold and
      italic. Bullets and numbering appear. The hyperlink works (Cmd/Ctrl-click
      opens the target).
- [ ] `headers_footers`: first-page header differs from the later header. The
      footer's page number shows the correct number in a normal font, and changes
      on page 2. The AI notice appears in every footer.
- [ ] `tables`: merged and nested cells are intact.
- [ ] `notes_comments`: footnote and endnote markers and text are readable.
      Tracked insertions and deletions show. **Known limit:** the comments pane
      does not use embedded fonts, so comment text there shows as boxes.
- [ ] `textbox_math`: text-box text is readable. The equation `E = mc²` is
      intact (equations are not veiled). The date field shows a date.
- [ ] `unicode`: accented Latin, Greek and Cyrillic are readable. CJK, Hebrew,
      Arabic and emoji are left as they were (not veiled) and render in a system
      font.

Extraction (should give gibberish):

- [ ] Select a paragraph, copy, and paste into a plain-text editor: the result is
      Private Use Area characters (boxes or blanks), not the original words.
- [ ] File > Save As > Plain Text (`.txt`): the saved file contains no original
      words.

Saving in Word:

- [ ] Type a word, save, close and reopen: the text still renders correctly.
      Word may embed a subset of the font and rename it internally; this is
      expected. On Mac, Word may drop the bold and italic font files and draw bold
      and italic from the regular one (synthetic styles): still readable.
- [ ] Run `inkveil veil` on the saved file: it reports "Re-veiled", and the new
      file opens and renders correctly, including the word you typed.

Print and PDF:

- [ ] File > Print preview looks right.
- [ ] File > Save As > PDF renders correctly. Text copied out of that PDF is
      gibberish.

Record the Word version, OS and any failure in the pull request.

## Last run

| Date | Word | OS | Result |
| --- | --- | --- | --- |
| 2026-12-09 | Word for Mac 16 | macOS 26 | Pass, except the comments pane shows boxes (known limit). Copy/paste, plain-text and PDF checks not yet run. Windows not yet run. |
