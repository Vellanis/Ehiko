use crate::crypto::{blake3, rng};
use crate::net::{self, Endpoint, Req, Resp};
use crate::relay;
use crate::server::Server;
use crate::util::{hex, unhex32, Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_PEERS: usize = 200;
const SHARE: usize = 24;
const FANOUT: usize = 8;
const STEM_PERCENT: u64 = 90;
const MAX_TUNNELS: usize = 2;

#[derive(Clone, Debug)]
pub struct Peer {
    pub addrs: String,
    pub key: [u8; 32],
    pub height: u64,
    pub last_ok: u64,
    pub fails: u32,
    pub member: bool,
}

type Vouch = Option<([u8; 32], [u8; 64])>;

fn vouch_message(node: &[u8; 32]) -> [u8; 32] {
    blake3::hash_parts("ehiko 2026 mirror owner", &[node])
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub reachable: Option<bool>,
    pub upnp: Option<String>,
    pub public: Vec<String>,
    pub via: Vec<String>,
}

enum Msg {
    Hello { addrs: String, key: [u8; 32], height: u64, peers: Vec<(String, [u8; 32])>, vouch: Vouch },
    Inv { addrs: String, key: [u8; 32], height: u64 },
    Stem { entry: Vec<u8> },
    Fluff { entry: Vec<u8> },
    DialBack { addr: String },
}

impl Msg {
    fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            Msg::Hello { addrs, key, height, peers, vouch } => {
                e.u8(1).str(addrs).raw(key).u64(*height).u32(peers.len() as u32);
                for (a, k) in peers {
                    e.str(a).raw(k);
                }
                match vouch {
                    Some((owner, sig)) => {
                        e.u8(1).raw(owner).raw(sig);
                    }
                    None => {
                        e.u8(0);
                    }
                }
            }
            Msg::Inv { addrs, key, height } => {
                e.u8(2).str(addrs).raw(key).u64(*height);
            }
            Msg::Stem { entry } => {
                e.u8(3).bytes(entry);
            }
            Msg::Fluff { entry } => {
                e.u8(4).bytes(entry);
            }
            Msg::DialBack { addr } => {
                e.u8(5).str(addr);
            }
        }
        e.finish()
    }

    fn decode(b: &[u8]) -> Result<Msg> {
        let mut d = Dec::new(b);
        let m = match d.u8()? {
            1 => {
                let addrs = d.str()?;
                let key = d.arr32()?;
                let height = d.u64()?;
                let n = (d.u32()? as usize).min(SHARE * 2);
                let mut peers = Vec::with_capacity(n);
                for _ in 0..n {
                    peers.push((d.str()?, d.arr32()?));
                }
                let vouch = match d.u8() {
                    Ok(1) => Some((d.arr32()?, d.raw(64)?.try_into().map_err(|_| err!("bad vouch"))?)),
                    _ => None,
                };
                Msg::Hello { addrs, key, height, peers, vouch }
            }
            2 => Msg::Inv { addrs: d.str()?, key: d.arr32()?, height: d.u64()? },
            3 => Msg::Stem { entry: d.bytes()? },
            4 => Msg::Fluff { entry: d.bytes()? },
            5 => Msg::DialBack { addr: d.str()? },
            k => bail!("unknown peer message {k}"),
        };
        Ok(m)
    }
}

pub struct Mesh {
    srv: Arc<Server>,
    dir: PathBuf,
    pub hub: Arc<relay::Hub>,
    mine: Arc<Mutex<Vec<String>>>,
    base: Vec<String>,
    port: u16,
    peers: Mutex<BTreeMap<[u8; 32], Peer>>,
    seen: Mutex<HashMap<[u8; 32], Instant>>,
    stem: Mutex<Option<([u8; 32], Instant)>>,
    embargo: Mutex<Vec<([u8; 32], Vec<u8>, Instant)>>,
    status: Mutex<Status>,
    tunnels: Mutex<Vec<(String, Arc<relay::TunnelStatus>, Instant)>>,
    mapping: Mutex<Option<crate::upnp::Mapping>>,
    pulling: AtomicBool,
    peers_changed: AtomicBool,
    owner: Option<crate::crypto::ed25519::SigningKey>,
}

static MESH: OnceLock<Arc<Mesh>> = OnceLock::new();

pub fn get() -> Option<Arc<Mesh>> {
    MESH.get().cloned()
}

pub fn enabled() -> bool {
    std::env::var("EHIKO_MESH").map(|v| v != "off").unwrap_or(true) && crate::config::get("mesh").is_none_or(|v| v != "off")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn entry_id(e: &[u8]) -> [u8; 32] {
    blake3::hash(e)
}

fn ep(addrs: &str, key: &[u8; 32]) -> Endpoint {
    Endpoint { server: addrs.to_string(), relay: None, server_pub: *key }
}

pub fn parse_peer(line: &str) -> Option<(String, [u8; 32])> {
    let (addrs, key) = line.trim().rsplit_once(' ')?;
    Some((addrs.to_string(), unhex32(key)?))
}

pub fn format_peer(addrs: &str, key: &[u8; 32]) -> String {
    format!("{addrs} {}", hex(key))
}

fn merge_addrs(new: &str, old: &str, verified: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    for a in new.split('|').chain(old.split('|')) {
        if !a.is_empty() && a.len() < 200 && !out.contains(&a) {
            out.push(a);
        }
    }
    out.truncate(if verified { 6 } else { 8 });
    out.join("|")
}

fn direct(addrs: &str) -> Vec<String> {
    addrs.split('|').filter(|a| !a.is_empty() && !a.contains('#')).map(|a| a.to_string()).collect()
}

fn call(p_addrs: &str, key: &[u8; 32], m: &Msg) -> Result<Vec<u8>> {
    match ep(p_addrs, key).call(&Req::Mesh { msg: m.encode() }, false)? {
        Resp::Mesh(b) => Ok(b),
        Resp::Err(e) => bail!("{e}"),
        _ => bail!("unexpected reply"),
    }
}

pub fn ask_peers(addrs: &str, key: &[u8; 32]) -> Result<(String, u64, Vec<(String, [u8; 32])>)> {
    let b = call(addrs, key, &Msg::Hello { addrs: String::new(), key: [0u8; 32], height: 0, peers: Vec::new(), vouch: None })?;
    match Msg::decode(&b)? {
        Msg::Hello { addrs, height, peers, .. } => Ok((addrs, height, peers)),
        _ => bail!("unexpected reply"),
    }
}

pub fn hand_over(addrs: &str, key: &[u8; 32], entry: &[u8]) -> Result<()> {
    call(addrs, key, &Msg::Stem { entry: entry.to_vec() }).map(|_| ())
}

impl Mesh {
    pub fn start(srv: Arc<Server>, dir: PathBuf, mine: Arc<Mutex<Vec<String>>>, port: u16, hub: Arc<relay::Hub>, seeds: Vec<(String, [u8; 32])>) -> Arc<Mesh> {
        let base = mine.lock().unwrap().clone();
        let m = Arc::new(Mesh {
            srv,
            dir,
            hub,
            mine,
            base,
            port,
            peers: Mutex::new(BTreeMap::new()),
            seen: Mutex::new(HashMap::new()),
            stem: Mutex::new(None),
            embargo: Mutex::new(Vec::new()),
            status: Mutex::new(Status::default()),
            tunnels: Mutex::new(Vec::new()),
            mapping: Mutex::new(None),
            pulling: AtomicBool::new(false),
            peers_changed: AtomicBool::new(false),
            owner: net::reader(),
        });
        if let Ok(t) = fs::read_to_string(m.dir.join("peers")) {
            for line in t.lines() {
                if let Some((a, k)) = parse_peer(line) {
                    m.learn(&a, &k, 0, false);
                }
            }
        }
        for (a, k) in seeds {
            m.learn(&a, &k, 0, false);
        }
        let _ = MESH.set(m.clone());
        let r = m.clone();
        std::thread::spawn(move || r.run());
        m
    }

    fn me(&self) -> String {
        self.mine.lock().unwrap().join("|")
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn peer_list(&self) -> Vec<Peer> {
        self.peers.lock().unwrap().values().cloned().collect()
    }

    fn learn(&self, addrs: &str, key: &[u8; 32], height: u64, ok: bool) {
        if *key == [0u8; 32] || *key == self.srv.public() || addrs.is_empty() || addrs.len() > 1000 {
            return;
        }
        let mut g = self.peers.lock().unwrap();
        if !g.contains_key(key) && g.len() >= MAX_PEERS {
            let worst = g.iter().filter(|(k, _)| **k != self.srv.host_key()).min_by_key(|(_, p)| (p.last_ok, std::cmp::Reverse(p.fails))).map(|(k, _)| *k);
            if let Some(w) = worst {
                g.remove(&w);
            }
        }
        let p = g.entry(*key).or_insert(Peer { addrs: addrs.to_string(), key: *key, height: 0, last_ok: 0, fails: 0, member: false });
        let before = (p.addrs.clone(), p.last_ok > 0);
        p.addrs = merge_addrs(addrs, &p.addrs, ok);
        p.height = p.height.max(height);
        if ok {
            p.last_ok = now();
            p.fails = 0;
        }
        if before != (p.addrs.clone(), p.last_ok > 0) {
            self.peers_changed.store(true, Ordering::SeqCst);
        }
    }

    fn vouched(&self, key: &[u8; 32], vouch: &Vouch) {
        let Some((owner, sig)) = vouch else { return };
        if !crate::crypto::ed25519::verify(owner, &vouch_message(key), sig) || !self.srv.is_member(owner) {
            return;
        }
        if let Some(p) = self.peers.lock().unwrap().get_mut(key) {
            p.member = true;
        }
    }

    fn may_receive(&self, p: &Peer) -> bool {
        p.member || self.srv.trusted_node(&p.key)
    }

    fn mark(&self, key: &[u8; 32], ok: bool) {
        let mut g = self.peers.lock().unwrap();
        if let Some(p) = g.get_mut(key) {
            if ok {
                if p.last_ok == 0 {
                    self.peers_changed.store(true, Ordering::SeqCst);
                }
                p.last_ok = now();
                p.fails = 0;
            } else {
                p.fails += 1;
            }
        }
        let host = self.srv.host_key();
        g.retain(|k, p| *k == host || p.fails < 12 || now().saturating_sub(p.last_ok) < 86_400);
    }

    fn sample(&self, n: usize, live_first: bool) -> Vec<Peer> {
        let mut v: Vec<Peer> = self.peer_list().into_iter().filter(|p| p.fails < 12).collect();
        rng::shuffle(&mut v);
        if live_first {
            v.sort_by_key(|p| (p.fails.min(3), std::cmp::Reverse(p.last_ok / 120)));
        }
        v.truncate(n);
        v
    }

    fn share_list(&self) -> Vec<(String, [u8; 32])> {
        let mut v = self.sample(SHARE * 2, true);
        v.retain(|p| (p.last_ok > 0 && self.may_receive(p)) || p.key == self.srv.host_key());
        v.truncate(SHARE);
        v.into_iter().map(|p| (p.addrs, p.key)).collect()
    }

    fn hello_msg(&self) -> Msg {
        let vouch = self.owner.as_ref().map(|k| (k.public, k.sign(&vouch_message(&self.srv.public()))));
        Msg::Hello { addrs: self.me(), key: self.srv.public(), height: self.srv.height(), peers: self.share_list(), vouch }
    }

    pub fn handle(&self, msg: &[u8]) -> Result<Vec<u8>> {
        match Msg::decode(msg)? {
            Msg::Hello { addrs, key, height, peers, vouch } => {
                if key != [0u8; 32] {
                    self.learn(&addrs, &key, height, false);
                    self.vouched(&key, &vouch);
                    if height > self.srv.height() {
                        self.pull_later(addrs.clone(), key);
                    }
                }
                for (a, k) in peers.into_iter().take(SHARE) {
                    self.learn(&a, &k, 0, false);
                }
                Ok(self.hello_msg().encode())
            }
            Msg::Inv { addrs, key, height } => {
                self.learn(&addrs, &key, height, false);
                if height > self.srv.height() {
                    self.pull_later(addrs, key);
                }
                Ok(vec![1])
            }
            Msg::Stem { entry } => {
                self.on_entry(entry, true);
                Ok(vec![1])
            }
            Msg::Fluff { entry } => {
                self.on_entry(entry, false);
                Ok(vec![1])
            }
            Msg::DialBack { addr } => {
                if addr.contains('#') || addr.len() > 200 {
                    bail!("only direct addresses can be checked");
                }
                Ok(match net::hello(&addr) {
                    Ok((k, _)) => k.to_vec(),
                    Err(_) => Vec::new(),
                })
            }
        }
    }

    fn on_entry(&self, entry: Vec<u8>, stem: bool) {
        let id = entry_id(&entry);
        {
            let mut s = self.seen.lock().unwrap();
            let now = Instant::now();
            s.retain(|_, t| now.duration_since(*t) < Duration::from_secs(3600));
            if s.contains_key(&id) && !stem {
                return;
            }
            if s.len() > 50_000 {
                return;
            }
            s.insert(id, now);
        }
        if self.srv.accept_gossip(entry.clone()).is_err() {
            return;
        }
        if self.srv.is_host() {
            return;
        }
        if stem && rng::below(100) < STEM_PERCENT {
            if let Some(p) = self.stem_peer() {
                let delay = 20 + rng::below(20);
                self.embargo.lock().unwrap().push((id, entry.clone(), Instant::now() + Duration::from_secs(delay)));
                let (a, k) = (p.addrs.clone(), p.key);
                std::thread::spawn(move || {
                    let _ = call(&a, &k, &Msg::Stem { entry });
                });
                return;
            }
        }
        self.fluff(entry);
    }

    fn stem_peer(&self) -> Option<Peer> {
        let mut g = self.stem.lock().unwrap();
        let live: Vec<Peer> = self.peer_list().into_iter().filter(|p| p.last_ok > 0 && p.fails == 0 && self.may_receive(p)).collect();
        if let Some((k, t)) = *g {
            if t.elapsed() < Duration::from_secs(600) {
                if let Some(p) = live.iter().find(|p| p.key == k) {
                    return Some(p.clone());
                }
            }
        }
        let p = live.get(rng::below(live.len().max(1) as u64) as usize)?.clone();
        *g = Some((p.key, Instant::now()));
        Some(p)
    }

    fn fluff(&self, entry: Vec<u8>) {
        let mut targets = self.sample(MAX_PEERS, true);
        targets.retain(|p| self.may_receive(p));
        targets.truncate(FANOUT);
        for p in targets {
            let e = entry.clone();
            std::thread::spawn(move || {
                let _ = call(&p.addrs, &p.key, &Msg::Fluff { entry: e });
            });
        }
    }

    pub fn announce(&self) {
        let m = Msg::Inv { addrs: self.me(), key: self.srv.public(), height: self.srv.height() }.encode();
        for p in self.sample(FANOUT, true) {
            let b = m.clone();
            std::thread::spawn(move || {
                let _ = ep(&p.addrs, &p.key).call(&Req::Mesh { msg: b }, false);
            });
        }
    }

    fn pull_later(&self, addrs: String, key: [u8; 32]) {
        if let Some(m) = get() {
            std::thread::spawn(move || {
                m.pull(&addrs, &key);
            });
        }
    }

    fn pull(&self, addrs: &str, key: &[u8; 32]) -> usize {
        if self.pulling.swap(true, Ordering::SeqCst) {
            return 0;
        }
        let e = ep(addrs, key);
        let mut added = 0;
        loop {
            let from = self.srv.height() + 1;
            let Ok(Resp::Blocks(bs)) = e.call(&Req::Blocks { from, max: 100 }, false) else {
                self.mark(key, false);
                break;
            };
            self.mark(key, true);
            if bs.is_empty() {
                break;
            }
            let mut moved = false;
            for raw in bs {
                match self.srv.append_followed(&raw) {
                    Ok(true) => {
                        moved = true;
                        added += 1;
                    }
                    _ => break,
                }
            }
            if !moved {
                break;
            }
        }
        self.pulling.store(false, Ordering::SeqCst);
        if added > 0 {
            self.announce();
        }
        added
    }

    fn gossip_round(&self) {
        let hello = self.hello_msg();
        for p in self.sample(3, false) {
            match call(&p.addrs, &p.key, &hello) {
                Ok(b) => {
                    self.mark(&p.key, true);
                    if let Ok(Msg::Hello { addrs, key, height, peers, vouch }) = Msg::decode(&b) {
                        if key == p.key {
                            self.learn(&addrs, &key, height, true);
                            self.vouched(&key, &vouch);
                        }
                        for (a, k) in peers.into_iter().take(SHARE) {
                            self.learn(&a, &k, 0, false);
                        }
                        if height > self.srv.height() {
                            self.pull(&addrs, &key);
                        }
                    }
                }
                Err(_) => self.mark(&p.key, false),
            }
        }
    }

    fn release_embargo(&self) {
        let due: Vec<Vec<u8>> = {
            let mut g = self.embargo.lock().unwrap();
            let now = Instant::now();
            let pending = self.srv.pending_ids();
            g.retain(|(id, _, _)| pending.contains(id));
            let (due, keep): (Vec<_>, Vec<_>) = g.drain(..).partition(|(_, _, t)| *t <= now);
            *g = keep;
            due.into_iter().map(|(_, e, _)| e).collect()
        };
        for e in due {
            self.fluff(e);
        }
    }

    fn push_to_host(&self) {
        if self.srv.is_host() {
            return;
        }
        let pending = self.srv.pending_snapshot();
        if pending.is_empty() {
            return;
        }
        let hk = self.srv.host_key();
        let Some(h) = self.peers.lock().unwrap().get(&hk).cloned() else { return };
        let e = ep(&h.addrs, &hk);
        for entry in pending {
            if let Err(x) = e.call(&Req::Submit { entry }, false) {
                if x.0.contains("can't reach") || x.0.contains("timed out") {
                    self.mark(&hk, false);
                    return;
                }
            }
        }
        self.mark(&hk, true);
    }

    fn reachability(&self) {
        let lan = crate::easy::lan_ip();
        let mut candidates: Vec<String> = self.base.iter().filter(|a| !a.contains('#')).filter(|a| a.rsplit_once(':').and_then(|(h, _)| h.trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok()).is_some_and(|ip| crate::upnp::is_public(&ip))).cloned().collect();
        if crate::upnp::enabled() && self.mapping.lock().unwrap().is_none() {
            match crate::upnp::map_port(self.port, &lan) {
                Ok(m) => {
                    self.status.lock().unwrap().upnp = Some(format!("{}:{}", m.external_ip, m.port));
                    *self.mapping.lock().unwrap() = Some(m);
                }
                Err(e) => self.status.lock().unwrap().upnp = Some(format!("not available: {e}")),
            }
        }
        if let Some(m) = self.mapping.lock().unwrap().clone() {
            candidates.push(format!("{}:{}", m.external_ip, m.port));
        }
        let mut confirmed = Vec::new();
        for c in &candidates {
            for p in self.sample(3, true).into_iter().filter(|p| p.last_ok > 0) {
                if let Ok(b) = call(&p.addrs, &p.key, &Msg::DialBack { addr: c.clone() }) {
                    if b.as_slice() == self.srv.public() {
                        confirmed.push(c.clone());
                        break;
                    }
                }
            }
        }
        let reachable = !confirmed.is_empty();
        {
            let mut st = self.status.lock().unwrap();
            st.public = confirmed.clone();
            st.reachable = Some(reachable);
        }
        {
            let mut t = self.tunnels.lock().unwrap();
            t.retain(|(_, s, since)| {
                let keep = s.connected.load(Ordering::SeqCst) || since.elapsed() < Duration::from_secs(60);
                if !keep {
                    s.stop.store(true, Ordering::SeqCst);
                }
                keep
            });
        }
        if !reachable {
            self.ensure_tunnels();
        }
        let mut addrs = self.base.clone();
        for c in confirmed {
            if !addrs.contains(&c) {
                addrs.insert(0, c);
            }
        }
        let t = self.tunnels.lock().unwrap();
        let routes: Vec<String> = t.iter().filter(|(_, s, _)| s.connected.load(Ordering::SeqCst)).map(|(r, _, _)| relay::route(r, &self.srv.public())).collect();
        self.status.lock().unwrap().via = t.iter().filter(|(_, s, _)| s.connected.load(Ordering::SeqCst)).map(|(r, _, _)| r.clone()).collect();
        drop(t);
        for r in routes {
            if !addrs.contains(&r) {
                addrs.push(r);
            }
        }
        *self.mine.lock().unwrap() = addrs.clone();
        let _ = fs::write(self.dir.join("addresses"), addrs.join("|"));
        let st = self.status();
        let text = format!(
            "reachable {}\npublic {}\nupnp {}\nvia {}\n",
            match st.reachable { Some(true) => "yes", Some(false) => "no", None => "unknown" },
            st.public.join(","),
            st.upnp.unwrap_or_default(),
            st.via.join(",")
        );
        self.save_peers();
        let _ = fs::write(self.dir.join("reach"), text);
    }

    fn ensure_tunnels(&self) {
        let have: Vec<String> = self.tunnels.lock().unwrap().iter().map(|(r, _, _)| r.clone()).collect();
        if have.len() >= MAX_TUNNELS {
            return;
        }
        let lan_only = |a: &str| a.rsplit_once(':').and_then(|(h, _)| h.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| !crate::upnp::is_public(&ip));
        let mut options: Vec<(bool, String)> = Vec::new();
        for p in self.sample(MAX_PEERS, true).into_iter().filter(|p| p.last_ok > 0 && p.fails == 0) {
            for a in direct(&p.addrs) {
                if have.contains(&a) || self.base.contains(&a) {
                    continue;
                }
                if matches!(net::hello(&a), Ok((k, _)) if k == p.key) {
                    options.push((lan_only(&a), a));
                    break;
                }
            }
        }
        let lan_ok = std::env::var("EHIKO_MESH_TUNNEL_LAN").is_ok_and(|v| v == "1");
        options.retain(|(lan, _)| lan_ok || !lan);
        options.sort();
        for (_, a) in options.into_iter().take(MAX_TUNNELS - have.len()) {
            let srv = self.srv.clone();
            let st = relay::keep_tunnel_with(a.clone(), srv.signing_key(), Arc::new(move |f: &[u8]| srv.handle_frame(f)), false);
            self.tunnels.lock().unwrap().push((a, st, Instant::now()));
        }
    }

    fn publish_codes(&self) {
        let codes = crate::invite::read_codes(&self.dir);
        if codes.is_empty() || !self.srv.is_host() {
            return;
        }
        let mut hubs = vec![format!("127.0.0.1:{}", self.port)];
        for p in self.sample(FANOUT, true).into_iter().filter(|p| p.last_ok > 0) {
            hubs.extend(direct(&p.addrs).into_iter().take(1));
        }
        for (code, exp) in codes {
            let inv = crate::invite::Invite { org: self.srv.org(), key: self.srv.public(), addrs: self.mine.lock().unwrap().clone(), expires: exp };
            for h in &hubs {
                let _ = crate::invite::publish(&code, &inv, h);
            }
        }
    }

    pub fn hints(&self) -> Vec<String> {
        let mut v: Vec<String> = self.status().public;
        for p in self.peer_list().into_iter().filter(|p| p.last_ok > 0) {
            for a in direct(&p.addrs) {
                if a.rsplit_once(':').and_then(|(h, _)| h.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| crate::upnp::is_public(&ip)) && !v.contains(&a) {
                    v.push(a);
                }
            }
        }
        v.truncate(3);
        v
    }

    fn save_peers(&self) {
        let mut out = String::new();
        for p in self.peer_list().into_iter().filter(|p| p.last_ok > 0 || p.key == self.srv.host_key()) {
            out.push_str(&format_peer(&p.addrs, &p.key));
            out.push('\n');
        }
        let _ = fs::write(self.dir.join("peers"), out);
    }

    fn run(self: Arc<Self>) {
        let ms = std::env::var("EHIKO_MESH_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(2000u64).max(100);
        let mut tick: u64 = 0;
        let mut last_height = self.srv.height();
        loop {
            if tick % 15 == 0 {
                for (a, k) in self.srv.seeds() {
                    self.learn(&a, &k, 0, false);
                }
            }
            if tick % 150 == 1 || (tick < 60 && tick % 10 == 1) {
                self.reachability();
            }
            self.gossip_round();
            if tick % 3 == 0 {
                self.release_embargo();
            }
            if tick % 5 == 2 {
                self.push_to_host();
            }
            if tick % 150 == 3 {
                self.publish_codes();
            }
            if tick % 15 == 4 || self.peers_changed.swap(false, Ordering::SeqCst) {
                self.save_peers();
            }
            let h = self.srv.height();
            if h > last_height {
                last_height = h;
                self.announce();
            }
            tick += 1;
            std::thread::sleep(Duration::from_millis(ms));
        }
    }

    pub fn stop(&self) {
        if let Some(m) = self.mapping.lock().unwrap().take() {
            crate::upnp::unmap(&m);
        }
    }
}

pub fn read_reach(dir: &std::path::Path) -> Status {
    let mut st = Status::default();
    let Ok(t) = fs::read_to_string(dir.join("reach")) else { return st };
    for line in t.lines() {
        let (k, v) = line.split_once(' ').unwrap_or((line, ""));
        let list = || v.split(',').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect::<Vec<_>>();
        match k {
            "reachable" => st.reachable = match v { "yes" => Some(true), "no" => Some(false), _ => None },
            "public" => st.public = list(),
            "upnp" => st.upnp = if v.is_empty() { None } else { Some(v.to_string()) },
            "via" => st.via = list(),
            _ => {}
        }
    }
    st
}

pub fn saved_peers(dir: &std::path::Path) -> Vec<(String, [u8; 32])> {
    fs::read_to_string(dir.join("peers")).map(|t| t.lines().filter_map(parse_peer).collect()).unwrap_or_default()
}

pub fn public_hubs(dir: &std::path::Path) -> Vec<String> {
    let lan_ok = std::env::var("EHIKO_MESH_TUNNEL_LAN").is_ok_and(|v| v == "1");
    let public = |a: &str| lan_ok || a.rsplit_once(':').and_then(|(h, _)| h.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| crate::upnp::is_public(&ip));
    let reach = read_reach(dir);
    let mut v: Vec<String> = reach.public;
    for a in reach.via {
        if public(&a) && !v.contains(&a) {
            v.push(a);
        }
    }
    for (a, _) in saved_peers(dir) {
        for d in direct(&a) {
            if public(&d) && !v.contains(&d) {
                v.push(d);
                break;
            }
        }
    }
    v.truncate(3);
    v
}

pub fn handle(msg: &[u8]) -> Resp {
    match get() {
        Some(m) => match m.handle(msg) {
            Ok(b) => Resp::Mesh(b),
            Err(e) => Resp::Err(e.0),
        },
        None => Resp::Err(err!("the peer network is off on this computer").0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_addresses_merge() {
        let owner = crate::crypto::ed25519::SigningKey::generate();
        let m = Msg::Hello { addrs: "1.2.3.4:7070|5.6.7.8:1#ab".into(), key: [7u8; 32], height: 42, peers: vec![("9.9.9.9:1".into(), [1u8; 32])], vouch: Some((owner.public, owner.sign(&vouch_message(&[7u8; 32])))) };
        match Msg::decode(&m.encode()).unwrap() {
            Msg::Hello { addrs, key, height, peers, vouch } => assert!(addrs.starts_with("1.2.3.4") && key == [7u8; 32] && height == 42 && peers.len() == 1 && vouch.is_some_and(|(o, s)| crate::crypto::ed25519::verify(&o, &vouch_message(&key), &s))),
            _ => panic!("wrong message"),
        }
        assert!(matches!(Msg::decode(&Msg::Stem { entry: vec![1, 2, 3] }.encode()).unwrap(), Msg::Stem { entry } if entry == vec![1, 2, 3]));
        assert!(Msg::decode(&[99]).is_err());
        assert_eq!(merge_addrs("b|c", "a|b", false), "b|c|a");
        assert_eq!(merge_addrs("1|2|3|4|5|6|7", "8|9", true).split('|').count(), 6);
        let line = format_peer("1.2.3.4:7070|x#y", &[3u8; 32]);
        assert_eq!(parse_peer(&line), Some(("1.2.3.4:7070|x#y".to_string(), [3u8; 32])));
        assert_eq!(direct("a:1|b:2#cc|c:3"), vec!["a:1".to_string(), "c:3".to_string()]);
    }
}