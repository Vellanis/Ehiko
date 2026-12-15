use crate::chain::*;
use crate::crypto::ed25519::{verify, SigningKey};
use crate::net::{self, Endpoint, Req, Resp};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NIL: Hash = [0u8; 32];
pub const FALLBACK_ROUND: u32 = 3;

#[derive(Clone, Debug)]
pub enum ConsMsg {
    Proposal { height: u64, round: u32, pol: Option<u32>, block: Vec<u8>, signer: [u8; 32], sig: [u8; 64] },
    Vote { kind: u8, height: u64, round: u32, hash: Hash, signer: [u8; 32], sig: [u8; 64] },
    Fallback { height: u64, prev: Hash, signer: [u8; 32], sig: [u8; 64] },
}

pub fn proposal_message(height: u64, round: u32, pol: Option<u32>, hash: &Hash) -> Vec<u8> {
    let mut m = b"ehiko 2026 proposal".to_vec();
    m.extend_from_slice(&height.to_le_bytes());
    m.extend_from_slice(&round.to_le_bytes());
    m.extend_from_slice(&pol.map(|p| p + 1).unwrap_or(0).to_le_bytes());
    m.extend_from_slice(hash);
    m
}

impl ConsMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            ConsMsg::Proposal { height, round, pol, block, signer, sig } => {
                e.u8(1).u64(*height).u32(*round).u32(pol.map(|p| p + 1).unwrap_or(0)).bytes(block).raw(signer).raw(sig);
            }
            ConsMsg::Vote { kind, height, round, hash, signer, sig } => {
                e.u8(2).u8(*kind).u64(*height).u32(*round).raw(hash).raw(signer).raw(sig);
            }
            ConsMsg::Fallback { height, prev, signer, sig } => {
                e.u8(3).u64(*height).raw(prev).raw(signer).raw(sig);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<ConsMsg> {
        let mut d = Dec::new(b);
        let sig = |d: &mut Dec| -> Result<[u8; 64]> { Ok(d.raw(64)?.try_into().unwrap()) };
        let m = match d.u8()? {
            1 => {
                let height = d.u64()?;
                let round = d.u32()?;
                let p = d.u32()?;
                ConsMsg::Proposal { height, round, pol: if p == 0 { None } else { Some(p - 1) }, block: d.bytes()?, signer: d.arr32()?, sig: sig(&mut d)? }
            }
            2 => ConsMsg::Vote { kind: d.u8()?, height: d.u64()?, round: d.u32()?, hash: d.arr32()?, signer: d.arr32()?, sig: sig(&mut d)? },
            3 => ConsMsg::Fallback { height: d.u64()?, prev: d.arr32()?, signer: d.arr32()?, sig: sig(&mut d)? },
            k => bail!("unknown consensus message {k}"),
        };
        d.finish()?;
        Ok(m)
    }

    pub fn verify(&self) -> bool {
        match self {
            ConsMsg::Proposal { height, round, pol, block, signer, sig } => match Block::decode(block) {
                Ok(b) => verify(signer, &proposal_message(*height, *round, *pol, &b.hash()), sig),
                Err(_) => false,
            },
            ConsMsg::Vote { kind, height, round, hash, signer, sig } => verify(signer, &vote_message(*kind, *height, *round, hash), sig),
            ConsMsg::Fallback { height, prev, signer, sig } => verify(signer, &fallback_message(*height, prev), sig),
        }
    }
}

pub struct Chain {
    dir: PathBuf,
    pub state: OrgState,
}

impl Chain {
    pub fn open(dir: &Path) -> Result<Chain> {
        fs::create_dir_all(dir)?;
        let mut heights: Vec<u64> = fs::read_dir(dir)?.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect();
        heights.sort();
        let mut state = OrgState::default();
        for h in heights {
            if h != state.height + 1 {
                break;
            }
            let b = Block::decode(&fs::read(dir.join(format!("{h:012}")))?)?;
            state.apply_verified(&b);
        }
        Ok(Chain { dir: dir.to_path_buf(), state })
    }

    pub fn append(&mut self, b: &Block) -> Result<bool> {
        if b.height != self.state.height + 1 {
            return Ok(false);
        }
        if self.state.height > 0 && b.prev != self.state.last_hash {
            bail!("block {} doesn't extend this copy of the history", b.height);
        }
        if !self.state.block_ok(b) {
            bail!("block {} isn't certified by the team's validators or host", b.height);
        }
        let p = self.dir.join(format!("{:012}", b.height));
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, b.encode())?;
        fs::rename(&tmp, &p)?;
        self.state.apply_verified(b);
        Ok(true)
    }

    pub fn raw(&self, h: u64) -> Result<Vec<u8>> {
        Ok(fs::read(self.dir.join(format!("{h:012}")))?)
    }
}

#[derive(Default)]
struct RoundState {
    proposal: Option<(Vec<u8>, Option<u32>, Hash)>,
    prevotes: BTreeMap<String, (Hash, [u8; 32], [u8; 64])>,
    precommits: BTreeMap<String, (Hash, [u8; 32], [u8; 64])>,
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
enum Step {
    Propose,
    Prevote,
    Precommit,
}

struct Cons {
    height: u64,
    round: u32,
    step: Step,
    started: bool,
    locked: Option<(u32, Vec<u8>)>,
    valid: Option<(u32, Vec<u8>)>,
    rounds: BTreeMap<u32, RoundState>,
    precommitted_value: bool,
    attested: bool,
    timeout: Option<(Instant, Step, u32)>,
    fired: HashSet<(u8, u32)>,
    round_started: Instant,
    heard: HashSet<String>,
}

impl Cons {
    fn new(height: u64) -> Cons {
        Cons { height, round: 0, step: Step::Propose, started: false, locked: None, valid: None, rounds: BTreeMap::new(), precommitted_value: false, attested: false, timeout: None, fired: HashSet::new(), round_started: Instant::now(), heard: HashSet::new() }
    }
}

pub struct Node {
    pub chain: Mutex<Chain>,
    mempool: Mutex<Vec<(Vec<u8>, Instant)>>,
    me: SigningKey,
    node_key: SigningKey,
    host: Option<String>,
    base_ms: u64,
    tx: Mutex<Sender<ConsMsg>>,
    org: String,
}

fn weight_of(w: &BTreeMap<String, u64>, votes: &BTreeMap<String, (Hash, [u8; 32], [u8; 64])>, hash: Option<&Hash>) -> u64 {
    votes.iter().filter(|(_, (h, _, _))| hash.is_none_or(|x| x == h)).map(|(a, _)| w.get(a).copied().unwrap_or(0)).sum()
}

impl Node {
    fn peers(&self) -> Vec<Endpoint> {
        let c = self.chain.lock().unwrap();
        let mine = c.state.account_of(&self.me.public).map(|s| s.to_string());
        c.state.validators.iter().filter(|(a, _)| Some(a.to_string()) != mine).map(|(_, (addr, k))| Endpoint { server: addr.clone(), relay: None, server_pub: *k }).collect()
    }

    fn host_endpoint(&self) -> Option<Endpoint> {
        let addr = self.host.clone()?;
        let pk = self.chain.lock().unwrap().state.host;
        if pk == [0u8; 32] {
            return None;
        }
        let state_addr = self.chain.lock().unwrap().state.host_address.clone();
        Some(Endpoint { server: if state_addr.is_empty() { addr } else { state_addr }, relay: None, server_pub: pk })
    }

    fn broadcast(&self, m: &ConsMsg, to_host: bool) {
        let bytes = m.encode();
        let mut targets = self.peers();
        if to_host {
            targets.extend(self.host_endpoint());
        }
        for ep in targets {
            let b = bytes.clone();
            std::thread::spawn(move || {
                let _ = ep.call(&Req::Consensus { msg: b }, false);
            });
        }
    }

    fn submit(&self, entry: Vec<u8>) -> Result<u64> {
        let e = Entry::decode(&entry)?;
        if entry.len() > 64 << 20 {
            bail!("entry too large");
        }
        let next = self.chain.lock().unwrap().state.height + 1;
        let mut mp = self.mempool.lock().unwrap();
        if mp.iter().any(|(x, _)| *x == entry) {
            bail!("already submitted");
        }
        if mp.len() >= 20_000 {
            bail!("too many waiting submissions — try again shortly");
        }
        if let Entry::AnonRing(a) = &e {
            let tag = a.proof.tag_id(0);
            if mp.iter().any(|(x, _)| matches!(Entry::decode(x), Ok(Entry::AnonRing(o)) if o.proof.tag_id(0) == tag)) {
                bail!("rate slot already used — try again");
            }
        }
        mp.push((entry, Instant::now()));
        drop(mp);
        let _ = self.tx.lock().unwrap().send(ConsMsg::Fallback { height: 0, prev: NIL, signer: [0u8; 32], sig: [0u8; 64] });
        Ok(next)
    }

    fn handle(&self, req: Req, reader: Option<[u8; 32]>) -> Result<Resp> {
        match req {
            Req::Submit { entry } => Ok(Resp::Accepted { height: self.submit(entry)? }),
            Req::Consensus { msg } => {
                let m = ConsMsg::decode(&msg)?;
                if !m.verify() {
                    bail!("bad consensus signature");
                }
                let _ = self.tx.lock().unwrap().send(m);
                Ok(Resp::Ok)
            }
            Req::Blocks { from, max } => {
                let c = self.chain.lock().unwrap();
                let member = c.state.may_read(reader);
                let top = c.state.height;
                let mut out = Vec::new();
                let mut h = from.max(1);
                while h <= top && out.len() < max.min(500) as usize {
                    out.push(if member { c.raw(h)? } else { crate::chain::withhold_team_content(&c.raw(h)?)? });
                    h += 1;
                }
                Ok(Resp::Blocks(out))
            }
            Req::Head => {
                let c = self.chain.lock().unwrap();
                let member = c.state.may_read(reader);
                let h = c.state.height;
                let block = match h {
                    0 => None,
                    _ if member => Some(c.raw(h)?),
                    _ => Some(crate::chain::withhold_team_content(&c.raw(h)?)?),
                };
                Ok(Resp::Head { height: h, block })
            }
            _ => bail!("a validator only accepts submissions, consensus messages and block requests"),
        }
    }

    fn handle_frame(&self, frame: &[u8]) -> Result<Vec<u8>> {
        match frame.first() {
            Some(0) => Ok(net::hello_reply(&self.node_key.public, &self.org)),
            Some(1) => net::serve(&self.node_key, &frame[1..], |req, reader| match self.handle(req, reader) {
                Ok(r) => r,
                Err(e) => Resp::Err(e.0),
            }),
            _ => bail!("bad frame"),
        }
    }

    fn after_append(&self) {
        let c = self.chain.lock().unwrap();
        let next = c.state.height + 1;
        let mut included: HashSet<Vec<u8>> = HashSet::new();
        if let Ok(raw) = c.raw(c.state.height) {
            if let Ok(b) = Block::decode(&raw) {
                included.extend(b.entries);
            }
        }
        let state = c.state.clone();
        drop(c);
        let mut mp = self.mempool.lock().unwrap();
        mp.retain(|(e, at)| !included.contains(e) && (at.elapsed() < Duration::from_secs(120) || Entry::decode(e).is_ok_and(|x| state.check(&x, next).is_ok())));
    }

    fn has_work(&self) -> bool {
        let c = self.chain.lock().unwrap();
        let next = c.state.height + 1;
        let state = c.state.clone();
        drop(c);
        self.mempool.lock().unwrap().iter().any(|(e, _)| Entry::decode(e).is_ok_and(|x| state.check(&x, next).is_ok()))
    }

    fn sync_once(&self) -> usize {
        let mut sources = self.peers();
        sources.extend(self.host_endpoint());
        let mut added = 0;
        for ep in sources {
            loop {
                let from = self.chain.lock().unwrap().state.height + 1;
                let Ok(Resp::Blocks(bs)) = ep.call(&Req::Blocks { from, max: 100 }, false) else { break };
                if bs.is_empty() {
                    break;
                }
                let mut progressed = false;
                for raw in bs {
                    let Ok(b) = Block::decode(&raw) else { break };
                    let ok = self.chain.lock().unwrap().append(&b).unwrap_or(false);
                    if ok {
                        added += 1;
                        progressed = true;
                        self.after_append();
                    } else {
                        break;
                    }
                }
                if !progressed {
                    break;
                }
            }
        }
        added
    }

    fn valid_block(&self, raw: &[u8], height: u64) -> Option<Hash> {
        let b = Block::decode(raw).ok()?;
        let c = self.chain.lock().unwrap();
        if b.height != height || b.prev != c.state.last_hash || b.epoch != c.state.epoch || b.cert != Cert::None || b.entries.len() > 2000 {
            return None;
        }
        let mut seen = HashSet::new();
        for e in &b.entries {
            if !seen.insert(e.clone()) {
                return None;
            }
            let x = Entry::decode(e).ok()?;
            c.state.check(&x, height).ok()?;
        }
        Some(b.hash())
    }

    fn build_block(&self, height: u64) -> Vec<u8> {
        let c = self.chain.lock().unwrap();
        let state = c.state.clone();
        drop(c);
        let mp = self.mempool.lock().unwrap();
        let mut entries: Vec<Vec<u8>> = mp.iter().map(|(e, _)| e).filter(|e| Entry::decode(e).is_ok_and(|x| state.check(&x, height).is_ok())).take(1000).cloned().collect();
        drop(mp);
        crate::crypto::rng::shuffle(&mut entries);
        Block { height, prev: state.last_hash, epoch: state.epoch, token_key: [0u8; 32], entries, sig: [0u8; 64], cert: Cert::None }.encode()
    }
}

fn engine(node: Arc<Node>, rx: Receiver<ConsMsg>) {
    let mut c = Cons::new(node.chain.lock().unwrap().state.height + 1);
    let mut last_sync = Instant::now() - Duration::from_secs(10);
    loop {
        let ev = rx.recv_timeout(Duration::from_millis(40));
        if last_sync.elapsed() > Duration::from_millis(node.base_ms.max(200)) {
            last_sync = Instant::now();
            if node.sync_once() > 0 {
                c = Cons::new(node.chain.lock().unwrap().state.height + 1);
            }
        }
        let height_now = node.chain.lock().unwrap().state.height + 1;
        if height_now != c.height {
            c = Cons::new(height_now);
        }
        if let Ok(m) = ev {
            record(&node, &mut c, m);
        }
        while let Ok(m) = rx.try_recv() {
            record(&node, &mut c, m);
        }
        let (w, total, active, me) = {
            let ch = node.chain.lock().unwrap();
            let w = ch.state.weights();
            let total: u64 = w.values().sum();
            let me = ch.state.account_of(&node.me.public).map(|s| s.to_string());
            (w, total, ch.state.in_consensus(), me)
        };
        if !active || total == 0 {
            continue;
        }
        let Some(me) = me else { continue };
        if !w.contains_key(&me) {
            continue;
        }
        if !c.started {
            if node.has_work() || !c.rounds.is_empty() {
                start_round(&node, &mut c, 0, &w, total);
            } else {
                continue;
            }
        }
        if c.round_started.elapsed() > Duration::from_millis(timeout_ms(&node, c.round) * 4) {
            let next = c.round + 1;
            start_round(&node, &mut c, next, &w, total);
        }
        if let Some((at, step, r)) = c.timeout {
            if Instant::now() >= at && r == c.round {
                c.timeout = None;
                match step {
                    Step::Propose if c.step == Step::Propose => cast(&node, &mut c, PREVOTE, NIL),
                    Step::Prevote if c.step == Step::Prevote => cast(&node, &mut c, PRECOMMIT, NIL),
                    Step::Precommit => {
                        let next = c.round + 1;
                        start_round(&node, &mut c, next, &w, total);
                    }
                    _ => {}
                }
            }
        }
        for _ in 0..8 {
            if !process(&node, &mut c, &w, total) {
                break;
            }
            if node.chain.lock().unwrap().state.height + 1 != c.height {
                break;
            }
        }
    }
}

fn quorum(x: u64, total: u64) -> bool {
    x * 3 > total * 2
}

fn timeout_ms(node: &Node, round: u32) -> u64 {
    node.base_ms + node.base_ms / 2 * round as u64
}

fn record(node: &Node, c: &mut Cons, m: ConsMsg) {
    let ch = node.chain.lock().unwrap();
    let account = |pk: &[u8; 32]| ch.state.account_of(pk).map(|s| s.to_string());
    match m {
        ConsMsg::Proposal { height, round, pol, block, signer, .. } if height == c.height => {
            if ch.state.proposer(height, round).as_deref() != account(&signer).as_deref() {
                return;
            }
            let Ok(b) = Block::decode(&block) else { return };
            if let Some(a) = account(&signer) {
                c.heard.insert(a);
            }
            let rs = c.rounds.entry(round).or_default();
            if rs.proposal.is_none() {
                rs.proposal = Some((block, pol, b.hash()));
            }
        }
        ConsMsg::Vote { kind, height, round, hash, signer, sig } if height == c.height => {
            let Some(acc) = account(&signer) else { return };
            c.heard.insert(acc.clone());
            let rs = c.rounds.entry(round).or_default();
            let map = if kind == PREVOTE { &mut rs.prevotes } else { &mut rs.precommits };
            map.entry(acc).or_insert((hash, signer, sig));
        }
        _ => {}
    }
}

fn start_round(node: &Node, c: &mut Cons, round: u32, w: &BTreeMap<String, u64>, total: u64) {
    c.started = true;
    c.round = round;
    c.step = Step::Propose;
    c.round_started = Instant::now();
    let (height, prev, proposer, me) = {
        let ch = node.chain.lock().unwrap();
        (c.height, ch.state.last_hash, ch.state.proposer(c.height, round), ch.state.account_of(&node.me.public).map(|s| s.to_string()))
    };
    let heard: u64 = c.heard.iter().chain(me.iter()).collect::<HashSet<_>>().iter().map(|a| w.get(*a).copied().unwrap_or(0)).sum();
    let quorum_reachable = heard * 3 > total * 2;
    if round >= FALLBACK_ROUND && !quorum_reachable && !c.precommitted_value && !c.attested && node.host.is_some() {
        c.attested = true;
        let sig = node.me.sign(&fallback_message(height, &prev));
        node.broadcast(&ConsMsg::Fallback { height, prev, signer: node.me.public, sig }, true);
    }
    if proposer.is_some() && proposer == me && w.contains_key(me.as_deref().unwrap_or("")) {
        let (block, pol) = match &c.valid {
            Some((vr, b)) => (b.clone(), Some(*vr)),
            None => (node.build_block(height), None),
        };
        let hash = Block::decode(&block).map(|b| b.hash()).unwrap_or(NIL);
        let sig = node.me.sign(&proposal_message(height, round, pol, &hash));
        let m = ConsMsg::Proposal { height, round, pol, block: block.clone(), signer: node.me.public, sig };
        c.rounds.entry(round).or_default().proposal.get_or_insert((block, pol, hash));
        node.broadcast(&m, false);
    }
    c.timeout = Some((Instant::now() + Duration::from_millis(timeout_ms(node, round)), Step::Propose, round));
}

fn cast(node: &Node, c: &mut Cons, kind: u8, hash: Hash) {
    let hash = if kind == PRECOMMIT && c.attested { NIL } else { hash };
    let sig = node.me.sign(&vote_message(kind, c.height, c.round, &hash));
    let me = node.chain.lock().unwrap().state.account_of(&node.me.public).map(|s| s.to_string());
    if let Some(me) = me {
        let rs = c.rounds.entry(c.round).or_default();
        let map = if kind == PREVOTE { &mut rs.prevotes } else { &mut rs.precommits };
        map.entry(me).or_insert((hash, node.me.public, sig));
    }
    if kind == PRECOMMIT && hash != NIL {
        c.precommitted_value = true;
    }
    c.step = if kind == PREVOTE { Step::Prevote } else { Step::Precommit };
    node.broadcast(&ConsMsg::Vote { kind, height: c.height, round: c.round, hash, signer: node.me.public, sig }, false);
}

fn commit(node: &Node, c: &Cons, round: u32, block: &[u8], hash: &Hash) -> bool {
    let Some(rs) = c.rounds.get(&round) else { return false };
    let sigs: Vec<([u8; 32], [u8; 64])> = rs.precommits.values().filter(|(h, _, _)| h == hash).map(|(_, pk, s)| (*pk, *s)).collect();
    let Ok(mut b) = Block::decode(block) else { return false };
    b.cert = Cert::Commit { round, sigs };
    let ok = node.chain.lock().unwrap().append(&b).unwrap_or(false);
    if ok {
        node.after_append();
    }
    ok
}

fn process(node: &Node, c: &mut Cons, w: &BTreeMap<String, u64>, total: u64) -> bool {
    let rounds: Vec<u32> = c.rounds.keys().copied().collect();
    for r in &rounds {
        let rs = &c.rounds[r];
        if let Some((block, _, hash)) = rs.proposal.clone() {
            if quorum(weight_of(w, &rs.precommits, Some(&hash)), total) && node.valid_block(&block, c.height).is_some() && commit(node, c, *r, &block, &hash) {
                return true;
            }
        }
    }
    for r in &rounds {
        if *r > c.round {
            let rs = &c.rounds[r];
            let mut signers: HashSet<&String> = rs.prevotes.keys().collect();
            signers.extend(rs.precommits.keys());
            let x: u64 = signers.iter().map(|a| w.get(*a).copied().unwrap_or(0)).sum();
            if x * 3 > total {
                start_round(node, c, *r, w, total);
                return true;
            }
        }
    }
    let round = c.round;
    let rs = c.rounds.entry(round).or_default();
    let proposal = rs.proposal.clone();
    let any_prevotes = weight_of(w, &rs.prevotes, None);
    let any_precommits = weight_of(w, &rs.precommits, None);
    let nil_prevotes = weight_of(w, &rs.prevotes, Some(&NIL));
    if c.step == Step::Propose {
        if let Some((block, pol, hash)) = &proposal {
            let valid = node.valid_block(block, c.height).is_some();
            let vote = match pol {
                None => valid && c.locked.as_ref().is_none_or(|(_, lb)| lb == block),
                Some(vr) => {
                    let ok_pol = *vr < round && c.rounds.get(vr).is_some_and(|x| quorum(weight_of(w, &x.prevotes, Some(hash)), total));
                    if !ok_pol {
                        return false;
                    }
                    valid && c.locked.as_ref().is_none_or(|(lr, lb)| *lr <= *vr || lb == block)
                }
            };
            cast(node, c, PREVOTE, if vote { *hash } else { NIL });
            return true;
        }
    }
    if c.step == Step::Prevote && quorum(any_prevotes, total) && c.fired.insert((1, round)) {
        c.timeout = Some((Instant::now() + Duration::from_millis(timeout_ms(node, round)), Step::Prevote, round));
    }
    if c.step >= Step::Prevote {
        if let Some((block, _, hash)) = &proposal {
            let rs = &c.rounds[&round];
            if quorum(weight_of(w, &rs.prevotes, Some(hash)), total) && !c.fired.contains(&(2, round)) && node.valid_block(block, c.height).is_some() {
                c.fired.insert((2, round));
                if c.step == Step::Prevote {
                    c.locked = Some((round, block.clone()));
                    cast(node, c, PRECOMMIT, *hash);
                }
                c.valid = Some((round, block.clone()));
                return true;
            }
        }
    }
    if c.step == Step::Prevote && quorum(nil_prevotes, total) {
        cast(node, c, PRECOMMIT, NIL);
        return true;
    }
    if quorum(any_precommits, total) && c.fired.insert((3, round)) {
        c.timeout = Some((Instant::now() + Duration::from_millis(timeout_ms(node, round)), Step::Precommit, round));
        return true;
    }
    false
}

pub struct ValidatorOptions {
    pub data: PathBuf,
    pub listen: String,
    pub host: Option<String>,
    pub base_ms: u64,
    pub org: String,
}

pub fn node_key(data: &Path) -> Result<SigningKey> {
    fs::create_dir_all(data)?;
    let p = data.join("node.key");
    if p.exists() {
        let b = fs::read(&p)?;
        return Ok(SigningKey::from_seed(&b[..32].try_into().map_err(|_| err!("bad node.key"))?));
    }
    let k = SigningKey::generate();
    fs::write(&p, k.seed())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
    }
    Ok(k)
}

pub fn run_validator(me: SigningKey, o: ValidatorOptions) -> Result<()> {
    net::set_reader(&me);
    let chain = Chain::open(&o.data.join("blocks"))?;
    let nk = node_key(&o.data)?;
    let (tx, rx) = channel();
    let node = Arc::new(Node { chain: Mutex::new(chain), mempool: Mutex::new(Vec::new()), me, node_key: nk, host: o.host.clone(), base_ms: o.base_ms, tx: Mutex::new(tx), org: o.org.clone() });
    let l = TcpListener::bind(&o.listen).map_err(|e| err!("can't listen on {}: {e}", o.listen))?;
    {
        let n = node.clone();
        std::thread::spawn(move || engine(n, rx));
    }
    for conn in l.incoming() {
        let Ok(mut s) = conn else { continue };
        let n = node.clone();
        std::thread::spawn(move || {
            let _ = s.set_read_timeout(Some(Duration::from_secs(60)));
            if let Ok(f) = net::read_frame(&mut s) {
                if let Ok(resp) = n.handle_frame(&f) {
                    let _ = net::write_frame(&mut s, &resp);
                }
            }
        });
    }
    Ok(())
}
