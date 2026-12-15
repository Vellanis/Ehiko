use crate::chain::{window_of, Block, Entry, GovOp, OrgState, RATE_CAP};
use crate::crypto::ed25519::{verify, SigningKey};
use crate::crypto::threshold::Dleq;
use crate::crypto::{oprf, rng, seal, tokens, Point, Scalar};
use crate::net::{self, Req, Resp};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Account {
    oprf_key: Scalar,
    envelope: Vec<u8>,
    m_kib: u32,
    t_cost: u32,
    pubkey: [u8; 32],
}

struct Inner {
    state: OrgState,
    pending: Vec<Vec<u8>>,
    genesis_queued: bool,
    spent: HashMap<(u64, u64), HashSet<[u8; 32]>>,
    issued: HashMap<([u8; 32], u64, u64), u32>,
    accounts: BTreeMap<String, Account>,
    reg_sessions: HashMap<String, Scalar>,
    attempts: HashMap<String, Vec<Instant>>,
    fallbacks: BTreeMap<String, ([u8; 32], [u8; 64])>,
    fallback_at: (u64, [u8; 32]),
}

pub struct Server {
    source_alive: std::sync::atomic::AtomicBool,
    key: SigningKey,
    dir: PathBuf,
    org: String,
    inner: Mutex<Inner>,
}

const LOGIN_PER_MINUTE: usize = 5;
const LOGIN_PER_DAY: usize = 50;

impl Server {
    pub fn open(dir: &Path, org: &str) -> Result<Server> {
        fs::create_dir_all(dir.join("blocks"))?;
        let kp = dir.join("server.key");
        let key = if kp.exists() {
            let b = fs::read(&kp)?;
            SigningKey::from_seed(&b[..32].try_into().map_err(|_| err!("bad server.key"))?)
        } else {
            let k = SigningKey::generate();
            fs::write(&kp, k.seed())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&kp, fs::Permissions::from_mode(0o600))?;
            }
            k
        };
        let org_file = dir.join("org");
        let org = if org_file.exists() { fs::read_to_string(&org_file)? } else {
            fs::write(&org_file, org)?;
            org.to_string()
        };
        let mut state = OrgState::default();
        let mut spent: HashMap<(u64, u64), HashSet<[u8; 32]>> = HashMap::new();
        let mut heights: Vec<u64> = fs::read_dir(dir.join("blocks"))?.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect();
        heights.sort();
        for h in heights {
            let b = Block::decode(&fs::read(dir.join("blocks").join(format!("{h:012}")))?)?;
            for raw in &b.entries {
                if let Ok(Entry::Anon(a)) = Entry::decode(raw) {
                    spent.entry((a.epoch, a.window)).or_default().insert(a.token);
                }
            }
            state.apply_verified(&b);
        }
        let w = window_of(state.height + 1);
        spent.retain(|(_, win), _| *win + 1 >= w);
        let s = Server {
            source_alive: std::sync::atomic::AtomicBool::new(false),
            key,
            dir: dir.to_path_buf(),
            org: org.trim().to_string(),
            inner: Mutex::new(Inner {
                state,
                pending: Vec::new(),
                genesis_queued: false,
                spent,
                issued: HashMap::new(),
                accounts: BTreeMap::new(),
                reg_sessions: HashMap::new(),
                attempts: HashMap::new(),
                fallbacks: BTreeMap::new(),
                fallback_at: (0, [0u8; 32]),
            }),
        };
        s.load_accounts()?;
        s.load_issued()?;
        Ok(s)
    }

    pub fn public(&self) -> [u8; 32] {
        self.key.public
    }

    pub fn signing_key(&self) -> SigningKey {
        SigningKey::from_seed(&self.key.seed())
    }

    pub fn host_key(&self) -> [u8; 32] {
        self.inner.lock().unwrap().state.host
    }

    pub fn is_member(&self, key: &[u8; 32]) -> bool {
        self.inner.lock().unwrap().state.members.values().any(|m| m.pubkey == *key)
    }

    pub fn trusted_node(&self, key: &[u8; 32]) -> bool {
        let g = self.inner.lock().unwrap();
        *key == g.state.host || g.state.validators.values().any(|(_, n)| n == key)
    }

    pub fn org(&self) -> String {
        self.org.clone()
    }

    pub fn seeds(&self) -> Vec<(String, [u8; 32])> {
        let g = self.inner.lock().unwrap();
        let mut v: Vec<(String, [u8; 32])> = g.state.validators.values().cloned().collect();
        if !g.state.host_address.is_empty() && g.state.host != [0u8; 32] {
            v.push((g.state.host_address.clone(), g.state.host));
        }
        v
    }

    pub fn pending_snapshot(&self) -> Vec<Vec<u8>> {
        self.inner.lock().unwrap().pending.clone()
    }

    pub fn pending_ids(&self) -> HashSet<[u8; 32]> {
        self.inner.lock().unwrap().pending.iter().map(|e| crate::crypto::blake3::hash(e)).collect()
    }

    pub fn accept_gossip(&self, entry: Vec<u8>) -> Result<bool> {
        if self.is_host() {
            return match self.handle_inner(Req::Submit { entry }, None) {
                Ok(_) => Ok(true),
                Err(e) if e.0.contains("already") => Ok(false),
                Err(e) => Err(e),
            };
        }
        let e = Entry::decode(&entry)?;
        if matches!(e, Entry::Genesis { .. } | Entry::Register { .. }) {
            bail!("that entry type comes from registration only");
        }
        let mut g = self.inner.lock().unwrap();
        let next = g.state.height + 1;
        g.state.check(&e, next)?;
        if g.pending.contains(&entry) {
            return Ok(false);
        }
        if g.pending.len() >= 5000 {
            bail!("too many waiting submissions");
        }
        if g.state.in_consensus() {
            Self::forward(&g.state, entry.clone());
        } else if !g.state.host_address.is_empty() && g.state.host != [0u8; 32] {
            let ep = net::Endpoint { server: g.state.host_address.clone(), relay: None, server_pub: g.state.host };
            let e = entry.clone();
            std::thread::spawn(move || {
                let _ = ep.call(&Req::Submit { entry: e }, false);
            });
        }
        g.pending.push(entry);
        Ok(true)
    }

    pub fn founded(&self) -> bool {
        self.inner.lock().unwrap().state.founded
    }

    fn forward(state: &OrgState, entry: Vec<u8>) {
        for (addr, key) in state.validators.values() {
            let ep = net::Endpoint { server: addr.clone(), relay: None, server_pub: *key };
            let e = entry.clone();
            std::thread::spawn(move || {
                let _ = ep.call(&Req::Submit { entry: e }, false);
            });
        }
    }

    pub fn reforward(&self) {
        let g = self.inner.lock().unwrap();
        for e in &g.pending {
            Self::forward(&g.state, e.clone());
        }
    }

    pub fn in_consensus(&self) -> bool {
        self.inner.lock().unwrap().state.in_consensus()
    }

    pub fn validator_endpoints(&self) -> Vec<net::Endpoint> {
        let g = self.inner.lock().unwrap();
        g.state.validators.values().map(|(a, k)| net::Endpoint { server: a.clone(), relay: None, server_pub: *k }).collect()
    }

    fn active(&self, g: &Inner) -> bool {
        !g.state.founded || g.state.host == self.key.public
    }

    fn not_host(g: &Inner) -> crate::util::Error {
        if g.state.host_address.is_empty() {
            err!("this computer isn't the team's host yet — teammates can vote to move hosting here with `ehiko vote-host`")
        } else {
            err!("this team is now hosted at {} — run `ehiko update`", g.state.host_address)
        }
    }

    pub fn height(&self) -> u64 {
        self.inner.lock().unwrap().state.height
    }

    pub fn is_host(&self) -> bool {
        let g = self.inner.lock().unwrap();
        self.active(&g)
    }

    pub fn host_address(&self) -> String {
        self.inner.lock().unwrap().state.host_address.clone()
    }

    pub fn append_followed(&self, raw: &[u8]) -> Result<bool> {
        let b = Block::decode(raw)?;
        let mut g = self.inner.lock().unwrap();
        if b.height != g.state.height + 1 {
            return Ok(false);
        }
        if b.prev != g.state.last_hash && g.state.height > 0 {
            bail!("the host's block {} doesn't extend this copy of the history", b.height);
        }
        if !g.state.block_ok(&b) {
            bail!("block {} isn't signed by the team's host or agreed by enough validators", b.height);
        }
        let tmp = self.block_path(b.height).with_extension("tmp");
        fs::write(&tmp, raw)?;
        fs::rename(&tmp, self.block_path(b.height))?;
        g.state.apply_verified(&b);
        let ids: HashSet<Vec<u8>> = b.entries.iter().cloned().collect();
        g.pending.retain(|e| !ids.contains(e));
        Ok(true)
    }

    fn accounts_key(&self) -> [u8; 32] {
        crate::crypto::blake3::derive_key("ehiko 2026 server accounts", &self.key.seed())
    }

    fn token_seed(&self) -> [u8; 32] {
        crate::crypto::blake3::derive_key("ehiko 2026 token seed", &self.key.seed())
    }

    pub fn token_key(&self, epoch: u64) -> [u8; 32] {
        Point::mul_base(&tokens::server_key(&self.token_seed(), epoch)).compress()
    }

    fn load_issued(&self) -> Result<()> {
        let p = self.dir.join("issued");
        if !p.exists() {
            return Ok(());
        }
        let b = seal::sym_open(&self.accounts_key(), b"issued", &fs::read(p)?)?;
        let mut d = Dec::new(&b);
        let n = d.u32()?;
        let mut g = self.inner.lock().unwrap();
        for _ in 0..n {
            let k = (d.arr32()?, d.u64()?, d.u64()?);
            let c = d.u32()?;
            g.issued.insert(k, c);
        }
        Ok(())
    }

    fn save_issued(&self, g: &Inner) -> Result<()> {
        let mut e = Enc::new();
        e.u32(g.issued.len() as u32);
        for ((pk, ep, w), c) in &g.issued {
            e.raw(pk).u64(*ep).u64(*w).u32(*c);
        }
        let tmp = self.dir.join("issued.tmp");
        fs::write(&tmp, seal::sym_seal(&self.accounts_key(), b"issued", &e.finish()))?;
        fs::rename(tmp, self.dir.join("issued"))?;
        Ok(())
    }

    fn load_accounts(&self) -> Result<()> {
        let p = self.dir.join("accounts");
        if !p.exists() {
            return Ok(());
        }
        let b = seal::sym_open(&self.accounts_key(), b"accounts", &fs::read(p)?)?;
        let mut d = Dec::new(&b);
        let n = d.u32()?;
        let mut g = self.inner.lock().unwrap();
        for _ in 0..n {
            let name = d.str()?;
            let oprf_key = Scalar::from_canonical(&d.arr32()?).ok_or_else(|| err!("bad account key"))?;
            g.accounts.insert(name, Account { oprf_key, envelope: d.bytes()?, m_kib: d.u32()?, t_cost: d.u32()?, pubkey: d.arr32()? });
        }
        Ok(())
    }

    fn save_accounts(&self, g: &Inner) -> Result<()> {
        let mut e = Enc::new();
        e.u32(g.accounts.len() as u32);
        for (name, a) in &g.accounts {
            e.str(name).raw(&a.oprf_key.to_bytes()).bytes(&a.envelope).u32(a.m_kib).u32(a.t_cost).raw(&a.pubkey);
        }
        let tmp = self.dir.join("accounts.tmp");
        fs::write(&tmp, seal::sym_seal(&self.accounts_key(), b"accounts", &e.finish()))?;
        fs::rename(tmp, self.dir.join("accounts"))?;
        Ok(())
    }

    fn rate_limited(g: &mut Inner, account: &str) -> bool {
        let now = Instant::now();
        let v = g.attempts.entry(account.to_string()).or_default();
        v.retain(|t| now.duration_since(*t) < Duration::from_secs(86_400));
        let last_min = v.iter().filter(|t| now.duration_since(**t) < Duration::from_secs(60)).count();
        if last_min >= LOGIN_PER_MINUTE || v.len() >= LOGIN_PER_DAY {
            return true;
        }
        v.push(now);
        false
    }

    fn valid_account(name: &str) -> bool {
        !name.is_empty() && name.len() <= 64 && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
    }

    pub fn handle(&self, req: Req, reader: Option<[u8; 32]>) -> Resp {
        if let Req::Mesh { msg } = &req {
            return crate::mesh::handle(msg);
        }
        match self.handle_inner(req, reader) {
            Ok(r) => r,
            Err(e) => Resp::Err(e.0),
        }
    }

    fn handle_inner(&self, req: Req, reader: Option<[u8; 32]>) -> Result<Resp> {
        let mut g = self.inner.lock().unwrap();
        let member = g.state.may_read(reader);
        match req {
            Req::RegisterStart { account, blinded } => {
                if !self.active(&g) {
                    return Err(Self::not_host(&g));
                }
                if !Self::valid_account(&account) {
                    bail!("account names use letters, digits, - _ .");
                }
                if g.accounts.contains_key(&account) {
                    bail!("account '{account}' already exists");
                }
                if Self::rate_limited(&mut g, &account) {
                    bail!("too many attempts — wait a minute");
                }
                let k = Scalar::random();
                let evaluated = oprf::evaluate(&k, &blinded)?;
                g.reg_sessions.insert(account, k);
                Ok(Resp::Evaluated { evaluated })
            }
            Req::RegisterFinish { account, pubkey, envelope, m_kib, t_cost } => {
                let k = g.reg_sessions.remove(&account).ok_or_else(|| err!("no registration in progress for '{account}'"))?;
                Point::decode_checked(&pubkey)?;
                if g.accounts.values().any(|a| a.pubkey == pubkey) {
                    bail!("that identity key is already registered");
                }
                g.accounts.insert(account.clone(), Account { oprf_key: k, envelope, m_kib, t_cost, pubkey });
                self.save_accounts(&g)?;
                let entry = if !g.state.founded && !g.genesis_queued {
                    g.genesis_queued = true;
                    Entry::Genesis { account, pubkey, host: self.key.public }
                } else {
                    Entry::Register { account, pubkey }
                };
                let raw = entry.encode();
                g.pending.push(raw.clone());
                if g.state.in_consensus() {
                    Self::forward(&g.state, raw);
                }
                Ok(Resp::Ok)
            }
            Req::LoginStart { account, blinded } => {
                if Self::rate_limited(&mut g, &account) {
                    bail!("too many login attempts — wait a minute");
                }
                let a = g.accounts.get(&account).ok_or_else(|| err!("no account '{account}'"))?;
                Ok(Resp::Login { evaluated: oprf::evaluate(&a.oprf_key, &blinded)?, envelope: a.envelope.clone(), m_kib: a.m_kib, t_cost: a.t_cost })
            }
            Req::RecoverStart { account, blinded, sig } => {
                let pubkey = match g.accounts.get(&account) {
                    Some(a) => a.pubkey,
                    None => g.state.members.get(&account).map(|m| m.pubkey).ok_or_else(|| err!("no account '{account}'"))?,
                };
                let msg = [b"ehiko recover".as_slice(), account.as_bytes(), &blinded].concat();
                if !verify(&pubkey, &msg, &sig) {
                    bail!("recovery key does not match this account");
                }
                let k = Scalar::random();
                let evaluated = oprf::evaluate(&k, &blinded)?;
                g.reg_sessions.insert(format!("recover:{account}"), k);
                Ok(Resp::Evaluated { evaluated })
            }
            Req::RecoverFinish { account, envelope, m_kib, t_cost, sig } => {
                let k = g.reg_sessions.remove(&format!("recover:{account}")).ok_or_else(|| err!("no recovery in progress"))?;
                if !g.accounts.contains_key(&account) {
                    let pubkey = g.state.members.get(&account).map(|m| m.pubkey).ok_or_else(|| err!("no account"))?;
                    g.accounts.insert(account.clone(), Account { oprf_key: k.clone(), envelope: Vec::new(), m_kib, t_cost, pubkey });
                }
                let a = g.accounts.get_mut(&account).ok_or_else(|| err!("no account"))?;
                let msg = [b"ehiko recover finish".as_slice(), account.as_bytes(), &envelope].concat();
                if !verify(&a.pubkey, &msg, &sig) {
                    bail!("bad recovery signature");
                }
                a.oprf_key = k;
                a.envelope = envelope;
                a.m_kib = m_kib;
                a.t_cost = t_cost;
                self.save_accounts(&g)?;
                Ok(Resp::Ok)
            }
            Req::Submit { entry } => {
                let e = Entry::decode(&entry)?;
                if matches!(e, Entry::Genesis { .. } | Entry::Register { .. }) {
                    bail!("that entry type comes from registration only");
                }
                let next = g.state.height + 1;
                if !self.active(&g) {
                    let moves_here = matches!(&e, Entry::Gov(gv) if matches!(&gv.op, GovOp::MoveHost { pubkey, .. } if *pubkey == self.key.public));
                    if !moves_here {
                        return Err(Self::not_host(&g));
                    }
                }
                g.state.check(&e, next)?;
                if !matches!(e, Entry::Anon(_)) && g.pending.contains(&entry) {
                    bail!("already submitted");
                }
                if let Entry::Anon(a) = &e {
                    let k = tokens::server_key(&self.token_seed(), a.epoch);
                    if !tokens::redeem_ok(&k, a.epoch, a.window, &a.token, &a.token_n) {
                        bail!("invalid token");
                    }
                    if !g.spent.entry((a.epoch, a.window)).or_default().insert(a.token) {
                        bail!("token already spent");
                    }
                }
                if g.state.in_consensus() {
                    Self::forward(&g.state, entry.clone());
                }
                g.pending.push(entry);
                Ok(Resp::Accepted { height: next })
            }
            Req::Consensus { msg } => {
                let m = crate::consensus::ConsMsg::decode(&msg)?;
                let crate::consensus::ConsMsg::Fallback { height, prev, signer, sig } = m else { return Ok(Resp::Ok) };
                if height != g.state.height + 1 || prev != g.state.last_hash {
                    return Ok(Resp::Ok);
                }
                let acc = g.state.account_of(&signer).map(|x| x.to_string()).ok_or_else(|| err!("not a member"))?;
                if !g.state.weights().contains_key(&acc) || !verify(&signer, &crate::chain::fallback_message(height, &prev), &sig) {
                    bail!("not a valid fallback signature");
                }
                if g.fallback_at != (height, prev) {
                    g.fallbacks.clear();
                    g.fallback_at = (height, prev);
                }
                g.fallbacks.insert(acc, (signer, sig));
                Ok(Resp::Ok)
            }
            Req::Blocks { from, max } => {
                let top = g.state.height;
                drop(g);
                let mut out = Vec::new();
                let mut size = 0usize;
                let mut h = from.max(1);
                while h <= top && out.len() < max.min(1000) as usize && size < 64 << 20 {
                    let raw = fs::read(self.block_path(h))?;
                    let b = if member { raw } else { crate::chain::withhold_team_content(&raw)? };
                    size += b.len();
                    out.push(b);
                    h += 1;
                }
                Ok(Resp::Blocks(out))
            }
            Req::IssueTokens { pubkey, epoch, window, blinded, sig } => {
                if !self.active(&g) {
                    return Err(Self::not_host(&g));
                }
                if g.state.in_consensus() {
                    bail!("validators order this team's blocks — anonymous messages carry a group proof instead of a token");
                }
                if !g.state.members.values().any(|m| m.pubkey == pubkey) {
                    bail!("tokens are only issued to members");
                }
                if !verify(&pubkey, &net::token_request_message(&pubkey, epoch, window, &blinded), &sig) {
                    bail!("token request signature invalid");
                }
                if epoch != g.state.epoch {
                    bail!("stale epoch {epoch} (current {})", g.state.epoch);
                }
                let w = window_of(g.state.height + 1);
                if window + 1 < w || window > w + 1 {
                    bail!("tokens can only be issued for the previous, current or next window");
                }
                if blinded.is_empty() {
                    bail!("no tokens requested");
                }
                let used = g.issued.get(&(pubkey, epoch, window)).copied().unwrap_or(0);
                if used as usize + blinded.len() > RATE_CAP as usize {
                    bail!("token quota for this window used up — wait for the next window");
                }
                let pts = blinded.iter().map(Point::decode_checked).collect::<Result<Vec<_>>>()?;
                let k = tokens::server_key(&self.token_seed(), epoch);
                let (evaluated, Dleq { c, z }) = tokens::issue(&k, &pts);
                g.issued.insert((pubkey, epoch, window), used + blinded.len() as u32);
                g.issued.retain(|(_, _, win), _| *win + 1 >= w);
                self.save_issued(&g)?;
                Ok(Resp::Tokens { evaluated: evaluated.iter().map(|p| p.compress()).collect(), c: c.to_bytes(), z: z.to_bytes() })
            }
            Req::Mesh { .. } => bail!("peer messages are handled by the peer network"),
            Req::Model { .. } => bail!("this computer hosts the team; shared AI models are served by  ehiko ai share"),
            Req::Head => {
                let h = g.state.height;
                drop(g);
                let block = match h {
                    0 => None,
                    _ if member => Some(fs::read(self.block_path(h))?),
                    _ => Some(crate::chain::withhold_team_content(&fs::read(self.block_path(h))?)?),
                };
                Ok(Resp::Head { height: h, block })
            }
        }
    }

    fn block_path(&self, h: u64) -> PathBuf {
        self.dir.join("blocks").join(format!("{h:012}"))
    }

    pub fn seal_block(&self, skip_empty: bool) -> Result<Option<u64>> {
        let mut g = self.inner.lock().unwrap();
        let standby = !self.active(&g);
        if (skip_empty || standby) && g.pending.is_empty() {
            return Ok(None);
        }
        if standby && self.source_alive.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(None);
        }
        let height = g.state.height + 1;
        let state = g.state.clone();
        g.pending.retain(|raw| Entry::decode(raw).is_ok_and(|e| state.check(&e, height).is_ok()));
        let mut entries = g.pending.clone();
        rng::shuffle(&mut entries);
        if g.state.in_consensus() {
            if standby || g.fallback_at != (height, g.state.last_hash) {
                return Ok(None);
            }
            let w = g.state.weights();
            let total: u64 = w.values().sum();
            let have: u64 = g.fallbacks.keys().map(|a| w.get(a).copied().unwrap_or(0)).sum();
            if have * 3 <= total {
                return Ok(None);
            }
            let sigs: Vec<([u8; 32], [u8; 64])> = g.fallbacks.values().cloned().collect();
            let mut b = Block::seal(&self.key, height, g.state.last_hash, g.state.epoch, [0u8; 32], entries);
            b.cert = crate::chain::Cert::Fallback { sigs };
            if !g.state.block_ok(&b) {
                return Ok(None);
            }
            let tmp = self.block_path(height).with_extension("tmp");
            fs::write(&tmp, b.encode())?;
            fs::rename(&tmp, self.block_path(height))?;
            g.state.apply_verified(&b);
            g.pending.clear();
            g.fallbacks.clear();
            return Ok(Some(height));
        }
        let probe = Block { height, prev: g.state.last_hash, epoch: g.state.epoch, token_key: [0u8; 32], entries: entries.clone(), sig: [0u8; 64], cert: crate::chain::Cert::None };
        let mut next = g.state.clone();
        next.apply_verified(&probe);
        if standby && next.host != self.key.public {
            return Ok(None);
        }
        g.pending.clear();
        let b = Block::seal(&self.key, height, g.state.last_hash, g.state.epoch, self.token_key(next.epoch), entries);
        let tmp = self.block_path(height).with_extension("tmp");
        fs::write(&tmp, b.encode())?;
        fs::rename(&tmp, self.block_path(height))?;
        g.state.apply_verified(&b);
        if g.state.founded {
            g.genesis_queued = false;
        }
        let w = window_of(height + 1);
        g.spent.retain(|(_, win), _| *win + 1 >= w);
        Ok(Some(height))
    }

    pub fn handle_frame(&self, frame: &[u8]) -> Result<Vec<u8>> {
        match frame.first() {
            Some(0) => Ok(net::hello_reply(&self.public(), &self.org)),
            Some(1) => net::serve(&self.key, &frame[1..], |req, reader| self.handle(req, reader)),
            _ => bail!("bad frame"),
        }
    }
}

pub struct HostOptions {
    pub listen: String,
    pub block_ms: u64,
    pub skip_empty: bool,
    pub follow: Option<String>,
    pub invite_address: Option<String>,
    pub relay: Option<String>,
    pub seeds: Vec<(String, [u8; 32])>,
}

pub fn run(dir: &Path, org: &str, listen: &str, block_ms: u64, skip_empty: bool) -> Result<()> {
    run_host(dir, org, HostOptions { listen: listen.into(), block_ms, skip_empty, follow: None, invite_address: None, relay: None, seeds: Vec::new() })
}

pub fn invite_line(address: &str, key: &[u8; 32]) -> String {
    format!("{address}/{}", &crate::util::hex(key)[..32])
}

fn follow_once(srv: &Server, source: &str) -> Result<usize> {
    let (pk, _) = net::hello(source)?;
    let ep = net::Endpoint { server: source.into(), relay: None, server_pub: pk };
    let mut added = 0;
    loop {
        let key = net::reader().unwrap_or_else(|| srv.signing_key());
        let Resp::Blocks(bs) = ep.call_as(&Req::Blocks { from: srv.height() + 1, max: 500 }, &key)? else { bail!("unexpected reply") };
        if bs.is_empty() {
            return Ok(added);
        }
        for raw in bs {
            if srv.append_followed(&raw)? {
                added += 1;
            }
        }
    }
}

pub fn run_host(dir: &Path, org: &str, o: HostOptions) -> Result<()> {
    let srv = Arc::new(Server::open(dir, org)?);
    let l = TcpListener::bind(&o.listen).map_err(|e| err!("can't listen on {}: {e}", o.listen))?;
    let mut addrs = vec![o.invite_address.clone().unwrap_or_else(|| o.listen.clone())];
    if let Some(r) = &o.relay {
        addrs.push(crate::relay::route(r, &srv.public()));
        let h = srv.clone();
        crate::relay::keep_tunnel(r.clone(), srv.signing_key(), Arc::new(move |f: &[u8]| h.handle_frame(f)));
    }
    let invite = invite_line(&addrs.join("|"), &srv.public());
    let _ = fs::write(dir.join("addresses"), addrs.join("|"));
    let shared_addrs = Arc::new(Mutex::new(addrs.clone()));
    let port = l.local_addr().map(|a| a.port()).unwrap_or(0);
    let hub = crate::relay::new_hub(None);
    let mesh = if crate::mesh::enabled() { Some(crate::mesh::Mesh::start(srv.clone(), dir.to_path_buf(), shared_addrs.clone(), port, hub.clone(), o.seeds.clone())) } else { None };
    crate::invite::announce(crate::invite::Announcer { org: srv.org.clone(), key: srv.public(), addrs: shared_addrs.clone(), data: dir.to_path_buf() });
    if let Some(r) = o.relay.clone() {
        let data = dir.to_path_buf();
        let org = srv.org.clone();
        let key = srv.public();
        let addrs = shared_addrs.clone();
        std::thread::spawn(move || loop {
            for (code, exp) in crate::invite::read_codes(&data) {
                let inv = crate::invite::Invite { org: org.clone(), key, addrs: addrs.lock().unwrap().clone(), expires: exp };
                let _ = crate::invite::publish(&code, &inv, &r);
            }
            std::thread::sleep(Duration::from_secs(300));
        });
    }
    {
        let g = srv.inner.lock().unwrap();
        println!("ehiko host for '{}' listening on {}", srv.org, o.listen);
        if !g.state.founded {
            println!("\nnew team — to start it, run this inside your project:\n  ehiko join {invite}");
        } else if srv.active(&g) {
            let mut codes = crate::invite::read_codes(dir);
            if codes.is_empty() {
                let code = crate::invite::new_code();
                let exp = crate::invite::now_secs() + 7 * 24 * 3600;
                if crate::invite::add_code(dir, &code, exp).is_ok() {
                    codes.push((code, exp));
                }
            }
            match codes.last() {
                Some((code, _)) => {
                    println!("\nteammates join with:\n  ehiko join {code}");
                    println!("\n(the code works for 7 days on this network{}; from anywhere else use the full line:\n  ehiko join {invite})", if o.relay.is_some() { " and through the relay" } else { "" });
                }
                None => println!("\nteammates join with:\n  ehiko join {invite}"),
            }
        } else {
            println!("\nthis computer has a full copy of the team's history (block {}), but isn't its host.", g.state.height);
            println!("to move hosting here, teammates who decide on team changes run:\n  ehiko vote-host {invite}");
            println!("enough votes and this computer takes over automatically.");
        }
    }
    if let Some(src) = o.follow.clone() {
        let f = srv.clone();
        f.source_alive.store(true, std::sync::atomic::Ordering::SeqCst);
        std::thread::spawn(move || loop {
            if f.is_host() {
                f.source_alive.store(false, std::sync::atomic::Ordering::SeqCst);
                break;
            }
            match follow_once(&f, &src) {
                Ok(_) => f.source_alive.store(true, std::sync::atomic::Ordering::SeqCst),
                Err(e) => {
                    if f.source_alive.swap(false, std::sync::atomic::Ordering::SeqCst) {
                        eprintln!("the current host {src} isn't answering ({e}) — votes to move hosting here can now take effect");
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(o.block_ms.max(200)));
        });
    }
    {
        let f = srv.clone();
        let ms = o.block_ms.max(200);
        std::thread::spawn(move || {
            let mut tick = 0u64;
            loop {
            std::thread::sleep(Duration::from_millis(ms));
            if !f.in_consensus() {
                continue;
            }
            tick += 1;
            if tick % 5 == 0 {
                f.reforward();
            }
            for ep in f.validator_endpoints() {
                loop {
                    let from = f.height() + 1;
                    let key = net::reader().unwrap_or_else(|| f.signing_key());
                    let Ok(Resp::Blocks(bs)) = ep.call_as(&Req::Blocks { from, max: 100 }, &key) else { break };
                    if bs.is_empty() {
                        break;
                    }
                    let mut moved = false;
                    for raw in bs {
                        if f.append_followed(&raw).unwrap_or(false) {
                            moved = true;
                        } else {
                            break;
                        }
                    }
                    if !moved {
                        break;
                    }
                }
            }
            }
        });
    }
    let sealer = srv.clone();
    let block_ms = o.block_ms;
    let skip_empty = o.skip_empty;
    std::thread::spawn(move || {
        let mut was_host = sealer.is_host();
        loop {
            std::thread::sleep(Duration::from_millis(block_ms));
            match sealer.seal_block(skip_empty) {
                Ok(Some(_)) => {
                    if let Some(m) = crate::mesh::get() {
                        m.announce();
                    }
                }
                Ok(None) => {}
                Err(e) => eprintln!("sealing failed: {e}"),
            }
            let now = sealer.is_host();
            if now && !was_host {
                println!("enough votes arrived — this computer is now the team's host");
            }
            if was_host && !now {
                println!("the team moved hosting to {} — this computer now only serves its copy of the history", sealer.host_address());
            }
            was_host = now;
        }
    });
    let _keep = mesh;
    let me = srv.public();
    for conn in l.incoming() {
        let Ok(mut c) = conn else { continue };
        let srv = srv.clone();
        let hub = hub.clone();
        std::thread::spawn(move || {
            let _ = c.set_read_timeout(Some(Duration::from_secs(120)));
            if let Ok(f) = net::read_frame(&mut c) {
                if crate::relay::is_relay_frame(&f) {
                    let s2 = srv.clone();
                    let h: crate::relay::Handler = Arc::new(move |x: &[u8]| s2.handle_frame(x));
                    let _ = crate::relay::serve_frame(&hub, c, f, Some((&me, &h)));
                } else if let Ok(resp) = srv.handle_frame(&f) {
                    let _ = net::write_frame(&mut c, &resp);
                }
            }
        });
    }
    Ok(())
}
