use crate::chain::{OrgState, EVERYONE};
use crate::crypto::blake3::hash_parts;
use crate::crypto::ring::{self, tag_base, RingProof};
use crate::crypto::{Point, Scalar};
use crate::store::chunker::padme;
use crate::store::{Id, Keyring};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};

pub fn author_base(change: &Id) -> Point {
    tag_base(&[b"author/".as_slice(), change].concat())
}

pub fn vote_base(version: &Id, group: &str) -> Point {
    tag_base(&[b"vote/".as_slice(), version, b"/", group.as_bytes()].concat())
}

pub fn thread_base(thread: &Id) -> Point {
    tag_base(&[b"thread/".as_slice(), thread].concat())
}

pub fn like_base(target: &Id) -> Point {
    tag_base(&[b"like/".as_slice(), target].concat())
}

#[derive(Clone, Debug)]
pub enum Body {
    Null,
    Send { branch: String, version: Id, objects: Vec<(Id, Vec<u8>)>, changes: Vec<Id>, groups: Vec<String> },
    Approve { version: Id, group: String, changes: Vec<Id> },
    Comment { thread: Id, text: String },
    Like { target: Id },
}

#[derive(Clone, Debug)]
pub struct Action {
    pub body: Body,
    pub audit_round: u64,
    pub proof: Option<RingProof>,
}

fn ids(e: &mut Enc, v: &[Id]) {
    e.u32(v.len() as u32);
    for x in v {
        e.raw(x);
    }
}

fn get_ids(d: &mut Dec) -> Result<Vec<Id>> {
    let n = d.u32()? as usize;
    if n > 1_000_000 {
        bail!("too many ids");
    }
    (0..n).map(|_| d.arr32()).collect()
}

impl Body {
    fn encode(&self, e: &mut Enc) {
        match self {
            Body::Null => {
                e.u8(0);
            }
            Body::Send { branch, version, objects, changes, groups } => {
                e.u8(1).str(branch).raw(version).u32(objects.len() as u32);
                for (id, blob) in objects {
                    e.raw(id).bytes(blob);
                }
                ids(e, changes);
                e.u32(groups.len() as u32);
                for g in groups {
                    e.str(g);
                }
            }
            Body::Approve { version, group, changes } => {
                e.u8(2).raw(version).str(group);
                ids(e, changes);
            }
            Body::Comment { thread, text } => {
                e.u8(3).raw(thread).str(text);
            }
            Body::Like { target } => {
                e.u8(4).raw(target);
            }
        }
    }

    fn decode(d: &mut Dec) -> Result<Body> {
        Ok(match d.u8()? {
            0 => Body::Null,
            1 => {
                let branch = d.str()?;
                let version = d.arr32()?;
                let n = d.u32()? as usize;
                let mut objects = Vec::with_capacity(n.min(100_000));
                for _ in 0..n {
                    objects.push((d.arr32()?, d.bytes()?));
                }
                let changes = get_ids(d)?;
                let g = d.u32()? as usize;
                let groups = (0..g.min(64)).map(|_| d.str()).collect::<Result<_>>()?;
                Body::Send { branch, version, objects, changes, groups }
            }
            2 => Body::Approve { version: d.arr32()?, group: d.str()?, changes: get_ids(d)? },
            3 => Body::Comment { thread: d.arr32()?, text: d.str()? },
            4 => Body::Like { target: d.arr32()? },
            k => bail!("unknown action {k}"),
        })
    }

    pub fn statement(&self) -> (Vec<String>, Vec<Point>) {
        match self {
            Body::Null => (vec![], vec![]),
            Body::Send { changes, groups, .. } => {
                let g = if groups.is_empty() { vec![EVERYONE.to_string()] } else { groups.clone() };
                (g, changes.iter().map(author_base).collect())
            }
            Body::Approve { version, group, changes } => {
                let mut b = vec![vote_base(version, group)];
                b.extend(changes.iter().map(author_base));
                (vec![group.clone()], b)
            }
            Body::Comment { thread, .. } => (vec![EVERYONE.into()], vec![thread_base(thread)]),
            Body::Like { target } => (vec![EVERYONE.into()], vec![like_base(target)]),
        }
    }
}

impl Action {
    fn message(body: &Body, epoch: u64, audit_round: u64) -> [u8; 32] {
        let mut e = Enc::new();
        body.encode(&mut e);
        hash_parts("ehiko 2026 action", &[&epoch.to_le_bytes(), &audit_round.to_le_bytes(), &e.finish()])
    }

    pub fn null() -> Action {
        Action { body: Body::Null, audit_round: 0, proof: None }
    }

    pub fn create(body: Body, org: &OrgState, secret: &Scalar) -> Result<Action> {
        let round = org.audit_round().ok_or_else(|| err!("the organisation has no auditor key yet — an auditor must run `ehiko update`"))?;
        let (groups, bases) = body.statement();
        let ring = org.ring(&groups);
        let me = Point::mul_base(secret);
        let index = ring.iter().position(|p| p.eq(&me)).ok_or_else(|| err!("you're not in the required group ({})", groups.join(" ∩ ")))?;
        let m = Self::message(&body, org.epoch, round.round);
        let proof = ring::sign(&m, &ring, index, secret, &bases, Some(&round.key()))?;
        Ok(Action { body, audit_round: round.round, proof: Some(proof) })
    }

    pub fn verify(&self, org: &OrgState, epoch: u64) -> Result<()> {
        if let Body::Null = self.body {
            return Ok(());
        }
        let p = self.proof.as_ref().ok_or_else(|| err!("missing proof"))?;
        let round = org.audit_round().ok_or_else(|| err!("no audit key"))?;
        if self.audit_round != round.round {
            bail!("audit ciphertext uses round {} (current {})", self.audit_round, round.round);
        }
        let (groups, bases) = self.body.statement();
        let ring = org.ring(&groups);
        if ring.is_empty() {
            bail!("empty ring");
        }
        let m = Self::message(&self.body, epoch, self.audit_round);
        if !ring::verify(&m, &ring, &bases, Some(&round.key()), p) {
            bail!("inner proof failed");
        }
        Ok(())
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        self.body.encode(&mut e);
        e.u64(self.audit_round);
        match &self.proof {
            Some(p) => {
                e.u8(1);
                p.encode(&mut e);
            }
            None => {
                e.u8(0);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Action> {
        let mut d = Dec::new(b);
        let body = Body::decode(&mut d)?;
        let audit_round = d.u64()?;
        let proof = match d.u8()? {
            0 => None,
            _ => Some(RingProof::decode(&mut d)?),
        };
        d.finish()?;
        Ok(Action { body, audit_round, proof })
    }
}

pub fn min_payload(members: usize) -> usize {
    padme(64 * members + 4096)
}

pub fn seal_payload(keys: &Keyring, action: &Action, members: usize) -> Result<Vec<u8>> {
    let epoch = keys.current().epoch;
    let raw = action.encode();
    let target = padme(raw.len() + 4).max(min_payload(members));
    let mut padded = (raw.len() as u32).to_le_bytes().to_vec();
    padded.extend_from_slice(&raw);
    padded.resize(target, 0);
    let mut out = epoch.to_le_bytes().to_vec();
    out.extend_from_slice(&crate::crypto::seal::sym_seal(&keys.payload_key(epoch)?, &[b"ehiko payload".as_slice(), &epoch.to_le_bytes()].concat(), &padded));
    Ok(out)
}

pub fn open_payload(keys: &Keyring, payload: &[u8]) -> Result<Action> {
    if payload.len() < 4 {
        bail!("short payload");
    }
    let epoch = u32::from_le_bytes(payload[..4].try_into().unwrap());
    let padded = crate::crypto::seal::sym_open(&keys.payload_key(epoch)?, &[b"ehiko payload".as_slice(), &epoch.to_le_bytes()].concat(), &payload[4..])?;
    let n = u32::from_le_bytes(padded[..4].try_into().unwrap()) as usize;
    if n + 4 > padded.len() {
        bail!("bad payload padding");
    }
    Action::decode(&padded[4..4 + n])
}

pub fn seal_team(keys: &Keyring, purpose: &[u8], plain: &[u8], min_len: usize) -> Result<Vec<u8>> {
    let epoch = keys.current().epoch;
    let target = padme(plain.len() + 4).max(min_len);
    let mut padded = (plain.len() as u32).to_le_bytes().to_vec();
    padded.extend_from_slice(plain);
    padded.resize(target, 0);
    let aad = [purpose, &epoch.to_le_bytes()].concat();
    let mut out = epoch.to_le_bytes().to_vec();
    out.extend_from_slice(&crate::crypto::seal::sym_seal(&keys.payload_key(epoch)?, &aad, &padded));
    Ok(out)
}

pub fn open_team(keys: &Keyring, purpose: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 4 {
        bail!("short sealed data");
    }
    let epoch = u32::from_le_bytes(data[..4].try_into().unwrap());
    let aad = [purpose, &epoch.to_le_bytes()].concat();
    let padded = crate::crypto::seal::sym_open(&keys.payload_key(epoch)?, &aad, &data[4..])?;
    let n = u32::from_le_bytes(padded[..4].try_into().unwrap()) as usize;
    if n + 4 > padded.len() {
        bail!("bad padding");
    }
    Ok(padded[4..4 + n].to_vec())
}
