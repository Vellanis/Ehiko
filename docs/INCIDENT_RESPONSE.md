# Incident response

Short playbooks for the incidents most likely to matter. In each case: write down what happened and when, act, then review what to change.

## A member's laptop is lost or their key may be leaked

1. Someone who decides team changes runs `ehiko admin remove NAME` (it needs the usual votes).
2. Run `ehiko access` to confirm they're gone and check nothing else looks wrong.
3. The member gets a new identity on a new computer and asks to join again (`ehiko invite` → `ehiko join CODE` → `ehiko admit NAME`).
4. With the majority rule, removing the person starts a new key round on its own. If the team names auditors and the person was one, set auditors again (`ehiko settings auditors NAME,NAME`) so a new key is dealt.
5. Remember: anything they could already read, they may still have. Rotate secrets that were in the code.

## The host computer is compromised

The host can read the team's code, so treat secrets in the code as leaked and rotate them. It can't tell who did what, but it can refuse service or show a forked history.

1. Members compare views: `ehiko heads` on one computer, `ehiko witness LINE` on another.
2. Start a host on a trusted computer (`ehiko host --background` in a project) and vote to move hosting there (`ehiko vote-host HOST:PORT/KEY`).
3. Once moved, members' `ehiko sync` follows the new host automatically.

## A relay is compromised

A relay forwards traffic, and connections aren't encrypted, so it could read what passes through it. Switch to another relay (`ehiko config relay ADDRESS`, and `ehiko host --relay ADDRESS` on the host) and make new invite codes; old codes published there may be withheld.

## The release signing key may be leaked

1. Stop publishing releases.
2. Generate a new key offline (`ehiko release keygen`).
3. Build a release with the new public key embedded (`EHIKO_RELEASE_PUBKEY`), sign it with the **old** key one last time so existing installs can upgrade to it, and announce the rotation in a security advisory.
4. Revoke the old key's trust in release notes and the website. Builds from then on only accept the new key.

## A vulnerability is reported

Follow `SECURITY.md`: confirm within 2 working days, assess within 7, fix critical and high issues within 30 days, publish an advisory with the fix.

## Someone posts abuse anonymously

1. Get the entry id: `ehiko review --ids`.
2. A member files a request with a written reason: `ehiko audit request ID --reason "REASON"`. Members can see it.
3. Members decide independently whether to approve (`ehiko audit approve REQUEST`). Only when more than half of all members agree, or enough of the named auditors if the team chose some, is the author revealed, and then to all members.
