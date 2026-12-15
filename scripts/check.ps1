Set-Location (Join-Path $PSScriptRoot '..')
$script:results = @()
function Step($name, [scriptblock]$body) {
  Write-Host ""
  Write-Host "== $name" -ForegroundColor Cyan
  $global:LASTEXITCODE = 0
  & $body
  $ok = ($global:LASTEXITCODE -eq 0)
  $script:results += [pscustomobject]@{ Result = $(if ($ok) { 'passed' } else { 'FAILED' }); Check = $name }
}
Step 'build' { cargo build --locked }
Step 'Rust tests (unit and full scenarios)' { cargo test --locked }
Step 'VS Code extension tests' {
  if (Get-Command node -ErrorAction SilentlyContinue) { node tests/vscode.js }
  else { Write-Host "Node.js isn't installed, so the extension tests can't run here"; $global:LASTEXITCODE = 1 }
}
Step 'no comments in code' {
  $hits = Get-ChildItem src, tests -Recurse -Filter *.rs | Select-String -Pattern '^\s*(//|/\*)'
  if ($hits) { $hits | ForEach-Object { Write-Host $_ }; Write-Host 'comments found (project rule: code stays comment-free)'; $global:LASTEXITCODE = 1 }
}
Write-Host ""
$script:results | Format-Table -AutoSize
if ($script:results.Result -contains 'FAILED') {
  Write-Host 'Something is broken. Scroll up to the first FAIL to see what.' -ForegroundColor Red
  exit 1
}
Write-Host 'All checks passed.' -ForegroundColor Green
