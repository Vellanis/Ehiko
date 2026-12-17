use crate::chain::{AuditRound, GovOp, Hash, Member, OrgState};
use crate::client::{AnonRec, Approval, CommentRec, Proposal, UnmaskRec, View};
use crate::crypto::Point;
use crate::store::Id;
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const MAGIC: &[u8; 4] = b"EHCB";

pub struct Checkpoint {
    pub height: u64,
    pub block_hash: Hash,
    pub view: View,
}

fn strs(e: &mut Enc, v: &[String]) {
    e.u32(v.len() as u32);
    for s in v {
        e.str(s);
    }
}

fn get_strs(d: &mut Dec) -> Result<Vec<String>> {
    let n = d.u32()? as usize;
    (0..n).map(|_| d.str()).collect()
}

fn set32<'a>(e: &mut Enc, v: impl ExactSizeIterator<Item = &'a [u8; 32]>) {
    e.u32(v.len() as u32);
    for x in v {
        e.raw(x);
    }
}

fn get_vec32(d: &mut Dec) -> Result<Vec<[u8; 32]>> {
    let n = d.u32()? as usize;
    (0..n).map(|_| d.arr32()).collect()
}

fn point(e: &mut Enc, p: &Point) {
    e.raw(&p.compress());
}

fn get_point(d: &mut Dec) -> Result<Point> {
    Point::decompress(&d.arr32()?).ok_or_else(|| err!("bad point in checkpoint"))
}

fn opt_str(e: &mut Enc, v: &Option<String>) {
    match v {
        Some(x) => {
            e.u8(1).str(x);
        }
        None => {
            e.u8(0);
        }
    }
}

fn get_opt_str(d: &mut Dec) -> Result<Option<String>> {
    Ok(if d.u8()? == 0 { None } else { Some(d.str()?) })
}

fn events(e: &mut Enc, v: &[(u64, String)]) {
    e.u32(v.len() as u32);
    for (h, s) in v {
        e.u64(*h).str(s);
    }
}

fn get_events(d: &mut Dec) -> Result<Vec<(u64, String)>> {
    let n = d.u32()? as usize;
    (0..n).map(|_| Ok((d.u64()?, d.str()?))).collect()
}

fn kind_code(k: &str) -> u8 {
    match k {
        "send" => 1,
        "approve" => 2,
        "comment" => 3,
        "like" => 4,
        _ => 0,
    }
}

fn kind_name(c: u8) -> &'static str {
    match c {
        1 => "send",
        2 => "approve",
        3 => "comment",
        4 => "like",
        _ => "?",
    }
}

pub fn encode_org(e: &mut Enc, o: &OrgState) {
    e.u64(o.height).raw(&o.last_hash).u64(o.epoch).u8(o.founded as u8).u32(o.members.len() as u32);
    for (a, m) in &o.members {
        e.str(a).raw(&m.pubkey);
        strs(e, &m.groups.iter().cloned().collect::<Vec<_>>());
    }
    e.u32(o.pending.len() as u32);
    for (a, k) in &o.pending {
        e.str(a).raw(k);
    }
    e.u32(o.admin_threshold).u32(o.audit_rounds.len() as u32);
    for r in &o.audit_rounds {
        e.u64(r.round);
        strs(e, &r.accounts);
        e.u32(r.threshold).u32(r.deals.len() as u32);
        for (i, cs) in &r.deals {
            e.u32(*i).u32(cs.len() as u32);
            for c in cs {
                point(e, c);
            }
        }
    }
    e.u32(o.gov_votes.len() as u32);
    for ((id, epoch), tags) in &o.gov_votes {
        e.raw(id).u64(*epoch);
        set32(e, tags.iter());
    }
    e.u32(o.gov_ops.len() as u32);
    for (id, op) in &o.gov_ops {
        e.raw(id).bytes(&op.encode());
    }
    e.u32(o.applied_ops.len() as u32);
    for (h, op) in &o.applied_ops {
        e.u64(*h).bytes(&op.encode());
    }
    e.u32(o.removals.len() as u32);
    for (h, k) in &o.removals {
        e.u64(*h).raw(k);
    }
    e.raw(&o.host).str(&o.host_address).str(&o.governance).u8(o.consensus as u8).u64(o.epoch_start);
    for d in [&o.delegations, &o.prev_delegations] {
        e.u32(d.len() as u32);
        for (t, a) in d.iter() {
            e.raw(t).str(a);
        }
    }
    e.u32(o.delegation_seen.len() as u32);
    for id in &o.delegation_seen {
        e.raw(id);
    }
    e.u32(o.validators.len() as u32);
    for (a, (addr, k)) in &o.validators {
        e.str(a).str(addr).raw(k);
    }
    e.u32(o.kem.len() as u32);
    for (k, ek) in &o.kem {
        e.raw(k).bytes(ek);
    }
    e.u32(o.backup_hosts.len() as u32);
    for (k, a) in &o.backup_hosts {
        e.raw(k).str(a);
    }
    e.u32(o.backup_after_secs);
    e.str(&o.team_model);
    e.u8(o.reveal_majority as u8);
}

fn get_op(d: &mut Dec) -> Result<GovOp> {
    let b = d.bytes()?;
    GovOp::decode(&mut Dec::new(&b))
}

pub fn decode_org(d: &mut Dec) -> Result<OrgState> {
    let mut o = OrgState { height: d.u64()?, last_hash: d.arr32()?, epoch: d.u64()?, founded: d.u8()? != 0, ..Default::default() };
    for _ in 0..d.u32()? {
        let a = d.str()?;
        let pubkey = d.arr32()?;
        let groups = get_strs(d)?.into_iter().collect();
        o.members.insert(a, Member { pubkey, groups });
    }
    for _ in 0..d.u32()? {
        let a = d.str()?;
        o.pending.insert(a, d.arr32()?);
    }
    o.admin_threshold = d.u32()?;
    for _ in 0..d.u32()? {
        let round = d.u64()?;
        let accounts = get_strs(d)?;
        let threshold = d.u32()?;
        let mut deals = BTreeMap::new();
        for _ in 0..d.u32()? {
            let i = d.u32()?;
            let n = d.u32()? as usize;
            deals.insert(i, (0..n).map(|_| get_point(d)).collect::<Result<Vec<_>>>()?);
        }
        o.audit_rounds.push(AuditRound { round, accounts, threshold, deals });
    }
    for _ in 0..d.u32()? {
        let id = d.arr32()?;
        let epoch = d.u64()?;
        o.gov_votes.insert((id, epoch), get_vec32(d)?.into_iter().collect());
    }
    for _ in 0..d.u32()? {
        let id = d.arr32()?;
        o.gov_ops.insert(id, get_op(d)?);
    }
    for _ in 0..d.u32()? {
        let h = d.u64()?;
        o.applied_ops.push((h, get_op(d)?));
    }
    for _ in 0..d.u32()? {
        o.removals.push((d.u64()?, d.arr32()?));
    }
    o.host = d.arr32()?;
    o.host_address = d.str()?;
    o.governance = d.str()?;
    o.consensus = d.u8()? != 0;
    o.epoch_start = d.u64()?;
    for i in 0..2 {
        let n = d.u32()?;
        for _ in 0..n {
            let t = d.arr32()?;
            let a = d.str()?;
            if i == 0 {
                o.delegations.insert(t, a);
            } else {
                o.prev_delegations.insert(t, a);
            }
        }
    }
    for _ in 0..d.u32()? {
        o.delegation_seen.insert(d.arr32()?);
    }
    for _ in 0..d.u32()? {
        let a = d.str()?;
        let addr = d.str()?;
        let k = d.arr32()?;
        o.validators.insert(a, (addr, k));
    }
    for _ in 0..d.u32()? {
        let k = d.arr32()?;
        o.kem.insert(k, d.bytes()?);
    }
    for _ in 0..d.u32()? {
        let k = d.arr32()?;
        o.backup_hosts.push((k, d.str()?));
    }
    o.backup_after_secs = d.u32()?;
    o.team_model = d.str()?;
    o.reveal_majority = d.u8()? != 0;
    Ok(o)
}

fn encode_view(e: &mut Enc, v: &View) {
    encode_org(e, &v.org);
    e.u64(v.height).opt32(&v.main).u32(v.branches.len() as u32);
    for (b, id) in &v.branches {
        e.str(b).raw(id);
    }
    e.u32(v.pending.len() as u32);
    for p in &v.pending {
        e.raw(&p.version).u64(p.height);
        strs(e, &p.groups);
        e.raw(&p.entry);
    }
    e.u32(v.merged.len() as u32);
    for (h, id) in &v.merged {
        e.u64(*h).raw(id);
    }
    e.u32(v.rejected.len() as u32);
    for (id, why) in &v.rejected {
        e.raw(id).str(why);
    }
    e.u32(v.approvals.len() as u32);
    for ((id, g), list) in &v.approvals {
        e.raw(id).str(g).u32(list.len() as u32);
        for a in list {
            e.raw(&a.tag);
            set32(e, a.changes.iter());
        }
    }
    e.u32(v.authors.len() as u32);
    for (c, t) in &v.authors {
        e.raw(c).raw(t);
    }
    e.u32(v.comments.len() as u32);
    for c in &v.comments {
        e.u64(c.height).raw(&c.entry).raw(&c.thread).raw(&c.pseudonym).str(&c.text).u8(c.resolved as u8);
        match &c.at {
            Some((ver, path, line)) => {
                e.u8(1).raw(ver).str(path).u32(*line);
            }
            None => {
                e.u8(0);
            }
        }
    }
    e.u32(v.likes.len() as u32);
    for (t, tags) in &v.likes {
        e.raw(t);
        set32(e, tags.iter());
    }
    set32(e, v.known_versions.iter());
    set32(e, v.known_objects.iter());
    e.u32(v.issues.len() as u32);
    for i in &v.issues {
        e.raw(&i.id).u32(i.n).u64(i.height).str(&i.title).str(&i.body).u8(i.open as u8);
        opt_str(e, &i.author);
        strs(e, &i.labels.iter().cloned().collect::<Vec<_>>());
        strs(e, &i.assignees.iter().cloned().collect::<Vec<_>>());
        set32(e, i.links.iter());
        e.u32(i.comments.len() as u32);
        for c in &i.comments {
            e.u64(c.height).str(&c.text);
            opt_str(e, &c.author);
        }
        e.u32(i.log.len() as u32);
        for (h, t) in &i.log {
            e.u64(*h).str(t);
        }
    }
    e.u32(v.checks.len() as u32);
    for ((ver, name), list) in &v.checks {
        e.raw(ver).str(name).u32(list.len() as u32);
        for c in list {
            e.raw(&c.tag).u8(c.ok as u8).str(&c.summary).u64(c.height);
        }
    }
    e.u32(v.anon.len() as u32);
    for (id, a) in &v.anon {
        e.raw(id).u64(a.height).u8(kind_code(a.kind)).u64(a.audit_round);
        point(e, &a.audit.0);
        point(e, &a.audit.1);
    }
    e.u32(v.unmasks.len() as u32);
    for u in &v.unmasks {
        e.raw(&u.id).raw(&u.target).str(&u.reason).str(&u.requester).u64(u.height);
        strs(e, &u.approvals);
        opt_str(e, &u.result);
    }
    e.u32(v.partials.len() as u32);
    for (id, parts) in &v.partials {
        e.raw(id).u32(parts.len() as u32);
        for (i, p) in parts {
            e.u32(*i);
            point(e, p);
        }
    }
    e.u32(v.accounts_ever.len() as u32);
    for (k, a) in &v.accounts_ever {
        e.raw(k).str(a);
    }
    events(e, &v.events);
    events(e, &v.invalid);
    e.raw(&v.token_key);
}

fn decode_view(d: &mut Dec) -> Result<View> {
    let mut v = View { org: decode_org(d)?, height: d.u64()?, main: d.opt32()?, ..Default::default() };
    for _ in 0..d.u32()? {
        let b = d.str()?;
        v.branches.insert(b, d.arr32()?);
    }
    for _ in 0..d.u32()? {
        v.pending.push(Proposal { version: d.arr32()?, height: d.u64()?, groups: get_strs(d)?, entry: d.arr32()? });
    }
    for _ in 0..d.u32()? {
        v.merged.push((d.u64()?, d.arr32()?));
    }
    for _ in 0..d.u32()? {
        v.rejected.push((d.arr32()?, d.str()?));
    }
    for _ in 0..d.u32()? {
        let id = d.arr32()?;
        let g = d.str()?;
        let mut list = Vec::new();
        for _ in 0..d.u32()? {
            let tag = d.arr32()?;
            list.push(Approval { tag, changes: get_vec32(d)?.into_iter().collect::<BTreeSet<Id>>() });
        }
        v.approvals.insert((id, g), list);
    }
    for _ in 0..d.u32()? {
        let c = d.arr32()?;
        v.authors.insert(c, d.arr32()?);
    }
    for _ in 0..d.u32()? {
        let mut c = CommentRec { height: d.u64()?, entry: d.arr32()?, thread: d.arr32()?, pseudonym: d.arr32()?, text: d.str()?, at: None, resolved: d.u8()? != 0 };
        if d.u8()? == 1 {
            c.at = Some((d.arr32()?, d.str()?, d.u32()?));
        }
        v.comments.push(c);
    }
    for _ in 0..d.u32()? {
        let t = d.arr32()?;
        v.likes.insert(t, get_vec32(d)?.into_iter().collect());
    }
    v.known_versions = get_vec32(d)?.into_iter().collect::<HashSet<_>>();
    v.known_objects = get_vec32(d)?.into_iter().collect::<HashSet<_>>();
    for _ in 0..d.u32()? {
        let id: [u8; 16] = d.raw(16)?.try_into().map_err(|_| err!("bad issue id"))?;
        let mut i = crate::client::Issue { id, n: d.u32()?, height: d.u64()?, title: d.str()?, body: d.str()?, open: d.u8()? != 0, ..Default::default() };
        i.author = get_opt_str(d)?;
        i.labels = get_strs(d)?.into_iter().collect();
        i.assignees = get_strs(d)?.into_iter().collect();
        i.links = get_vec32(d)?;
        for _ in 0..d.u32()? {
            let height = d.u64()?;
            let text = d.str()?;
            i.comments.push(crate::client::IssueComment { height, text, author: get_opt_str(d)? });
        }
        for _ in 0..d.u32()? {
            i.log.push((d.u64()?, d.str()?));
        }
        v.issues.push(i);
    }
    for _ in 0..d.u32()? {
        let ver = d.arr32()?;
        let name = d.str()?;
        let mut list = Vec::new();
        for _ in 0..d.u32()? {
            list.push(crate::client::CheckRec { tag: d.arr32()?, ok: d.u8()? != 0, summary: d.str()?, height: d.u64()? });
        }
        v.checks.insert((ver, name), list);
    }
    for _ in 0..d.u32()? {
        let id = d.arr32()?;
        let height = d.u64()?;
        let kind = kind_name(d.u8()?);
        let audit_round = d.u64()?;
        let audit = (get_point(d)?, get_point(d)?);
        v.anon.insert(id, AnonRec { height, kind, audit_round, audit });
    }
    for _ in 0..d.u32()? {
        v.unmasks.push(UnmaskRec {
            id: d.arr32()?,
            target: d.arr32()?,
            reason: d.str()?,
            requester: d.str()?,
            height: d.u64()?,
            approvals: get_strs(d)?,
            result: get_opt_str(d)?,
        });
    }
    for _ in 0..d.u32()? {
        let id = d.arr32()?;
        let mut parts = BTreeMap::new();
        for _ in 0..d.u32()? {
            let i = d.u32()?;
            parts.insert(i, get_point(d)?);
        }
        v.partials.insert(id, parts);
    }
    for _ in 0..d.u32()? {
        let k = d.arr32()?;
        v.accounts_ever.insert(k, d.str()?);
    }
    v.events = get_events(d)?;
    v.invalid = get_events(d)?;
    v.token_key = d.arr32()?;
    Ok(v)
}

pub fn encode(c: &Checkpoint) -> Vec<u8> {
    let mut e = Enc::new();
    e.raw(MAGIC).u64(c.height).raw(&c.block_hash);
    encode_view(&mut e, &c.view);
    e.finish()
}

pub fn decode(b: &[u8]) -> Result<Checkpoint> {
    let mut d = Dec::new(b);
    if d.raw(4)? != MAGIC {
        bail!("old checkpoint format");
    }
    let height = d.u64()?;
    let block_hash = d.arr32()?;
    let view = decode_view(&mut d)?;
    d.finish()?;
    Ok(Checkpoint { height, block_hash, view })
}

pub fn fingerprint(v: &View) -> String {
    let h = |x: &[u8]| crate::util::hex(&x[..6]);
    let mut out = Vec::new();
    out.push(format!("height {} epoch {} main {:?}", v.height, v.org.epoch, v.main.map(|m| h(&m))));
    let mut members: Vec<String> = v.org.members.iter().map(|(a, m)| format!("{a}:{}:{:?}", h(&m.pubkey), m.groups)).collect();
    members.sort();
    out.push(format!("members {members:?} pending {:?}", v.org.pending.keys().collect::<Vec<_>>()));
    out.push(format!("rounds {:?}", v.org.audit_rounds.iter().map(|r| (r.round, r.deals.len())).collect::<Vec<_>>()));
    out.push(format!("branches {:?}", v.branches.iter().map(|(b, x)| (b.clone(), h(x))).collect::<Vec<_>>()));
    out.push(format!("pending {:?} merged {:?}", v.pending.iter().map(|p| h(&p.version)).collect::<Vec<_>>(), v.merged.iter().map(|(n, x)| (*n, h(x))).collect::<Vec<_>>()));
    let mut ap: Vec<String> = v.approvals.iter().map(|((x, g), l)| format!("{}/{g}:{}", h(x), l.len())).collect();
    ap.sort();
    out.push(format!("approvals {ap:?}"));
    let mut au: Vec<String> = v.authors.iter().map(|(c, t)| format!("{}={}", h(c), h(t))).collect();
    au.sort();
    out.push(format!("authors {au:?}"));
    out.push(format!("comments {:?}", v.comments.iter().map(|c| (c.height, h(&c.pseudonym), c.text.clone())).collect::<Vec<_>>()));
    let mut lk: Vec<String> = v.likes.iter().map(|(t, s)| format!("{}:{}", h(t), s.len())).collect();
    lk.sort();
    out.push(format!("likes {lk:?} versions {} objects {}", v.known_versions.len(), v.known_objects.len()));
    out.push(format!("issues {:?} anon {}", v.issues.iter().map(|i| (i.n, i.open, i.title.clone(), i.comments.len(), i.labels.len())).collect::<Vec<_>>(), v.anon.len()));
    out.push(format!("unmasks {:?}", v.unmasks.iter().map(|u| (u.reason.clone(), u.approvals.clone(), u.result.clone())).collect::<Vec<_>>()));
    out.push(format!("events {:?}", v.events));
    out.push(format!("invalid {:?}", v.invalid));
    out.push(format!("host {} {} {} consensus={} start={} delegations={:?} prev={:?} validators={:?}", h(&v.org.host), v.org.host_address, v.org.governance, v.org.consensus, v.org.epoch_start, v.org.delegations.values().collect::<Vec<_>>(), v.org.prev_delegations.values().collect::<Vec<_>>(), v.org.validators));
    out.push(format!("token key {}", h(&v.token_key)));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_team_model_survives_a_checkpoint() {
        let mut o = OrgState::default();
        o.team_model = "qwen2.5-coder:7b".into();
        o.reveal_majority = true;
        o.backup_after_secs = 600;
        let mut e = Enc::new();
        encode_org(&mut e, &o);
        let bytes = e.finish();
        let back = decode_org(&mut Dec::new(&bytes)).unwrap();
        assert_eq!(back.team_model, "qwen2.5-coder:7b");
        assert!(back.reveal_majority);
        assert_eq!(back.backup_after_secs, 600);
        assert_eq!(MAGIC, b"EHCB");
    }

    #[test]
    fn issues_survive_a_checkpoint() {
        let mut v = View::default();
        let mut i = crate::client::Issue { id: [3; 16], n: 1, height: 4, title: "Crash".into(), body: "steps".into(), open: true, author: Some("ana".into()), ..Default::default() };
        i.labels.insert("bug".into());
        i.assignees.insert("bo".into());
        i.links.push([5; 32]);
        i.comments.push(crate::client::IssueComment { height: 5, author: None, text: "same here".into() });
        i.log.push((4, "opened".into()));
        v.issues.push(i.clone());
        v.checks.insert(([6; 32], "tests".into()), vec![crate::client::CheckRec { tag: [7; 32], ok: true, summary: "12 passed".into(), height: 9 }]);
        let c = Checkpoint { height: 0, block_hash: [0; 32], view: v };
        let back = decode(&encode(&c)).unwrap();
        assert_eq!(back.view.issues, vec![i]);
        assert_eq!(back.view.checks.get(&([6; 32], "tests".to_string())).map(|l| l[0].summary.clone()), Some("12 passed".into()));
    }
}
