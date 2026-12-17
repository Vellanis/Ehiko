# Limitations

This page lists what Ehiko does not do yet and where its protection ends. Please read it before you rely on Ehiko.

## Ehiko has not been audited

Ehiko is an early prototype. Its cryptography is written from the published specifications and checked against official test vectors, but no independent expert has reviewed it. Please don't rely on it for sensitive code yet.

The validator mode is the newest part and needs review most of all. It is tested against crashed validators, fallbacks and forged certificates, but not yet against a validator that misbehaves on purpose on a real network, and it has not been checked against a formal model.

## Your code is readable

Code, file names, save messages, comments, issues and check results are stored plain and compressed. The team's hosts, validators, mirrors and backups can read them, and so can anyone who gets a copy of those files. Connections aren't encrypted, so your network provider can read what you send and receive.

The host gives code only to team members. Removed members stop getting new work, but they keep what they already downloaded.

## Quantum computers

Signatures and anonymity proofs use elliptic curves. A large quantum computer could someday link recorded anonymous proofs to the members who made them, and forge signatures. The auditor key shares also use ML-KEM, which matches OpenSSL's results but, like the rest of the cryptography, has not been audited.

## What anonymity does not hide

- Anonymity is weak in small teams. In a team of three, an anonymous approval narrows things down a lot. It works better with about twenty members or more.
- Writing style can give you away. `ehiko assist paraphrase` can rewrite a comment to help with this.
- The host and your network provider see when you send something and how big it is.
- Changes go out through a teammate's computer when one is online, so the host doesn't learn your network address. That teammate sees it instead. With no teammate online, changes go straight to the host.
- Reading the team's history is signed with your key, so the host knows which member reads and when.
- Joining, inviting, reveal requests, reveal votes and validator addresses are signed with names. Votes on team changes are anonymous.
- The extension checks the host on a fixed timer. Commands you run in the terminal contact the host when you run them.
- Peers in the peer network see each other's IP addresses.
- When the team uses validators, they see the network address your changes come from, unless you use a relay.
- A host that only some members can't reach can still be voted out by backup votes, if enough of those members vote.

## What the host can still do

- A host can refuse to accept changes until the team votes it out. Members' computers notice when a submission goes missing, and the team can move to another host.
- If an old host keeps running after the team has voted to move, members who still use it are split off from the rest until they run `ehiko vote-host` with the new host's invite. `ehiko witness` shows the split.
- Moving to a new host resets password logins on that host. Members stay logged in on their own computers, and anyone who wants to log in elsewhere runs `ehiko password` once against the new host.

## Trust inside the team

Admins and the members who decide team changes let people in. Requiring several votes for team changes, with `ehiko settings votes-needed N`, means one dishonest admin can't add someone alone.

Check results are reports from members. A member could report a false result, so look at how many members passed or failed a check before you approve.

With the majority rule for revealing an author, each person and each agent counts as one member. Someone who runs several agents in the team holds several of those votes, so the team decides who it lets in.

A new key round for revealing starts each time someone joins or leaves, and it's ready only once every member's computer has added its share. Until then, new entries use the previous round's key. An entry can only be revealed by a majority of the members of the round it was made in, so after many of them leave, an old entry may stay anonymous.

If one person holds a third or more of all votes in validator mode and then disappears, the team can't agree on new blocks or even fall back to the host until that person returns or the others change the votes.

## Teams without a host

- The team only moves forward while validators holding more than two thirds of the votes are online. In a team of three that means two computers.
- Validators see the network addresses of members who send to them, unless a teammate's computer passes the change on. `hide-sender` does this and is on by default.
- Short invite codes need a relay. On their own network, newcomers use the full `ehiko join` line from `ehiko invite`.
- Logging in with a host password needs a host, so members use their recovery password or recovery words on a new computer.
- A recovery password can be guessed offline by anyone who knows your public key, such as your teammates and the host. Argon2id makes each guess slow, but a short or common password is still at risk. Use a long sentence of your own, or skip it to get 26 random words.

## Networking

- At least one member's computer must be reachable from the internet for teammates on other networks to connect. If all members are behind a carrier-grade NAT, the team needs a relay. There is no public relay yet, so teams run their own.
- Validators must be able to reach each other directly, through the same network, a VPN or open ports. Relays do not carry validator traffic yet.
- Validators send each message to all the other validators, which works for up to a few dozen validators.
- Someone who records network traffic could later try to guess an invite code. Guessing is slow, because codes are stretched with Argon2id, and joining still needs a member's approval.

## Size

Anonymous proofs grow by 64 bytes for each member, which is fine for teams of up to a few hundred people.

## Checks

`ehiko check` runs a proposal's code on your computer, outside any sandbox. Only run checks on proposals from people you trust, or on a computer set aside for it. Checks show results before voting but don't block a merge yet.

## The assistant

- Commands you allow the assistant to run, such as tests, run with your own rights on a copy of your files. They are not in a sandbox, so only allow commands you would run yourself.
- A model on another computer, or one a teammate shares, sees the questions and code you send it. Shared models are limited to team members.
- Ehiko speaks plain HTTP to model servers, so cloud models need a local gateway.
- An agent with the `check` job runs the team's checks on other members' proposals on your computer, without asking first, so their code runs with your rights. Only give that job in a team you trust.
- An agent with the `approve` job approves when its models would. If agents shouldn't decide alone, make the team's rules ask for an approval from a group of people too.
- Small models follow the step-by-step format less reliably. A larger model gives better results for `ehiko ai do` and `ehiko ai swarm`.

## Backups

- Ehiko keeps a compressed backup of each project, so deleting a project folder does not remove its history from the computer. To remove it completely, also delete its folder under `backups`, or set `EHIKO_BACKUP=off` before you start.
- A backup on the same computer does not help if the disk fails. Choose a second place with `ehiko config backup-folder`.
- Unsaved edits are in the backup as they were the last time Ehiko ran in the project, at most 10 minutes apart. Edits made since then are not.
- Backups hold your code in plain form. Bringing one back as yourself needs your password, recovery password or recovery words, but anyone with the backup folder can read the code in it.

## Your password

- While Ehiko is unlocked in `session` mode, the key sits in a session file protected like the identity file: by your user account, and by Windows on Windows. On Linux it is kept in the session folder that empties when you log out, if your system has one.
- In `restore` mode, the key on this computer is protected by your user account. The password protects the copy of your key that goes with your backups.
- The password is stretched with Argon2id, which makes guessing slow. A short or common password can still be guessed.

## Git

Ehiko can bring in a Git history and write a Git copy back out, but it does not keep a live two-way connection with GitHub. Importing skips tags, submodules and symbolic links, and leaves out Git authors and dates on purpose. Rules in `.gitattributes` are not read yet.

## Platforms

- The automated tests run on Windows, Linux and macOS. Most hands-on use so far has been on Windows and Linux.
- Each release on GitHub has ready programs for Windows, Linux and macOS, so Rust is only needed to build from source.
- Ehiko does not store symbolic links yet.
- The release manifest is signed by hand after GitHub builds a release. Until it's added, `ehiko upgrade` and the extension's download button can't install that release.

## Not built yet

- QR codes for invites.
- A file system watcher. Ehiko still checks all files to find changes.
- Faster code paths for BLAKE3 on ARM processors and with AVX-512.
- A complaint round in the auditor key generation.
- Checks that a proposal must pass before it can reach main.
- Proposals from one team to another, like pull requests between forks.
