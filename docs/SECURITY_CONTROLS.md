# Security controls

This lists the security practices built into ehiko and its development process, and where to find evidence for each. It's meant to help teams that need to show their tools follow good practice (for example during a SOC 2 or ISO 27001 audit of their own organisation).

ehiko itself is **not certified** against any standard. The references below show which areas of common frameworks each control helps with; they are not claims of compliance.

Frameworks referenced: NIST SP 800-218 Secure Software Development Framework (SSDF) 1.1, OWASP ASVS 4.0, and the AICPA Trust Services Criteria (TSC) used for SOC 2.

## In the product

| Control | How ehiko does it | Evidence | Helps with |
|---|---|---|---|
| Encryption of data at rest on servers | Content is encrypted on the member's computer before upload; hosts and relays store and carry only ciphertext | `src/crypto`, `src/store`, test `e2e` | ASVS V6, TSC CC6.1, CC6.7 |
| Encryption in transit | Requests use short-term keys signed by the host's pinned key, combining Edwards25519 and ML-KEM-768, replaced every 10 minutes for forward secrecy; responses are authenticated; relays forward only sealed frames | `src/net.rs`, `src/relay.rs` | ASVS V9, TSC CC6.7 |
| Server identity | Host keys are pinned on first contact; a changed key is refused | `client::server_key`, `client::pin` | ASVS V9 |
| Strong authentication | OPAQUE-style password login (designed so the host does not see the password), Argon2id, rate limits per account; identity files protected by the OS | `src/crypto/oprf.rs`, `src/identity.rs`, `src/server.rs` | ASVS V2, TSC CC6.1 |
| Least privilege and separation of duties | Group-based write and approval rules per path (`ehiko.policy`); team changes need a configurable number of votes; unmasking needs a threshold of auditors | `src/policy.rs`, `src/chain.rs` | ASVS V4, TSC CC6.1, CC6.3 |
| Joining needs approval | Invite codes only let someone ask to join; an admin (or vote) must admit them | `ehiko admit`, `GovOp::AddMember` | TSC CC6.2 |
| Periodic access review | `ehiko access` lists each member's groups, decision rights, auditor role, votes and join block, with findings (single decider, low vote thresholds, vote concentration, pending joins); `--export` writes CSV evidence | `src/access.rs` | TSC CC6.2, CC6.3 |
| Prompt removal of access | `ehiko admin remove NAME` takes effect at the next block for all members | `GovOp::RemoveMember` | TSC CC6.2, CC6.3 |
| Tamper-evident team history | Blocks are hash-chained and verified by members; validators sign with over two thirds of votes | `src/chain.rs`, `src/consensus.rs`, tests `adversarial`, `consensus` | TSC CC7.2, CC8.1 |
| Tamper-evident local audit log | Actions that change something are appended to `.ehiko/journal`, hash-chained and signed with the member's key; secrets (recovery codes, invite codes, `--key`) are redacted; `ehiko journal --verify` detects edits, removals and reordering; `--export` writes JSON lines | `src/journal.rs`, test `easy` | ASVS V7, TSC CC7.2 |
| Accountable unmasking | Revealing an anonymous author needs a threshold of auditors, a written reason, and is recorded for all members | `ehiko audit` | TSC CC7.3 |
| Change management for code | Changes to main need the approvals the team's policy requires; proposals and approvals are recorded on the chain | `ehiko propose`, `ehiko approve` | TSC CC8.1 |
| Local UI hardening | `ehiko ui` binds to 127.0.0.1, checks Host and Origin, requires a random per-session token in a header, sends CSP, no-store, nosniff, frame-deny; only a fixed list of commands can run | `src/ui.rs`, test `easy` | ASVS V3, V4, V14 |
| Recovery | Recovery codes, grouped for readability, with a printable copy option and reminders until the member confirms it's stored | `src/guide.rs` | TSC A1.2 |
| Secure updates | `ehiko upgrade` installs only releases whose manifest is signed with the offline release key and whose size and BLAKE3 hash match; keeps the previous version for rollback | `src/upgrade.rs`, test `easy` | SSDF PS.2, ASVS V10 |
| Safe error messages | Errors say what happened and how to fix it, without exposing keys or secrets | `guide::friendly` | ASVS V7 |

## In development and release

| Practice | How | Evidence | Helps with |
|---|---|---|---|
| Written security requirements and threat model | `docs/THREAT_MODEL.md`, reviewed when security-relevant parts change | this folder | SSDF PO.1 |
| No third-party dependencies | All crypto and networking in-tree; CI and the release script fail if `Cargo.toml` gains a dependency | `.github/workflows/ci.yml`, `packaging/build-release.sh` | SSDF PW.4, TSC CC9.2 |
| Software bill of materials | `ehiko sbom` produces CycloneDX 1.5 with the binary's BLAKE3 hash; published with each release | `src/upgrade.rs` | SSDF PS.3, PW.4 |
| Automated tests on each change | Unit tests (including official crypto test vectors) and end-to-end tests on Linux and Windows | `.github/workflows/ci.yml`, `tests/` | SSDF PW.8 |
| Static analysis | Clippy correctness and suspicious lints must pass | `.github/workflows/ci.yml` | SSDF PW.7 |
| Protected release integrity | Locked builds (`--locked`), SHA-256 checksums, Ed25519-signed manifest from an offline key, platform code signing (Authenticode, Apple notarization) | `.github/workflows/release.yml`, `packaging/` | SSDF PS.1, PS.2, PS.3 |
| Vulnerability disclosure and response times | `SECURITY.md` | `SECURITY.md` | SSDF RV.1, RV.2 |
| Incident response | Playbooks for a leaked release key, a compromised host, a compromised member and a lost device | `docs/INCIDENT_RESPONSE.md` | SSDF RV.2, RV.3, TSC CC7.4 |

## What your organisation still needs to do

- Turn on full-disk encryption on members' computers.
- Run `ehiko access --export` on a schedule (for example quarterly) and keep the file.
- Keep each member's `ehiko journal --export` if you need per-device action logs.
- Decide who holds the release signing key if you build your own releases, and keep it offline.
- Set the security contact in `SECURITY.md`.
