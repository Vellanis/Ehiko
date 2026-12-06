# Limitations

This page lists what Ehiko does not do yet and where its protection ends. Please read it before you rely on Ehiko.

## Ehiko has not been audited

Ehiko is an early prototype. Its cryptography is written from the published specifications and checked against official test vectors, but no independent expert has reviewed it. Please do not use it for real secrets yet.

The validator mode is the newest part and needs review most of all. It is tested against crashed validators, fallbacks and forged certificates, but not yet against a validator that misbehaves on purpose on a real network, and it has not been checked against a formal model.

## What anonymity cannot hide

- Anonymity is weak in small teams. In a team of three, an anonymous approval narrows things down a lot. It works better with about twenty members or more.
- Writing style can give you away. `ehiko assist paraphrase` can rewrite a comment to help with this.
- Without `ehiko cover`, the host learns in which time windows you were active, although not what you did.
- Very large changes can be told apart by their size group.
- The host sees how often you sync.
- Peers in the peer network see each other's IP addresses.

## What the host can still do

- A host can refuse to accept changes until the team votes it out. Members' computers notice when a submission goes missing, and the team can move to another host.
- If an old host keeps running after the team has voted to move, members who still use it are split off from the rest until they run `ehiko vote-host` with the new host's invite. `ehiko witness` shows the split.
- Moving to a new host resets password logins on that host. Everyone stays logged in on their own computers, and anyone who wants to log in elsewhere runs `ehiko password` once against the new host.

## Trust inside the team

Admins and the members who decide team changes hand out the team keys to new members. A dishonest one could hand out wrong keys. Requiring several votes for team changes, with `ehiko settings votes-needed N`, reduces this risk.

If one person holds a third or more of all votes in validator mode and then disappears, the team cannot agree on new blocks or even fall back to the host until that person returns or the others change the votes.

## Networking

- At least one member's computer must be reachable from the internet for teammates on other networks to connect. If every member is behind a carrier-grade NAT, the team needs a relay. There is no public relay yet, so teams run their own.
- Validators must be able to reach each other directly, through the same network, a VPN or open ports. Relays do not carry validator traffic yet.
- Validators send every message to every other validator, which works for up to a few dozen validators.
- Someone who records network traffic could later try to guess an invite code. Guessing is slow, because codes are stretched with Argon2id, and joining still needs a member's approval.

## Size

Anonymous proofs grow by 64 bytes for every member, which is fine for teams of up to a few hundred people.

## Git

Ehiko can bring in a Git history and write a Git copy back out, but it does not keep a live two-way connection with GitHub. Importing skips tags, submodules and symbolic links, and leaves out Git authors and dates on purpose. Rules in `.gitattributes` are not read yet.

## Platforms

- Ehiko has been tested on Windows and Linux. It should build on macOS, but nobody has tested it there yet.
- There are no published downloads yet, so you need to build Ehiko from source.
- Ehiko does not store symbolic links yet.

## Not built yet

- QR codes for invites.
- A file system watcher. Ehiko still checks every file to find changes.
- Faster code paths for BLAKE3 on ARM processors and with AVX-512.
- A complaint round in the auditor key generation.
- Published releases. The install scripts, package manifests, signing scripts and the extension's download button are ready, but they need a signed release first. [Releasing](RELEASING.md) explains the steps.
