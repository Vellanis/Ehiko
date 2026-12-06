#!/bin/sh
set -eu
DIST="${1:?usage: finalize-release.sh dist/VERSION}"
cd "$(dirname "$0")/.."
VERSION=$(basename "$DIST")
: "${EHIKO_RELEASE_KEY_FILE:?set EHIKO_RELEASE_KEY_FILE to the release signing key file (kept offline)}"
cp install/install.sh install/install.ps1 "$DIST/"
(cd "$DIST" && rm -f SHA256SUMS manifest.txt && sha256sum ehiko-* > SHA256SUMS)
cargo run --release --quiet -- sbom --out "$DIST/sbom.cdx.json"
cargo run --release --quiet -- release sign --key "$EHIKO_RELEASE_KEY_FILE" --version "$VERSION" "$DIST"
echo "upload everything in $DIST to the release: the binaries, install scripts, SHA256SUMS, manifest.txt and sbom.cdx.json"
echo "then fill the SHA256 values into packaging/winget, packaging/homebrew and packaging/scoop"
