param(
    [Parameter(Mandatory = $true)][string]$Dist,
    [Parameter(Mandatory = $true)][string]$CertThumbprint,
    [string]$TimestampUrl = 'http://timestamp.digicert.com'
)
$ErrorActionPreference = 'Stop'
$SignTool = Get-Command signtool.exe -ErrorAction SilentlyContinue
if (-not $SignTool) { throw 'signtool.exe not found - install the Windows SDK' }
Get-ChildItem -Path $Dist -Filter 'ehiko-windows-*.exe' | ForEach-Object {
    & $SignTool.Source sign /sha1 $CertThumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 /d 'ehiko' $_.FullName
    if ($LASTEXITCODE -ne 0) { throw "signing $($_.Name) failed" }
    & $SignTool.Source verify /pa $_.FullName
}
Write-Host 'signed. Re-run SHA256SUMS and "ehiko release sign" afterwards, because signing changes the files.'
