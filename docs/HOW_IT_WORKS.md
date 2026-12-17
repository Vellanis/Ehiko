# How Ehiko works

This page explains how Ehiko keeps your team's code and reviews. The first part explains the ideas in plain words. The second part names the exact methods for readers who want to check them.

## The ideas

### Your team hosts its code

Ehiko keeps the history of your files on computers your team runs: a host, validators or members' own computers. No outside company runs a server for you.

Files are split into pieces at points that depend on their content, so a small edit to a big file stores only the pieces that changed. Each piece is compressed, and many small pieces are packed into a few larger files.

### Only members get the code

Code is stored plain, so the team's computers can read it. The host gives the full history only to members, who sign each request with their key. Anyone else gets the same blocks with the team's content replaced by a fingerprint. They can still check the blocks and see names and votes, which they need to join, but not the code, comments or issues. Removed members stop getting new work.

### Reviews are anonymous

When you approve, comment on a change or one of its lines, like it, update an issue or report a check result, Ehiko attaches a mathematical proof that the action came from one of the team's members. The proof does not reveal which member.

The proofs still enforce the rules. They are designed to stop a member from approving the same change twice, approving a change they wrote, or liking the same thing twice. Members' computers check these proofs themselves.

Within one proposal, a member's comments share a pseudonym, so a conversation is easy to follow. Pseudonyms do not carry over between proposals.

Issue updates can carry your name instead, if you add `--name`.

### Your network address stays with your teammates

When a teammate's computer is online, your change goes to it first and it passes the change on. The host then sees the teammate's network address instead of yours. This is the `hide-sender` setting, which is on by default.

### Anonymity can be lifted, but only openly

Sometimes a team needs to know who did something, for example after a serious abuse. Each proof carries the author's identity in a form that only a majority of the team's members can open together. A team can name a smaller group of auditors instead, and then only enough of them together can open it.

A request to reveal an author must name the entry and give a reason. Members can see who asked, the reason and who approved it.

### Issues, line comments and checks

Issues live in the team's history next to comments. Members open, comment on, label, assign, link, edit and close them. A save message with "fixes #12" closes issue 12 when the change reaches main.

Line comments point at a file and line in one version of a proposal. Any member can mark a comment thread resolved or open it again.

A file called `ehiko.checks` on main lists commands, such as `tests: cargo test`. `ehiko check` runs them on a proposal in a temporary folder and posts pass or fail. Each member's result counts once per check and version, and the result carries no name.

### The team makes the rules

The rules live in a file in the project called `ehiko.policy`. They say who may change which files and how many approvals a change needs. Changing the rules is itself a change that has to follow the current rules.

Team changes, such as adding members, removing members, choosing auditors and moving the host, go through anonymous votes. The team decides who may vote on them and how many votes are needed.

### The host puts things in order but decides nothing

A team has a host. The host collects changes and votes and puts them in order in a shared history made of numbered, signed blocks.

The host does not decide what is allowed. Members' computers check the blocks, proofs and rules on their own, and work out the main version for themselves. A host that tries to cheat is caught, because its blocks fail those checks.

If a host shows different members different histories, `ehiko witness` turns the two conflicting signed blocks into proof that the host lied. If the host drops a submission, the member's computer notices that its change did not arrive.

### The team can replace the host

Any member can offer to host, and the members who decide team changes can vote to move. If the old host is still running, it adds the votes to the history and steps down. If it has disappeared, the new host collects the votes and continues the history from its own copy. Members' computers accept the new host only when the move carries enough valid votes.

A team can also name backup hosts in advance with `ehiko settings backup-hosts`. If the host stays offline for longer than the team chose, ten minutes by default, members' computers vote for the first backup that answers on their own. The backup takes over once enough votes arrive, and nobody has to run `ehiko vote-host` by hand.

### Agreeing without a single host

A team can choose to have no single computer in charge of the order. With `ehiko settings ordering validators`, members who hold votes run `ehiko validate`, and their computers agree on each block together.

In this mode, members send their changes straight to the validators. The host only receives a change when the validators have not included it after a few seconds, so the team keeps working while the host is switched off. Members also download new blocks from the validators when the host can't be reached.

A block counts when validators holding more than two thirds of all votes have signed it. If too few validators are online to agree, and validators holding more than a third of the votes ask for help, the host adds the block as a fallback.

Members can give their vote to someone else with `ehiko delegate NAME`. Members can see how many votes each person holds, but not who gave them.

### Teammates on different networks

Members' computers that run Ehiko keep the full history and talk to the computers of other members. The idea comes from how Bitcoin nodes work.

- Computers tell each other about new blocks and pass along the addresses of other members' computers.
- A computer behind a home router asks the router to open a port. Teammates then check from outside whether that worked.
- If a computer still can't be reached, it keeps a connection open to a teammate's computer that can be reached, and others reach it through that teammate.
- A change sent while the host is offline first goes quietly to one teammate and then spreads to the others. This makes it harder for the first computer that sees the change to tell who made it. The change goes in as soon as the host is back.

Peers carry and keep the history, but they do not decide it. New blocks still come from the host, or from the validators when that mode is on.

### Your identity

Your identity is a private key. If you chose a recovery password in setup, the key is made from it with Argon2id, using a lot of memory so that each guess is slow. Otherwise the key is random. It is not made from your everyday password. On Windows it is protected so that only your Windows account on that computer can open it. On Linux and macOS it is stored in a file only you can read.

If you set a password, Ehiko also keeps the key in a password file. Your password is stretched with Argon2id into a key that opens a random vault key, and the vault key opens your identity. Changing the password only changes the first step. In `session` mode, this password file is the only copy on disk while Ehiko is locked. A copy goes with your backups, so a new computer can open them with your password.

Your recovery words are the key itself in a form you can write down: 26 words from a list of 2048. The last 30 bits are a CRC check, which catches any single wrong word and any two neighbouring words swapped, and lets through about one other mistake in a billion. The first four letters of each word are enough. Ehiko 0.15.1 and older wrote 24 words with a weaker check that misses about 1 mistake in 256. Those lists still work, and Ehiko then asks you to write down the new 26 words, which hold the same key. Both the recovery password and the words give the same key.

### Backups

Each backup holds the project's `.ehiko` folder, compressed, and a record of your unsaved files. Backups aren't encrypted. The password file that goes with them protects only your key.

## The technical details

### Storage

- Files are split with FastCDC content-defined chunking, with chunks of 4 to 64 KiB.
- Each chunk, file list, folder and version is an object. Its id is a BLAKE3 hash of its content, so the same content has the same id on any computer.
- Objects of 64 bytes or more are compressed with DEFLATE, implemented in this repository. When a 4 KiB sample from the middle doesn't shrink, the object is stored as it is.
- New objects start as single files. Once there are 512 of them, Ehiko packs them into one pack file with a sorted index. A save with many new files writes a pack straight away. When there are 8 packs, they are merged into one.

### Anonymous proofs

Approvals, comments, likes, issue updates, check results and anonymous submissions use accountable linkable ring signatures over Edwards25519. Each proof carries tags whose contexts are separate for each feature.

- A submission is tagged with `author/<change>`, so each change has one anonymous author and only that author can update it.
- An approval is tagged with `vote/<version>/<group>`, which allows one approval per member per group. It is also checked against `author/<change>`, which rejects self-approval.
- A comment, a line comment and marking a thread resolved are tagged with `thread/<change>`, which gives a stable pseudonym within one proposal.
- A like is tagged with `like/<target>`, which allows one like per member.
- An issue update is tagged with `issue/<nonce>`, where the nonce is fresh for each update.
- A check result is tagged with `check/<version>/<name>`, which allows one result per member per check and version.

Each proof also encrypts the signer's key to the auditors' threshold key, with a proof that it encrypted the right key. With the majority rule, every member is an auditor and the threshold is more than half of the members. Each time someone joins or leaves, a new key round starts. It's ready once every member's computer has added its share, and until then new entries use the previous key. An entry can only be opened by a majority of the members of the round it was made in. The auditor key is created by a dealer-free distributed key generation (joint Feldman). Revealing a signer needs k partial decryptions, each with a Chaum–Pedersen proof. Auditor key shares reach each auditor in a hybrid package: an Edwards25519 Diffie–Hellman secret and an ML-KEM-768 shared secret, hashed with BLAKE3 into one key, with XChaCha20-Poly1305.

Proofs grow by 64 bytes per member, which is comfortable up to a few hundred members.

### Anonymous tokens

The host does not check ring signatures. Instead, each member asks for a batch of blinded tokens once per window of 30 blocks and signs that request with their own key. The host signs the batch with the epoch's token key and proves with a batched DLEQ proof that it used the key published in the signed block header. Each anonymous message spends one token. The host can check a token quickly and refuse a second spend, but the blinding is designed to stop it from linking a token to the request it came from.

### Connections

Requests and responses are plain. A request for history carries the member's Ed25519 signature over the host's key, the time, a random nonce and the request, and the host checks the signer against the team's members. Each response is signed with the host's long-term key over the nonce and the response, and the client checks it against the key it pinned when it joined. Anonymous submissions carry no signature.

For readers who aren't members, the host replaces each anonymous entry with its Merkle leaf hash, so the block hash and signature still check out.

### Accounts

The identity key sits in an envelope that is opened with an OPRF (2HashDH) and Argon2id. New envelopes use 256 MiB of memory and 3 passes. Envelopes made by older versions keep their settings until the password is changed or recovered. Invite codes are stretched with Argon2id at 64 MiB and 3 passes. The login protocol is designed so the host does not see the password or anything that could replace it, and guessing a password needs the host, which limits attempts.

### Blocks

Blocks have heights instead of timestamps. They are hash-linked and signed. Each block is one anonymity round, in which submissions are shuffled.
After verifying the history, a computer saves a checkpoint, so the next check only has to process new blocks.

### Validator agreement

Validator mode follows a Tendermint-style protocol with propose, prevote and precommit rounds, locking and per-round timeouts. It stays safe as long as dishonest validators hold less than a third of the votes. If a height is not agreed after three rounds, validators sign a fallback message and refuse to commit at that height, and the host signs the block once those signatures hold more than a third of the votes. A fork between an agreed block and a fallback block would need a validator to sign both, and those two signatures are the proof.

### Teams without a host

When the team votes for `ehiko settings host none`, the host's key in the team's history becomes empty. From the next block on, only blocks signed by validators holding more than two thirds of the votes count, and the fallback that needs the host's signature can no longer happen. Members' computers switch their connection to a validator that answers, and download new blocks from validators.

A newcomer signs a join request with their own key and sends it to a validator. The request only counts in a team without a host, and only once per name and key. A member then lets them in with the usual vote. Joining with a host password needs a host, so members of such a team use their recovery password or recovery words on a new computer.

### Validators and backup hosts

When the team uses validators, a member's computer sends each entry to all validators in parallel and waits for it to appear in a block. If it has not appeared after 8 seconds, it also gives the entry to the host, which needs it to add a fallback block. If the member uses a relay, entries go through the relay to the host instead, so validators do not learn the member's network address.

Backup hosts are a team setting, chosen by vote, with up to five computers and a waiting time. A member's computer notes when the host first stopped answering. After the waiting time, if the member can vote on team changes, it casts an anonymous vote to move hosting to the first backup that answers with the expected key. This is the same vote as `ehiko vote-host`, so the usual vote threshold applies.

### Peer network

Peer messages exchange addresses and heights, announce new blocks, check reachability from outside, and spread offline submissions with Dandelion++ (stem then fluff). Port mapping uses UPnP. Each host also runs a small relay hub, so that members who can't be reached directly can keep a tunnel open through a reachable teammate. Each peer node signs its node key with its owner's member key. Nodes pass submissions on only to nodes vouched for by a current member, the host and validators, and the host shares only those addresses.

### Cryptography in this repository

Ehiko has no third-party dependencies. BLAKE3, ChaCha20-Poly1305, Ed25519, Argon2id, SHA-512, SHA-3, SHAKE, ML-KEM-768 and the other primitives are implemented in `src/crypto/` from their specifications. The unit tests check them against the official test vectors from the relevant RFCs and reference implementations. ML-KEM is checked against OpenSSL's implementation: the same seed gives the same public key, and each side decapsulates the other's ciphertexts to the same shared secret.
