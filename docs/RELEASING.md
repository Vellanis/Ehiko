# Releasing ehiko

Releases are built from a tagged commit, code-signed per platform, and covered by a manifest signed with the offline ehiko release key. `ehiko upgrade` refuses anything else.

## One-time setup

1. Generate the release key on an offline machine:
   `ehiko release keygen --out ehiko-release.key`
   Keep the key file offline (hardware-backed storage or an encrypted vault, with a backup). Record the public key it prints.
2. Put the public key in the CI secret `EHIKO_RELEASE_PUBKEY`. Release builds embed it, and those builds only upgrade to manifests signed by the matching private key.
3. Optional: get platform signing identities, a Windows code-signing certificate (Authenticode) and an Apple Developer ID with notarization credentials. Without them, releases still work, but Windows SmartScreen and macOS Gatekeeper warn people the first time they open the program.
4. Turn on private vulnerability reporting in the repository settings (Settings → Code security → Private vulnerability reporting), because `SECURITY.md` points reporters there.

## Each release

1. Check the release checklist below.
2. Bump `version` in `Cargo.toml` and `vscode/package.json`, commit, tag `vX.Y.Z`.
3. Build: pushing the tag runs `.github/workflows/release.yml`, which builds each platform with the release public key embedded and creates a **draft** GitHub release with the binaries, install scripts and `SHA256SUMS`. (To build locally instead: `EHIKO_RELEASE_PUBKEY=... packaging/build-release.sh`.)
4. Code-sign, if you have the identities from step 3: `packaging/sign-windows.ps1 -Dist dist/X.Y.Z -CertThumbprint ...` and `DIST=dist/X.Y.Z packaging/sign-macos.sh`.
5. On the offline machine (or with the key brought in for this step only):
   `EHIKO_RELEASE_KEY_FILE=ehiko-release.key packaging/finalize-release.sh dist/X.Y.Z`
   This writes `SHA256SUMS`, `sbom.cdx.json` and the signed `manifest.txt`.
6. Replace the binaries in the draft release with the signed ones and add `SHA256SUMS`, `manifest.txt` and `sbom.cdx.json` from `dist/X.Y.Z`, then publish the draft.
7. Update the hashes in `packaging/winget`, `packaging/homebrew`, `packaging/scoop` and submit them (winget-pkgs PR, your tap, your bucket).
8. Build the VS Code extension with the release key and download address baked in, so its **Download ehiko** button only accepts your signed builds:
   `EHIKO_RELEASE_PUBKEY=<public key> EHIKO_DOWNLOAD_URL=https://github.com/Vellanis/Ehiko/releases/latest/download/manifest.txt vscode/package.sh`,
   then publish with `npx @vscode/vsce publish --packagePath ehiko-X.Y.Z.vsix`. The manifest's SHA-512 column (added by `ehiko release sign`) is what the extension checks.
9. Check from a clean machine: install script, `ehiko version`, `ehiko upgrade --check` from the previous version.

## Release checklist

- [ ] `cargo test --locked` passes on Linux, Windows and macOS (CI is green)
- [ ] `Cargo.toml` still has no dependencies
- [ ] No comments in `src/` or `tests/` (project rule)
- [ ] `docs/THREAT_MODEL.md` reviewed if the protocol, crypto, relay, UI server or release process changed
- [ ] Security fixes have an advisory ready (see `SECURITY.md`)
- [ ] `ehiko sbom` output attached
- [ ] Manifest signed; `ehiko upgrade` from the previous version tested
