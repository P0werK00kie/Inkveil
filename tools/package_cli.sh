#!/usr/bin/env bash
# Build the inkveil CLI for one target and package it for a release:
#   tools/package_cli.sh <target> <out-dir>
# <target> is a Rust target triple, or "universal-apple-darwin" for a macOS
# binary that runs on both Apple silicon and Intel (needs both targets
# installed: rustup target add aarch64-apple-darwin x86_64-apple-darwin).
# Writes inkveil-<version>-<target>.tar.gz (.zip on Windows) to <out-dir>.
set -euo pipefail

target="${1:?usage: package_cli.sh <target> <out-dir>}"
out="${2:?usage: package_cli.sh <target> <out-dir>}"
repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"
mkdir -p "$out"
out="$(cd "$out" && pwd)"

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
name="inkveil-${version}-${target}"
exe=""
case "$target" in *windows*) exe=".exe" ;; esac

build() {
  cargo build --release --locked -p inkveil-cli --target "$1"
}

stage="$(mktemp -d)"
trap 'rm -rf -- "${stage:?}"' EXIT
mkdir "$stage/$name"

if [ "$target" = "universal-apple-darwin" ]; then
  build aarch64-apple-darwin
  build x86_64-apple-darwin
  lipo -create -output "$stage/$name/inkveil" \
    target/aarch64-apple-darwin/release/inkveil \
    target/x86_64-apple-darwin/release/inkveil
else
  build "$target"
  cp "target/$target/release/inkveil$exe" "$stage/$name/"
fi
cp LICENSE README.md SECURITY.md "$stage/$name/"

cd "$stage"
if [ -n "$exe" ]; then
  7z a -tzip -bd "$out/$name.zip" "$name" >/dev/null
  echo "$out/$name.zip"
else
  tar -czf "$out/$name.tar.gz" "$name"
  echo "$out/$name.tar.gz"
fi
