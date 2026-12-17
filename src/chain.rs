use crate::crypto::blake3::{hash, hash_parts};
use crate::crypto::ed25519::{verify, SigningKey};
use crate::crypto::ring::{self, tag_base, RingProof};
use crate::crypto::threshold::Dleq;
use crate::crypto::{Point, Scalar};
use crate::util::{hex, Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub type Hash = [u8; 32];

pub const WINDOW: u64 = 30;
pub const RATE_CAP: u32 = 64;
pub const GRACE: u64 = 50;

pub fn rate_base(epoch: u64, window: u64, k: u32) -> Point {
    let mut c = b"rate/".to_vec();
    c.extend_from_slice(&epoch.to_le_bytes());
    c.extend_from_slice(&window.to_le_bytes());
    c.extend_from_slice(&k.to_le_bytes());
    tag_base(&c)
}

pub fn delegate_base(epoch: u64) -> Point {
    let mut c = b"delegate/".to_vec();
    c.extend_from_slice(&epoch.to_le_bytes());
    tag_base(&c)
}

pub fn delegation_id(dl: &Delegation) -> [u8; 32] {
    hash_parts("ehiko 2026 delegation id", &[&dl.epoch.to_le_bytes(), dl.to.as_bytes(), &dl.proof.c0.to_bytes()])
}

pub fn delegate_message(epoch: u64, to: &str) -> Hash {
    hash_parts("ehiko 2026 delegate", &[&epoch.to_le_bytes(), to.as_bytes()])
}

pub fn anon_ring_message(epoch: u64, window: u64, k: u32, payload: &[u8]) -> Hash {
    hash_parts("ehiko 2026 anon ring", &[&epoch.to_le_bytes(), &window.to_le_bytes(), &k.to_le_bytes(), payload])
}

pub fn vote_message(kind: u8, height: u64, round: u32, hash: &Hash) -> Vec<u8> {
    let mut m = b"ehiko 2026 vote".to_vec();
    m.push(kind);
    m.extend_from_slice(&height.to_le_bytes());
    m.extend_from_slice(&round.to_le_bytes());
    m.extend_from_slice(hash);
    m
}

pub fn fallback_message(height: u64, prev: &Hash) -> Vec<u8> {
    let mut m = b"ehiko 2026 fallback".to_vec();
    m.extend_from_slice(&height.to_le_bytes());
    m.extend_from_slice(prev);
    m
}

pub const PREVOTE: u8 = 1;
pub const PRECOMMIT: u8 = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Cert {
    None,
    Commit { round: u32, sigs: Vec<([u8; 32], [u8; 64])> },
    Fallback { sigs: Vec<([u8; 32], [u8; 64])> },
}

#[derive(Clone, Debug)]
pub struct AnonRing {
    pub epoch: u64,
    pub window: u64,
    pub k: u32,
    pub proof: RingProof,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Delegation {
    pub epoch: u64,
    pub to: String,
    pub proof: RingProof,
}

pub fn window_of(height: u64) -> u64 {
    height / WINDOW
}

fn put_point(e: &mut Enc, p: &Point) {
    e.raw(&p.compress());
}

fn get_point(d: &mut Dec) -> Result<Point> {
    Point::decode_checked(&d.arr32()?)
}

fn get_scalar(d: &mut Dec) -> Result<Scalar> {
    Scalar::from_canonical(&d.arr32()?).ok_or_else(|| err!("non-canonical scalar"))
}

fn strings(e: &mut Enc, v: &[String]) {
    e.u32(v.len() as u32);
    for s in v {
        e.str(s);
    }
}

fn get_strings(d: &mut Dec) -> Result<Vec<String>> {
    let n = d.u32()? as usize;
    (0..n).map(|_| d.str()).collect()
}

#[derive(Clone, Debug)]
pub struct AnonSubmission {
    pub epoch: u64,
    pub window: u64,
    pub token: [u8; 32],
    pub token_n: [u8; 32],
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GovOp {
    AddMember { account: String, pubkey: [u8; 32], groups: Vec<String> },
    RemoveMember { account: String },
    SetGroups { account: String, groups: Vec<String> },
    SetAuditors { accounts: Vec<String>, threshold: u32 },
    SetAdminThreshold { n: u32 },
    SetGovernance { group: String },
    MoveHost { pubkey: [u8; 32], address: String },
    SetOrdering { consensus: bool },
    SetBackupHosts { hosts: Vec<([u8; 32], String)>, after_secs: u32 },
    SetTeamModel { name: String },
    SetRevealByMajority { on: bool },
}

impl GovOp {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            GovOp::AddMember { account, pubkey, groups } => {
                e.u8(1).str(account).raw(pubkey);
                strings(&mut e, groups);
            }
            GovOp::RemoveMember { account } => {
                e.u8(2).str(account);
            }
            GovOp::SetGroups { account, groups } => {
                e.u8(3).str(account);
                strings(&mut e, groups);
            }
            GovOp::SetAuditors { accounts, threshold } => {
                e.u8(4);
                strings(&mut e, accounts);
                e.u32(*threshold);
            }
            GovOp::SetAdminThreshold { n } => {
                e.u8(5).u32(*n);
            }
            GovOp::SetGovernance { group } => {
                e.u8(6).str(group);
            }
            GovOp::MoveHost { pubkey, address } => {
                e.u8(7).raw(pubkey).str(address);
            }
            GovOp::SetOrdering { consensus } => {
                e.u8(8).u8(*consensus as u8);
            }
            GovOp::SetBackupHosts { hosts, after_secs } => {
                e.u8(9).u32(hosts.len() as u32);
                for (k, a) in hosts {
                    e.raw(k).str(a);
                }
                e.u32(*after_secs);
            }
            GovOp::SetTeamModel { name } => {
                e.u8(10).str(name);
            }
            GovOp::SetRevealByMajority { on } => {
                e.u8(11).u8(*on as u8);
            }
        }
        e.finish()
    }

    pub fn decode(d: &mut Dec) -> Result<GovOp> {
        Ok(match d.u8()? {
            1 => GovOp::AddMember { account: d.str()?, pubkey: d.arr32()?, groups: get_strings(d)? },
            2 => GovOp::RemoveMember { account: d.str()? },
            3 => GovOp::SetGroups { account: d.str()?, groups: get_strings(d)? },
            4 => GovOp::SetAuditors { accounts: get_strings(d)?, threshold: d.u32()? },
            5 => GovOp::SetAdminThreshold { n: d.u32()? },
            6 => GovOp::SetGovernance { group: d.str()? },
            7 => GovOp::MoveHost { pubkey: d.arr32()?, address: d.str()? },
            8 => GovOp::SetOrdering { consensus: d.u8()? != 0 },
            9 => {
                let n = d.u32()? as usize;
                if n > 5 {
                    bail!("too many backup hosts");
                }
                let mut hosts = Vec::with_capacity(n);
                for _ in 0..n {
                    hosts.push((d.arr32()?, d.str()?));
                }
                GovOp::SetBackupHosts { hosts, after_secs: d.u32()? }
            }
            10 => GovOp::SetTeamModel { name: d.str()? },
            11 => GovOp::SetRevealByMajority { on: d.u8()? != 0 },
            k => bail!("unknown governance op {k}"),
        })
    }

    pub fn id(&self) -> Hash {
        hash_parts("ehiko 2026 gov op", &[&self.encode()])
    }

    pub fn describe(&self) -> String {
        match self {
            GovOp::AddMember { account, groups, .. } => format!("add {account} to {}", groups.join(", ")),
            GovOp::RemoveMember { account } => format!("remove {account}"),
            GovOp::SetGroups { account, groups } => format!("set {account}'s groups to {}", groups.join(", ")),
            GovOp::SetAuditors { accounts, threshold } => format!("auditors {} (any {threshold} can unmask)", accounts.join(", ")),
            GovOp::SetAdminThreshold { n } => format!("team changes need {n} vote{}", if *n == 1 { "" } else { "s" }),
            GovOp::SetGovernance { group } => format!("team changes are decided by {}", group_label(group)),
            GovOp::MoveHost { pubkey, .. } if *pubkey == [0u8; 32] => "run without a host: validators agree on every block and members join through them".into(),
            GovOp::MoveHost { pubkey, address } => format!("move hosting to {address} (key {})", &hex(pubkey)[..16]),
            GovOp::SetOrdering { consensus } => if *consensus { "validators agree on every block (the host only steps in as a fallback)".into() } else { "the host orders blocks on its own".into() },
            GovOp::SetBackupHosts { hosts, after_secs } => {
                if hosts.is_empty() {
                    "no backup hosts".into()
                } else {
                    format!("backup hosts {} take over after the host is offline for {}", hosts.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>().join(", "), describe_wait(*after_secs))
                }
            }
            GovOp::SetTeamModel { name } => {
                if name.is_empty() { "no shared AI model for the team".into() } else { format!("the team's AI model is {name}") }
            }
            GovOp::SetRevealByMajority { on } => {
                if *on { "revealing an author takes a majority vote of all members".into() } else { "revealing an author goes back to named auditors".into() }
            }
        }
    }
}

pub fn describe_wait(secs: u32) -> String {
    let unit = |n: u32, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    if secs % 3600 == 0 {
        unit(secs / 3600, "hour")
    } else if secs % 60 == 0 {
        unit(secs / 60, "minute")
    } else {
        unit(secs, "second")
    }
}

pub fn group_label(g: &str) -> String {
    if g == EVERYONE { "the whole team".into() } else { format!("the {g} group") }
}

#[derive(Clone, Debug)]
pub struct GovApproval {
    pub epoch: u64,
    pub audit_round: u64,
    pub op: GovOp,
    pub proof: RingProof,
}

pub fn gov_base(op: &GovOp) -> Point {
    let mut c = b"admin/".to_vec();
    c.extend_from_slice(&op.id());
    tag_base(&c)
}

impl GovApproval {
    pub fn message(epoch: u64, audit_round: u64, op: &GovOp) -> Hash {
        hash_parts("ehiko 2026 gov message", &[&epoch.to_le_bytes(), &audit_round.to_le_bytes(), &op.encode()])
    }
}

#[derive(Clone, Debug)]
pub enum SignedBody {
    DkgDeal { round: u64, commitments: Vec<Point>, shares: Vec<(u32, Vec<u8>)> },
    UnmaskRequest { details: Vec<u8> },
    PartialDecrypt { request: Hash, index: u32, d: Point, proof: Dleq },
    ValidatorAddress { address: String, node_key: [u8; 32] },
    KemKey { ek: Vec<u8> },
}

#[derive(Clone, Debug)]
pub struct SignedEntry {
    pub signer: [u8; 32],
    pub body: SignedBody,
    pub sig: [u8; 64],
}

impl SignedEntry {
    fn body_bytes(body: &SignedBody) -> Vec<u8> {
        let mut e = Enc::new();
        match body {
            SignedBody::DkgDeal { round, commitments, shares } => {
                e.u8(2).u64(*round).u32(commitments.len() as u32);
                for c in commitments {
                    put_point(&mut e, c);
                }
                e.u32(shares.len() as u32);
                for (i, s) in shares {
                    e.u32(*i).bytes(s);
                }
            }
            SignedBody::UnmaskRequest { details } => {
                e.u8(3).bytes(details);
            }
            SignedBody::PartialDecrypt { request, index, d, proof } => {
                e.u8(4).raw(request).u32(*index);
                put_point(&mut e, d);
                e.raw(&proof.c.to_bytes()).raw(&proof.z.to_bytes());
            }
            SignedBody::ValidatorAddress { address, node_key } => {
                e.u8(5).str(address).raw(node_key);
            }
            SignedBody::KemKey { ek } => {
                e.u8(6).bytes(ek);
            }
        }
        e.finish()
    }

    fn body_decode(d: &mut Dec) -> Result<SignedBody> {
        Ok(match d.u8()? {
            2 => {
                let round = d.u64()?;
                let n = d.u32()? as usize;
                if n > 1000 {
                    bail!("too many commitments");
                }
                let commitments = (0..n).map(|_| get_point(d)).collect::<Result<_>>()?;
                let m = d.u32()? as usize;
                let mut shares = Vec::with_capacity(m.min(1000));
                for _ in 0..m {
                    shares.push((d.u32()?, d.bytes()?));
                }
                SignedBody::DkgDeal { round, commitments, shares }
            }
            3 => SignedBody::UnmaskRequest { details: d.bytes()? },
            4 => SignedBody::PartialDecrypt {
                request: d.arr32()?,
                index: d.u32()?,
                d: get_point(d)?,
                proof: Dleq { c: get_scalar(d)?, z: get_scalar(d)? },
            },
            5 => SignedBody::ValidatorAddress { address: d.str()?, node_key: d.arr32()? },
            6 => SignedBody::KemKey { ek: d.bytes()? },
            k => bail!("unknown signed body {k}"),
        })
    }

    pub fn create(key: &SigningKey, body: SignedBody) -> SignedEntry {
        let msg = Self::signing_message(&key.public, &body);
        SignedEntry { signer: key.public, sig: key.sign(&msg), body }
    }

    fn signing_message(signer: &[u8; 32], body: &SignedBody) -> Vec<u8> {
        let mut m = b"ehiko 2026 signed entry".to_vec();
        m.extend_from_slice(signer);
        m.extend_from_slice(&Self::body_bytes(body));
        m
    }

    pub fn verify(&self) -> bool {
        verify(&self.signer, &Self::signing_message(&self.signer, &self.body), &self.sig)
    }
}

#[derive(Clone, Debug)]
pub enum Entry {
    Anon(AnonSubmission),
    Genesis { account: String, pubkey: [u8; 32], host: [u8; 32] },
    Register { account: String, pubkey: [u8; 32] },
    Gov(GovApproval),
    Signed(SignedEntry),
    AnonRing(AnonRing),
    Delegate(Delegation),
    Join { account: String, pubkey: [u8; 32], sig: [u8; 64] },
}

pub fn join_message(account: &str, pubkey: &[u8; 32]) -> Vec<u8> {
    [b"ehiko 2026 join request".as_slice(), account.as_bytes(), &[0], pubkey].concat()
}

pub fn valid_account(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
}

impl Entry {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            Entry::Anon(a) => {
                e.u8(1).u64(a.epoch).u64(a.window).raw(&a.token).raw(&a.token_n).bytes(&a.payload);
            }
            Entry::Genesis { account, pubkey, host } => {
                e.u8(2).str(account).raw(pubkey).raw(host);
            }
            Entry::Register { account, pubkey } => {
                e.u8(3).str(account).raw(pubkey);
            }
            Entry::Gov(g) => {
                e.u8(4).u64(g.epoch).u64(g.audit_round).raw(&g.op.encode());
                g.proof.encode(&mut e);
            }
            Entry::Signed(s) => {
                e.u8(5).raw(&s.signer).raw(&SignedEntry::body_bytes(&s.body)).raw(&s.sig);
            }
            Entry::AnonRing(a) => {
                e.u8(6).u64(a.epoch).u64(a.window).u32(a.k);
                a.proof.encode(&mut e);
                e.bytes(&a.payload);
            }
            Entry::Delegate(dl) => {
                e.u8(7).u64(dl.epoch).str(&dl.to);
                dl.proof.encode(&mut e);
            }
            Entry::Join { account, pubkey, sig } => {
                e.u8(8).str(account).raw(pubkey).raw(sig);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Entry> {
        let mut d = Dec::new(b);
        let e = match d.u8()? {
            1 => Entry::Anon(AnonSubmission { epoch: d.u64()?, window: d.u64()?, token: d.arr32()?, token_n: d.arr32()?, payload: d.bytes()? }),
            2 => Entry::Genesis { account: d.str()?, pubkey: d.arr32()?, host: d.arr32()? },
            3 => Entry::Register { account: d.str()?, pubkey: d.arr32()? },
            4 => Entry::Gov(GovApproval {
                epoch: d.u64()?,
                audit_round: d.u64()?,
                op: GovOp::decode(&mut d)?,
                proof: RingProof::decode(&mut d)?,
            }),
            5 => {
                let signer = d.arr32()?;
                let body = SignedEntry::body_decode(&mut d)?;
                let sig: [u8; 64] = d.raw(64)?.try_into().unwrap();
                Entry::Signed(SignedEntry { signer, body, sig })
            }
            6 => Entry::AnonRing(AnonRing { epoch: d.u64()?, window: d.u64()?, k: d.u32()?, proof: RingProof::decode(&mut d)?, payload: d.bytes()? }),
            7 => Entry::Delegate(Delegation { epoch: d.u64()?, to: d.str()?, proof: RingProof::decode(&mut d)? }),
            8 => Entry::Join { account: d.str()?, pubkey: d.arr32()?, sig: d.raw(64)?.try_into().unwrap() },
            k => bail!("unknown entry kind {k}"),
        };
        d.finish()?;
        Ok(e)
    }
}

pub fn entry_id(bytes: &[u8]) -> Hash {
    hash_parts("ehiko 2026 entry", &[bytes])
}

#[derive(Clone, Debug)]
pub struct Block {
    pub height: u64,
    pub prev: Hash,
    pub epoch: u64,
    pub token_key: [u8; 32],
    pub entries: Vec<Vec<u8>>,
    pub sig: [u8; 64],
    pub cert: Cert,
}

pub const WITHHELD: u8 = 0xFE;

impl OrgState {
    pub fn may_read(&self, reader: Option<[u8; 32]>) -> bool {
        reader.is_some_and(|k| k == self.host || self.members.values().any(|m| m.pubkey == k) || self.validators.values().any(|(_, n)| *n == k))
    }
}

pub fn is_team_content(entry: &[u8]) -> bool {
    matches!(entry.first(), Some(1) | Some(6))
}

pub fn is_withheld(entry: &[u8]) -> bool {
    entry.len() == 33 && entry[0] == WITHHELD
}

fn leaf(entry: &[u8]) -> Hash {
    if is_withheld(entry) {
        entry[1..].try_into().unwrap()
    } else {
        hash_parts("ehiko leaf", &[entry])
    }
}

pub fn withhold_team_content(raw: &[u8]) -> Result<Vec<u8>> {
    let mut b = Block::decode(raw)?;
    let mut changed = false;
    for e in b.entries.iter_mut() {
        if is_team_content(e) {
            let mut w = vec![WITHHELD];
            w.extend_from_slice(&leaf(e));
            *e = w;
            changed = true;
        }
    }
    Ok(if changed { b.encode() } else { raw.to_vec() })
}

pub fn merkle_root(items: &[Vec<u8>]) -> Hash {
    if items.is_empty() {
        return hash(b"ehiko empty");
    }
    let mut level: Vec<Hash> = items.iter().map(|i| leaf(i)).collect();
    while level.len() > 1 {
        level = level.chunks(2).map(|p| hash_parts("ehiko node", &[&p[0], p.get(1).unwrap_or(&p[0])])).collect();
    }
    level[0]
}

impl Block {
    pub fn header_hash(height: u64, prev: &Hash, epoch: u64, token_key: &[u8; 32], root: &Hash) -> Hash {
        hash_parts("ehiko 2026 block", &[&height.to_le_bytes(), prev, &epoch.to_le_bytes(), token_key, root])
    }

    pub fn hash(&self) -> Hash {
        Block::header_hash(self.height, &self.prev, self.epoch, &self.token_key, &merkle_root(&self.entries))
    }

    pub fn seal(key: &SigningKey, height: u64, prev: Hash, epoch: u64, token_key: [u8; 32], entries: Vec<Vec<u8>>) -> Block {
        let h = Block::header_hash(height, &prev, epoch, &token_key, &merkle_root(&entries));
        Block { height, prev, epoch, token_key, entries, sig: key.sign(&head_message(height, &h)), cert: Cert::None }
    }

    pub fn verify_sig(&self, server: &[u8; 32]) -> bool {
        verify(server, &head_message(self.height, &self.hash()), &self.sig)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        e.u64(self.height).raw(&self.prev).u64(self.epoch).raw(&self.token_key).u32(self.entries.len() as u32);
        for x in &self.entries {
            e.bytes(x);
        }
        e.raw(&self.sig);
        match &self.cert {
            Cert::None => {
                e.u8(0);
            }
            Cert::Commit { round, sigs } => {
                e.u8(1).u32(*round).u32(sigs.len() as u32);
                for (k, s) in sigs {
                    e.raw(k).raw(s);
                }
            }
            Cert::Fallback { sigs } => {
                e.u8(2).u32(sigs.len() as u32);
                for (k, s) in sigs {
                    e.raw(k).raw(s);
                }
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Block> {
        let mut d = Dec::new(b);
        let height = d.u64()?;
        let prev = d.arr32()?;
        let epoch = d.u64()?;
        let token_key = d.arr32()?;
        let n = d.u32()? as usize;
        let entries = (0..n).map(|_| d.bytes()).collect::<Result<_>>()?;
        let sig = d.raw(64)?.try_into().unwrap();
        let sigs = |d: &mut Dec| -> Result<Vec<([u8; 32], [u8; 64])>> {
            let n = d.u32()? as usize;
            if n > 10_000 {
                bail!("too many signatures");
            }
            (0..n).map(|_| Ok((d.arr32()?, d.raw(64)?.try_into().unwrap()))).collect()
        };
        let cert = match d.u8()? {
            0 => Cert::None,
            1 => {
                let round = d.u32()?;
                Cert::Commit { round, sigs: sigs(&mut d)? }
            }
            2 => Cert::Fallback { sigs: sigs(&mut d)? },
            k => bail!("unknown certificate kind {k}"),
        };
        d.finish()?;
        Ok(Block { height, prev, epoch, token_key, entries, sig, cert })
    }
}

fn head_message(height: u64, h: &Hash) -> Vec<u8> {
    let mut m = b"ehiko 2026 head".to_vec();
    m.extend_from_slice(&height.to_le_bytes());
    m.extend_from_slice(h);
    m
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignedHead {
    pub height: u64,
    pub hash: Hash,
    pub sig: [u8; 64],
}

impl SignedHead {
    pub fn of(b: &Block) -> SignedHead {
        SignedHead { height: b.height, hash: b.hash(), sig: b.sig }
    }
    pub fn verify(&self, server: &[u8; 32]) -> bool {
        verify(server, &head_message(self.height, &self.hash), &self.sig)
    }
    pub fn to_line(&self) -> String {
        format!("ehiko-head {} {} {}", self.height, hex(&self.hash), hex(&self.sig))
    }
    pub fn from_line(s: &str) -> Result<SignedHead> {
        let p: Vec<&str> = s.split_whitespace().collect();
        if p.len() != 4 || p[0] != "ehiko-head" {
            bail!("not a signed head line");
        }
        Ok(SignedHead {
            height: p[1].parse().map_err(|_| err!("bad height"))?,
            hash: crate::util::unhex32(p[2]).ok_or_else(|| err!("bad hash"))?,
            sig: crate::util::unhex(p[3]).and_then(|v| v.try_into().ok()).ok_or_else(|| err!("bad signature"))?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Member {
    pub pubkey: [u8; 32],
    pub groups: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub struct AuditRound {
    pub round: u64,
    pub accounts: Vec<String>,
    pub threshold: u32,
    pub deals: BTreeMap<u32, Vec<Point>>,
}

impl AuditRound {
    pub fn complete(&self) -> bool {
        self.deals.len() == self.accounts.len() && !self.accounts.is_empty()
    }
    pub fn key(&self) -> Point {
        crate::crypto::threshold::group_key(&self.deals.values().cloned().collect::<Vec<_>>())
    }
    pub fn index_of(&self, account: &str) -> Option<u32> {
        self.accounts.iter().position(|a| a == account).map(|i| i as u32 + 1)
    }
}

#[derive(Clone, Debug, Default)]
pub struct OrgState {
    pub height: u64,
    pub last_hash: Hash,
    pub epoch: u64,
    pub founded: bool,
    pub members: BTreeMap<String, Member>,
    pub pending: BTreeMap<String, [u8; 32]>,
    pub admin_threshold: u32,
    pub audit_rounds: Vec<AuditRound>,
    pub gov_votes: HashMap<(Hash, u64), BTreeSet<[u8; 32]>>,
    pub gov_ops: BTreeMap<Hash, GovOp>,
    pub applied_ops: Vec<(u64, GovOp)>,
    pub removals: Vec<(u64, [u8; 32])>,
    pub host: [u8; 32],
    pub host_address: String,
    pub governance: String,
    pub consensus: bool,
    pub delegations: BTreeMap<[u8; 32], String>,
    pub prev_delegations: BTreeMap<[u8; 32], String>,
    pub delegation_seen: std::collections::BTreeSet<[u8; 32]>,
    pub epoch_start: u64,
    pub validators: BTreeMap<String, (String, [u8; 32])>,
    pub kem: BTreeMap<[u8; 32], Vec<u8>>,
    pub backup_hosts: Vec<([u8; 32], String)>,
    pub backup_after_secs: u32,
    pub team_model: String,
    pub reveal_majority: bool,
}

pub const EVERYONE: &str = "everyone";
pub const ADMINS: &str = "admins";

impl OrgState {
    pub fn account_of(&self, pubkey: &[u8; 32]) -> Option<&str> {
        self.members.iter().find(|(_, m)| &m.pubkey == pubkey).map(|(a, _)| a.as_str())
    }

    pub fn gov_group(&self) -> String {
        if self.governance.is_empty() { ADMINS.to_string() } else { self.governance.clone() }
    }

    pub fn gov_ring(&self) -> Vec<Point> {
        self.ring(&[self.gov_group()])
    }

    pub fn weights(&self) -> BTreeMap<String, u64> {
        let pick = |d: &BTreeMap<[u8; 32], String>| -> BTreeMap<String, u64> {
            let mut w = BTreeMap::new();
            for to in d.values() {
                if self.members.contains_key(to) {
                    *w.entry(to.clone()).or_insert(0) += 1;
                }
            }
            w
        };
        let cur = pick(&self.delegations);
        let prev = pick(&self.prev_delegations);
        let size = |w: &BTreeMap<String, u64>| w.values().sum::<u64>();
        let in_grace = self.height < self.epoch_start + GRACE;
        if (in_grace && size(&prev) > size(&cur)) || size(&cur) == 0 { prev } else { cur }
    }

    pub fn total_weight(&self) -> u64 {
        self.weights().values().sum()
    }

    fn signed_weight(&self, w: &BTreeMap<String, u64>, sigs: &[([u8; 32], [u8; 64])], msg: &[u8]) -> u64 {
        let mut seen = BTreeSet::new();
        let mut total = 0;
        for (pk, sig) in sigs {
            let Some(acc) = self.account_of(pk) else { continue };
            if !seen.insert(acc.to_string()) {
                continue;
            }
            if let Some(n) = w.get(acc) {
                if verify(pk, msg, sig) {
                    total += n;
                }
            }
        }
        total
    }

    pub fn hostless(&self) -> bool {
        self.founded && self.host == [0u8; 32]
    }

    pub fn in_consensus(&self) -> bool {
        self.founded && self.consensus && self.total_weight() > 0
    }

    pub fn block_ok(&self, b: &Block) -> bool {
        if !self.in_consensus() {
            return matches!(b.cert, Cert::None) && self.host_ok(b);
        }
        let w = self.weights();
        let total: u64 = w.values().sum();
        match &b.cert {
            Cert::Commit { round, sigs } => self.signed_weight(&w, sigs, &vote_message(PRECOMMIT, b.height, *round, &b.hash())) * 3 > total * 2,
            Cert::Fallback { sigs } => b.verify_sig(&self.host) && self.signed_weight(&w, sigs, &fallback_message(b.height, &b.prev)) * 3 > total,
            Cert::None => false,
        }
    }

    pub fn proposer(&self, height: u64, round: u32) -> Option<String> {
        let w = self.weights();
        let total: u64 = w.values().sum();
        if total == 0 {
            return None;
        }
        let h = hash_parts("ehiko 2026 proposer", &[&height.to_le_bytes(), &round.to_le_bytes(), &self.last_hash]);
        let mut x = u64::from_le_bytes(h[..8].try_into().unwrap()) % total;
        for (a, n) in &w {
            if x < *n {
                return Some(a.clone());
            }
            x -= n;
        }
        None
    }

    pub fn host_ok(&self, b: &Block) -> bool {
        if self.founded && b.verify_sig(&self.host) {
            return true;
        }
        let mut next = self.clone();
        next.apply_verified(b);
        if !self.founded {
            return !next.founded || b.verify_sig(&next.host);
        }
        next.host != self.host && b.verify_sig(&next.host)
    }

    pub fn apply_verified(&mut self, b: &Block) {
        let ok: Vec<Entry> = b.entries.iter().filter_map(|raw| Entry::decode(raw).ok()).filter(|e| self.check(e, b.height).is_ok()).collect();
        self.apply_entries(b.height, b.hash(), ok);
    }

    pub fn host_candidates(b: &Block) -> Vec<[u8; 32]> {
        let mut out = Vec::new();
        for raw in &b.entries {
            if let Ok(Entry::Gov(g)) = Entry::decode(raw) {
                if let GovOp::MoveHost { pubkey, .. } = g.op {
                    if !out.contains(&pubkey) {
                        out.push(pubkey);
                    }
                }
            }
            if let Ok(Entry::Genesis { host, .. }) = Entry::decode(raw) {
                if !out.contains(&host) {
                    out.push(host);
                }
            }
        }
        out
    }

    pub fn in_group(&self, account: &str, group: &str) -> bool {
        match self.members.get(account) {
            Some(m) => group == EVERYONE || m.groups.contains(group),
            None => false,
        }
    }

    pub fn ring(&self, groups: &[String]) -> Vec<Point> {
        let mut keys: Vec<[u8; 32]> = self
            .members
            .iter()
            .filter(|(a, _)| groups.iter().all(|g| self.in_group(a, g)))
            .map(|(_, m)| m.pubkey)
            .collect();
        keys.sort();
        keys.iter().filter_map(|k| Point::decompress(k)).collect()
    }

    pub fn ring_keys(&self, groups: &[String]) -> Vec<[u8; 32]> {
        self.ring(groups).iter().map(|p| p.compress()).collect()
    }

    pub fn majority(n: usize) -> u32 {
        (n / 2 + 1) as u32
    }

    fn majority_round(&mut self) {
        let accounts: Vec<String> = self.members.keys().cloned().collect();
        if accounts.is_empty() {
            return;
        }
        let threshold = Self::majority(accounts.len());
        let round = self.audit_rounds.last().map(|r| r.round + 1).unwrap_or(1);
        self.audit_rounds.push(AuditRound { round, accounts, threshold, deals: BTreeMap::new() });
    }

    pub fn audit_round(&self) -> Option<&AuditRound> {
        self.audit_rounds.iter().rev().find(|r| r.complete())
    }

    pub fn latest_round(&self) -> Option<&AuditRound> {
        self.audit_rounds.last()
    }

    pub fn round(&self, n: u64) -> Option<&AuditRound> {
        self.audit_rounds.iter().find(|r| r.round == n)
    }

    pub fn groups(&self) -> BTreeSet<String> {
        let mut g: BTreeSet<String> = self.members.values().flat_map(|m| m.groups.iter().cloned()).collect();
        g.insert(EVERYONE.into());
        g
    }

    pub fn check(&self, e: &Entry, next_height: u64) -> Result<()> {
        match e {
            Entry::Anon(a) => {
                if !self.founded {
                    bail!("organisation not founded yet");
                }
                if self.in_consensus() {
                    bail!("validators order this team's blocks — use a group proof, not a token");
                }
                if a.epoch != self.epoch {
                    bail!("stale epoch {} (current {})", a.epoch, self.epoch);
                }
                let w = window_of(next_height);
                if a.window != w && a.window + 1 != w {
                    bail!("stale rate window");
                }
            }
            Entry::Genesis { .. } => {
                if self.founded {
                    bail!("already founded");
                }
            }
            Entry::Register { account, .. } => {
                if self.members.contains_key(account) {
                    bail!("account exists");
                }
            }
            Entry::Join { account, pubkey, sig } => {
                if !self.hostless() {
                    bail!("this team has a host, so joining goes through the host");
                }
                if !valid_account(account) {
                    bail!("names use letters, digits, - _ and .");
                }
                if self.members.contains_key(account) || self.pending.contains_key(account) {
                    bail!("account exists");
                }
                if self.members.values().any(|m| m.pubkey == *pubkey) || self.pending.values().any(|p| p == pubkey) {
                    bail!("that identity key has already asked to join");
                }
                if Point::decompress(pubkey).is_none() || !crate::crypto::ed25519::verify(pubkey, &join_message(account, pubkey), sig) {
                    bail!("the join request isn't signed by its key");
                }
            }
            Entry::Gov(g) => {
                if g.epoch != self.epoch {
                    bail!("stale epoch");
                }
                let round = self.audit_round().ok_or_else(|| err!("no auditor key yet"))?;
                if g.audit_round != round.round {
                    bail!("wrong audit round");
                }
                let voters = self.gov_ring();
                let m = GovApproval::message(g.epoch, g.audit_round, &g.op);
                if !ring::verify(&m, &voters, &[gov_base(&g.op)], Some(&round.key()), &g.proof) {
                    bail!("vote proof failed");
                }
                self.check_op(&g.op)?;
            }
            Entry::AnonRing(a) => {
                if !self.founded {
                    bail!("organisation not founded yet");
                }
                if a.epoch != self.epoch {
                    bail!("stale epoch {} (current {})", a.epoch, self.epoch);
                }
                let w = window_of(next_height);
                if a.window != w && a.window + 1 != w {
                    bail!("stale rate window");
                }
                if a.k >= RATE_CAP {
                    bail!("rate slot out of range");
                }
                let m = anon_ring_message(a.epoch, a.window, a.k, &a.payload);
                if !ring::verify(&m, &self.ring(&[EVERYONE.into()]), &[rate_base(a.epoch, a.window, a.k)], None, &a.proof) {
                    bail!("membership proof failed");
                }
            }
            Entry::Delegate(dl) => {
                if dl.epoch != self.epoch {
                    bail!("stale epoch");
                }
                if self.delegation_seen.contains(&delegation_id(dl)) {
                    bail!("that delegation is already included");
                }
                if !self.members.contains_key(&dl.to) {
                    bail!("{} isn't a member", dl.to);
                }
                if !ring::verify(&delegate_message(dl.epoch, &dl.to), &self.ring(&[EVERYONE.into()]), &[delegate_base(dl.epoch)], None, &dl.proof) {
                    bail!("delegation proof failed");
                }
            }
            Entry::Signed(s) => {
                if !s.verify() {
                    bail!("bad signature");
                }
                if let SignedBody::KemKey { ek } = &s.body {
                    if ek.len() != crate::crypto::mlkem::EK_LEN {
                        bail!("bad quantum-resistant key");
                    }
                    if self.account_of(&s.signer).is_none() && !self.pending.values().any(|k| k == &s.signer) {
                        bail!("signer is not a member or a pending member");
                    }
                    if self.kem.contains_key(&s.signer) {
                        bail!("this key is already published");
                    }
                    return Ok(());
                }
                let who = self.account_of(&s.signer).ok_or_else(|| err!("signer is not a member"))?.to_string();
                match &s.body {
                    SignedBody::DkgDeal { round, commitments, .. } => {
                        let r = self.round(*round).ok_or_else(|| err!("unknown audit round"))?;
                        let idx = r.index_of(&who).ok_or_else(|| err!("not an auditor this round"))?;
                        if r.deals.contains_key(&idx) {
                            bail!("already dealt");
                        }
                        if commitments.len() != r.threshold as usize {
                            bail!("wrong polynomial degree");
                        }
                    }
                    SignedBody::UnmaskRequest { .. } => {
                        if !self.audit_rounds.iter().any(|r| r.index_of(&who).is_some()) {
                            bail!("only auditors request unmasking");
                        }
                    }
                    SignedBody::PartialDecrypt { index, .. } => {
                        if !self.audit_rounds.iter().any(|r| r.index_of(&who) == Some(*index)) {
                            bail!("share index does not belong to signer");
                        }
                    }
                    SignedBody::ValidatorAddress { address, node_key } => {
                        if address.trim().is_empty() || address.len() > 200 || Point::decompress(node_key).is_none() {
                            bail!("bad validator address");
                        }
                    }
                    SignedBody::KemKey { .. } => {}
                }
            }
        }
        Ok(())
    }

    pub fn check_op(&self, op: &GovOp) -> Result<()> {
        match op {
            GovOp::AddMember { account, pubkey, .. } => {
                if self.members.contains_key(account) {
                    bail!("{account} is already a member");
                }
                if self.pending.get(account) != Some(pubkey) {
                    bail!("{account} has not registered with that key");
                }
            }
            GovOp::RemoveMember { account } | GovOp::SetGroups { account, .. } => {
                if !self.members.contains_key(account) {
                    bail!("no member {account}");
                }
            }
            GovOp::SetAuditors { accounts, threshold } => {
                if accounts.is_empty() || *threshold == 0 || *threshold as usize > accounts.len() {
                    bail!("bad auditor threshold");
                }
                for a in accounts {
                    if !self.members.contains_key(a) {
                        bail!("no member {a}");
                    }
                }
            }
            GovOp::SetAdminThreshold { n } => {
                let size = self.gov_ring().len();
                if *n == 0 || *n as usize > size {
                    bail!("{n} votes needed, but {} has only {size} member{}", group_label(&self.gov_group()), if size == 1 { "" } else { "s" });
                }
            }
            GovOp::SetGovernance { group } => {
                if self.ring(&[group.clone()]).is_empty() {
                    bail!("{} has no members", group_label(group));
                }
            }
            GovOp::SetOrdering { consensus } => {
                if !*consensus && self.hostless() {
                    bail!("this team has no host, so validators must keep agreeing on blocks. Name a host first with  ehiko settings host INVITE");
                }
                if *consensus {
                    let w = self.weights();
                    let total: u64 = w.values().sum();
                    let reachable: u64 = w.iter().filter(|(a, _)| self.validators.contains_key(*a)).map(|(_, n)| n).sum();
                    if total == 0 || reachable * 3 <= total * 2 {
                        bail!("only {reachable} of {total} votes belong to members running `ehiko validate` — more than two thirds must, or the team would stall");
                    }
                }
            }
            GovOp::MoveHost { pubkey, .. } if *pubkey == [0u8; 32] => {
                if self.hostless() {
                    bail!("the team already has no host");
                }
                if !self.consensus {
                    bail!("a team without a host needs validators to agree on blocks first:  ehiko settings ordering validators");
                }
            }
            GovOp::MoveHost { pubkey, address } => {
                if Point::decompress(pubkey).is_none() {
                    bail!("not a valid host key");
                }
                if *pubkey == self.host {
                    bail!("the team is already hosted with that key");
                }
                if address.trim().is_empty() || address.len() > 200 {
                    bail!("bad host address");
                }
            }
            GovOp::SetBackupHosts { hosts, after_secs } => {
                if hosts.len() > 5 {
                    bail!("a team can name up to five backup hosts");
                }
                if *after_secs == 0 || *after_secs > 7 * 24 * 3600 {
                    bail!("the wait before a backup takes over must be between 1 second and 7 days");
                }
                for (k, a) in hosts {
                    if Point::decompress(k).is_none() || a.trim().is_empty() || a.len() > 200 {
                        bail!("bad backup host");
                    }
                }
            }
            GovOp::SetTeamModel { name } => {
                if name.len() > 120 || name.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    bail!("a model name is one word of up to 120 characters, like qwen2.5-coder:14b");
                }
            }
            GovOp::SetRevealByMajority { on } => {
                if *on == self.reveal_majority {
                    bail!("{}", if *on { "revealing already takes a majority vote" } else { "revealing already goes to named auditors" });
                }
            }
        }
        Ok(())
    }

    pub fn apply(&mut self, b: &Block) {
        let entries: Vec<Entry> = b.entries.iter().filter_map(|raw| Entry::decode(raw).ok()).collect();
        self.apply_entries(b.height, b.hash(), entries);
    }

    pub fn apply_entries(&mut self, height: u64, hash: Hash, entries: Vec<Entry>) {
        self.height = height;
        self.last_hash = hash;
        let mut ready: Vec<GovOp> = Vec::new();
        for e in entries {
            match e {
                Entry::Genesis { account, pubkey, host } if !self.founded => {
                    self.host = host;
                    let mut groups = BTreeSet::new();
                    groups.insert(ADMINS.to_string());
                    self.members.insert(account.clone(), Member { pubkey, groups });
                    self.founded = true;
                    self.admin_threshold = 1;
                    self.audit_rounds.push(AuditRound { round: 1, accounts: vec![account], threshold: 1, deals: BTreeMap::new() });
                }
                Entry::Register { account, pubkey } | Entry::Join { account, pubkey, .. } => {
                    if !self.members.contains_key(&account) {
                        self.pending.insert(account, pubkey);
                    }
                }
                Entry::Gov(g) if g.epoch == self.epoch => {
                    let id = g.op.id();
                    let votes = self.gov_votes.entry((id, g.epoch)).or_default();
                    votes.insert(g.proof.tag_id(0));
                    self.gov_ops.insert(id, g.op.clone());
                    if votes.len() as u32 >= self.admin_threshold && !ready.contains(&g.op) {
                        ready.push(g.op);
                    }
                }
                Entry::Delegate(dl) if dl.epoch == self.epoch => {
                    if self.delegation_seen.insert(delegation_id(&dl)) {
                        self.delegations.insert(dl.proof.tag_id(0), dl.to.clone());
                    }
                }
                Entry::Signed(s) => {
                    if let SignedBody::KemKey { ek } = &s.body {
                        self.kem.entry(s.signer).or_insert_with(|| ek.clone());
                    }
                    if let SignedBody::ValidatorAddress { address, node_key } = &s.body {
                        if let Some(who) = self.account_of(&s.signer).map(|x| x.to_string()) {
                            self.validators.insert(who, (address.clone(), *node_key));
                        }
                    }
                    if let SignedBody::DkgDeal { round, commitments, .. } = &s.body {
                        let who = self.account_of(&s.signer).map(|x| x.to_string());
                        if let (Some(who), Some(r)) = (who, self.audit_rounds.iter_mut().find(|r| r.round == *round)) {
                            if let Some(idx) = r.index_of(&who) {
                                r.deals.entry(idx).or_insert_with(|| commitments.clone());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let epoch_before = self.epoch;
        for op in ready {
            if self.check_op(&op).is_ok() {
                self.apply_op(height, op);
            }
        }
        if self.epoch != epoch_before {
            if !self.delegations.is_empty() {
                self.prev_delegations = std::mem::take(&mut self.delegations);
            }
            self.delegation_seen.clear();
            self.epoch_start = height;
            let members = self.members.clone();
            self.validators.retain(|a, _| members.contains_key(a));
            let epoch = self.epoch;
            self.gov_votes.retain(|(_, e), _| *e == epoch);
            let live: BTreeSet<Hash> = self.gov_votes.keys().map(|(id, _)| *id).collect();
            self.gov_ops.retain(|id, _| live.contains(id));
        }
    }

    fn apply_op(&mut self, height: u64, op: GovOp) {
        match &op {
            GovOp::AddMember { account, pubkey, groups } => {
                self.pending.remove(account);
                self.members.insert(account.clone(), Member { pubkey: *pubkey, groups: groups.iter().filter(|g| *g != EVERYONE).cloned().collect() });
                if self.reveal_majority {
                    self.majority_round();
                }
            }
            GovOp::RemoveMember { account } => {
                if let Some(m) = self.members.remove(account) {
                    self.removals.push((height, m.pubkey));
                }
                if self.reveal_majority {
                    self.majority_round();
                }
                let voters = self.gov_ring().len() as u32;
                self.admin_threshold = self.admin_threshold.min(voters.max(1));
            }
            GovOp::SetGroups { account, groups } => {
                if let Some(m) = self.members.get_mut(account) {
                    m.groups = groups.iter().filter(|g| *g != EVERYONE).cloned().collect();
                }
            }
            GovOp::SetAuditors { accounts, threshold } => {
                self.reveal_majority = false;
                let round = self.audit_rounds.last().map(|r| r.round + 1).unwrap_or(1);
                self.audit_rounds.push(AuditRound { round, accounts: accounts.clone(), threshold: *threshold, deals: BTreeMap::new() });
            }
            GovOp::SetAdminThreshold { n } => self.admin_threshold = *n,
            GovOp::SetGovernance { group } => {
                self.governance = group.clone();
                let voters = self.gov_ring().len() as u32;
                self.admin_threshold = self.admin_threshold.min(voters.max(1));
            }
            GovOp::MoveHost { pubkey, address } => {
                self.host = *pubkey;
                self.host_address = address.clone();
            }
            GovOp::SetOrdering { consensus } => self.consensus = *consensus,
            GovOp::SetBackupHosts { hosts, after_secs } => {
                self.backup_hosts = hosts.clone();
                self.backup_after_secs = *after_secs;
            }
            GovOp::SetTeamModel { name } => self.team_model = name.clone(),
            GovOp::SetRevealByMajority { on } => {
                self.reveal_majority = *on;
                if *on {
                    self.majority_round();
                }
            }
        }
        self.applied_ops.push((height, op));
        self.epoch += 1;
    }
}

#[cfg(test)]
mod team_model_tests {
    use super::*;

    #[test]
    fn team_model_votes_round_trip_and_check_names() {
        for name in ["qwen2.5-coder:14b", ""] {
            let op = GovOp::SetTeamModel { name: name.to_string() };
            let bytes = op.encode();
            let back = GovOp::decode(&mut Dec::new(&bytes)).unwrap();
            assert_eq!(back.encode(), bytes);
            assert_eq!(back.id(), op.id());
        }
        assert_eq!(GovOp::SetTeamModel { name: "llama3.2".into() }.describe(), "the team's AI model is llama3.2");
        assert_eq!(GovOp::SetTeamModel { name: String::new() }.describe(), "no shared AI model for the team");
        let org = OrgState::default();
        assert!(org.check_op(&GovOp::SetTeamModel { name: "llama3.2".into() }).is_ok());
        assert!(org.check_op(&GovOp::SetTeamModel { name: "two words".into() }).is_err());
        assert!(org.check_op(&GovOp::SetTeamModel { name: "x".repeat(121) }).is_err());
        assert!(org.check_op(&GovOp::SetTeamModel { name: "bad\nname".into() }).is_err());
        assert_ne!(GovOp::SetTeamModel { name: "a".into() }.id(), GovOp::SetTeamModel { name: "b".into() }.id());
    }
}
#[cfg(test)]
mod majority_tests {
    use super::*;

    fn add(o: &mut OrgState, h: u64, name: &str) {
        let k = crate::crypto::ed25519::SigningKey::generate();
        o.pending.insert(name.into(), k.public);
        o.apply_op(h, GovOp::AddMember { account: name.into(), pubkey: k.public, groups: vec![] });
    }

    fn latest(o: &OrgState) -> (Vec<String>, u32) {
        let r = o.latest_round().unwrap();
        (r.accounts.clone(), r.threshold)
    }

    #[test]
    fn majority_is_more_than_half() {
        assert_eq!((1..=7).map(OrgState::majority).collect::<Vec<_>>(), vec![1, 2, 2, 3, 3, 4, 4]);
    }

    #[test]
    fn the_reveal_group_follows_the_members() {
        let mut o = OrgState::default();
        add(&mut o, 1, "ana");
        assert!(o.audit_rounds.is_empty(), "without the rule, joining doesn't change who can reveal");
        o.apply_op(2, GovOp::SetRevealByMajority { on: true });
        assert!(o.reveal_majority);
        assert_eq!(latest(&o), (vec!["ana".to_string()], 1));
        add(&mut o, 3, "ben");
        add(&mut o, 4, "cleo");
        assert_eq!(latest(&o), (vec!["ana".to_string(), "ben".into(), "cleo".into()], 2));
        add(&mut o, 5, "dan");
        assert_eq!(latest(&o).1, 3);
        o.apply_op(6, GovOp::RemoveMember { account: "dan".into() });
        assert_eq!(latest(&o), (vec!["ana".to_string(), "ben".into(), "cleo".into()], 2));
        let rounds: Vec<u64> = o.audit_rounds.iter().map(|r| r.round).collect();
        assert_eq!(rounds, vec![1, 2, 3, 4, 5], "each change starts a new round, so older entries keep their own key");
    }

    #[test]
    fn named_auditors_turn_the_majority_rule_off() {
        let mut o = OrgState::default();
        add(&mut o, 1, "ana");
        add(&mut o, 2, "ben");
        o.apply_op(3, GovOp::SetRevealByMajority { on: true });
        assert!(o.check_op(&GovOp::SetRevealByMajority { on: true }).is_err(), "turning it on twice is refused");
        o.apply_op(4, GovOp::SetAuditors { accounts: vec!["ana".into()], threshold: 1 });
        assert!(!o.reveal_majority);
        let n = o.audit_rounds.len();
        add(&mut o, 5, "cleo");
        assert_eq!(o.audit_rounds.len(), n, "with named auditors, a new member doesn't change the auditors");
        assert!(o.check_op(&GovOp::SetRevealByMajority { on: false }).is_err());
    }

    #[test]
    fn the_rule_round_trips_and_reads_well() {
        for on in [true, false] {
            let op = GovOp::SetRevealByMajority { on };
            let bytes = op.encode();
            assert_eq!(GovOp::decode(&mut Dec::new(&bytes)).unwrap(), op);
        }
        assert_eq!(GovOp::SetRevealByMajority { on: true }.describe(), "revealing an author takes a majority vote of all members");
        assert_ne!(GovOp::SetRevealByMajority { on: true }.id(), GovOp::SetRevealByMajority { on: false }.id());
    }
}

