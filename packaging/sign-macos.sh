#!/bin/sh
set -eu
: "${DIST:?set DIST to the release folder}"
: "${IDENTITY:?set IDENTITY to your Developer ID Application certificate name}"
: "${NOTARY_PROFILE:?set NOTARY_PROFILE (xcrun notarytool store-credentials NAME)}"
for f in "$DIST"/ehiko-macos-*; do
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$f"
  ditto -c -k --keepParent "$f" "$f.zip"
  xcrun notarytool submit "$f.zip" --keychain-profile "$NOTARY_PROFILE" --wait
  rm "$f.zip"
  codesign --verify --strict --verbose=2 "$f"
done
echo "signed and notarized. Re-run SHA256SUMS and 'ehiko release sign' afterwards, because signing changes the files."
