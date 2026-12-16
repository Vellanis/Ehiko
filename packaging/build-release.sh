#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DIST="dist/$VERSION"
: "${EHIKO_RELEASE_PUBKEY:?set EHIKO_RELEASE_PUBKEY to the release public key (ehiko release keygen prints it)}"
TARGETS="${TARGETS:-x86_64-unknown-linux-gnu:linux-x86_64 aarch64-unknown-linux-gnu:linux-aarch64 x86_64-apple-darwin:macos-x86_64 aarch64-apple-darwin:macos-aarch64 x86_64-pc-windows-msvc:windows-x86_64 aarch64-pc-windows-msvc:windows-aarch64}"

test -z "$(grep -A100 '^\[dependencies\]' Cargo.toml | sed -n '2,/^\[/p' | grep -v '^\[' | grep -v '^$' || true)" || { echo "refusing to release: Cargo.toml lists dependencies (ehiko is dependency-free by policy)"; exit 1; }

rm -rf "$DIST"
mkdir -p "$DIST"
for pair in $TARGETS; do
  target=${pair%%:*}
  plat=${pair##*:}
  if ! rustup target list --installed 2>/dev/null | grep -qx "$target"; then
    echo "skipping $plat ($target not installed — rustup target add $target)"
    continue
  fi
  echo "building $plat"
  case "$plat" in linux-*|windows-*) flags="-C target-feature=+crt-static" ;; *) flags="" ;; esac
  RUSTFLAGS="$flags" cargo build --release --locked --target "$target"
  ext=""
  case "$plat" in windows-*) ext=".exe" ;; esac
  cp "target/$target/release/ehiko$ext" "$DIST/ehiko-$plat$ext"
done

echo "built into $DIST"
echo "next: code-sign the binaries (packaging/sign-windows.ps1, packaging/sign-macos.sh), then run packaging/finalize-release.sh $DIST"
