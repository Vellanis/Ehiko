#!/bin/sh
cd "$(dirname "$0")/.." || exit 1
summary=""
failed=0
step() {
  name="$1"
  shift
  printf '\n== %s\n' "$name"
  if "$@"; then
    summary="$summary
  passed   $name"
  else
    summary="$summary
  FAILED   $name"
    failed=1
  fi
}
no_comments() {
  if grep -rnE '^\s*(//|/\*)' src tests --include='*.rs'; then
    echo "comments found (project rule: code stays comment-free)"
    return 1
  fi
}
extension_tests() {
  if ! command -v node >/dev/null 2>&1; then
    echo "Node.js isn't installed, so the extension tests can't run here"
    return 1
  fi
  node tests/vscode.js
}
step "build" cargo build --locked
step "Rust tests (unit and full scenarios)" cargo test --locked
step "VS Code extension tests" extension_tests
step "no comments in code" no_comments
printf '\nSummary%s\n\n' "$summary"
if [ "$failed" -ne 0 ]; then
  echo "Something is broken. Scroll up to the first FAIL to see what."
  exit 1
fi
echo "All checks passed."
