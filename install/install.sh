#!/bin/sh
set -eu

BASE="${EHIKO_DOWNLOAD:-https://github.com/Vellanis/Ehiko/releases/latest/download}"
DEST="${EHIKO_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
fail() { printf 'ehiko install: %s\n' "$*" >&2; exit 1; }

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) fail "this script is for Linux and macOS — on Windows use install.ps1" ;;
esac
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  arm64|aarch64) arch=aarch64 ;;
  *) fail "no build for $(uname -m) yet" ;;
esac
name="ehiko-$os-$arch"

command -v curl >/dev/null 2>&1 || fail "needs curl"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

say "downloading $name…"
curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/$name" "$BASE/$name" || fail "download failed"
curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/SHA256SUMS" "$BASE/SHA256SUMS" || fail "couldn't get the checksums"

want=$(grep " $name\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)
[ -n "$want" ] || fail "no checksum listed for $name"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$tmp/$name" | cut -d' ' -f1); else got=$(shasum -a 256 "$tmp/$name" | cut -d' ' -f1); fi
[ "$want" = "$got" ] || fail "checksum mismatch — the download was damaged or tampered with; nothing was installed"

mkdir -p "$DEST"
install -m 0755 "$tmp/$name" "$DEST/ehiko"

say "installed ehiko to $DEST/ehiko"
case ":$PATH:" in
  *":$DEST:"*) ;;
  *) say "add it to your PATH:  echo 'export PATH=\"$DEST:\$PATH\"' >> ~/.profile   (then open a new terminal)" ;;
esac
say ""
if [ -z "${EHIKO_NO_SETUP:-}" ] && [ -t 1 ] && (: </dev/tty) 2>/dev/null; then
  "$DEST/ehiko" setup </dev/tty || say "run  ehiko setup  later to choose your password, recovery words and backups"
else
  say "next: run  ehiko setup  to choose your password, recovery words and backups"
fi
