use crate::actions::{Action, Body};
use crate::chain::*;
use crate::crypto::ring::RingProof;
use crate::crypto::threshold::Dleq;
use crate::crypto::tokens::{self, Token};
use crate::crypto::{oprf, ring, seal, threshold, Point, Scalar};
use crate::identity::{self, Identity};
use crate::net::{hello, Endpoint, Req, Resp};
use crate::ops::flat_changes;
use crate::policy::{self, Policy};
use crate::repo::{cshort, vshort, Repo};
use crate::store::{Id, Object};
use crate::util::{hex, unhex32, Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Remote {
    pub server: String,
    pub relay: Option<String>,
    pub server_pub: [u8; 32],
    pub candidate: Option<String>,
}

impl Remote {
    pub fn endpoint(&self) -> Endpoint {
        Endpoint { server: self.server.clone(), relay: self.relay.clone(), server_pub: self.server_pub }
    }
}

pub fn load_remote(r: &Repo) -> Result<Option<Remote>> {
    let Some(b) = r.read_local_opt("remote")? else { return Ok(None) };
    let mut d = Dec::new(&b);
    let server = d.str()?;
    let relay = match d.u8()? {
        0 => None,
        _ => Some(d.str()?),
    };
    let server_pub = d.arr32()?;
    let candidate = match d.u8() {
        Ok(1) => Some(d.str()?),
        _ => None,
    };
    Ok(Some(Remote { server, relay, server_pub, candidate }))
}

pub fn require_remote(r: &Repo) -> Result<Remote> {
    let rem = load_remote(r)?.ok_or_else(|| err!("this project isn't connected to a server (`ehiko connect SERVER`)"))?;
    *FALLBACK.lock().unwrap() = load_peers(r);
    Ok(rem)
}

static FALLBACK: std::sync::Mutex<Vec<(String, [u8; 32])>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    static HANDED_OVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub const HANDED_OVER_MSG: &str = "the team's host can't be reached right now — your change was passed to teammates' computers and goes in as soon as the host (or enough vote holders) is back; `ehiko sync` shows when";
pub const PASSED_ON_MSG: &str = "your change went to a teammate's computer, which passes it on so the host doesn't see your address; `ehiko sync` shows when it arrives";
static HAND_MSG: std::sync::Mutex<&'static str> = std::sync::Mutex::new(HANDED_OVER_MSG);

fn hand_msg() -> &'static str {
    *HAND_MSG.lock().unwrap()
}

pub fn load_peers(r: &Repo) -> Vec<(String, [u8; 32])> {
    r.read_local_opt("peers").ok().flatten().map(|b| String::from_utf8_lossy(&b).lines().filter_map(crate::mesh::parse_peer).collect()).unwrap_or_default()
}

fn save_peers(r: &Repo, peers: &[(String, [u8; 32])]) {
    let text: String = peers.iter().map(|(a, k)| crate::mesh::format_peer(a, k) + "\n").collect();
    let _ = r.write_local("peers", text.as_bytes());
}

fn unreachable(e: &crate::util::Error) -> bool {
    let m = e.0.to_lowercase();
    m.contains("can't reach") || m.contains("timed out") || m.contains("refused") || m.contains("connection reset") || m.contains("isn't connected right now") || m.contains("failed to fill")
}

fn refresh_peers(r: &mut Repo, rem: &Remote) {
    let Ok((addrs, _, peers)) = crate::mesh::ask_peers(&rem.server, &rem.server_pub) else { return };
    let mut keep: Vec<(String, [u8; 32])> = peers.into_iter().filter(|(_, k)| *k != rem.server_pub).collect();
    keep.truncate(24);
    if !keep.is_empty() {
        save_peers(r, &keep);
    }
    if !addrs.is_empty() && addrs != rem.server {
        let mut merged: Vec<String> = addrs.split('|').map(|s| s.to_string()).collect();
        for a in rem.server.split('|') {
            if !merged.iter().any(|m| m == a) && !a.contains('#') {
                merged.push(a.to_string());
            }
        }
        let _ = save_remote(r, &Remote { server: merged.join("|"), ..rem.clone() });
    }
}

fn host_via_peers(rem: &Remote) -> Option<String> {
    let peers = FALLBACK.lock().unwrap().clone();
    for (a, k) in peers {
        if let Ok((_, _, list)) = crate::mesh::ask_peers(&a, &k) {
            if let Some((addrs, _)) = list.into_iter().find(|(_, key)| *key == rem.server_pub) {
                if addrs != rem.server && matches!(hello(&addrs), Ok((key, _)) if key == rem.server_pub) {
                    return Some(addrs);
                }
            }
        }
    }
    None
}

pub fn save_remote(r: &Repo, rem: &Remote) -> Result<()> {
    let mut e = Enc::new();
    e.str(&rem.server);
    match &rem.relay {
        Some(x) => {
            e.u8(1).str(x);
        }
        None => {
            e.u8(0);
        }
    }
    e.raw(&rem.server_pub);
    match &rem.candidate {
        Some(c) => {
            e.u8(1).str(c);
        }
        None => {
            e.u8(0);
        }
    }
    r.write_local("remote", &e.finish())
}

fn pins_path() -> PathBuf {
    identity::home().join("servers")
}

pub fn pinned(addr: &str) -> Option<[u8; 32]> {
    let t = fs::read_to_string(pins_path()).ok()?;
    t.lines().find_map(|l| {
        let (a, k) = l.split_once(' ')?;
        if a == addr { unhex32(k) } else { None }
    })
}

pub fn server_key(addr: &str) -> Result<([u8; 32], String)> {
    let (k, org) = hello(addr)?;
    match pinned(addr) {
        Some(p) if p != k => bail!("SERVER KEY CHANGED for {addr} — expected {} got {}. Refusing to continue.", hex(&p), hex(&k)),
        Some(_) => {}
        None => {
            fs::create_dir_all(identity::home())?;
            let mut t = fs::read_to_string(pins_path()).unwrap_or_default();
            t.push_str(&format!("{addr} {}\n", hex(&k)));
            fs::write(pins_path(), t)?;
        }
    }
    Ok((k, org))
}

pub fn register(server: &str, account: &str, password: &[u8]) -> Result<(Identity, String, bool)> {
    let (pk, org) = server_key(server)?;
    let ep = Endpoint { server: server.into(), relay: None, server_pub: pk };
    let seed = if identity::exists() { identity::load()?.key.seed() } else { crate::crypto::rng::bytes32() };
    let id = Identity::from_seed(account, &seed);
    let (b, blinded) = oprf::blind(account, password);
    let Resp::Evaluated { evaluated } = ep.call(&Req::RegisterStart { account: account.into(), blinded }, false)? else { bail!("unexpected reply") };
    let rwd = oprf::finalize(&b, account, password, &evaluated)?;
    let p = oprf::params();
    let envelope = oprf::seal_envelope(account, &rwd, &p, &seed);
    ep.call(&Req::RegisterFinish { account: account.into(), pubkey: id.public(), envelope, m_kib: p.m_kib, t_cost: p.t_cost }, false)?;
    identity::save(&id)?;
    let founder = wait_for(&ep, |org| org.members.contains_key(account) || org.pending.contains_key(account))?;
    let is_founder = founder.members.contains_key(account);
    if !founder.kem.contains_key(&id.public()) {
        let e = Entry::Signed(SignedEntry::create(&id.key, SignedBody::KemKey { ek: id.kem_public() })).encode();
        let _ = submit_raw(&ep, e);
    }
    Ok((id, org, is_founder))
}

pub fn login(server: &str, account: &str, password: &[u8]) -> Result<Identity> {
    let (pk, _) = server_key(server)?;
    let ep = Endpoint { server: server.into(), relay: None, server_pub: pk };
    let (b, blinded) = oprf::blind(account, password);
    let Resp::Login { evaluated, envelope, m_kib, t_cost } = ep.call(&Req::LoginStart { account: account.into(), blinded }, false)? else { bail!("unexpected reply") };
    let rwd = oprf::finalize(&b, account, password, &evaluated)?;
    let p = crate::crypto::argon2::Params { t_cost, m_kib, lanes: 1 };
    let seed: [u8; 32] = oprf::open_envelope(account, &rwd, &p, &envelope)?.try_into().map_err(|_| err!("bad envelope"))?;
    let id = Identity::from_seed(account, &seed);
    identity::save(&id)?;
    Ok(id)
}

pub fn recover(server: &str, account: &str, seed_hex: &str, password: &[u8]) -> Result<Identity> {
    let (pk, _) = server_key(server)?;
    let ep = Endpoint { server: server.into(), relay: None, server_pub: pk };
    let seed = crate::words::decode(seed_hex)?;
    let id = Identity::from_seed(account, &seed);
    let (b, blinded) = oprf::blind(account, password);
    let sig = id.sign(&[b"ehiko recover".as_slice(), account.as_bytes(), &blinded].concat());
    let Resp::Evaluated { evaluated } = ep.call(&Req::RecoverStart { account: account.into(), blinded, sig }, false)? else { bail!("unexpected reply") };
    let rwd = oprf::finalize(&b, account, password, &evaluated)?;
    let p = oprf::params();
    let envelope = oprf::seal_envelope(account, &rwd, &p, &seed);
    let sig = id.sign(&[b"ehiko recover finish".as_slice(), account.as_bytes(), &envelope].concat());
    ep.call(&Req::RecoverFinish { account: account.into(), envelope, m_kib: p.m_kib, t_cost: p.t_cost, sig }, false)?;
    identity::save(&id)?;
    Ok(id)
}

fn wait_for(ep: &Endpoint, pred: impl Fn(&OrgState) -> bool) -> Result<OrgState> {
    let start = Instant::now();
    loop {
        let (blocks, _) = fetch_all(ep, 0, &[0u8; 32], None)?;
        let mut org = OrgState::default();
        for b in &blocks {
            org.apply(b);
        }
        if pred(&org) {
            return Ok(org);
        }
        if start.elapsed() > Duration::from_secs(60) {
            bail!("timed out waiting for the server to seal a block");
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn chain_dir(r: &Repo) -> PathBuf {
    r.dot.join("chain")
}

pub fn stored_height(r: &Repo) -> u64 {
    let dir = chain_dir(r);
    let has = |h: u64| dir.join(format!("{h:012}")).exists();
    if !has(1) {
        return 0;
    }
    let mut lo = 1u64;
    let mut hi = 2u64;
    while has(hi) {
        lo = hi;
        hi *= 2;
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if has(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

pub fn load_block(r: &Repo, h: u64) -> Result<Block> {
    Block::decode(&fs::read(chain_dir(r).join(format!("{h:012}")))?)
}

fn store_block(r: &Repo, b: &Block) -> Result<()> {
    fs::create_dir_all(chain_dir(r))?;
    fs::write(chain_dir(r).join(format!("{:012}", b.height)), b.encode())?;
    if b.entries.iter().any(|e| crate::chain::is_withheld(e)) {
        let marker = chain_dir(r).join("withheld");
        let first = fs::read_to_string(&marker).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(u64::MAX);
        if b.height < first {
            fs::write(&marker, b.height.to_string())?;
        }
    }
    Ok(())
}

fn refresh_withheld(r: &Repo, ep: &Endpoint) -> Result<bool> {
    let marker = chain_dir(r).join("withheld");
    let Some(first) = fs::read_to_string(&marker).ok().and_then(|s| s.trim().parse::<u64>().ok()) else { return Ok(false) };
    let Resp::Blocks(bs) = ep.call(&Req::Blocks { from: first, max: 1 }, false)? else { return Ok(false) };
    let Some(raw) = bs.first() else { return Ok(false) };
    if Block::decode(raw)?.entries.iter().any(|e| crate::chain::is_withheld(e)) {
        return Ok(false);
    }
    let dir = chain_dir(r);
    let mut h = first;
    while dir.join(format!("{h:012}")).exists() {
        fs::remove_file(dir.join(format!("{h:012}")))?;
        h += 1;
    }
    let _ = fs::remove_file(&marker);
    let _ = fs::remove_file(r.dot.join("checkpoint"));
    Ok(true)
}

fn fetch_all(ep: &Endpoint, mut from: u64, prev: &Hash, host: Option<[u8; 32]>) -> Result<(Vec<Block>, [u8; 32])> {
    let mut out = Vec::new();
    let mut last = *prev;
    let mut host = host.or(Some(ep.server_pub));
    loop {
        let Resp::Blocks(bs) = ep.call(&Req::Blocks { from: from + 1, max: 500 }, true)? else { bail!("unexpected reply") };
        if bs.is_empty() {
            return Ok((out, host.unwrap_or(ep.server_pub)));
        }
        for raw in bs {
            let b = Block::decode(&raw)?;
            if b.height != from + 1 {
                bail!("server sent block {} where {} was expected", b.height, from + 1);
            }
            if b.prev != last {
                bail!("FORK DETECTED: block {} does not extend the history this client already holds", b.height);
            }
            let signed = host.is_some_and(|k| b.verify_sig(&k)) || !matches!(b.cert, Cert::None);
            if !signed {
                match OrgState::host_candidates(&b).into_iter().find(|k| b.verify_sig(k)) {
                    Some(k) => host = Some(k),
                    None => bail!("block {} isn't signed by the team's host", b.height),
                }
            }
            last = b.hash();
            from = b.height;
            out.push(b);
        }
    }
}

fn host_down_path(r: &Repo) -> PathBuf {
    r.dot.join("host-down-since")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn maybe_failover(r: &mut Repo, rem: &Remote) -> Result<Option<String>> {
    let Some(since) = fs::read_to_string(host_down_path(r)).ok().and_then(|s| s.trim().parse::<u64>().ok()) else { return Ok(None) };
    let v = replay(r)?;
    if v.org.hostless() || v.org.backup_hosts.is_empty() || now_secs().saturating_sub(since) < v.org.backup_after_secs as u64 {
        return Ok(None);
    }
    let me = r.id.point();
    if !v.org.gov_ring().iter().any(|p| p.eq(&me)) {
        return Ok(None);
    }
    let voted = fs::read_to_string(r.dot.join("backup-vote")).unwrap_or_default();
    for (key, addr) in &v.org.backup_hosts {
        if *key == v.org.host || voted.trim() == hex(key) {
            continue;
        }
        match hello(addr) {
            Ok((k, _)) if k == *key => {}
            _ => continue,
        }
        let cand = Remote { server: addr.clone(), relay: None, server_pub: *key, candidate: None };
        let e = gov_entry(r, &v, GovOp::MoveHost { pubkey: *key, address: addr.clone() })?;
        if submit_raw(&cand.endpoint(), e).is_err() {
            continue;
        }
        fs::write(r.dot.join("backup-vote"), hex(key))?;
        let mut moved = rem.clone();
        moved.candidate = Some(crate::server::invite_line(addr, key));
        save_remote(r, &moved)?;
        return Ok(Some(addr.clone()));
    }
    Ok(None)
}

pub fn fetch(r: &mut Repo, rem: &Remote) -> Result<usize> {
    let first = fetch_from(r, rem);
    match &first {
        Ok(_) => {
            let _ = fs::remove_file(host_down_path(r));
        }
        Err(e) if unreachable(e) && !host_down_path(r).exists() => {
            let _ = fs::write(host_down_path(r), now_secs().to_string());
        }
        _ => {}
    }
    let e = match first {
        Ok(n) => return Ok(n),
        Err(e) => e,
    };
    if let Some(c) = rem.candidate.clone() {
        if let Ok((addr, prefix)) = parse_invite(&c) {
            if let Ok((k, _)) = hello(&addr) {
                if hex(&k).starts_with(&prefix) {
                    if let Ok(n) = fetch_from(r, &Remote { server: addr, relay: None, server_pub: k, candidate: None }) {
                        return Ok(n);
                    }
                }
            }
        }
    }
    if !unreachable(&e) || stored_height(r) == 0 {
        return Err(e);
    }
    if let Ok(v) = replay(r) {
        note_validators(&v.org);
    }
    if FALLBACK.lock().unwrap().is_empty() {
        return Err(e);
    }
    if let Some(addrs) = host_via_peers(rem) {
        if addrs != rem.server {
            let moved = Remote { server: addrs, ..rem.clone() };
            if let Ok(n) = fetch_from(r, &moved) {
                save_remote(r, &moved)?;
                return Ok(n);
            }
        }
    }
    let peers = FALLBACK.lock().unwrap().clone();
    for (a, k) in peers {
        if let Ok(n) = fetch_from(r, &Remote { server: a, relay: None, server_pub: k, candidate: None }) {
            return Ok(n);
        }
    }
    Err(e)
}

fn fetch_from(r: &mut Repo, rem: &Remote) -> Result<usize> {
    let h = stored_height(r);
    let prev = if h == 0 { [0u8; 32] } else { load_block(r, h)?.hash() };
    let host = if h == 0 { None } else { Some(replay(r)?.org.host) };
    let ep = rem.endpoint();
    let (blocks, last_host) = fetch_all(&ep, h, &prev, host)?;
    if h == 0 && !trusted_source(&blocks, &last_host, &ep.server_pub) {
        bail!("this server's history doesn't lead to the host key you were given — check the invite");
    }
    for b in &blocks {
        store_block(r, b)?;
    }
    Ok(blocks.len())
}

#[derive(Clone, Debug)]
pub struct Proposal {
    pub version: Id,
    pub height: u64,
    pub groups: Vec<String>,
    pub entry: Hash,
}

#[derive(Clone, Debug)]
pub struct Approval {
    pub tag: [u8; 32],
    pub changes: BTreeSet<Id>,
}

#[derive(Clone, Debug)]
pub struct CommentRec {
    pub height: u64,
    pub entry: Hash,
    pub thread: Id,
    pub pseudonym: [u8; 32],
    pub text: String,
    pub at: Option<(Id, String, u32)>,
    pub resolved: bool,
}

#[derive(Clone, Debug)]
pub struct UnmaskRec {
    pub id: Hash,
    pub target: Hash,
    pub reason: String,
    pub requester: String,
    pub height: u64,
    pub approvals: Vec<String>,
    pub result: Option<String>,
}

#[derive(Clone)]
pub struct AnonRec {
    pub height: u64,
    pub kind: &'static str,
    pub audit_round: u64,
    pub audit: (Point, Point),
}


#[derive(Clone, Debug, Default, PartialEq)]
pub struct IssueComment {
    pub height: u64,
    pub author: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Issue {
    pub id: [u8; 16],
    pub n: u32,
    pub height: u64,
    pub title: String,
    pub body: String,
    pub author: Option<String>,
    pub open: bool,
    pub labels: BTreeSet<String>,
    pub assignees: BTreeSet<String>,
    pub links: Vec<Id>,
    pub comments: Vec<IssueComment>,
    pub log: Vec<(u64, String)>,
}

fn messages_since(r: &Repo, tip: Id, stop: Option<Id>) -> String {
    let mut out = String::new();
    let mut stack = vec![tip];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if Some(id) == stop || !seen.insert(id) || seen.len() > 200 {
            continue;
        }
        let Ok(v) = r.version(&id) else { continue };
        out.push_str(&v.title);
        out.push('\n');
        out.push_str(&v.description);
        out.push('\n');
        stack.extend(v.parents.iter().copied());
    }
    out
}

pub fn closing_refs(text: &str) -> Vec<u32> {
    let low = text.to_lowercase();
    let mut out = Vec::new();
    for word in ["closes", "close", "closed", "fixes", "fix", "fixed", "resolves", "resolve", "resolved"] {
        let mut rest = low.as_str();
        while let Some(i) = rest.find(word) {
            let before = rest[..i].chars().last();
            rest = &rest[i + word.len()..];
            if before.is_some_and(|c| c.is_alphanumeric()) {
                continue;
            }
            let t = rest.trim_start_matches([' ', ':']);
            if let Some(num) = t.strip_prefix('#') {
                let digits: String = num.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = digits.parse::<u32>() {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckRec {
    pub tag: [u8; 32],
    pub ok: bool,
    pub summary: String,
    pub height: u64,
}

pub fn check_counts(v: &View, version: &Id) -> Vec<(String, usize, usize, String)> {
    v.checks
        .iter()
        .filter(|((ver, _), _)| ver == version)
        .map(|((_, name), list)| {
            let pass = list.iter().filter(|c| c.ok).count();
            let last = list.iter().max_by_key(|c| c.height).map(|c| c.summary.clone()).unwrap_or_default();
            (name.clone(), pass, list.len() - pass, last)
        })
        .collect()
}

#[derive(Default)]
pub struct View {
    pub org: OrgState,
    pub height: u64,
    pub main: Option<Id>,
    pub branches: BTreeMap<String, Id>,
    pub pending: Vec<Proposal>,
    pub merged: Vec<(u64, Id)>,
    pub rejected: Vec<(Id, String)>,
    pub approvals: HashMap<(Id, String), Vec<Approval>>,
    pub authors: HashMap<Id, [u8; 32]>,
    pub comments: Vec<CommentRec>,
    pub likes: HashMap<Id, BTreeSet<[u8; 32]>>,
    pub known_versions: HashSet<Id>,
    pub known_objects: HashSet<Id>,
    pub anon: HashMap<Hash, AnonRec>,
    pub unmasks: Vec<UnmaskRec>,
    pub partials: HashMap<Hash, BTreeMap<u32, Point>>,
    pub needs_advance: bool,
    pub accounts_ever: HashMap<[u8; 32], String>,
    pub events: Vec<(u64, String)>,
    pub invalid: Vec<(u64, String)>,
    pub token_key: [u8; 32],
    pub issues: Vec<Issue>,
    pub checks: BTreeMap<(Id, String), Vec<CheckRec>>,
}

fn take_action(r: &mut Repo, v: &mut View, pre: &OrgState, h: u64, eid: Hash, epoch: u64, action: &Action) {
    if let Err(err) = action.verify(pre, epoch) {
        v.invalid.push((h, format!("action {} rejected: {err}", &hex(&eid)[..8])));
        return;
    }
    if let Err(err) = apply_action(r, v, h, eid, action) {
        v.invalid.push((h, format!("action {} rejected: {err}", &hex(&eid)[..8])));
    }
}

fn is_ancestor(r: &Repo, a: &Id, b: &Id) -> bool {
    r.is_ancestor(a, b).unwrap_or(false)
}

fn new_changes(r: &Repo, v: &Id, base: Option<&Id>) -> Result<BTreeSet<Id>> {
    let base_anc = match base {
        Some(b) => r.ancestors(b)?,
        None => HashSet::new(),
    };
    let mut out = BTreeSet::new();
    for x in r.ancestors(v)? {
        if !base_anc.contains(&x) {
            out.insert(r.version(&x)?.change);
        }
    }
    Ok(out)
}

pub fn policy_at(r: &Repo, main: Option<&Id>) -> Result<Option<Policy>> {
    let Some(m) = main else { return Ok(None) };
    let flat = r.tree_flat(Some(m))?;
    match flat.get(policy::FILE) {
        Some((_, id)) => Ok(Some(Policy::parse(&String::from_utf8_lossy(&r.store.read_file(id)?.1))?)),
        None => Ok(Some(Policy::default())),
    }
}

pub struct Evaluation {
    pub requirements: policy::Requirements,
    pub counts: BTreeMap<String, usize>,
    pub missing_write: Vec<String>,
    pub stale: bool,
    pub founding: bool,
}

impl View {
    pub fn evaluate(&self, r: &Repo, p: &Proposal) -> Result<Evaluation> {
        let stale = match &self.main {
            Some(m) => !is_ancestor(r, m, &p.version) || *m == p.version,
            None => false,
        };
        let Some(pol) = policy_at(r, self.main.as_ref())? else {
            return Ok(Evaluation { requirements: Default::default(), counts: BTreeMap::new(), missing_write: vec![], stale, founding: true });
        };
        let touched = flat_changes(&r.tree_flat(self.main.as_ref())?, &r.tree_flat(Some(&p.version))?);
        let paths: Vec<String> = touched.added.into_iter().chain(touched.changed).chain(touched.removed).collect();
        let req = pol.requirements(&paths);
        let missing_write = req.write_groups.iter().filter(|g| !p.groups.contains(g) && !(g.as_str() == EVERYONE && p.groups.is_empty())).cloned().collect();
        let nc = new_changes(r, &p.version, self.main.as_ref())?;
        let mut counts = BTreeMap::new();
        for g in req.approvals.keys() {
            let n = self.approvals.get(&(p.version, g.clone())).map(|v| v.iter().filter(|a| a.changes.is_superset(&nc)).count()).unwrap_or(0);
            counts.insert(g.clone(), n);
        }
        Ok(Evaluation { requirements: req, counts, missing_write, stale, founding: false })
    }

    fn try_advance(&mut self, r: &Repo, height: u64) {
        loop {
            let mut advanced = false;
            let mut drop_idx = Vec::new();
            for (i, p) in self.pending.iter().enumerate() {
                let Ok(ev) = self.evaluate(r, p) else { continue };
                if ev.stale {
                    if self.main.as_ref().map(|m| is_ancestor(r, &p.version, m)).unwrap_or(false) {
                        drop_idx.push(i);
                    }
                    continue;
                }
                if !ev.missing_write.is_empty() {
                    self.rejected.push((p.version, format!("sender isn't in required write group(s): {}", ev.missing_write.join(", "))));
                    drop_idx.push(i);
                    continue;
                }
                let ok = ev.founding || ev.requirements.approvals.iter().all(|(g, need)| ev.counts.get(g).copied().unwrap_or(0) >= *need as usize);
                if ok {
                    let old_main = self.main;
                    self.main = Some(p.version);
                    self.merged.push((height, p.version));
                    let title = r.version(&p.version).map(|v| v.title).unwrap_or_default();
                    for n in closing_refs(&messages_since(r, p.version, old_main)) {
                        if let Some(is) = self.issues.iter_mut().find(|i| i.n == n) {
                            if !is.links.contains(&p.version) {
                                is.links.push(p.version);
                            }
                            if is.open {
                                is.open = false;
                                is.log.push((height, format!("closed when \"{title}\" reached main")));
                                self.events.push((height, format!("issue #{n} closed by \"{title}\"")));
                            }
                        }
                    }
                    self.events.push((height, format!("main → {} \"{}\"{}", vshort(&p.version), title, if ev.founding { " (founding import)" } else { "" })));
                    drop_idx.push(i);
                    advanced = true;
                    break;
                }
            }
            for i in drop_idx.into_iter().rev() {
                self.pending.remove(i);
            }
            if !advanced {
                break;
            }
        }
    }

    pub fn proposal(&self, version: &Id) -> Option<&Proposal> {
        self.pending.iter().find(|p| p.version == *version)
    }

    pub fn pseudonym(&self, thread: &Id, tag: &[u8; 32]) -> String {
        let mut order: Vec<[u8; 32]> = Vec::new();
        for c in self.comments.iter().filter(|c| c.thread == *thread) {
            if !order.contains(&c.pseudonym) {
                order.push(c.pseudonym);
            }
        }
        let n = order.iter().position(|t| t == tag).map(|i| i + 1).unwrap_or(0);
        format!("anon #{n} ({})", &hex(tag)[..4])
    }
}

fn load_checkpoint(r: &Repo, top: u64) -> Option<crate::checkpoint::Checkpoint> {
    let b = r.read_local_opt("checkpoint").ok()??;
    let c = crate::checkpoint::decode(&b).ok()?;
    if c.height > top || load_block(r, c.height).ok()?.hash() != c.block_hash {
        return None;
    }
    Some(c)
}

pub fn replay(r: &mut Repo) -> Result<View> {
    replay_with(r, true)
}

pub fn replay_from_scratch(r: &mut Repo) -> Result<View> {
    replay_with(r, false)
}

fn replay_with(r: &mut Repo, use_checkpoint: bool) -> Result<View> {
    r.store.begin_batch();
    let v = replay_inner(r, use_checkpoint);
    r.store.finish_batch()?;
    v
}

fn replay_inner(r: &mut Repo, use_checkpoint: bool) -> Result<View> {
    let top = stored_height(r);
    let resumed = if use_checkpoint { load_checkpoint(r, top) } else { None };
    let (mut v, start) = match resumed {
        Some(c) => (c.view, c.height),
        None => (View::default(), 0),
    };
    let _ = std::fs::remove_file(r.dot.join("vcache"));
    for h in start + 1..=top {
        let b = load_block(r, h)?;
        if !v.org.block_ok(&b) {
            let dir = chain_dir(r);
            let mut k = h;
            while dir.join(format!("{k:012}")).exists() {
                let _ = fs::remove_file(dir.join(format!("{k:012}")));
                k += 1;
            }
            bail!("block {h} isn't signed by the team's host or agreed by enough validators — it was discarded; run `ehiko update` again");
        }
        v.token_key = b.token_key;
        if b.entries.is_empty() {
            v.org.height = h;
            v.org.last_hash = b.hash();
            v.height = h;
            continue;
        }
        let pre = v.org.clone();
        let mut valid = Vec::new();
        let mut decoded = Vec::new();
        for raw in &b.entries {
            if crate::chain::is_withheld(raw) {
                continue;
            }
            let eid = entry_id(raw);
            let Ok(e) = Entry::decode(raw) else {
                v.invalid.push((h, "undecodable entry".into()));
                continue;
            };
            if let Err(err) = pre.check(&e, h) {
                v.invalid.push((h, format!("entry {} rejected: {err}", &hex(&eid)[..8])));
                continue;
            }
            if let Entry::Register { account, pubkey } | Entry::Genesis { account, pubkey, .. } | Entry::Join { account, pubkey, .. } = &e {
                v.accounts_ever.insert(*pubkey, account.clone());
            }
            valid.push(e.clone());
            decoded.push((eid, e));
        }
        for (eid, e) in decoded {
            let anon = match &e {
                Entry::Anon(a) => Some((a.epoch, a.payload.clone())),
                Entry::AnonRing(a) => Some((a.epoch, a.payload.clone())),
                _ => None,
            };
            match e {
                Entry::Anon(_) | Entry::AnonRing(_) => {
                    let (a_epoch, a_payload) = anon.unwrap();
                    let action = match Action::decode(&a_payload) {
                        Ok(x) => x,
                        Err(_) => continue,
                    };
                    take_action(r, &mut v, &pre, h, eid, a_epoch, &action);
                }
                Entry::Genesis { account, .. } => v.events.push((h, format!("{account} founded the organisation"))),
                Entry::Register { account, .. } => v.events.push((h, format!("{account} registered and is waiting to be added"))),
                Entry::Join { account, .. } => v.events.push((h, format!("{account} asked to join and is waiting to be added"))),
                Entry::Gov(g) => v.events.push((h, format!("vote: {}", g.op.describe()))),
                Entry::Signed(s) => apply_signed(&mut v, &pre, h, eid, &s),
                Entry::Delegate(dl) => v.events.push((h, format!("a vote was delegated to {}", dl.to))),
            }
        }
        let before_epoch = v.org.epoch;
        v.org.apply_entries(h, b.hash(), valid);
        if v.org.epoch != before_epoch {
            for (hh, op) in v.org.applied_ops.iter().filter(|(hh, _)| *hh == h) {
                v.events.push((*hh, format!("applied: {}", op.describe())));
            }
        }
        for (a, m) in &v.org.members {
            v.accounts_ever.insert(m.pubkey, a.clone());
        }
        if v.needs_advance {
            v.try_advance(r, h);
            v.needs_advance = false;
        }
        v.height = h;
    }
    r.store.finish_batch()?;
    if top > start || !use_checkpoint {
        if let Ok(b) = load_block(r, top) {
            let c = crate::checkpoint::Checkpoint { height: top, block_hash: b.hash(), view: v };
            r.write_local("checkpoint", &crate::checkpoint::encode(&c))?;
            v = c.view;
        }
    }
    r.save_versions()?;
    note_validators(&v.org);
    Ok(v)
}

fn new_versions(r: &Repo, start: &Id, known: &HashSet<Id>) -> Result<Vec<Id>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![*start];
    while let Some(x) = stack.pop() {
        if known.contains(&x) || !seen.insert(x) {
            continue;
        }
        stack.extend(r.version(&x)?.parents);
        out.push(x);
    }
    Ok(out)
}

fn apply_action(r: &mut Repo, v: &mut View, h: u64, eid: Hash, a: &Action) -> Result<()> {
    let proof = a.proof.as_ref();
    let kind = match &a.body {
        Body::Send { .. } => "send",
        Body::Approve { .. } => "approve",
        Body::Comment { .. } | Body::LineComment { .. } => "comment",
        Body::Resolve { .. } => "resolve",
        Body::Check { .. } => "check",
        Body::Like { .. } => "like",
        Body::Issue { .. } => "issue",
    };
    let p = proof.ok_or_else(|| err!("missing proof"))?;
    if let Some(audit) = p.audit {
        v.anon.insert(eid, AnonRec { height: h, kind, audit_round: a.audit_round, audit });
    }
    match &a.body {
        Body::Send { branch, version, objects, changes, groups } => {
            for (id, blob) in objects {
                r.store.put_blob(id, blob)?;
            }
            r.version(version)?;
            let fresh = new_versions(r, version, &v.known_versions)?;
            let mut introduced = BTreeSet::new();
            for x in &fresh {
                introduced.insert(r.version(x)?.change);
            }
            for c in &introduced {
                if !changes.contains(c) && !v.authors.contains_key(c) {
                    bail!("send introduces change {} without an author tag", cshort(c));
                }
            }
            for (i, c) in changes.iter().enumerate() {
                let tag = p.tag_id(i);
                if let Some(t) = v.authors.get(c) {
                    if *t != tag {
                        bail!("change {} belongs to another author", cshort(c));
                    }
                }
            }
            for (i, c) in changes.iter().enumerate() {
                v.authors.entry(*c).or_insert(p.tag_id(i));
            }
            for (id, _) in objects {
                v.known_objects.insert(*id);
            }
            for x in fresh {
                v.known_versions.insert(x);
                r.state.versions.insert(x);
            }
            let title = r.version(version)?.title;
            if branch == "main" {
                v.needs_advance = true;
                let change = r.version(version)?.change;
                let main = v.main;
                v.pending.retain(|q| {
                    let superseded = main.is_some_and(|m| !is_ancestor(r, &m, &q.version)) && r.version(&q.version).is_ok_and(|x| x.change == change);
                    q.version != *version && !superseded
                });
                v.pending.push(Proposal { version: *version, height: h, groups: groups.clone(), entry: eid });
                v.events.push((h, format!("proposal for main: {} \"{title}\"", vshort(version))));
            } else {
                v.branches.insert(branch.clone(), *version);
                v.events.push((h, format!("server/{branch} → {} \"{title}\"", vshort(version))));
            }
        }
        Body::Approve { version, group, changes } => {
            let vote = p.tag_id(0);
            for (i, c) in changes.iter().enumerate() {
                if v.authors.get(c) == Some(&p.tag_id(i + 1)) {
                    bail!("an author tried to approve their own change");
                }
            }
            let list = v.approvals.entry((*version, group.clone())).or_default();
            if list.iter().any(|x| x.tag == vote) {
                bail!("duplicate approval (same member, same group)");
            }
            list.push(Approval { tag: vote, changes: changes.iter().copied().collect() });
            v.needs_advance = true;
            v.events.push((h, format!("approval for {} from a member of {group}", vshort(version))));
        }
        Body::Comment { thread, text } => {
            v.comments.push(CommentRec { height: h, entry: eid, thread: *thread, pseudonym: p.tag_id(0), text: text.clone(), at: None, resolved: false });
            v.events.push((h, format!("comment on {}", cshort(thread))));
        }
        Body::LineComment { thread, version, path, line, text } => {
            if text.trim().is_empty() || text.len() > 64 * 1024 || path.is_empty() || path.len() > 4096 || path.starts_with('/') || path.split('/').any(|x| x == "..") || *line == 0 {
                bail!("a line comment needs text, a file inside the project and a line number");
            }
            v.comments.push(CommentRec { height: h, entry: eid, thread: *thread, pseudonym: p.tag_id(0), text: text.clone(), at: Some((*version, path.clone(), *line)), resolved: false });
            v.events.push((h, format!("comment on {} at {path}:{line}", cshort(thread))));
        }
        Body::Check { version, name, ok, summary } => {
            if !label_ok(name) || summary.len() > 8 * 1024 {
                bail!("a check has a short name and a summary under 8 KB");
            }
            let list = v.checks.entry((*version, name.clone())).or_default();
            let tag = p.tag_id(0);
            if list.iter().any(|c| c.tag == tag) {
                bail!("this member already reported {name} for this version");
            }
            list.push(CheckRec { tag, ok: *ok, summary: summary.clone(), height: h });
            v.events.push((h, format!("check {name} {} for {}", if *ok { "passed" } else { "failed" }, vshort(version))));
        }
        Body::Resolve { thread, comment, reopen } => {
            let c = v.comments.iter_mut().find(|c| c.entry == *comment && c.thread == *thread).ok_or_else(|| err!("no such comment in this thread"))?;
            if c.resolved != *reopen {
                bail!("that comment is already {}", if *reopen { "open" } else { "resolved" });
            }
            c.resolved = !reopen;
            v.events.push((h, format!("comment [c:{}] {}", &hex(comment)[..8], if *reopen { "reopened" } else { "resolved" })));
        }
        Body::Like { target } => {
            if !v.likes.entry(*target).or_default().insert(p.tag_id(0)) {
                bail!("duplicate like");
            }
        }
        Body::Issue { nonce, issue, op, text, extra, by } => apply_issue(v, h, nonce, issue, *op, text, extra, by)?,
    }
    Ok(())
}

fn label_ok(l: &str) -> bool {
    !l.is_empty() && l.len() <= 30 && l.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
}

fn list_of(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

#[allow(clippy::too_many_arguments)]
fn apply_issue(v: &mut View, h: u64, nonce: &[u8; 16], issue: &[u8; 16], op: u8, text: &str, extra: &str, by: &Option<(String, [u8; 32], [u8; 64])>) -> Result<()> {
    use crate::actions::issue_op::*;
    let author = match by {
        Some((a, k, s)) => {
            let known = v.org.members.get(a).is_some_and(|m| m.pubkey == *k);
            if !known || !crate::crypto::ed25519::verify(k, &crate::actions::issue_message(nonce, issue, op, text, extra), s) {
                bail!("the name on this issue update doesn't match its signature");
            }
            Some(a.clone())
        }
        None => None,
    };
    let who = author.clone().unwrap_or_else(|| "someone".into());
    if text.len() > 64 * 1024 || extra.len() > 64 * 1024 {
        bail!("issue text too long");
    }
    if op == OPEN {
        if v.issues.iter().any(|i| i.id == *issue) {
            bail!("duplicate issue");
        }
        let title = text.trim();
        if title.is_empty() || title.chars().count() > 200 {
            bail!("an issue title is 1 to 200 characters");
        }
        let n = v.issues.len() as u32 + 1;
        v.issues.push(Issue { id: *issue, n, height: h, title: title.to_string(), body: extra.to_string(), author, open: true, log: vec![(h, format!("{who} opened it"))], ..Default::default() });
        v.events.push((h, format!("issue #{n} opened: {title}")));
        return Ok(());
    }
    let members: Vec<String> = v.org.members.keys().cloned().collect();
    let is = v.issues.iter_mut().find(|i| i.id == *issue).ok_or_else(|| err!("unknown issue"))?;
    let n = is.n;
    match op {
        COMMENT => {
            if text.trim().is_empty() {
                bail!("empty comment");
            }
            is.comments.push(IssueComment { height: h, author, text: text.to_string() });
        }
        CLOSE | REOPEN => {
            let open = op == REOPEN;
            if is.open == open {
                bail!("issue #{n} is already {}", if open { "open" } else { "closed" });
            }
            is.open = open;
            is.log.push((h, format!("{who} {} it", if open { "reopened" } else { "closed" })));
            v.events.push((h, format!("issue #{n} {}", if open { "reopened" } else { "closed" })));
        }
        LABEL | UNLABEL => {
            let ls = list_of(extra);
            if ls.is_empty() || ls.iter().any(|l| !label_ok(l)) {
                bail!("labels use letters, digits, spaces, - _ and .");
            }
            if op == LABEL && is.labels.iter().chain(ls.iter()).collect::<BTreeSet<_>>().len() > 20 {
                bail!("an issue has at most 20 labels");
            }
            for l in &ls {
                if op == LABEL {
                    is.labels.insert(l.clone());
                } else {
                    is.labels.remove(l);
                }
            }
            is.log.push((h, format!("{who} {} {}", if op == LABEL { "labeled it" } else { "removed the label" }, ls.join(", "))));
        }
        ASSIGN | UNASSIGN => {
            let ns = list_of(extra);
            if ns.is_empty() {
                bail!("no names");
            }
            if op == ASSIGN {
                if let Some(x) = ns.iter().find(|x| !members.contains(x)) {
                    bail!("{x} isn't a member");
                }
            }
            for x in &ns {
                if op == ASSIGN {
                    is.assignees.insert(x.clone());
                } else {
                    is.assignees.remove(x);
                }
            }
            is.log.push((h, format!("{who} {} {}", if op == ASSIGN { "assigned" } else { "unassigned" }, ns.join(", "))));
        }
        LINK => {
            let id = unhex32(extra).ok_or_else(|| err!("bad version id"))?;
            if !is.links.contains(&id) {
                is.links.push(id);
            }
            is.log.push((h, format!("{who} linked proposal {}", vshort(&id))));
        }
        EDIT => {
            let title = text.trim();
            if title.is_empty() || title.chars().count() > 200 {
                bail!("an issue title is 1 to 200 characters");
            }
            is.title = title.to_string();
            is.body = extra.to_string();
            is.log.push((h, format!("{who} edited it")));
        }
        _ => bail!("unknown issue change"),
    }
    Ok(())
}

fn apply_signed(v: &mut View, pre: &OrgState, h: u64, eid: Hash, s: &SignedEntry) {
    let who = pre.account_of(&s.signer).unwrap_or("?").to_string();
    match &s.body {
        SignedBody::DkgDeal { round, .. } => v.events.push((h, format!("auditor {who} joined key setup for audit round {round}"))),
        SignedBody::ValidatorAddress { address, .. } => v.events.push((h, format!("{who} runs a validator at {address}"))),
        SignedBody::KemKey { .. } => {
            let name = pre.pending.iter().find(|(_, k)| **k == s.signer).map(|(a, _)| a.clone()).unwrap_or(who);
            v.events.push((h, format!("{name} published a quantum-resistant key")));
        }
        SignedBody::UnmaskRequest { details } => {
            let opened = {
                let mut d = Dec::new(details);
                d.arr32().ok().zip(d.str().ok())
            };
            let Some((target, reason)) = opened else {
                v.invalid.push((h, format!("auditor {who} posted an unreadable unmask request")));
                return;
            };
            v.unmasks.push(UnmaskRec { id: eid, target, reason: reason.clone(), requester: who.clone(), height: h, approvals: vec![], result: None });
            v.events.push((h, format!("UNMASK REQUESTED by auditor {who} for entry {}: {reason}", &hex(&target)[..8])));
        }
        SignedBody::PartialDecrypt { request, index, d, proof } => {
            let Some(u) = v.unmasks.iter_mut().find(|u| u.id == *request) else { return };
            let Some(t) = v.anon.get(&u.target) else { return };
            let Some(round) = pre.round(t.audit_round) else { return };
            let deals: Vec<Vec<Point>> = round.deals.values().cloned().collect();
            let vshare = threshold::verification_share(&deals, *index);
            if !threshold::verify_partial(request, &vshare, &t.audit.0, d, proof) {
                v.invalid.push((h, format!("auditor {who} posted an invalid partial decryption")));
                return;
            }
            let parts = v.partials.entry(*request).or_default();
            parts.insert(*index, *d);
            if !u.approvals.contains(&who) {
                u.approvals.push(who.clone());
            }
            v.events.push((h, format!("auditor {who} approved unmask {}", &hex(request)[..8])));
            if parts.len() >= round.threshold as usize && u.result.is_none() {
                let list: Vec<(u32, Point)> = parts.iter().map(|(i, p)| (*i, *p)).collect();
                if let Ok(ac) = threshold::combine(&list[..round.threshold as usize]) {
                    let pk = t.audit.1.sub(&ac).compress();
                    let name = v.accounts_ever.get(&pk).cloned().unwrap_or_else(|| format!("unknown key {}", &hex(&pk)[..8]));
                    u.result = Some(name.clone());
                    v.events.push((h, format!("UNMASKED: the {} in entry {} was written by {name}", t.kind, &hex(&u.target)[..8])));
                }
            }
        }
    }
}

pub fn remote_branch(r: &Repo, name: &str) -> Result<Option<Id>> {
    if load_remote(r)?.is_none() {
        return Ok(None);
    }
    let mut r2 = Repo::open(&r.root, identity::load()?)?;
    let v = replay(&mut r2)?;
    Ok(if name == "main" { v.main } else { v.branches.get(name).copied() })
}

pub enum Submitted {
    Included(u64),
    Queued,
}

static VALIDATOR_EPS: std::sync::Mutex<Vec<Endpoint>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    static CONFIRM_VIA: std::cell::RefCell<Option<Endpoint>> = const { std::cell::RefCell::new(None) };
}

static HOSTED_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn note_validators(org: &OrgState) {
    HOSTED_ONLY.store(!org.in_consensus() && org.validators.is_empty() && !org.hostless(), std::sync::atomic::Ordering::SeqCst);
    let eps: Vec<Endpoint> = if org.in_consensus() {
        org.validators.values().map(|(addr, key)| Endpoint { server: addr.clone(), relay: None, server_pub: *key }).collect()
    } else {
        Vec::new()
    };
    let mut fb = FALLBACK.lock().unwrap();
    for e in &eps {
        if !fb.iter().any(|(a, k)| *a == e.server && *k == e.server_pub) {
            fb.push((e.server.clone(), e.server_pub));
        }
    }
    *VALIDATOR_EPS.lock().unwrap() = eps;
}

fn submit_to_validators(entry: &[u8]) -> Option<(u64, Endpoint)> {
    let eps = VALIDATOR_EPS.lock().unwrap().clone();
    if eps.is_empty() {
        return None;
    }
    let handles: Vec<_> = eps
        .into_iter()
        .map(|ep| {
            let e = entry.to_vec();
            std::thread::spawn(move || match ep.call(&Req::Submit { entry: e }, false) {
                Ok(Resp::Accepted { height }) => Some((height, ep)),
                _ => None,
            })
        })
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok().flatten()).next()
}

fn hand_to_teammate(entry: &[u8]) -> bool {
    let validators: Vec<[u8; 32]> = VALIDATOR_EPS.lock().unwrap().iter().map(|e| e.server_pub).collect();
    if validators.is_empty() && !HOSTED_ONLY.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let peers: Vec<(String, [u8; 32])> = FALLBACK.lock().unwrap().iter().filter(|(_, k)| !validators.contains(k)).cloned().collect();
    let mut order: Vec<usize> = (0..peers.len()).collect();
    crate::crypto::rng::shuffle(&mut order);
    for i in order {
        let (a, k) = &peers[i];
        if crate::mesh::hand_over(a, k, entry).is_ok() {
            return true;
        }
    }
    false
}

fn appears(ep: &Endpoint, mut from: u64, entry: &[u8], wait: Duration) -> Option<u64> {
    let start = Instant::now();
    while start.elapsed() < wait {
        if let Ok(Resp::Blocks(bs)) = ep.call(&Req::Blocks { from, max: 50 }, true) {
            for raw in &bs {
                let b = Block::decode(raw).ok()?;
                if b.entries.iter().any(|e| e == entry) {
                    return Some(b.height);
                }
                from = b.height + 1;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

fn submit_raw(ep: &Endpoint, entry: Vec<u8>) -> Result<u64> {
    HANDED_OVER.with(|h| h.set(false));
    CONFIRM_VIA.with(|c| *c.borrow_mut() = None);
    if crate::config::get_or_default("hide-sender") == "on" {
        let before = match ep.call(&Req::Head, true) {
            Ok(Resp::Head { height, .. }) => Some(height),
            _ => None,
        };
        if hand_to_teammate(&entry) {
            if let Some(h) = before.and_then(|b| appears(ep, b + 1, &entry, Duration::from_secs(20))) {
                return Ok(h);
            }
            *HAND_MSG.lock().unwrap() = if before.is_some() { PASSED_ON_MSG } else { HANDED_OVER_MSG };
            HANDED_OVER.with(|h| h.set(true));
            return Ok(0);
        }
    }
    *HAND_MSG.lock().unwrap() = HANDED_OVER_MSG;
    if ep.relay.is_none() {
        if let Some((height, via)) = submit_to_validators(&entry) {
            CONFIRM_VIA.with(|c| *c.borrow_mut() = Some(via));
            return Ok(height);
        }
    }
    match ep.call(&Req::Submit { entry: entry.clone() }, true) {
        Ok(Resp::Accepted { height }) => Ok(height),
        Ok(_) => bail!("unexpected reply"),
        Err(e) if unreachable(&e) => {
            let peers = FALLBACK.lock().unwrap().clone();
            let mut order: Vec<usize> = (0..peers.len()).collect();
            crate::crypto::rng::shuffle(&mut order);
            for i in order {
                let (a, k) = &peers[i];
                if crate::mesh::hand_over(a, k, &entry).is_ok() {
                    HANDED_OVER.with(|h| h.set(true));
                    return Ok(0);
                }
            }
            Err(e)
        }
        Err(e) => Err(e),
    }
}

pub fn handed_over() -> bool {
    let v = HANDED_OVER.with(|h| h.replace(false));
    if v {
        LAST_HANDED_OVER.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    v
}

static LAST_HANDED_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);


pub fn queued_note(default: &str) -> String {
    if LAST_HANDED_OVER.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return hand_msg().to_string();
    }
    default.to_string()
}


pub fn parse_every(s: &str) -> Result<u64> {
    let s = s.trim();
    let (num, mul) = match s.chars().last() {
        Some('s') => (&s[..s.len() - 1], 1),
        Some('m') => (&s[..s.len() - 1], 60),
        Some('h') => (&s[..s.len() - 1], 3600),
        _ => (s, 60),
    };
    let n: f64 = num.trim().parse().map_err(|_| err!("--every takes a time such as 5m, 90s or 1h"))?;
    let secs = (n * mul as f64).round() as u64;
    if secs == 0 {
        bail!("--every must be at least 1s");
    }
    Ok(secs)
}

fn wait_height(ep: &Endpoint, h: u64) -> Result<()> {
    let start = Instant::now();
    loop {
        if let Resp::Head { height, .. } = ep.call(&Req::Head, true)? {
            if height >= h {
                return Ok(());
            }
        }
        if start.elapsed() > Duration::from_secs(90) {
            bail!("timed out waiting for block {h}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn confirm_included(host_ep: &Endpoint, h: u64, entry: &[u8]) -> Result<()> {
    if HANDED_OVER.with(|x| x.get()) {
        bail!("{}", hand_msg());
    }
    let via = CONFIRM_VIA.with(|c| c.borrow_mut().take());
    if let Some(vep) = via {
        return confirm_via_validators(&vep, host_ep, h, entry);
    }
    let ep = host_ep;
    wait_height(ep, h)?;
    let start = Instant::now();
    let mut from = h;
    loop {
        let Resp::Blocks(bs) = ep.call(&Req::Blocks { from, max: 50 }, true)? else { bail!("unexpected reply") };
        for raw in &bs {
            let b = Block::decode(raw)?;
            if matches!(b.cert, Cert::None) && !b.verify_sig(&host_ep.server_pub) {
                bail!("block {} has an invalid signature", b.height);
            }
            if b.entries.iter().any(|e| e == entry) {
                return Ok(());
            }
            from = b.height + 1;
            if b.height >= h + 20 || (matches!(b.cert, Cert::None) && b.height >= h) {
                bail!("the host accepted the submission but left it out of block {} — possible censorship; try again or alert your team", b.height);
            }
        }
        if start.elapsed() > Duration::from_secs(90) {
            bail!("timed out waiting for the submission to be included");
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn found_in(ep: &Endpoint, from: &mut u64, entry: &[u8]) -> bool {
    let Ok(Resp::Blocks(bs)) = ep.call(&Req::Blocks { from: *from, max: 50 }, false) else { return false };
    for raw in &bs {
        let Ok(b) = Block::decode(raw) else { return false };
        if b.entries.iter().any(|e| e == entry) {
            return true;
        }
        *from = b.height + 1;
    }
    false
}

fn confirm_via_validators(vep: &Endpoint, host_ep: &Endpoint, h: u64, entry: &[u8]) -> Result<()> {
    let start = Instant::now();
    let mut from_v = h.saturating_sub(2).max(1);
    let mut from_h = from_v;
    let mut asked_host = false;
    loop {
        if found_in(vep, &mut from_v, entry) || (asked_host && found_in(host_ep, &mut from_h, entry)) {
            return Ok(());
        }
        if !asked_host && start.elapsed() > Duration::from_secs(8) {
            asked_host = true;
            let _ = host_ep.call(&Req::Submit { entry: entry.to_vec() }, true);
        }
        if start.elapsed() > Duration::from_secs(90) {
            bail!("timed out waiting for the submission to be included");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn spread(v: &View, rem: &Remote, entry: &[u8]) {
    if !v.org.in_consensus() || rem.relay.is_some() {
        return;
    }
    for (addr, key) in v.org.validators.values() {
        let ep = Endpoint { server: addr.clone(), relay: None, server_pub: *key };
        let e = entry.to_vec();
        std::thread::spawn(move || {
            let _ = ep.call(&Req::Submit { entry: e }, false);
        });
    }
}

fn submit_ring(r: &Repo, rem: &Remote, v: &View, payload: Vec<u8>) -> Result<(u64, Vec<u8>)> {
    let ep = rem.endpoint();
    let everyone = v.org.ring(&[EVERYONE.into()]);
    let me = r.id.point();
    let idx = everyone.iter().position(|p| p.eq(&me)).ok_or_else(|| err!("you're not a member of this organisation yet"))?;
    let height = match ep.call(&Req::Head, true) {
        Ok(Resp::Head { height, .. }) => height.max(v.height),
        _ => v.height,
    };
    let window = window_of(height + 1);
    let mut last = err!("no free rate slot");
    for _ in 0..6 {
        let k = crate::crypto::rng::below(RATE_CAP as u64) as u32;
        let m = anon_ring_message(v.org.epoch, window, k, &payload);
        let proof = ring::sign(&m, &everyone, idx, &r.id.secret(), &[rate_base(v.org.epoch, window, k)], None)?;
        let e = Entry::AnonRing(AnonRing { epoch: v.org.epoch, window, k, proof, payload: payload.clone() }).encode();
        match submit_raw(&ep, e.clone()) {
            Ok(h) => {
                spread(v, rem, &e);
                return Ok((h, e));
            }
            Err(x) if x.0.contains("rate slot") || x.0.contains("already") => last = x,
            Err(x) => return Err(x),
        }
    }
    Err(last)
}

fn load_wallet(r: &Repo) -> Vec<Token> {
    let Ok(Some(b)) = r.read_local_opt("tokens") else { return Vec::new() };
    let mut d = Dec::new(&b);
    let mut out = Vec::new();
    let Ok(n) = d.u32() else { return out };
    for _ in 0..n {
        let (Ok(epoch), Ok(window), Ok(t), Ok(n)) = (d.u64(), d.u64(), d.arr32(), d.arr32()) else { break };
        out.push(Token { epoch, window, t, n });
    }
    out
}

fn save_wallet(r: &Repo, w: &[Token]) -> Result<()> {
    let mut e = Enc::new();
    e.u32(w.len() as u32);
    for t in w {
        e.u64(t.epoch).u64(t.window).raw(&t.t).raw(&t.n);
    }
    r.write_local("tokens", &e.finish())
}

pub fn fetch_tokens(r: &Repo, ep: &Endpoint, v: &View, window: u64) -> Result<Vec<Token>> {
    let key = Point::decode_checked(&v.token_key).map_err(|_| err!("no token key published yet — run `ehiko update`"))?;
    let (pending, blinded) = tokens::prepare(v.org.epoch, window, RATE_CAP as usize);
    let enc: Vec<[u8; 32]> = blinded.iter().map(|p| p.compress()).collect();
    let pubkey = r.id.public();
    let sig = r.id.sign(&crate::net::token_request_message(&pubkey, v.org.epoch, window, &enc));
    let req = Req::IssueTokens { pubkey, epoch: v.org.epoch, window, blinded: enc, sig };
    let Resp::Tokens { evaluated, c, z } = ep.call(&req, false)? else { bail!("unexpected reply") };
    let evaluated = evaluated.iter().map(Point::decode_checked).collect::<Result<Vec<_>>>()?;
    let proof = Dleq {
        c: Scalar::from_canonical(&c).ok_or_else(|| err!("bad token proof"))?,
        z: Scalar::from_canonical(&z).ok_or_else(|| err!("bad token proof"))?,
    };
    tokens::finish(v.org.epoch, window, &key, pending, &blinded, &evaluated, &proof)
}

fn take_token(r: &Repo, ep: &Endpoint, v: &View) -> Result<Token> {
    let height = match ep.call(&Req::Head, true) {
        Ok(Resp::Head { height, .. }) => height.max(v.height),
        _ => v.height,
    };
    let cur = window_of(height + 1);
    let mut w = load_wallet(r);
    w.retain(|t| t.epoch == v.org.epoch && t.window + 1 >= cur && t.window <= cur);
    if w.is_empty() {
        w = fetch_tokens(r, ep, v, cur)?;
    }
    w.sort_by_key(|t| std::cmp::Reverse(t.window));
    let t = w.pop().ok_or_else(|| err!("no tokens"))?;
    save_wallet(r, &w)?;
    Ok(t)
}

fn submit_anon(r: &Repo, rem: &Remote, v: &View, action: &Action) -> Result<(u64, Vec<u8>)> {
    let ep = rem.endpoint();
    let everyone = v.org.ring(&[EVERYONE.into()]);
    let me = r.id.point();
    if !everyone.iter().any(|p| p.eq(&me)) {
        bail!("you're not a member of this organisation yet");
    }
    let payload = action.encode();
    if v.org.in_consensus() {
        return submit_ring(r, rem, v, payload);
    }
    let mut last_err = err!("no usable token");
    for _ in 0..4 {
        let t = take_token(r, &ep, v)?;
        let e = Entry::Anon(AnonSubmission { epoch: t.epoch, window: t.window, token: t.t, token_n: t.n, payload: payload.clone() }).encode();
        match submit_raw(&ep, e.clone()) {
            Ok(h) => return Ok((h, e)),
            Err(e) if e.0.contains("token") || e.0.contains("stale rate window") => last_err = e,
            Err(e) => return Err(e),
        }
    }
    Err(last_err)
}

pub fn submit_action(r: &mut Repo, rem: &Remote, v: &View, action: Action) -> Result<Submitted> {
    let (h, e) = submit_anon(r, rem, v, &action)?;
    if handed_over() {
        return Ok(Submitted::Queued);
    }
    confirm_included(&rem.endpoint(), h, &e)?;
    Ok(Submitted::Included(h))
}

fn action_view(r: &mut Repo) -> Result<View> {
    Ok(update(r)?.0)
}

pub fn submit_signed(rem: &Remote, key: &crate::crypto::ed25519::SigningKey, body: SignedBody) -> Result<u64> {
    let e = Entry::Signed(SignedEntry::create(key, body)).encode();
    let ep = rem.endpoint();
    let h = submit_raw(&ep, e.clone())?;
    confirm_included(&ep, h, &e)?;
    Ok(h)
}

pub fn gov_entry(r: &Repo, v: &View, op: GovOp) -> Result<Vec<u8>> {
    let voters = v.org.gov_ring();
    let me = r.id.point();
    let idx = voters.iter().position(|p| p.eq(&me)).ok_or_else(|| err!("only {} can vote on team changes", group_label(&v.org.gov_group())))?;
    let round = v.org.audit_round().ok_or_else(|| err!("no auditor key yet — the founder must run `ehiko update` once"))?;
    let m = GovApproval::message(v.org.epoch, round.round, &op);
    let proof = ring::sign(&m, &voters, idx, &r.id.secret(), &[gov_base(&op)], Some(&round.key()))?;
    Ok(Entry::Gov(GovApproval { epoch: v.org.epoch, audit_round: round.round, op, proof }).encode())
}

pub fn submit_gov(r: &Repo, rem: &Remote, v: &View, op: GovOp) -> Result<u64> {
    let e = gov_entry(r, v, op)?;
    let ep = rem.endpoint();
    let h = submit_raw(&ep, e.clone())?;
    confirm_included(&ep, h, &e)?;
    Ok(h)
}

pub fn parse_invite(invite: &str) -> Result<(String, String)> {
    let (addr, key) = match invite.rsplit_once('/') {
        Some((a, k)) if k.len() >= 16 && k.chars().all(|c| c.is_ascii_hexdigit()) => (a.to_string(), k.to_lowercase()),
        _ => (invite.to_string(), String::new()),
    };
    if addr.is_empty() {
        bail!("an invite looks like HOST:PORT/KEY");
    }
    Ok((addr, key))
}

pub fn invited_key(invite: &str) -> Result<(String, [u8; 32], String)> {
    let (addr, prefix) = parse_invite(invite)?;
    let (k, org) = hello(&addr)?;
    if !prefix.is_empty() && !hex(&k).starts_with(&prefix) {
        bail!("the computer at {addr} has key {} — not the one in your invite ({prefix}). Refusing to continue.", &hex(&k)[..32]);
    }
    if prefix.is_empty() {
        server_key(&addr)?;
    } else {
        pin(&addr, &k)?;
    }
    Ok((addr, k, org))
}

pub fn pin(addr: &str, k: &[u8; 32]) -> Result<()> {
    let mut t = fs::read_to_string(pins_path()).unwrap_or_default();
    t = t.lines().filter(|l| !l.starts_with(&format!("{addr} "))).map(|l| format!("{l}\n")).collect();
    t.push_str(&format!("{addr} {}\n", hex(k)));
    fs::create_dir_all(identity::home())?;
    fs::write(pins_path(), t)?;
    Ok(())
}

pub fn vote_host(r: &mut Repo, invite: &str) -> Result<(String, bool)> {
    let (addr, key, _) = invited_key(invite)?;
    let mut rem = require_remote(r)?;
    let current_ok = fetch(r, &rem).is_ok();
    let cand = Remote { server: addr.clone(), relay: None, server_pub: key, candidate: None };
    if !current_ok {
        fetch(r, &cand)?;
    }
    let v = replay(r)?;
    if v.org.host == key {
        follow_host(r, &v)?;
        return Ok((addr, true));
    }
    let e = gov_entry(r, &v, GovOp::MoveHost { pubkey: key, address: addr.clone() })?;
    let mut sent = false;
    if current_ok && submit_raw(&rem.endpoint(), e.clone()).is_ok() {
        sent = true;
    }
    if submit_raw(&cand.endpoint(), e).is_ok() {
        sent = true;
    }
    if !sent {
        bail!("neither the current host nor {addr} accepted the vote");
    }
    rem.candidate = Some(crate::server::invite_line(&addr, &key));
    save_remote(r, &rem)?;
    Ok((addr, false))
}

pub fn peek_team(addr: &str, key: [u8; 32]) -> Result<OrgState> {
    let ep = Endpoint { server: addr.into(), relay: None, server_pub: key };
    let (blocks, last) = fetch_all(&ep, 0, &[0u8; 32], None)?;
    if !trusted_source(&blocks, &last, &key) {
        bail!("this host's history doesn't lead to its own key — refusing to trust it");
    }
    let mut org = OrgState::default();
    for b in &blocks {
        org.apply_verified(b);
    }
    Ok(org)
}

pub fn set_password(r: &Repo, password: &[u8]) -> Result<()> {
    let rem = require_remote(r)?;
    recover(&rem.server, &r.id.account, &hex(&r.id.key.seed()), password)?;
    Ok(())
}

pub struct UpdateReport {
    pub new_blocks: usize,
    pub events: Vec<(u64, String)>,
    pub invalid: Vec<(u64, String)>,
    pub duties: Vec<String>,
    pub caught_up: Option<Id>,
}

pub fn validator_endpoints(org: &OrgState) -> Vec<Endpoint> {
    org.validators.values().map(|(addr, key)| Endpoint { server: addr.clone(), relay: None, server_pub: *key }).collect()
}

pub fn follow_validators(r: &mut Repo, v: &View) -> Result<Option<String>> {
    if !v.org.hostless() {
        return Ok(None);
    }
    let rem = require_remote(r)?;
    let eps = validator_endpoints(&v.org);
    if eps.iter().any(|e| e.server_pub == rem.server_pub) && rem.endpoint().call(&Req::Head, false).is_ok() {
        return Ok(None);
    }
    let mut order: Vec<usize> = (0..eps.len()).collect();
    crate::crypto::rng::shuffle(&mut order);
    for i in order {
        let ep = &eps[i];
        if ep.call(&Req::Head, false).is_ok() {
            let moved = Remote { server: ep.server.clone(), relay: None, server_pub: ep.server_pub, candidate: None };
            save_remote(r, &moved)?;
            let mut t = fs::read_to_string(pins_path()).unwrap_or_default();
            t = t.lines().filter(|l| !l.starts_with(&format!("{} ", moved.server))).map(|l| format!("{l}\n")).collect();
            t.push_str(&format!("{} {}\n", moved.server, hex(&moved.server_pub)));
            let _ = fs::write(pins_path(), t);
            return Ok(Some(moved.server));
        }
    }
    Ok(None)
}

fn org_of(blocks: &[Block]) -> OrgState {
    let mut org = OrgState::default();
    for b in blocks {
        org.apply_verified(b);
    }
    org
}

fn trusted_source(blocks: &[Block], last_host: &[u8; 32], key: &[u8; 32]) -> bool {
    if blocks.is_empty() || last_host == key {
        return true;
    }
    let org = org_of(blocks);
    org.hostless() && org.validators.values().any(|(_, k)| k == key)
}

pub fn request_join(addr: &str, key: [u8; 32], id: &Identity) -> Result<()> {
    let ep = Endpoint { server: addr.into(), relay: None, server_pub: key };
    let sig = id.sign(&crate::chain::join_message(&id.account, &id.public()));
    let e = Entry::Join { account: id.account.clone(), pubkey: id.public(), sig }.encode();
    match ep.call(&Req::Submit { entry: e.clone() }, false)? {
        Resp::Accepted { .. } => {}
        other => bail!("unexpected reply {other:?}"),
    }
    if let Ok(org) = peek_team(addr, key) {
        note_validators(&org);
        let _ = submit_to_validators(&e);
    }
    Ok(())
}

pub fn follow_host(r: &mut Repo, v: &View) -> Result<Option<String>> {
    let mut rem = require_remote(r)?;
    if v.org.host == rem.server_pub || v.org.host_address.is_empty() || v.org.host == [0u8; 32] {
        return Ok(None);
    }
    rem.server = v.org.host_address.clone();
    rem.server_pub = v.org.host;
    rem.relay = None;
    rem.candidate = None;
    save_remote(r, &rem)?;
    let mut t = fs::read_to_string(pins_path()).unwrap_or_default();
    t = t.lines().filter(|l| !l.starts_with(&format!("{} ", rem.server))).map(|l| format!("{l}\n")).collect();
    t.push_str(&format!("{} {}\n", rem.server, hex(&rem.server_pub)));
    let _ = fs::write(pins_path(), t);
    Ok(Some(rem.server))
}

pub fn update(r: &mut Repo) -> Result<(View, UpdateReport)> {
    let _wait = crate::util::spin("getting your team's latest work");
    let rem = require_remote(r)?;
    let _ = refresh_withheld(r, &rem.endpoint());
    let start = stored_height(r);
    let fetched = fetch(r, &rem);
    let failover = maybe_failover(r, &rem).unwrap_or(None);
    let n = match fetched {
        Ok(n) => n,
        Err(e) => {
            if let Some(addr) = failover {
                bail!("the team's host has been offline too long, so you voted to move hosting to the backup host {addr}. Run `ehiko update` again in a moment");
            }
            return Err(e);
        }
    };
    let mut v = replay(r)?;
    let mut notes: Vec<(u64, String)> = Vec::new();
    if let Some(addr) = failover {
        notes.push((u64::MAX, format!("the team's host has been offline too long, so you voted to move hosting to the backup host {addr}")));
    }
    if let Some(addr) = follow_host(r, &v)? {
        notes.push((v.height, format!("hosting moved to {addr} — this project now talks to it (set a relay again with `ehiko settings relay ADDR` if you use one)")));
    }
    if let Some(addr) = follow_validators(r, &v)? {
        notes.push((v.height, format!("the team has no host, so this project now gets its updates from the validator at {addr}")));
    }
    let rem = require_remote(r)?;
    refresh_peers(r, &rem);
    let rem = require_remote(r)?;
    let mut duties = Vec::new();
    for _ in 0..3 {
        let d = do_duties(r, &rem, &v)?;
        if d.is_empty() {
            break;
        }
        duties.extend(d);
        fetch(r, &rem)?;
        v = replay(r)?;
    }
    v.events.extend(notes);
    let mut caught_up = None;
    if let Some(m) = v.main {
        let local = r.state.branches.get("main").copied();
        let can_ff = match local {
            None => true,
            Some(l) => l != m && r.is_ancestor(&l, &m)?,
        };
        if can_ff && r.state.current == "main" && r.state.merging.is_none() && r.state.moving.is_none() && r.is_clean()? {
            let before = r.begin_op()?;
            let from = r.head_flat()?;
            let to = r.tree_flat(Some(&m))?;
            r.materialize(&from, &to)?;
            r.set_head(m);
            r.commit_op("update: catch up to server/main", before)?;
            caught_up = Some(m);
        }
    }
    let events = v.events.iter().filter(|(h, _)| *h > start).cloned().collect();
    let invalid = v.invalid.iter().filter(|(h, _)| *h > start).cloned().collect();
    Ok((v, UpdateReport { new_blocks: n, events, invalid, duties, caught_up }))
}

pub fn my_delegation_tag(r: &Repo, epoch: u64) -> [u8; 32] {
    delegate_base(epoch).mul(&r.id.secret()).compress()
}

pub fn delegation_choice(r: &Repo, v: &View) -> Option<String> {
    let mine = v.org.account_of(&r.id.public())?.to_string();
    let saved = r.read_local_opt("delegation").ok().flatten().and_then(|b| String::from_utf8(b).ok());
    Some(saved.filter(|s| v.org.members.contains_key(s)).unwrap_or(mine))
}

pub fn where_is_my_vote(r: &Repo, v: &View) -> Option<String> {
    let t = my_delegation_tag(r, v.org.epoch);
    v.org.delegations.get(&t).cloned()
}

pub fn delegate_entry(r: &Repo, v: &View, to: &str) -> Result<Vec<u8>> {
    let everyone = v.org.ring(&[EVERYONE.into()]);
    let me = r.id.point();
    let idx = everyone.iter().position(|p| p.eq(&me)).ok_or_else(|| err!("you're not a member of this team yet"))?;
    let proof = ring::sign(&delegate_message(v.org.epoch, to), &everyone, idx, &r.id.secret(), &[delegate_base(v.org.epoch)], None)?;
    Ok(Entry::Delegate(Delegation { epoch: v.org.epoch, to: to.to_string(), proof }).encode())
}

pub fn delegate(r: &mut Repo, to: &str) -> Result<u64> {
    let rem = require_remote(r)?;
    let (v, _) = update(r)?;
    if !v.org.members.contains_key(to) {
        bail!("{to} isn't a member of this team");
    }
    r.write_local("delegation", to.as_bytes())?;
    let e = delegate_entry(r, &v, to)?;
    let ep = rem.endpoint();
    let h = submit_raw(&ep, e.clone())?;
    spread(&v, &rem, &e);
    confirm_included(&ep, h, &e)?;
    Ok(h)
}

fn kem_of(v: &View, pk: &[u8; 32]) -> Vec<u8> {
    v.org.kem.get(pk).cloned().unwrap_or_default()
}

pub fn publish_kem_key(rem: &Remote, id: &Identity, org: &OrgState) -> Result<bool> {
    let me = id.public();
    if org.kem.contains_key(&me) || (org.account_of(&me).is_none() && !org.pending.values().any(|k| *k == me)) {
        return Ok(false);
    }
    submit_signed(rem, &id.key, SignedBody::KemKey { ek: id.kem_public() })?;
    Ok(true)
}

fn do_duties(r: &mut Repo, rem: &Remote, v: &View) -> Result<Vec<String>> {
    let mut done = Vec::new();
    if publish_kem_key(rem, &r.id, &v.org).unwrap_or(false) {
        done.push("published your quantum-resistant key".to_string());
    }
    if (v.org.consensus || !v.org.validators.is_empty()) && v.org.account_of(&r.id.public()).is_some() && where_is_my_vote(r, v).is_none() {
        if let Some(to) = delegation_choice(r, v) {
            let e = delegate_entry(r, v, &to)?;
            let ep = rem.endpoint();
            let h = submit_raw(&ep, e.clone())?;
            spread(v, rem, &e);
            confirm_included(&ep, h, &e)?;
            done.push(format!("confirmed where your vote goes for this period ({})", if Some(&to) == v.org.account_of(&r.id.public()).map(|s| s.to_string()).as_ref() { "you keep it".to_string() } else { format!("delegated to {to}") }));
        }
    }
    let Some(my_account) = v.org.account_of(&r.id.public()).map(|s| s.to_string()) else { return Ok(done) };
    if let Some(round) = v.org.latest_round() {
        if let Some(idx) = round.index_of(&my_account) {
            if !round.deals.contains_key(&idx) {
                let n = round.accounts.len();
                let deal = threshold::deal(round.threshold as usize, n);
                let mut shares = Vec::new();
                for (i, acct) in round.accounts.iter().enumerate() {
                    let pk = v.org.members.get(acct).ok_or_else(|| err!("auditor {acct} missing"))?.pubkey;
                    let p = Point::decompress(&pk).unwrap();
                    shares.push((i as u32 + 1, seal::seal_best(&p, &kem_of(v, &pk), &dkg_aad(round.round, i as u32 + 1), &deal.shares[i].to_bytes())));
                }
                submit_signed(rem, &r.id.key, SignedBody::DkgDeal { round: round.round, commitments: deal.commitments, shares })?;
                done.push(format!("joined auditor key setup (round {})", round.round));
            }
        }
    }
    Ok(done)
}

fn dkg_aad(round: u64, index: u32) -> Vec<u8> {
    [b"ehiko dkg share".as_slice(), &round.to_le_bytes(), &index.to_le_bytes()].concat()
}

pub fn my_audit_share(r: &Repo, round: u64) -> Result<(u32, Scalar)> {
    let top = stored_height(r);
    let mut org = OrgState::default();
    let mut shares: Vec<Scalar> = Vec::new();
    let mut idx = None;
    for h in 1..=top {
        let b = load_block(r, h)?;
        for raw in &b.entries {
            let Ok(Entry::Signed(s)) = Entry::decode(raw) else { continue };
            let SignedBody::DkgDeal { round: rd, commitments, shares: sh } = &s.body else { continue };
            if *rd != round {
                continue;
            }
            let Some(rr) = org.round(round) else { continue };
            let my_idx = rr.index_of(org.account_of(&r.id.public()).unwrap_or("")).ok_or_else(|| err!("you're not an auditor in round {round}"))?;
            idx = Some(my_idx);
            let Some((_, sealed)) = sh.iter().find(|(i, _)| *i == my_idx) else { continue };
            let sb = seal::open_any(&r.id.secret(), &r.id.kem_secret(), &dkg_aad(round, my_idx), sealed)?;
            let share = Scalar::from_canonical(&sb.try_into().map_err(|_| err!("bad share"))?).ok_or_else(|| err!("bad share"))?;
            if !threshold::verify_share(commitments, my_idx, &share) {
                bail!("a dealer sent an invalid share — key setup must be redone");
            }
            shares.push(share);
        }
        org.apply(&b);
    }
    let idx = idx.ok_or_else(|| err!("no key setup found for round {round}"))?;
    Ok((idx, shares.iter().fold(Scalar::ZERO, |a, s| a.add(s))))
}

pub fn send(r: &mut Repo, to: Option<&str>) -> Result<(Submitted, String, Id)> {
    let head = r.state.head.ok_or_else(|| err!("record something first"))?;
    send_version(r, head, to)
}

pub fn send_version(r: &mut Repo, head: Id, to: Option<&str>) -> Result<(Submitted, String, Id)> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let branch = to.map(|s| s.to_string()).unwrap_or_else(|| r.state.current.clone());
    if v.known_versions.contains(&head) && branch != "main" && v.branches.get(&branch) == Some(&head) {
        bail!("server/{branch} already has this");
    }
    let mut all = BTreeSet::new();
    r.store.reachable(&head, &mut all)?;
    let objects: Vec<(Id, Vec<u8>)> = all.iter().filter(|id| !v.known_objects.contains(*id)).map(|id| Ok((*id, r.store.blob(id)?))).collect::<Result<_>>()?;
    let mut changes = BTreeSet::new();
    for x in r.ancestors(&head)? {
        if !v.known_versions.contains(&x) {
            let c = r.version(&x)?.change;
            if let Some(_t) = v.authors.get(&c) {
            }
            changes.insert(c);
        }
    }
    let groups = if branch == "main" {
        if let Some(m) = &v.main {
            if !r.is_ancestor(m, &head)? {
                bail!("your branch doesn't contain server/main yet — `ehiko combine server/main` (or `ehiko move server/main`) first");
            }
        }
        let pol = policy_at(r, v.main.as_ref())?;
        match pol {
            Some(p) => {
                let t = flat_changes(&r.tree_flat(v.main.as_ref())?, &r.tree_flat(Some(&head))?);
                let paths: Vec<String> = t.added.into_iter().chain(t.changed).chain(t.removed).collect();
                p.requirements(&paths).write_groups.into_iter().collect()
            }
            None => vec![EVERYONE.to_string()],
        }
    } else {
        vec![EVERYONE.to_string()]
    };
    let body = Body::Send { branch: branch.clone(), version: head, objects, changes: changes.into_iter().collect(), groups };
    let action = Action::create(body, &v.org, &r.id.secret())?;
    let s = submit_action(r, &rem, &v, action)?;
    Ok((s, branch, head))
}

pub fn approve(r: &mut Repo, reference: &str, group: Option<&str>) -> Result<Vec<(String, Submitted)>> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let target = r.resolve(reference)?;
    let p = v.proposal(&target).ok_or_else(|| err!("{} isn't an open proposal for main (see `ehiko review`)", vshort(&target)))?.clone();
    let ev = v.evaluate(r, &p)?;
    let me = v.org.account_of(&r.id.public()).ok_or_else(|| err!("not a member"))?.to_string();
    let groups: Vec<String> = match group {
        Some(g) => vec![g.to_string()],
        None => ev.requirements.approvals.keys().filter(|g| v.org.in_group(&me, g)).cloned().collect(),
    };
    if groups.is_empty() {
        bail!("you're not in any group whose approval this proposal needs ({})", ev.requirements.approvals.keys().cloned().collect::<Vec<_>>().join(", "));
    }
    let changes: Vec<Id> = new_changes(r, &target, v.main.as_ref())?.into_iter().collect();
    let secret = r.id.secret();
    for c in &changes {
        if v.authors.get(c) == Some(&crate::actions::author_base(c).mul(&secret).compress()) {
            bail!("you wrote change {} in this proposal — approvals must come from someone else", cshort(c));
        }
    }
    for g in &groups {
        let mine = crate::actions::vote_base(&target, g).mul(&secret).compress();
        if v.approvals.get(&(target, g.clone())).map(|l| l.iter().any(|a| a.tag == mine)).unwrap_or(false) {
            bail!("you already approved this as a member of {g}");
        }
    }
    let mut out = Vec::new();
    for g in groups {
        let body = Body::Approve { version: target, group: g.clone(), changes: changes.clone() };
        let action = Action::create(body, &v.org, &r.id.secret())?;
        out.push((g, submit_action(r, &rem, &v, action)?));
    }
    Ok(out)
}

pub fn comment(r: &mut Repo, target: &str, text: &str) -> Result<(Submitted, Id)> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let thread = resolve_thread(r, &v, target)?;
    let action = Action::create(Body::Comment { thread, text: text.into() }, &v.org, &r.id.secret())?;
    Ok((submit_action(r, &rem, &v, action)?, thread))
}

pub fn issue_change(r: &mut Repo, number: Option<u32>, op: u8, text: &str, extra: &str, named: bool) -> Result<(Submitted, Option<u32>)> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let issue: [u8; 16] = match number {
        Some(n) => v.issues.iter().find(|i| i.n == n).map(|i| i.id).ok_or_else(|| err!("there's no issue #{n} (see  ehiko issues --all)"))?,
        None => crate::crypto::rng::bytes32()[..16].try_into().unwrap(),
    };
    let nonce: [u8; 16] = crate::crypto::rng::bytes32()[..16].try_into().unwrap();
    let by = if named {
        let account = v.org.account_of(&r.id.public()).ok_or_else(|| err!("you're not a member of this team yet"))?.to_string();
        Some((account, r.id.public(), r.id.sign(&crate::actions::issue_message(&nonce, &issue, op, text, extra))))
    } else {
        None
    };
    let mut check = View { org: v.org.clone(), issues: v.issues.clone(), ..Default::default() };
    apply_issue(&mut check, v.height + 1, &nonce, &issue, op, text, extra, &by)?;
    let action = Action::create(Body::Issue { nonce, issue, op, text: text.into(), extra: extra.into(), by }, &v.org, &r.id.secret())?;
    let s = submit_action(r, &rem, &v, action)?;
    let n = match &s {
        Submitted::Included(_) => update(r).ok().and_then(|(v2, _)| v2.issues.iter().find(|i| i.id == issue).map(|i| i.n)),
        Submitted::Queued => None,
    };
    Ok((s, n))
}

pub fn line_comment(r: &mut Repo, target: &str, path: &str, line: u32, text: &str) -> Result<(Submitted, Id)> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let version = r.resolve(target)?;
    let ver = r.version(&version)?;
    let flat = r.tree_flat(Some(&version))?;
    let path = path.replace('\\', "/").trim_start_matches("./").to_string();
    let (_, fid) = flat.get(&path).ok_or_else(|| err!("{path} isn't in that version"))?;
    let lines = String::from_utf8_lossy(&r.store.read_file(fid)?.1).lines().count().max(1) as u32;
    if line == 0 || line > lines {
        bail!("{path} has {lines} line{} in that version", if lines == 1 { "" } else { "s" });
    }
    let action = Action::create(Body::LineComment { thread: ver.change, version, path, line, text: text.into() }, &v.org, &r.id.secret())?;
    Ok((submit_action(r, &rem, &v, action)?, ver.change))
}

pub fn report_check(r: &mut Repo, version: Id, name: &str, ok: bool, summary: &str) -> Result<Submitted> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let mine = crate::actions::check_base(&version, name).mul(&r.id.secret()).compress();
    if v.checks.get(&(version, name.to_string())).is_some_and(|l| l.iter().any(|c| c.tag == mine)) {
        bail!("you already reported {name} for this version");
    }
    let action = Action::create(Body::Check { version, name: name.into(), ok, summary: summary.into() }, &v.org, &r.id.secret())?;
    submit_action(r, &rem, &v, action)
}

pub fn resolve_comment(r: &mut Repo, target: &str, reopen: bool) -> Result<Submitted> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let c = find_comment(&v, target).or_else(|| find_comment(&v, &format!("c:{target}"))).ok_or_else(|| err!("no comment {target} (ids look like c:1a2b3c4d in  ehiko review)"))?;
    if c.resolved != reopen {
        bail!("that comment is already {}", if reopen { "open" } else { "resolved" });
    }
    let action = Action::create(Body::Resolve { thread: c.thread, comment: c.entry, reopen }, &v.org, &r.id.secret())?;
    submit_action(r, &rem, &v, action)
}

pub fn like(r: &mut Repo, target: &str) -> Result<Submitted> {
    let v = action_view(r)?;
    let rem = require_remote(r)?;
    let t = resolve_target(r, &v, target)?;
    let action = Action::create(Body::Like { target: t }, &v.org, &r.id.secret())?;
    submit_action(r, &rem, &v, action)
}

fn resolve_thread(r: &Repo, v: &View, target: &str) -> Result<Id> {
    if let Some(c) = find_comment(v, target) {
        return Ok(c.thread);
    }
    Ok(r.version(&r.resolve(target)?)?.change)
}

fn find_comment<'a>(v: &'a View, s: &str) -> Option<&'a CommentRec> {
    let s = s.strip_prefix("c:")?;
    v.comments.iter().find(|c| hex(&c.entry).starts_with(s))
}

fn resolve_target(r: &Repo, v: &View, target: &str) -> Result<Id> {
    if let Some(c) = find_comment(v, target) {
        return Ok(c.entry);
    }
    r.resolve(target)
}

pub fn copy(server: &str, relay: Option<&str>, dir: &std::path::Path) -> Result<Repo> {
    let _wait = crate::util::spin("copying the project");
    let id = identity::load()?;
    let (pk, _) = server_key(server)?;
    let ep = Endpoint { server: server.into(), relay: relay.map(|s| s.to_string()), server_pub: pk };
    let (blocks, last_host) = fetch_all(&ep, 0, &[0u8; 32], None)?;
    if !trusted_source(&blocks, &last_host, &pk) {
        bail!("this server's history doesn't lead to its own host key — refusing to copy");
    }
    fs::create_dir_all(dir)?;
    let mut r = Repo::create(dir, id)?;
    save_remote(&r, &Remote { server: server.into(), relay: relay.map(|s| s.to_string()), server_pub: pk, candidate: None })?;
    for b in &blocks {
        store_block(&r, b)?;
    }
    let v = replay(&mut r)?;
    if let Some(m) = v.main {
        let to = r.tree_flat(Some(&m))?;
        r.materialize(&Default::default(), &to)?;
        r.set_head(m);
        r.save()?;
    }
    Ok(r)
}

pub fn signed_head(r: &Repo) -> Result<SignedHead> {
    let h = stored_height(r);
    if h == 0 {
        bail!("no blocks yet — run `ehiko update`");
    }
    Ok(SignedHead::of(&load_block(r, h)?))
}

pub fn witness(r: &Repo, line: &str) -> Result<String> {
    let rem = require_remote(r)?;
    let theirs = SignedHead::from_line(line)?;
    if !theirs.verify(&rem.server_pub) {
        bail!("that head isn't signed by this server's key");
    }
    let ours = stored_height(r);
    if theirs.height <= ours {
        let b = load_block(r, theirs.height)?;
        if b.hash() == theirs.hash {
            Ok(format!("consistent: block {} matches", theirs.height))
        } else {
            Ok(format!(
                "EQUIVOCATION PROOF: the server signed two different blocks at height {}.\n  ours:   {}\n  theirs: {}\nBoth signatures verify. The server showed different histories to different members.",
                theirs.height, SignedHead::of(&b).to_line(), theirs.to_line()
            ))
        }
    } else {
        Ok(format!("their head ({}) is ahead of ours ({ours}) — run `ehiko update`, then compare again", theirs.height))
    }
}

pub fn audit_request(r: &mut Repo, target: &str, reason: &str) -> Result<Hash> {
    let (v, _) = update(r)?;
    let rem = require_remote(r)?;
    let id = v.anon.keys().find(|k| hex(&k[..]).starts_with(target)).copied().ok_or_else(|| err!("no anonymous entry starting with {target} (ids are shown by `ehiko review --ids`)"))?;
    let mut e = Enc::new();
    e.raw(&id).str(reason);
    submit_signed(&rem, &r.id.key, SignedBody::UnmaskRequest { details: e.finish() })?;
    let (v2, _) = update(r)?;
    Ok(v2.unmasks.last().map(|u| u.id).unwrap_or(id))
}

pub fn reveal_by_majority(r: &mut Repo) -> Result<bool> {
    for _ in 0..8 {
        let (v, _) = update(r)?;
        if v.org.reveal_majority {
            return Ok(true);
        }
        if v.org.audit_round().is_some() {
            let rem = require_remote(r)?;
            submit_gov(r, &rem, &v, GovOp::SetRevealByMajority { on: true })?;
            let (v, _) = update(r)?;
            return Ok(v.org.reveal_majority);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(false)
}

pub struct RevealVote {
    pub result: Option<String>,
    pub agreed: usize,
    pub needed: u32,
    pub total: usize,
    pub majority: bool,
}

pub fn audit_approve(r: &mut Repo, request: &str) -> Result<Option<String>> {
    Ok(reveal_vote(r, request)?.result)
}

pub fn reveal_vote(r: &mut Repo, request: &str) -> Result<RevealVote> {
    let (v, _) = update(r)?;
    let rem = require_remote(r)?;
    let u = v.unmasks.iter().find(|u| hex(&u.id).starts_with(request)).ok_or_else(|| err!("no unmask request {request}"))?.clone();
    let t = v.anon.get(&u.target).ok_or_else(|| err!("target entry not found or unreadable"))?.clone();
    let (idx, share) = my_audit_share(r, t.audit_round)?;
    let (d, proof) = threshold::partial_decrypt(&u.id, &share, &t.audit.0);
    submit_signed(&rem, &r.id.key, SignedBody::PartialDecrypt { request: u.id, index: idx, d, proof })?;
    let (v2, _) = update(r)?;
    let now = v2.unmasks.iter().find(|x| x.id == u.id);
    let needed = v2.org.round(t.audit_round).map(|x| x.threshold).unwrap_or(1);
    Ok(RevealVote {
        result: now.and_then(|x| x.result.clone()),
        agreed: now.map(|x| x.approvals.len()).unwrap_or(0),
        needed,
        total: v2.org.round(t.audit_round).map(|x| x.accounts.len()).unwrap_or(0),
        majority: v2.org.round(t.audit_round).is_some_and(|x| x.accounts.len() > 1 && x.threshold == crate::chain::OrgState::majority(x.accounts.len()) && v2.org.reveal_majority),
    })
}

pub fn proof_bytes(p: &RingProof) -> usize {
    p.to_bytes().len()
}

pub fn object_kind(r: &Repo, id: &Id) -> &'static str {
    match r.store.get(id) {
        Ok(Object::Version(_)) => "version",
        Ok(Object::Tree(_)) => "tree",
        Ok(Object::File { .. }) => "file",
        Ok(Object::Chunk(_)) => "chunk",
        Err(_) => "?",
    }
}


#[cfg(test)]
mod issue_tests {
    use super::*;
    use crate::actions::issue_op::*;

    #[test]
    fn closing_words_find_issue_numbers() {
        assert_eq!(closing_refs("Fix save. Fixes #3, closes: #12 and resolved #3"), vec![3, 12]);
        assert!(closing_refs("prefixes #4 and #5 alone").is_empty());
        assert_eq!(closing_refs("fix #7"), vec![7]);
    }

    fn view() -> View {
        let mut v = View::default();
        let k = crate::crypto::ed25519::SigningKey::generate();
        v.org.members.insert("ana".into(), crate::chain::Member { pubkey: k.public, groups: Default::default() });
        v
    }

    #[test]
    fn issue_rules() {
        let mut v = view();
        let id = [1u8; 16];
        apply_issue(&mut v, 1, &[0; 16], &id, OPEN, "Crash", "steps", &None).unwrap();
        assert!(apply_issue(&mut v, 1, &[0; 16], &id, OPEN, "Again", "", &None).is_err());
        assert!(apply_issue(&mut v, 1, &[0; 16], &[2; 16], OPEN, " ", "", &None).is_err());
        apply_issue(&mut v, 2, &[0; 16], &id, LABEL, "", "bug, ui", &None).unwrap();
        assert_eq!(v.issues[0].labels.len(), 2);
        let many: Vec<String> = (0..25).map(|i| format!("l{i}")).collect();
        assert!(apply_issue(&mut v, 2, &[0; 16], &id, LABEL, "", &many.join(","), &None).is_err());
        assert_eq!(v.issues[0].labels.len(), 2, "a refused change leaves the issue as it was");
        assert!(apply_issue(&mut v, 3, &[0; 16], &id, ASSIGN, "", "ana, zed", &None).is_err());
        assert!(v.issues[0].assignees.is_empty());
        apply_issue(&mut v, 3, &[0; 16], &id, ASSIGN, "", "ana", &None).unwrap();
        apply_issue(&mut v, 4, &[0; 16], &id, CLOSE, "", "", &None).unwrap();
        assert!(apply_issue(&mut v, 4, &[0; 16], &id, CLOSE, "", "", &None).is_err());
        let forged = Some(("ana".to_string(), [9u8; 32], [0u8; 64]));
        assert!(apply_issue(&mut v, 5, &[0; 16], &id, COMMENT, "hi", "", &forged).is_err());
        assert!(v.issues[0].comments.is_empty());
    }
}
