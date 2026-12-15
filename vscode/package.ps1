param(
  [Parameter(Mandatory = $true)][string]$Publisher,
  [string]$ReleaseKey = $env:EHIKO_RELEASE_PUBKEY
)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding $false

$pkgPath = Join-Path $PSScriptRoot 'package.json'
$pkgText = [System.IO.File]::ReadAllText($pkgPath)
$pkgText = [regex]::Replace($pkgText, '"publisher":\s*"[^"]*"', '"publisher": "' + $Publisher + '"')
[System.IO.File]::WriteAllText($pkgPath, $pkgText, $utf8)
$pkg = $pkgText | ConvertFrom-Json
$version = $pkg.version
$out = Join-Path $PSScriptRoot ("ehiko-$version.vsix")

$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("ehiko-vsix-" + [guid]::NewGuid().ToString('N'))
$ext = Join-Path $stage 'extension'
New-Item -ItemType Directory -Path $ext | Out-Null
foreach ($f in 'package.json', 'extension.js', 'panels.js', 'review.js', 'work.js', 'assistant.js', 'download.js', 'lock.js', 'README.md') {
  Copy-Item -LiteralPath (Join-Path $PSScriptRoot $f) -Destination $ext
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'media') -Destination $ext -Recurse
$license = Join-Path (Split-Path $PSScriptRoot -Parent) 'LICENSE'
if (Test-Path -LiteralPath $license) { Copy-Item -LiteralPath $license -Destination (Join-Path $ext 'LICENSE.txt') }

if ($ReleaseKey -match '^[0-9a-fA-F]{64}$') {
  $dl = Join-Path $ext 'download.js'
  $js = [System.IO.File]::ReadAllText($dl).Replace('__EHIKO_RELEASE_PUBKEY__', $ReleaseKey)
  [System.IO.File]::WriteAllText($dl, $js, $utf8)
  Write-Host 'release key built in: the Download ehiko button will accept your signed releases'
} else {
  Write-Host 'no release key given: the extension works, but its Download ehiko button stays off'
}

$types = '<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".svg" ContentType="image/svg+xml"/><Default Extension=".png" ContentType="image/png"/><Default Extension=".txt" ContentType="text/plain"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>'
[System.IO.File]::WriteAllText((Join-Path $stage '[Content_Types].xml'), $types, $utf8)

$name = [System.Security.SecurityElement]::Escape($pkg.displayName)
$desc = [System.Security.SecurityElement]::Escape($pkg.description)
$repo = 'https://github.com/Vellanis/Ehiko'
$manifest = '<?xml version="1.0" encoding="utf-8"?><PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011"><Metadata>' +
  '<Identity Language="en-US" Id="' + $pkg.name + '" Version="' + $version + '" Publisher="' + $Publisher + '"/>' +
  '<DisplayName>' + $name + '</DisplayName><Description xml:space="preserve">' + $desc + '</Description>' +
  '<Tags>version control,git,code hosting,code review,scm</Tags><Categories>SCM Providers,Other</Categories><GalleryFlags>Public Preview</GalleryFlags><Properties>' +
  '<Property Id="Microsoft.VisualStudio.Code.Engine" Value="^1.82.0"/><Property Id="Microsoft.VisualStudio.Code.ExtensionDependencies" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExtensionPack" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace"/><Property Id="Microsoft.VisualStudio.Code.LocalizedLanguages" Value=""/><Property Id="Microsoft.VisualStudio.Code.EnabledApiProposals" Value=""/><Property Id="Microsoft.VisualStudio.Code.ExecutesCode" Value="true"/><Property Id="Microsoft.VisualStudio.Services.Links.Source" Value="' + $repo + '"/><Property Id="Microsoft.VisualStudio.Services.Links.Getstarted" Value="' + $repo + '"/><Property Id="Microsoft.VisualStudio.Services.Links.GitHub" Value="' + $repo + '"/><Property Id="Microsoft.VisualStudio.Services.Links.Support" Value="' + $repo + '/issues"/><Property Id="Microsoft.VisualStudio.Services.Links.Learn" Value="' + $repo + '"/><Property Id="Microsoft.VisualStudio.Services.GitHubFlavoredMarkdown" Value="true"/><Property Id="Microsoft.VisualStudio.Services.Content.Pricing" Value="Free"/></Properties>' +
  '<License>extension/LICENSE.txt</License><Icon>extension/media/icon.png</Icon></Metadata><Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation><Dependencies/><Assets><Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Content.License" Path="extension/LICENSE.txt" Addressable="true"/><Asset Type="Microsoft.VisualStudio.Services.Icons.Default" Path="extension/media/icon.png" Addressable="true"/></Assets></PackageManifest>'
[System.IO.File]::WriteAllText((Join-Path $stage 'extension.vsixmanifest'), $manifest, $utf8)

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out }
$zip = [System.IO.Compression.ZipFile]::Open($out, [System.IO.Compression.ZipArchiveMode]::Create)
try {
  foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File) {
    $entry = $file.FullName.Substring($stage.Length + 1).Replace('\', '/')
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.FullName, $entry) | Out-Null
  }
} finally {
  $zip.Dispose()
}
Remove-Item -LiteralPath $stage -Recurse -Force
Write-Host "built $out for publisher $Publisher"
