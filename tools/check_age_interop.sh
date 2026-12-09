#!/usr/bin/env bash
# Check that Inkveil's sealed files and key files work with the reference
# age tools (`age`, `age-keygen`), in both directions:
#   - post-quantum keys made by `inkveil keygen`,
#   - classic X25519 keys made by `age-keygen`,
#   - binary and ASCII-armored files.
# Passphrase mode is not covered: both tools only read passphrases from a
# terminal.
#
# Needs: a Rust toolchain, and `age` and `age-keygen` on PATH (a version with
# post-quantum support). Used by the optional `age-interop` CI job.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"
cargo build --release --locked -p inkveil-cli
bin="$repo/target/release/inkveil"

for tool in age age-keygen; do
  if ! command -v "$tool" >/dev/null; then
    echo "$tool must be on PATH" >&2
    exit 2
  fi
done
echo "age version: $(age --version)"

work="$(mktemp -d)"
trap 'rm -rf -- "${work:?}"' EXIT
cd "$work"
cp "$repo/testdata/basic.docx" doc.docx

fail=0
check() {
  local name="$1"
  shift
  if "$@"; then
    echo "ok   $name"
  else
    echo "FAIL $name"
    fail=1
  fi
}

# Post-quantum keys made by Inkveil.
"$bin" keygen -o pq.key >/dev/null
"$bin" pubkey pq.key >pq.pub

pq_age_to_inkveil() {
  age -R pq.pub -o a.sealed doc.docx &&
    "$bin" unseal a.sealed -i pq.key -o a.docx >/dev/null &&
    cmp -s doc.docx a.docx
}
pq_inkveil_to_age() {
  "$bin" seal doc.docx -R pq.pub -o b.sealed >/dev/null &&
    age -d -i pq.key -o b.docx b.sealed &&
    cmp -s doc.docx b.docx
}
pq_armored_inkveil_to_age() {
  "$bin" seal doc.docx -R pq.pub --armor -o c.sealed >/dev/null &&
    head -1 c.sealed | grep -q "BEGIN AGE ENCRYPTED FILE" &&
    age -d -i pq.key -o c.docx c.sealed &&
    cmp -s doc.docx c.docx
}
pq_pubkey_matches_age_keygen() {
  [ "$(age-keygen -y pq.key)" = "$(cat pq.pub)" ]
}

# Classic X25519 keys made by age-keygen.
age-keygen -o x.key 2>/dev/null
age-keygen -y x.key >x.pub

x25519_age_to_inkveil() {
  age -R x.pub -o d.sealed doc.docx &&
    "$bin" unseal d.sealed -i x.key -o d.docx >/dev/null &&
    cmp -s doc.docx d.docx
}
x25519_inkveil_to_age() {
  "$bin" seal doc.docx -R x.pub -o e.sealed >/dev/null 2>&1 &&
    age -d -i x.key -o e.docx e.sealed &&
    cmp -s doc.docx e.docx
}
x25519_armored_age_to_inkveil() {
  age -a -R x.pub -o f.sealed doc.docx &&
    "$bin" unseal f.sealed -i x.key -o f.docx >/dev/null &&
    cmp -s doc.docx f.docx
}
x25519_pubkey_matches() {
  [ "$("$bin" pubkey x.key)" = "$(cat x.pub)" ]
}

check "post-quantum: age seals, inkveil unseals" pq_age_to_inkveil
check "post-quantum: inkveil seals, age unseals" pq_inkveil_to_age
check "post-quantum: inkveil armored, age unseals" pq_armored_inkveil_to_age
check "post-quantum: inkveil pubkey matches age-keygen -y" pq_pubkey_matches_age_keygen
check "X25519: age seals, inkveil unseals" x25519_age_to_inkveil
check "X25519: inkveil seals, age unseals" x25519_inkveil_to_age
check "X25519: age armored, inkveil unseals" x25519_armored_age_to_inkveil
check "X25519: inkveil pubkey matches age-keygen -y" x25519_pubkey_matches
exit "$fail"
