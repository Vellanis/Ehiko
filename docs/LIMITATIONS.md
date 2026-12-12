# Limitations

This page lists what Ehiko does not do yet and where its protection ends. Please read it before you rely on Ehiko.

## Ehiko has not been audited

Ehiko is an early prototype. Its cryptography is written from the published specifications and checked against official test vectors, but no independent expert has reviewed it. Please do not use it for real secrets yet.

The validator mode is the newest part and needs review most of all. It is tested against crashed validators, fallbacks and forged certificates, but not yet against a validator that misbehaves on purpose on a real network, and it has not been checked against a formal model.

## Quantum computers

ML-KEM protects the team keys and the connections, but not the anonymity proofs or the signatures. A large quantum computer could someday link recorded anonymous proofs to the members who made them, and forge signatures. History written before all members published an ML-KEM key stays protected only by elliptic-curve encryption. ML-KEM in Ehiko matches OpenSSL's results, but like the rest of the cryptography, it has not been audited.

## What anonymity does not hide

- Anonymity is weak in small teams. In a team of three, an anonymous approval narrows things down a lot. It works better with about twenty members or more.
- Writing style can give you away. `ehiko assist paraphrase` can rewrite a comment to help with this.
- Cover traffic runs while VS Code is open or while `ehiko cover` runs. The host can see when it runs, so it learns when your editor is open, but not when you work within that time.
- Without cover traffic, the host learns when you act and roughly how big each save is.
- Teammates should use the same cover interval, because a different pace can help tell members apart.
- Joining, inviting, team votes and key changes are signed and go out right away, so the host sees when they happen.
- The host sees each member's network address unless the team uses a relay. It also sees how much encrypted data the team stores in total.
- The extension checks the host on a fixed timer. Commands you run in the terminal contact the host when you run them, unless cover traffic queues them.
- Peers in the peer network see each other's IP addresses.
- When the team uses validators, they see the network address your changes come from, unless you use a relay.
- A host that only some members can't reach can still be voted out by backup votes, if enough of those members vote.

## Cover traffic is slower

With cover traffic, a shared change waits for the next cover message, which is up to 5 minutes at the default pace. A large save goes out one piece per message. A save of 100 KB needs about seven pieces, which takes about half an hour. A first upload of a big project can take days. Adding `--now` to a command sends it right away, and then the host sees when you sent it and roughly how big it is.

Cover messages are stored in the history. At the default pace, that is about 5 MB a day for each member while cover traffic runs.

## What the host can still do

- A host can refuse to accept changes until the team votes it out. Members' computers notice when a submission goes missing, and the team can move to another host.
- If an old host keeps running after the team has voted to move, members who still use it are split off from the rest until they run `ehiko vote-host` with the new host's invite. `ehiko witness` shows the split.
- Moving to a new host resets password logins on that host. Members stay logged in on their own computers, and anyone who wants to log in elsewhere runs `ehiko password` once against the new host.

## Trust inside the team

Admins and the members who decide team changes hand out the team keys to new members. A dishonest one could hand out wrong keys. Requiring several votes for team changes, with `ehiko settings votes-needed N`, reduces this risk.

If one person holds a third or more of all votes in validator mode and then disappears, the team can't agree on new blocks or even fall back to the host until that person returns or the others change the votes.

## Networking

- At least one member's computer must be reachable from the internet for teammates on other networks to connect. If all members are behind a carrier-grade NAT, the team needs a relay. There is no public relay yet, so teams run their own.
- Validators must be able to reach each other directly, through the same network, a VPN or open ports. Relays do not carry validator traffic yet.
- Validators send each message to all the other validators, which works for up to a few dozen validators.
- Someone who records network traffic could later try to guess an invite code. Guessing is slow, because codes are stretched with Argon2id, and joining still needs a member's approval.

## Size

Anonymous proofs grow by 64 bytes for each member, which is fine for teams of up to a few hundred people.

## The assistant

- Commands you allow the assistant to run, such as tests, run with your own rights on a copy of your files. They are not in a sandbox, so only allow commands you would run yourself.
- A model on another computer, or one a teammate shares, sees the questions and code you send it. Shared models are encrypted on the way and limited to team members.
- Ehiko speaks plain HTTP to model servers, so cloud models need a local gateway.
- Small models follow the step-by-step format less reliably. A larger model gives better results for `ehiko ai do` and `ehiko ai swarm`.

## Backups

- Ehiko keeps an encrypted backup of each project next to your identity, so deleting a project folder does not remove its history from the computer. To remove it completely, also delete its folder under `backups`, or set `EHIKO_BACKUP=off` before you start.
- The backup is on the same computer, so it does not help if the disk fails. A team host or a teammate's copy covers that.

## Git

Ehiko can bring in a Git history and write a Git copy back out, but it does not keep a live two-way connection with GitHub. Importing skips tags, submodules and symbolic links, and leaves out Git authors and dates on purpose. Rules in `.gitattributes` are not read yet.

## Platforms

- Ehiko has been tested on Windows and Linux. It should build on macOS, but nobody has tested it there yet.
- Each release on GitHub has ready programs for Windows, Linux and macOS, so Rust is only needed to build from source.
- Ehiko does not store symbolic links yet.

## Not built yet

- QR codes for invites.
- A file system watcher. Ehiko still checks all files to find changes.
- Faster code paths for BLAKE3 on ARM processors and with AVX-512.
- A complaint round in the auditor key generation.
- Signed release manifests for every release. `ehiko upgrade` and the extension's download button only work with a release signed with the Ehiko release key.
