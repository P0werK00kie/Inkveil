#!/usr/bin/env bash
# Check that the version is the same everywhere it is written down, and
# (optionally) that it matches a release tag.
#
#   tools/check_version.sh           # versions agree with each other
#   tools/check_version.sh v1.2.3    # ...and with this tag
set -euo pipefail
cd "$(dirname "$0")/.."

cargo_version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
tauri_version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' app/src-tauri/tauri.conf.json | head -1)"
npm_version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' app/package.json | head -1)"

echo "Cargo.toml:      ${cargo_version:-?}"
echo "tauri.conf.json: ${tauri_version:-?}"
echo "package.json:    ${npm_version:-?}"

if [ -z "$cargo_version" ] || [ "$cargo_version" != "$tauri_version" ] || [ "$cargo_version" != "$npm_version" ]; then
  echo "Versions differ: update all three to the same version." >&2
  exit 1
fi

if [ "$#" -gt 0 ]; then
  tag="$1"
  if [ "$tag" != "v$cargo_version" ]; then
    echo "Tag $tag does not match version $cargo_version (expected v$cargo_version)." >&2
    exit 1
  fi
  echo "Tag $tag matches."
fi
