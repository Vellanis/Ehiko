$ErrorActionPreference = 'Stop'

$Base = if ($env:EHIKO_DOWNLOAD) { $env:EHIKO_DOWNLOAD } else { 'https://github.com/Vellanis/Ehiko/releases/latest/download' }
$Dest = if ($env:EHIKO_INSTALL_DIR) { $env:EHIKO_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\ehiko' }
$Arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
$Name = "ehiko-windows-$Arch.exe"

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("ehiko-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
    Write-Host "downloading $Name..."
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/$Name" -OutFile (Join-Path $Tmp $Name)
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/SHA256SUMS" -OutFile (Join-Path $Tmp 'SHA256SUMS')
    $Line = Get-Content (Join-Path $Tmp 'SHA256SUMS') | Where-Object { $_ -match " $([regex]::Escape($Name))$" } | Select-Object -First 1
    if (-not $Line) { throw "no checksum listed for $Name" }
    $Want = ($Line -split ' ')[0].ToLower()
    $Got = (Get-FileHash -Algorithm SHA256 (Join-Path $Tmp $Name)).Hash.ToLower()
    if ($Want -ne $Got) { throw 'checksum mismatch - the download was damaged or tampered with; nothing was installed' }

    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Copy-Item (Join-Path $Tmp $Name) (Join-Path $Dest 'ehiko.exe') -Force

    $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not ($UserPath -split ';' | Where-Object { $_ -eq $Dest })) {
        [Environment]::SetEnvironmentVariable('Path', ($UserPath.TrimEnd(';') + ';' + $Dest), 'User')
        Write-Host "added $Dest to your PATH (open a new terminal to use it)"
    }

    Write-Host "installed ehiko to $Dest\ehiko.exe"
    Write-Host ''
    if (-not $env:EHIKO_NO_SETUP -and [Environment]::UserInteractive -and -not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected) {
        & (Join-Path $Dest 'ehiko.exe') setup
    }
    else {
        Write-Host 'next: open a new terminal and run  ehiko setup  to choose your password, recovery words and backups'
    }
}
finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
