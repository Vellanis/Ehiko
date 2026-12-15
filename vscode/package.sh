#!/bin/sh
set -eu
cd "$(dirname "$0")"
VERSION=$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' package.json | head -1)
OUT="ehiko-$VERSION.vsix"
TMP=$(mktemp -d)
mkdir -p "$TMP/extension"
cp package.json extension.js panels.js review.js work.js assistant.js download.js lock.js README.md "$TMP/extension/"
if [ -n "${EHIKO_RELEASE_PUBKEY:-}" ]; then
  sed -i.bak "s/__EHIKO_RELEASE_PUBKEY__/$EHIKO_RELEASE_PUBKEY/" "$TMP/extension/download.js" && rm -f "$TMP/extension/download.js.bak"
fi
if [ -n "${EHIKO_DOWNLOAD_URL:-}" ]; then
  sed -i.bak "s#https://github.com/Vellanis/Ehiko/releases/latest/download/manifest.txt#$EHIKO_DOWNLOAD_URL#" "$TMP/extension/download.js" && rm -f "$TMP/extension/download.js.bak"
fi
cp -R media "$TMP/extension/media"
[ -f ../LICENSE ] && cp ../LICENSE "$TMP/extension/LICENSE.txt"
cat > "$TMP/[Content_Types].xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".svg" ContentType="image/svg+xml"/><Default Extension=".png" ContentType="image/png"/><Default Extension=".txt" ContentType="text/plain"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>
XML
field() { sed -n "s/^  \"$1\": \"\\(.*\\)\",\$/\\1/p" package.json | head -1; }
PUBLISHER=$(field publisher)
NAME=$(field name)
DISPLAY=$(field displayName | sed 's/\\u2014/—/g; s/&/\&amp;/g; s/</\&lt;/g')
DESC=$(field description | sed 's/&/\&amp;/g; s/</\&lt;/g')
REPO=https://github.com/Vellanis/Ehiko
cat > "$TMP/extension.vsixmanifest" <<XML
<?xml version="1.0" encoding="utf-8"?><PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011"><Metadata><Identity Language="en-US" Id="$NAME" Version="$VERSION" Publisher="$PUBLISHER"/><DisplayName>$DISPLAY</DisplayName><Description xml:space="preserve">$DESC</Description><Tags>version control,git,code hosting,code review,scm</Tags><Categories>SCM Providers,Other</Categories><GalleryFlags>Public Preview</GalleryFlags><Properties><Property Id="Microsoft.VisualStudio.Code.Engine" Value="^1.82.0"/><Property Id="Microsoft.VisualStudio.Code.ExtensionDependencies" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExtensionPack" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace"/><Property Id="Microsoft.VisualStudio.Code.LocalizedLanguages" Value=""/><Property Id="Microsoft.VisualStudio.Code.EnabledApiProposals" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExecutesCode" Value="true"/><Property Id="Microsoft.VisualStudio.Services.Links.Source" Value="$REPO"/><Property Id="Microsoft.VisualStudio.Services.Links.Getstarted" Value="$REPO"/><Property Id="Microsoft.VisualStudio.Services.Links.GitHub" Value="$REPO"/><Property Id="Microsoft.VisualStudio.Services.Links.Support" Value="$REPO/issues"/><Property Id="Microsoft.VisualStudio.Services.Links.Learn" Value="$REPO"/><Property Id="Microsoft.VisualStudio.Services.GitHubFlavoredMarkdown" Value="true"/><Property Id="Microsoft.VisualStudio.Services.Content.Pricing" Value="Free"/></Properties><License>extension/LICENSE.txt</License><Icon>extension/media/icon.png</Icon></Metadata><Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation><Dependencies/><Assets><Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Content.License" Path="extension/LICENSE.txt" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Icons.Default" Path="extension/media/icon.png" Addressable="true"/></Assets></PackageManifest>
XML
rm -f "$OUT"
(cd "$TMP" && zip -qr -X -D "$OLDPWD/$OUT" "[Content_Types].xml" extension.vsixmanifest extension)
rm -rf "$TMP"
echo "built $OUT — install with: code --install-extension $OUT"
echo "publish with: npx @vscode/vsce publish --packagePath $OUT  (needs a Marketplace publisher token)"
