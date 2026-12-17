# Threat model

This describes what ehiko protects, from whom, and where the limits are. It is reviewed at each release that changes the protocol, the crypto, the relay or the release process (see the release checklist).

## What we protect

| Asset | Why it matters |
|---|---|
| Code and history | The team's work. Hosts only hand it to team members. It is stored and sent unencrypted, so whoever runs the host, a relay or the network in between can read it. |
| Who wrote, approved or commented on what | Reviews are anonymous by design; linking an action to a person would undermine that. |
| Identity keys (and recovery passwords and words) | Whoever holds one can act as that member. |
| Backups and the password file | Whoever opens them sees the project's files and history. |
| The team's rules and membership | Who can change main and who decides team changes. |
| The ehiko program itself | A tampered binary or update could defeat the protections above. |

## Who might attack

| Actor | What they can do | What stops them |
|---|---|---|
| Curious or hostile host operator | Reads the team's code and history, sees timing, sizes and network addresses | Actions are signed with ring signatures and blind tokens, so the host can't tell which member did what. Changes go through a teammate's computer when one is online, which hides the sender's address. The team can vote the host out and move to its own. |
| Host that lies or rewrites history | Could show different members different histories, drop entries, or fork | Members replay and verify the blocks; blocks are hash-chained; `ehiko heads` / `ehiko witness` compare views; with validators, blocks need over two thirds of votes. The team can vote the host out. |
| Relay operator | Sees which host key gets connections, connection timing and sizes, and lookups of invite codes; can read traffic passing through | Responses are signed by the host's pinned key, so the relay can't change them; invite-code blobs are encrypted with a key derived from the code (Argon2id); lookups use a derived identifier, not the code. The relay keeps no logs. |
| Future quantum attacker with recorded traffic and history | Could try to link anonymous proofs or forge signatures later | Auditor key shares combine Edwards25519 with ML-KEM-768. Anonymity proofs and signatures are not quantum-resistant (see limitations). |
| Network attacker (same Wi-Fi, ISP) | Can read traffic, block it, or try to impersonate a host or relay | Traffic isn't encrypted, so code and comments on the wire are readable. Responses are signed by the pinned host key, host keys are pinned on first contact and a change is refused loudly. LAN code replies are authenticated by the code itself. |
| Outsider who knows the host's address | Could ask the host for the team's history | Without a member's signature, the host withholds the team's content and gives only names, votes and fingerprints of the rest. Peer nodes pass submissions only to nodes vouched for by a member. |
| Someone who guesses an invite code | Could try to find a team | Codes have ~37 bits of randomness, expire (default 7 days), and are stretched with Argon2id (64 MiB, 3 passes) before use, making guessing slow. Even with a valid code, a person only gets to *ask* to join, and a member who decides team changes must admit them. |
| Malicious member | Can read the code (they're on the team), spam, or post abuse | Rate limits per member per window; anonymous entries can be unmasked only by a majority vote of all members, or by enough of the named auditors, and unmask requests are visible to all members. Membership changes need the team's votes. |
| Stolen or lost laptop | Gets the project folder, identity file and backups | In `session` mode the identity key is encrypted with your password (Argon2id) while Ehiko is locked. In `restore` mode it is protected by the OS (DPAPI on Windows). Project files and backups on disk are as safe as the disk, so use full-disk encryption. The recovery password or words restore access elsewhere, and the team can remove the lost key. |
| Someone finds your backup folder | Gets the code in your backups and the password file | They can read the code. To act as you, they need your password, recovery password or recovery words, and Argon2id makes each guess slow. |
| Someone who knows your public key | Can try to guess a recovery password offline | Argon2id with 256 MiB of memory makes each guess slow, and setup asks for at least 12 characters. Random recovery words can't be guessed. |
| Local malware or other local users | Could read files or keystrokes | Out of scope. Ehiko does not run a local web page, so there is no browser page for them to talk to. |
| Supply-chain attacker | Could tamper with dependencies, builds or updates | ehiko has zero third-party dependencies (enforced in CI and at release). Releases are signed with an offline Ed25519 key; `ehiko upgrade` refuses anything whose manifest signature, size or BLAKE3 hash doesn't match. Install scripts verify SHA-256 checksums. Maintainers can add platform code signing with the scripts in `packaging/`. |

## Trust boundaries

1. Your computer ↔ the network: data leaving is plain; requests for history are signed by you, and replies are signed by the host.
2. Member ↔ host: the host is trusted to keep the code from outsiders and to stay available, not for honesty about the history.
3. Host ↔ relay: the relay is trusted for nothing except forwarding.
4. Maintainers ↔ users: only signed releases are installed by `ehiko upgrade`.
5. Member ↔ member (peer network): a peer is not trusted; each block it passes on is checked against the host's signature or the validators' certificate, and submissions are checked by the host. A peer can withhold, delay or drop, not forge.

## Known limits

- **No independent audit yet.** The crypto follows published specs and passes official test vectors, but that is not an audit.
- **Plain code.** The host, validators, mirrors, backups and anyone on the network path can read the code.
- **Traffic analysis.** The host sees when changes arrive and how big they are, when entries signed with names, such as joins and reveal votes, arrive, and which member reads the history.
- **Small teams.** Anonymity is only as large as the group: in a team of two, the other person knows it was you.
- **Writing style.** Comment text can identify its author. `ehiko comment --paraphrase` can rewrite it with a local model.
- **Invite codes on a hostile LAN.** A passive observer who records a code lookup and reply could brute-force the code offline (slowly, because of Argon2id) after the fact. By then the joiner has already pinned the right host key, and joining still needs an admin's approval.
- **Same-machine attackers** with your user account can read your files and keys.
- **The assistant.** It can only do what a member allows in that project. Commands it may run execute with the member's rights on a copy of the files, without a sandbox. A model on another computer, or one a teammate shares, sees what is sent to it. Shared models check with a ring signature that the request comes from a current member without learning which one, and refuse old or repeated requests.
- **Peer network.** Peers learn each other's IP addresses and when they're online. The first computer to receive a change sent through peers could guess its sender; Dandelion++ (one quiet hop chain, then broadcast) makes that much harder but doesn't rule it out in tiny teams. Address lists can be polluted with bogus entries, which only slows connections; peers are dropped after repeated failures. UPnP asks the router to open one TCP port, only while ehiko runs and for an hour at a time.
- **Denial of service.** A host or relay can refuse service. Teams can move hosting by vote, and members keep full copies of the history.

## Out of scope

Physical attacks, compromised operating systems, and attacks on the person (coercion, social engineering).
