# Threat model

This describes what ehiko protects, from whom, and where the limits are. It is reviewed at each release that changes the protocol, the crypto, the relay, the UI server or the release process (see the release checklist).

## What we protect

| Asset | Why it matters |
|---|---|
| Code and history | The team's work. Must stay unreadable to anyone outside the team, including whoever runs the host or relay. |
| Who wrote, approved or commented on what | Reviews are anonymous by design; linking an action to a person would undermine that. |
| Identity keys (and recovery codes) | Whoever holds one can act as that member. |
| The team's rules and membership | Who can change main and who decides team changes. |
| The ehiko program itself | A tampered binary or update could defeat the protections above. |

## Who might attack

| Actor | What they can do | What stops them |
|---|---|---|
| Curious or hostile host operator | Sees encrypted blocks, timing, sizes, network addresses | Content is encrypted to the team before upload; actions are signed with ring signatures and blind tokens, so the host can't tell which member did what. Cover traffic sends equal-size messages on a fixed clock and splits large saves into equal pieces, which hides when members act and how big their saves are. A relay hides network addresses. |
| Host that lies or rewrites history | Could show different members different histories, drop entries, or fork | Members replay and verify the blocks; blocks are hash-chained; `ehiko heads` / `ehiko witness` compare views; with validators, blocks need over two thirds of votes. The team can vote the host out. |
| Relay operator | Sees which host key gets connections, connection timing and sizes, and lookups of invite codes | Traffic passing through is sealed to the host's key; invite-code blobs are encrypted with a key derived from the code (Argon2id); lookups use a derived identifier, not the code. The relay keeps no logs. |
| Future quantum attacker with recorded traffic and history | Could try to break today's elliptic-curve encryption later | Team key grants, auditor shares and connections combine Edwards25519 with ML-KEM-768. Anonymity proofs and signatures are not quantum-resistant (see limitations). |
| Network attacker (same Wi-Fi, ISP) | Can watch, block, or try to impersonate a host or relay | Requests are sealed to the pinned host key; responses are authenticated; host keys are pinned on first contact and a change is refused loudly. LAN code replies are authenticated by the code itself. |
| Someone who guesses an invite code | Could try to find a team | Codes have ~37 bits of randomness, expire (default 7 days), and are stretched with Argon2id (64 MiB, 3 passes) before use, making guessing slow; the relay rate-limits lookups. Even with a valid code, a person only gets to *ask* to join — an admin must admit them. |
| Malicious member | Can read the code (they're on the team), spam, or post abuse | Rate limits per member per window; anonymous entries can be unmasked only by a threshold of auditors, and unmask requests are visible to all members. Membership changes need the team's votes. |
| Stolen or lost laptop | Gets the project folder and identity file | The identity file is protected by the OS (DPAPI on Windows) or a password; project files on disk are as safe as the disk. Use full-disk encryption. A recovery code restores access elsewhere; an admin can remove the lost key. |
| Local malware or other local users | Could read files, keystrokes, or talk to `ehiko ui` | Out of scope for full protection. `ehiko ui` only listens on 127.0.0.1, checks the Host header, refuses cross-site requests and needs a random per-session token. |
| Supply-chain attacker | Could tamper with dependencies, builds or updates | ehiko has zero third-party dependencies (enforced in CI and at release). Releases are signed with an offline Ed25519 key; `ehiko upgrade` refuses anything whose manifest signature, size or BLAKE3 hash doesn't match. Install scripts verify SHA-256 checksums. Platform code signing is applied on top. |

## Trust boundaries

1. Your computer ↔ the network: data leaving is encrypted to the team or sealed to the host.
2. Member ↔ host: the host is trusted for availability, not for confidentiality or honesty.
3. Host ↔ relay: the relay is trusted for nothing except forwarding.
4. Browser ↔ `ehiko ui`: only same-machine, same-session requests with the token are served.
5. Maintainers ↔ users: only signed releases are installed by `ehiko upgrade`.
6. Member ↔ member (peer network): a peer is not trusted; each block it passes on is checked against the host's signature or the validators' certificate, and submissions are checked by the host. A peer can withhold, delay or drop, not forge.

## Known limits

- **No independent audit yet.** The crypto follows published specs and passes official test vectors, but that is not an audit.
- **Traffic analysis.** Cover traffic hides when members act within the time it runs, but the host still sees when each member's cover traffic starts and stops, when signed entries such as joins and votes arrive, and the total size of the history. Without a relay, it also sees network addresses.
- **Small teams.** Anonymity is only as large as the group: in a team of two, the other person knows it was you.
- **Writing style.** Comment text can identify its author. `ehiko comment --paraphrase` can rewrite it with a local model.
- **Invite codes on a hostile LAN.** A passive observer who records a code lookup and reply could brute-force the code offline (slowly, because of Argon2id) after the fact. By then the joiner has already pinned the right host key, and joining still needs an admin's approval.
- **Same-machine attackers** with your user account can read your files and keys.
- **The assistant.** It can only do what a member allows in that project. Commands it may run execute with the member's rights on a copy of the files, without a sandbox. A model on another computer, or one a teammate shares, sees what is sent to it. Shared models check with a ring signature that the request comes from a current member without learning which one, and refuse old or repeated requests.
- **Peer network.** Peers learn each other's IP addresses and when they're online. The first computer to receive a change sent through peers could guess its sender; Dandelion++ (one quiet hop chain, then broadcast) makes that much harder but doesn't rule it out in tiny teams. Address lists can be polluted with bogus entries, which only slows connections; peers are dropped after repeated failures. UPnP asks the router to open one TCP port, only while ehiko runs and for an hour at a time.
- **Denial of service.** A host or relay can refuse service. Teams can move hosting by vote, and members keep full copies of the history.

## Out of scope

Physical attacks, compromised operating systems, and attacks on the person (coercion, social engineering).
