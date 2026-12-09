#!/usr/bin/env bash
# Veil every sample in testdata/, convert each result to PDF with headless
# LibreOffice, and check that:
#   - LibreOffice opens the file and produces a PDF,
#   - the PDF uses the embedded cipher font ("Inkveil ..."),
#   - the PDF's extractable text contains none of the sample's longer words.
#
# Needs: a Rust toolchain, LibreOffice (soffice), poppler-utils (pdffonts,
# pdftotext) and python3. Used by the optional `libreoffice` CI job.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo build --release --locked -p inkveil-cli
bin=target/release/inkveil

out="$(mktemp -d)"
trap 'rm -rf -- "${out:?}"' EXIT

for f in testdata/*.docx; do
  name="$(basename "$f" .docx)"
  "$bin" veil "$f" -o "$out/$name.veiled.docx" --notice >/dev/null
done

soffice --headless --norestore --convert-to pdf --outdir "$out" "$out"/*.veiled.docx >/dev/null

# Words of 5+ ASCII letters from a sample's run text, minus the words of the
# optional AI notice (which is deliberately left readable).
sample_words() {
  python3 -I - "$1" <<'EOF'
import re, sys, zipfile
NOTICE = {"document", "licensed", "processing", "training"}
words = set()
with zipfile.ZipFile(sys.argv[1]) as z:
    for name in z.namelist():
        if re.fullmatch(r"word/(document|header\d*|footer\d*|footnotes|endnotes)\.xml", name):
            xml = z.read(name).decode("utf-8")
            for t in re.findall(r"<w:t(?:\s[^>]*)?>([^<]*)</w:t>", xml):
                words.update(w.lower() for w in re.findall(r"[A-Za-z]{5,}", t))
print("\n".join(sorted(words - NOTICE)))
EOF
}

fail=0
for f in testdata/*.docx; do
  name="$(basename "$f" .docx)"
  pdf="$out/$name.veiled.pdf"
  if [ ! -s "$pdf" ]; then
    echo "FAIL $name: LibreOffice produced no PDF"
    fail=1
    continue
  fi
  if ! pdffonts "$pdf" | grep -q "Inkveil"; then
    echo "FAIL $name: the PDF does not use the embedded cipher font"
    pdffonts "$pdf"
    fail=1
  fi
  text="$(pdftotext -enc UTF-8 "$pdf" - | tr '[:upper:]' '[:lower:]')"
  leaked=""
  while IFS= read -r word; do
    [ -n "$word" ] || continue
    case "$text" in *"$word"*) leaked="$leaked $word" ;; esac
  done < <(sample_words "$f")
  if [ -n "$leaked" ]; then
    echo "FAIL $name: original words in the PDF text:$leaked"
    fail=1
  else
    echo "ok   $name"
  fi
done
exit "$fail"
