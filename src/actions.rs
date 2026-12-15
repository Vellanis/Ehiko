use crate::chain::{OrgState, EVERYONE};
use crate::crypto::blake3::hash_parts;
use crate::crypto::ring::{self, tag_base, RingProof};
use crate::crypto::{Point, Scalar};
use crate::store::Id;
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
    Send { branch: String, version: Id, objects: Vec<(Id, Vec<u8>)>, changes: Vec<Id>, groups: Vec<String> },
    Approve { version: Id, group: String, changes: Vec<Id> },
    Comment { thread: Id, text: String },
    Like { target: Id },
    Issue { nonce: [u8; 16], issue: [u8; 16], op: u8, text: String, extra: String, by: Option<(String, [u8; 32], [u8; 64])> },
    LineComment { thread: Id, version: Id, path: String, line: u32, text: String },
    Resolve { thread: Id, comment: Id, reopen: bool },
    Check { version: Id, name: String, ok: bool, summary: String },
}

pub mod issue_op {
    pub const OPEN: u8 = 0;
    pub const COMMENT: u8 = 1;
    pub const CLOSE: u8 = 2;
    pub const REOPEN: u8 = 3;
    pub const LABEL: u8 = 4;
    pub const UNLABEL: u8 = 5;
    pub const ASSIGN: u8 = 6;
    pub const UNASSIGN: u8 = 7;
    pub const LINK: u8 = 8;
    pub const EDIT: u8 = 9;
}

pub fn check_base(version: &Id, name: &str) -> Point {
    tag_base(&[b"check/".as_slice(), version, name.as_bytes()].concat())
}

pub fn issue_base(nonce: &[u8; 16]) -> Point {
    tag_base(&[b"issue/".as_slice(), nonce].concat())
}

pub fn issue_message(nonce: &[u8; 16], issue: &[u8; 16], op: u8, text: &str, extra: &str) -> [u8; 32] {
    hash_parts("ehiko 2026 issue", &[nonce, issue, &[op], text.as_bytes(), &[0], extra.as_bytes()])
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
            Body::LineComment { thread, version, path, line, text } => {
                e.u8(7).raw(thread).raw(version).str(path).u32(*line).str(text);
            }
            Body::Resolve { thread, comment, reopen } => {
                e.u8(8).raw(thread).raw(comment).u8(*reopen as u8);
            }
            Body::Check { version, name, ok, summary } => {
                e.u8(9).raw(version).str(name).u8(*ok as u8).str(summary);
            }
            Body::Like { target } => {
                e.u8(4).raw(target);
            }
            Body::Issue { nonce, issue, op, text, extra, by } => {
                e.u8(6).raw(nonce).raw(issue).u8(*op).str(text).str(extra);
                match by {
                    Some((a, k, s)) => {
                        e.u8(1).str(a).raw(k).raw(s);
                    }
                    None => {
                        e.u8(0);
                    }
                }
            }
        }
    }

    fn decode(d: &mut Dec) -> Result<Body> {
        Ok(match d.u8()? {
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
            6 => Body::Issue {
                nonce: d.raw(16)?.try_into().unwrap(),
                issue: d.raw(16)?.try_into().unwrap(),
                op: d.u8()?,
                text: d.str()?,
                extra: d.str()?,
                by: if d.u8()? == 1 { Some((d.str()?, d.arr32()?, d.raw(64)?.try_into().unwrap())) } else { None },
            },
            7 => Body::LineComment { thread: d.arr32()?, version: d.arr32()?, path: d.str()?, line: d.u32()?, text: d.str()? },
            8 => Body::Resolve { thread: d.arr32()?, comment: d.arr32()?, reopen: d.u8()? != 0 },
            9 => Body::Check { version: d.arr32()?, name: d.str()?, ok: d.u8()? != 0, summary: d.str()? },
            k => bail!("unknown action {k}"),
        })
    }

    pub fn statement(&self) -> (Vec<String>, Vec<Point>) {
        match self {
            Body::Send { changes, groups, .. } => {
                let g = if groups.is_empty() { vec![EVERYONE.to_string()] } else { groups.clone() };
                (g, changes.iter().map(author_base).collect())
            }
            Body::Approve { version, group, changes } => {
                let mut b = vec![vote_base(version, group)];
                b.extend(changes.iter().map(author_base));
                (vec![group.clone()], b)
            }
            Body::Comment { thread, .. } | Body::LineComment { thread, .. } | Body::Resolve { thread, .. } => (vec![EVERYONE.into()], vec![thread_base(thread)]),
            Body::Like { target } => (vec![EVERYONE.into()], vec![like_base(target)]),
            Body::Issue { nonce, .. } => (vec![EVERYONE.into()], vec![issue_base(nonce)]),
            Body::Check { version, name, .. } => (vec![EVERYONE.into()], vec![check_base(version, name)]),
        }
    }
}

impl Action {
    fn message(body: &Body, epoch: u64, audit_round: u64) -> [u8; 32] {
        let mut e = Enc::new();
        body.encode(&mut e);
        hash_parts("ehiko 2026 action", &[&epoch.to_le_bytes(), &audit_round.to_le_bytes(), &e.finish()])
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
