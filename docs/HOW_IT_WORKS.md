# How Ehiko works

This page explains how Ehiko protects your work. The first part explains the ideas in plain words. The second part names the exact methods for readers who want to check them.

## The ideas

### Your work is encrypted

Ehiko encrypts your files on your own computer before they go anywhere. File names, folder names, branch names, save messages, comments and votes are encrypted too.

Each project has a team key that only members hold. The host stores and passes on encrypted pieces without the key to open them. When a member is removed, Ehiko creates a new team key, so the removed member doesn't get the key for anything added after they left.

Ehiko also splits files into pieces of varying size and pads each piece, so that the size of what is stored reveals as little as possible about what is inside.

### Protection against future quantum computers

A host keeps your encrypted history for a long time, so someone could copy it today and try to open it years later with a quantum computer. To guard against this, each member gets the team key in a package locked twice: once with today's elliptic-curve encryption and once with ML-KEM, a method designed to resist quantum computers. Both locks must be broken to open it.

Connections to hosts, validators and teammates' computers use the same two locks, with fresh keys that the other side replaces every few minutes and then deletes. A host key that is stolen later does not unlock traffic that someone recorded earlier.

### When you work stays hidden

Encryption hides what you send, but the host could still see when you send it and how big it is. Cover traffic hides this. While it runs, your computer sends one small encrypted message on a fixed clock, every 5 minutes by default. When you share a change, approve or comment, your action takes the place of the next empty message.

All of these messages have the same size. A large save is split into equal pieces, and each piece goes out in place of one empty message. Teammates' computers put the pieces back together. To the host, a busy afternoon and an idle one look the same.

The VS Code extension runs cover traffic while VS Code is open. In the terminal, `ehiko cover` starts it. The cost is speed: shared changes wait for the next message, and large saves take one message per piece.

### Reviews are anonymous

When you approve, comment on or like a change, Ehiko attaches a mathematical proof that the action came from one of the team's members. The proof does not reveal which member.

The proofs still enforce the rules. They are designed to stop a member from approving the same change twice, approving a change they wrote, or liking the same thing twice. Members' computers check these proofs themselves.

Within one proposal, a member's comments share a pseudonym, so a conversation is easy to follow. Pseudonyms do not carry over between proposals.

### Anonymity can be lifted, but only openly

Sometimes a team needs to know who did something, for example after a serious abuse. Each proof carries the author's identity in a form that only the team's auditors can open, and only when enough of them work together.

A request to reveal an author must name the entry and give a reason. Members can see that the request exists and who approved it. The reason is encrypted with the team key, so the host does not see it.

### The team makes the rules

The rules live in a file in the project called `ehiko.policy`. They say who may change which files and how many approvals a change needs. Changing the rules is itself a change that has to follow the current rules.

Team changes, such as adding members, removing members, choosing auditors and moving the host, go through anonymous votes. The team decides who may vote on them and how many votes are needed.

### The host puts things in order but decides nothing

A team has a host. The host collects changes and votes and puts them in order in a shared history made of numbered, signed blocks.

The host does not decide what is allowed. Members' computers check the blocks, proofs and rules on their own, and work out the main version for themselves. A host that tries to cheat is caught, because its blocks fail those checks.

If a host shows different members different histories, `ehiko witness` turns the two conflicting signed blocks into proof that the host lied. If the host drops a submission, the member's computer notices that its change did not arrive.

### The team can replace the host

Any member can offer to host, and the members who decide team changes can vote to move. If the old host is still running, it seals the votes and steps down. If it has disappeared, the new host collects the votes and continues the history from its own copy. Members' computers accept the new host only when the move carries enough valid votes.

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

Your identity is a random private key. It is not made from your password. On Windows it is protected so that only your Windows account on that computer can open it. On Linux and macOS it is stored in a file only you can read.

Your recovery code is the key itself in a form you can write down. It is the only way to move your identity to another computer.

## The technical details

### Storage

- Files are split with FastCDC content-defined chunking. The chunk boundaries are keyed per project, so chunk sizes do not reveal content that is shared between projects.
- Each chunk is padded with Padmé and sealed with XChaCha20-Poly1305.
- Object ids are keyed BLAKE3 hashes. The id key does not rotate, so unchanged content keeps its id after a key rotation, while the encryption key rotates in epochs.

### Anonymous proofs

Approvals, comments, likes and anonymous submissions use accountable linkable ring signatures over Edwards25519. Each proof carries tags whose contexts are separate for each feature.

- A submission is tagged with `author/<change>`, so each change has one anonymous author and only that author can update it.
- An approval is tagged with `vote/<version>/<group>`, which allows one approval per member per group. It is also checked against `author/<change>`, which rejects self-approval.
- A comment is tagged with `thread/<change>`, which gives a stable pseudonym within one proposal.
- A like is tagged with `like/<target>`, which allows one like per member.

Each proof also encrypts the signer's key to the auditors' threshold key, with a proof that it encrypted the right key. The auditor key is created by a dealer-free distributed key generation (joint Feldman). Revealing a signer needs k partial decryptions, each with a Chaum–Pedersen proof.

Proofs grow by 64 bytes per member, which is comfortable up to a few hundred members.

### Anonymous tokens

The host does not check ring signatures. Instead, each member asks for a batch of blinded tokens once per window of 30 blocks and signs that request with their own key. The host signs the batch with the epoch's token key and proves with a batched DLEQ proof that it used the key published in the signed block header. Each anonymous message spends one token. The host can check a token quickly and refuse a second spend, but the blinding is designed to stop it from linking a token to the request it came from.

### Team keys

Team keys reach each member in a hybrid package. The sender combines an Edwards25519 Diffie–Hellman secret with an ML-KEM-768 shared secret, hashes both with BLAKE3 into one key, and encrypts with XChaCha20-Poly1305. Each member's ML-KEM key is derived from their identity key and published once in a signed entry. Members who are still waiting to be admitted can publish theirs too, so their first key grant is already hybrid.

When all members have published an ML-KEM key and some member still holds the current team key only in an elliptic-curve package, an admin's computer moves the team to a new key epoch whose packages are all hybrid. History written before that point stays protected by the earlier packages. Auditor key shares are sent in the same hybrid packages.

### Connections

Each host, validator and peer node keeps a short-term key pair, an Edwards25519 key and an ML-KEM-768 key, signed by its long-term key. It replaces the pair every 10 minutes and deletes it after the next replacement. A client fetches the current pair, checks the signature against the pinned long-term key, and sends its request encrypted under a key derived from an ephemeral Diffie–Hellman secret and an ML-KEM shared secret. The reply is encrypted under a second key from the same derivation. Requests in the old format, sealed only to the long-term key, are refused.

### Accounts

The identity key sits in an envelope that is opened with an OPRF (2HashDH) and Argon2id. New envelopes use 256 MiB of memory and 3 passes. Envelopes made by older versions keep their settings until the password is changed or recovered. Invite codes are stretched with Argon2id at 64 MiB and 3 passes. The login protocol is designed so the host does not see the password or anything that could replace it, and guessing a password needs the host, which limits attempts.

### Blocks

Blocks have heights instead of timestamps. They are hash-linked and signed. Each block is one anonymity round, in which submissions are shuffled.

### Cover traffic

Cover rounds follow the wall clock. With `ehiko cover --every 5m`, each member sends one anonymous message at each multiple of 5 minutes, so the messages of a team that uses the same interval arrive together and land in the same block. Actions are queued in an encrypted outbox and take the place of empty messages. While cover traffic runs, commands that queue an action work from the copy of the history on your computer and do not contact the host.

Anonymous payloads are padded to one size, which is Padmé(16 KiB + 64 bytes per member). An action that does not fit is split into parts of that size. The parts form a hash chain: each part carries the hash of the next one, and the first part starts the chain. Members' computers only accept a part whose hash matches the chain, so another member is stopped from slipping a forged part into someone's upload. The joined action must still carry a valid ring proof. Unfinished chains are dropped after 1,000 blocks without progress. If the team changes while a large save is on its way, the sender signs it again for the new team and starts over.

After verifying the history, a computer saves an encrypted checkpoint, so the next check only has to process new blocks.

### Validator agreement

Validator mode follows a Tendermint-style protocol with propose, prevote and precommit rounds, locking and per-round timeouts. It stays safe as long as dishonest validators hold less than a third of the votes. If a height is not agreed after three rounds, validators sign a fallback message and refuse to commit at that height, and the host seals the block once those signatures hold more than a third of the votes. A fork between an agreed block and a fallback block would need a validator to sign both, and those two signatures are the proof.

### Validators and backup hosts

When the team uses validators, a member's computer sends each entry to all validators in parallel and waits for it to appear in a block. If it has not appeared after 8 seconds, it also gives the entry to the host, which needs it to seal a fallback block. If the member uses a relay, entries go through the relay to the host instead, so validators do not learn the member's network address.

Backup hosts are a team setting, chosen by vote, with up to five computers and a waiting time. A member's computer notes when the host first stopped answering. After the waiting time, if the member can vote on team changes, it casts an anonymous vote to move hosting to the first backup that answers with the expected key. This is the same vote as `ehiko vote-host`, so the usual vote threshold applies.

### Peer network

Peer messages exchange addresses and heights, announce new blocks, check reachability from outside, and spread offline submissions with Dandelion++ (stem then fluff). Port mapping uses UPnP. Each host also runs a small relay hub, so that members who can't be reached directly can keep a tunnel open through a reachable teammate.

### Cryptography in this repository

Ehiko has no third-party dependencies. BLAKE3, ChaCha20-Poly1305, Ed25519, Argon2id, SHA-512, SHA-3, SHAKE, ML-KEM-768 and the other primitives are implemented in `src/crypto/` from their specifications. The unit tests check them against the official test vectors from the relevant RFCs and reference implementations. ML-KEM is checked against OpenSSL's implementation: the same seed gives the same public key, and each side decapsulates the other's ciphertexts to the same shared secret.
