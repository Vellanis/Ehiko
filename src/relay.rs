use crate::crypto::ed25519::{self, SigningKey};
use crate::crypto::rng;
use crate::net::{dial, read_frame, write_frame};
use crate::util::{hex, Result};
use crate::{bail, err};
use std::collections::HashMap;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_CODES: usize = 100_000;
const MAX_BLOB: usize = 4096;
const MAX_TTL: u32 = 7 * 24 * 3600;
const GETS_PER_MINUTE: usize = 120;
const TUNNEL_CONTEXT: &[u8] = b"ehiko relay tunnel v1";

struct Tunnel {
    w: Mutex<TcpStream>,
    pending: Mutex<HashMap<u64, mpsc::Sender<Vec<u8>>>>,
    next: AtomicU64,
    alive: AtomicBool,
}

impl Tunnel {
    fn call(&self, inner: &[u8]) -> Result<Vec<u8>> {
        if !self.alive.load(Ordering::SeqCst) {
            bail!("tunnel closed");
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut f = id.to_le_bytes().to_vec();
        f.extend_from_slice(inner);
        let sent = {
            let mut w = self.w.lock().unwrap();
            write_frame(&mut w, &f)
        };
        if let Err(e) = sent {
            self.pending.lock().unwrap().remove(&id);
            self.alive.store(false, Ordering::SeqCst);
            return Err(e);
        }
        let r = rx.recv_timeout(Duration::from_secs(120));
        self.pending.lock().unwrap().remove(&id);
        r.map_err(|_| err!("the host didn't answer through the relay"))
    }
}

struct Code {
    blob: Vec<u8>,
    owner: [u8; 32],
    expires: Instant,
}

pub struct Hub {
    upstream: Option<String>,
    tunnels: Mutex<HashMap<[u8; 32], Arc<Tunnel>>>,
    codes: Mutex<HashMap<[u8; 16], Code>>,
    gets: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl Hub {
    fn allow_get(&self, ip: IpAddr) -> bool {
        let mut g = self.gets.lock().unwrap();
        let now = Instant::now();
        if g.len() > 10_000 {
            g.retain(|_, v| v.last().is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60)));
        }
        let v = g.entry(ip).or_default();
        v.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        if v.len() >= GETS_PER_MINUTE {
            return false;
        }
        v.push(now);
        true
    }

    fn put(&self, lookup: [u8; 16], owner: [u8; 32], ttl: u32, blob: Vec<u8>) -> bool {
        if blob.len() > MAX_BLOB || ttl == 0 {
            return false;
        }
        let mut c = self.codes.lock().unwrap();
        let now = Instant::now();
        if c.len() >= MAX_CODES {
            c.retain(|_, x| x.expires > now);
            if c.len() >= MAX_CODES {
                return false;
            }
        }
        if let Some(x) = c.get(&lookup) {
            if x.expires > now && x.owner != owner {
                return false;
            }
        }
        c.insert(lookup, Code { blob, owner, expires: now + Duration::from_secs(ttl.min(MAX_TTL) as u64) });
        true
    }

    fn get(&self, lookup: &[u8; 16]) -> Option<Vec<u8>> {
        let c = self.codes.lock().unwrap();
        c.get(lookup).filter(|x| x.expires > Instant::now()).map(|x| x.blob.clone())
    }
}

pub fn new_hub(upstream: Option<&str>) -> Arc<Hub> {
    Arc::new(Hub { upstream: upstream.map(|s| s.to_string()), tunnels: Mutex::new(HashMap::new()), codes: Mutex::new(HashMap::new()), gets: Mutex::new(HashMap::new()) })
}

pub fn is_relay_frame(f: &[u8]) -> bool {
    matches!(f.first(), Some(2..=5))
}

pub fn tunnel_count(hub: &Hub) -> usize {
    hub.tunnels.lock().unwrap().values().filter(|t| t.alive.load(Ordering::SeqCst)).count()
}

pub fn run(listen: &str, upstream: Option<&str>) -> Result<()> {
    let l = TcpListener::bind(listen).map_err(|e| err!("can't listen on {listen}: {e}"))?;
    match upstream {
        Some(s) => println!("relay listening on {listen}, forwarding to {s} (no logs kept)"),
        None => println!("relay listening on {listen} — hosts can connect through it and invite codes can be looked up (no logs kept; connections aren't encrypted, so a relay can read what it carries)"),
    }
    let hub = new_hub(upstream);
    for conn in l.incoming() {
        let Ok(c) = conn else { continue };
        let hub = hub.clone();
        std::thread::spawn(move || {
            let _ = serve(&hub, c);
        });
    }
    Ok(())
}

fn serve(hub: &Arc<Hub>, mut c: TcpStream) -> Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(120)))?;
    c.set_write_timeout(Some(Duration::from_secs(120)))?;
    let f = read_frame(&mut c)?;
    serve_frame(hub, c, f, None)
}

pub fn serve_frame(hub: &Arc<Hub>, mut c: TcpStream, f: Vec<u8>, local: Option<(&[u8; 32], &Handler)>) -> Result<()> {
    c.set_write_timeout(Some(Duration::from_secs(120)))?;
    let ip = c.peer_addr().map(|a| a.ip()).unwrap_or(IpAddr::from([0, 0, 0, 0]));
    match f.first() {
        Some(0) => write_frame(&mut c, b"ehiko relay 1"),
        Some(1) => {
            let up = hub.upstream.as_deref().ok_or_else(|| err!("no upstream"))?;
            let mut s = dial(up)?;
            write_frame(&mut s, &f)?;
            let resp = read_frame(&mut s)?;
            write_frame(&mut c, &resp)
        }
        Some(2) if f.len() > 33 => {
            let key: [u8; 32] = f[1..33].try_into().unwrap();
            if let Some((mine, h)) = local {
                if *mine == key {
                    return write_frame(&mut c, &h(&f[33..]).unwrap_or_default());
                }
            }
            let t = hub.tunnels.lock().unwrap().get(&key).cloned();
            let resp = match t {
                Some(t) => t.call(&f[33..]).unwrap_or_default(),
                None => Vec::new(),
            };
            write_frame(&mut c, &resp)
        }
        Some(3) if f.len() == 33 => {
            let key: [u8; 32] = f[1..33].try_into().unwrap();
            let challenge = rng::bytes32();
            write_frame(&mut c, &challenge)?;
            let sig = read_frame(&mut c)?;
            let sig: [u8; 64] = sig.as_slice().try_into().map_err(|_| err!("bad proof"))?;
            if !ed25519::verify(&key, &[TUNNEL_CONTEXT, &challenge[..]].concat(), &sig) {
                write_frame(&mut c, &[0])?;
                bail!("bad tunnel proof");
            }
            write_frame(&mut c, &[1])?;
            c.set_read_timeout(Some(Duration::from_secs(90)))?;
            let t = Arc::new(Tunnel { w: Mutex::new(c.try_clone()?), pending: Mutex::new(HashMap::new()), next: AtomicU64::new(1), alive: AtomicBool::new(true) });
            if let Some(old) = hub.tunnels.lock().unwrap().insert(key, t.clone()) {
                old.alive.store(false, Ordering::SeqCst);
            }
            let r = (|| -> Result<()> {
                loop {
                    let fr = read_frame(&mut c)?;
                    if fr.len() < 8 {
                        continue;
                    }
                    let id = u64::from_le_bytes(fr[..8].try_into().unwrap());
                    if id == 0 {
                        continue;
                    }
                    if let Some(tx) = t.pending.lock().unwrap().remove(&id) {
                        let _ = tx.send(fr[8..].to_vec());
                    }
                }
            })();
            t.alive.store(false, Ordering::SeqCst);
            let mut g = hub.tunnels.lock().unwrap();
            if g.get(&key).is_some_and(|x| Arc::ptr_eq(x, &t)) {
                g.remove(&key);
            }
            r
        }
        Some(4) if f.len() >= 1 + 16 + 32 + 4 => {
            let lookup: [u8; 16] = f[1..17].try_into().unwrap();
            let owner: [u8; 32] = f[17..49].try_into().unwrap();
            let ttl = u32::from_le_bytes(f[49..53].try_into().unwrap());
            let ok = hub.put(lookup, owner, ttl, f[53..].to_vec());
            write_frame(&mut c, &[ok as u8])
        }
        Some(5) if f.len() == 17 => {
            let lookup: [u8; 16] = f[1..17].try_into().unwrap();
            if !hub.allow_get(ip) {
                return write_frame(&mut c, &[0]);
            }
            match hub.get(&lookup) {
                Some(b) => write_frame(&mut c, &[&[1u8][..], &b].concat()),
                None => write_frame(&mut c, &[0]),
            }
        }
        _ => bail!("unknown relay frame"),
    }
}

pub fn check(relay: &str) -> Result<()> {
    let mut s = dial(relay)?;
    write_frame(&mut s, &[0])?;
    let r = read_frame(&mut s)?;
    if !r.starts_with(b"ehiko relay") {
        bail!("{relay} answered, but it isn't an ehiko relay");
    }
    Ok(())
}

pub fn put_code(relay: &str, lookup: &[u8; 16], owner: &[u8; 32], ttl: u32, blob: &[u8]) -> Result<()> {
    let mut s = dial(relay)?;
    let mut f = vec![4u8];
    f.extend_from_slice(lookup);
    f.extend_from_slice(owner);
    f.extend_from_slice(&ttl.to_le_bytes());
    f.extend_from_slice(blob);
    write_frame(&mut s, &f)?;
    match read_frame(&mut s)?.first() {
        Some(1) => Ok(()),
        _ => bail!("the relay at {relay} didn't accept the invite code"),
    }
}

pub fn get_code(relay: &str, lookup: &[u8; 16]) -> Result<Option<Vec<u8>>> {
    let mut s = dial(relay)?;
    let mut f = vec![5u8];
    f.extend_from_slice(lookup);
    write_frame(&mut s, &f)?;
    let r = read_frame(&mut s)?;
    Ok(if r.first() == Some(&1) { Some(r[1..].to_vec()) } else { None })
}

pub type Handler = Arc<dyn Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync>;

pub fn route(relay: &str, key: &[u8; 32]) -> String {
    format!("{relay}#{}", hex(key))
}

pub struct TunnelStatus {
    pub connected: AtomicBool,
    pub stop: AtomicBool,
}

pub fn keep_tunnel(relay: String, key: SigningKey, handler: Handler) {
    keep_tunnel_with(relay, key, handler, true);
}

pub fn keep_tunnel_with(relay: String, key: SigningKey, handler: Handler, chatty: bool) -> Arc<TunnelStatus> {
    let status = Arc::new(TunnelStatus { connected: AtomicBool::new(false), stop: AtomicBool::new(false) });
    let st = status.clone();
    std::thread::spawn(move || {
        let mut announced = !chatty;
        let mut warned = !chatty;
        loop {
            if st.stop.load(Ordering::SeqCst) {
                break;
            }
            let r = (|| -> Result<()> {
                let mut c = dial(&relay)?;
                let mut f = vec![3u8];
                f.extend_from_slice(&key.public);
                write_frame(&mut c, &f)?;
                let challenge = read_frame(&mut c)?;
                write_frame(&mut c, &key.sign(&[TUNNEL_CONTEXT, &challenge[..]].concat()))?;
                if read_frame(&mut c)?.first() != Some(&1) {
                    bail!("the relay refused this host");
                }
                c.set_read_timeout(Some(Duration::from_secs(120)))?;
                if !announced {
                    println!("connected to the relay {relay} — teammates outside this network can reach this host through it");
                    announced = true;
                }
                warned = !chatty;
                st.connected.store(true, Ordering::SeqCst);
                let w = Arc::new(Mutex::new(c.try_clone()?));
                let alive = Arc::new(AtomicBool::new(true));
                {
                    let w = w.clone();
                    let alive = alive.clone();
                    let st2 = st.clone();
                    std::thread::spawn(move || {
                        while alive.load(Ordering::SeqCst) {
                            if st2.stop.load(Ordering::SeqCst) {
                                let _ = w.lock().unwrap().shutdown(std::net::Shutdown::Both);
                                break;
                            }
                            std::thread::sleep(Duration::from_secs(20));
                            if write_frame(&mut w.lock().unwrap(), &0u64.to_le_bytes()).is_err() {
                                break;
                            }
                        }
                    });
                }
                let out = (|| -> Result<()> {
                    loop {
                        let fr = read_frame(&mut c)?;
                        if fr.len() < 8 {
                            continue;
                        }
                        let id: [u8; 8] = fr[..8].try_into().unwrap();
                        let payload = fr[8..].to_vec();
                        let w = w.clone();
                        let h = handler.clone();
                        std::thread::spawn(move || {
                            let resp = h(&payload).unwrap_or_default();
                            let mut f = id.to_vec();
                            f.extend_from_slice(&resp);
                            let _ = write_frame(&mut w.lock().unwrap(), &f);
                        });
                    }
                })();
                alive.store(false, Ordering::SeqCst);
                st.connected.store(false, Ordering::SeqCst);
                out
            })();
            if let Err(e) = r {
                if !warned {
                    eprintln!("relay {relay}: {e} — retrying in the background");
                    warned = true;
                }
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
    status
}
