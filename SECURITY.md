# Security policy

ehiko exists to keep code private and reviews anonymous, so security reports get priority over everything else.

## Reporting a vulnerability

Please report privately. Don't open a public issue for a vulnerability.

- Use GitHub's private vulnerability reporting: https://github.com/Vellanis/Ehiko/security/advisories/new (on the repository page, open Security and choose "Report a vulnerability").

Include what you found, how to reproduce it, and the version (`ehiko version`). If you want credit, say how you'd like to be named.

## What happens next

| Step | Target |
|---|---|
| We confirm we received it | 2 working days |
| We tell you whether we can reproduce it and how serious we think it is | 7 days |
| Fix released for critical and high issues | 30 days |
| Fix released for medium and low issues | 90 days |
| Public advisory | when the fix ships, or 90 days after the report — whichever comes first, unless we agree otherwise |

Severity follows CVSS v3.1. Releases that fix security issues are signed like every release (see `docs/RELEASING.md`), and `ehiko upgrade` only installs signed releases.

## Supported versions

Until 1.0, only the latest release gets security fixes. After 1.0, the latest minor release of each supported major version does.

## Scope

In scope: the `ehiko` program, its network protocol, the relay, the browser UI (`ehiko ui`), the VS Code extension in `vscode/`, the install scripts in `install/`, and the release process.

Out of scope: denial of service by flooding a host you're allowed to reach, attacks that need someone's unlocked computer or recovery code, and social engineering of the maintainers.

## Safe harbour

We won't take legal action against good-faith research that respects this policy, avoids privacy violations and service disruption, and gives us reasonable time to fix the problem before disclosure.

## Current status

ehiko is an early prototype. Its cryptography is implemented in-tree from the published specifications and is tested against official test vectors, but it has **not had an independent security audit**. Don't rely on it for high-risk work until it has.
