use crate::crypto::seal;
use crate::crypto::ed25519::SigningKey;
use crate::crypto::{Point, Scalar};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const MAX_FRAME: usize = 512 << 20;

pub fn write_frame(s: &mut TcpStream, b: &[u8]) -> Result<()> {
    s.write_all(&(b.len() as u32).to_le_bytes())?;
    s.write_all(b)?;
    s.flush()?;
    Ok(())
}

pub fn read_frame(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut l = [0u8; 4];
    s.read_exact(&mut l)?;
    let n = u32::from_le_bytes(l) as usize;
    if n > MAX_FRAME {
        bail!("frame too large");
    }
    let mut b = vec![0u8; n];
    s.read_exact(&mut b)?;
    Ok(b)
}

pub fn dial(addr: &str) -> Result<TcpStream> {
    use std::net::ToSocketAddrs;
    let secs = std::env::var("EHIKO_CONNECT_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let addrs: Vec<std::net::SocketAddr> = addr.to_socket_addrs().map_err(|e| err!("can't reach {addr}: {e}"))?.collect();
    let mut last = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(secs)) {
            Ok(s) => {
                s.set_read_timeout(Some(Duration::from_secs(120)))?;
                s.set_write_timeout(Some(Duration::from_secs(120)))?;
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(err!("can't reach {addr}: {}", last.map(|e| e.to_string()).unwrap_or_else(|| "no address".into())))
}

fn connect(addr: &str) -> Result<TcpStream> {
    dial(addr)
}

pub fn split_route(addr: &str) -> Option<(&str, [u8; 32])> {
    let (relay, key) = addr.rsplit_once('#')?;
    Some((relay, crate::util::unhex32(key)?))
}

fn exchange_one(addr: &str, frame: &[u8]) -> Result<Vec<u8>> {
    match split_route(addr) {
        Some((relay, key)) => {
            let mut s = connect(relay)?;
            let mut f = Vec::with_capacity(frame.len() + 33);
            f.push(2);
            f.extend_from_slice(&key);
            f.extend_from_slice(frame);
            write_frame(&mut s, &f)?;
            let resp = read_frame(&mut s)?;
            if resp.is_empty() {
                bail!("can't reach the team's host through the relay at {relay}: it isn't connected right now");
            }
            Ok(resp)
        }
        None => {
            let mut s = connect(addr)?;
            write_frame(&mut s, frame)?;
            read_frame(&mut s)
        }
    }
}

static PREFERRED: std::sync::Mutex<Vec<(String, usize)>> = std::sync::Mutex::new(Vec::new());

pub fn exchange(addr: &str, frame: &[u8]) -> Result<Vec<u8>> {
    let options: Vec<&str> = addr.split('|').filter(|a| !a.is_empty()).collect();
    if options.len() <= 1 {
        return exchange_one(addr, frame);
    }
    let start = PREFERRED.lock().unwrap().iter().find(|(a, _)| a == addr).map(|(_, i)| *i).unwrap_or(0);
    let mut last = None;
    for k in 0..options.len() {
        let i = (start + k) % options.len();
        match exchange_one(options[i], frame) {
            Ok(r) => {
                let mut p = PREFERRED.lock().unwrap();
                p.retain(|(a, _)| a != addr);
                p.push((addr.to_string(), i));
                return Ok(r);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap())
}

pub fn first_address(addr: &str) -> &str {
    addr.split('|').next().unwrap_or(addr)
}

pub fn describe(addr: &str) -> String {
    let a = first_address(addr);
    match split_route(a) {
        Some((relay, _)) => format!("through the relay {relay}"),
        None => a.to_string(),
    }
}

#[derive(Clone, Debug)]
pub enum Req {
    RegisterStart { account: String, blinded: [u8; 32] },
    RegisterFinish { account: String, pubkey: [u8; 32], envelope: Vec<u8>, m_kib: u32, t_cost: u32 },
    LoginStart { account: String, blinded: [u8; 32] },
    RecoverStart { account: String, blinded: [u8; 32], sig: [u8; 64] },
    RecoverFinish { account: String, envelope: Vec<u8>, m_kib: u32, t_cost: u32, sig: [u8; 64] },
    Submit { entry: Vec<u8> },
    Blocks { from: u64, max: u32 },
    Head,
    IssueTokens { pubkey: [u8; 32], epoch: u64, window: u64, blinded: Vec<[u8; 32]>, sig: [u8; 64] },
    Consensus { msg: Vec<u8> },
    Mesh { msg: Vec<u8> },
    Model { msg: Vec<u8> },
}

pub fn token_request_message(pubkey: &[u8; 32], epoch: u64, window: u64, blinded: &[[u8; 32]]) -> Vec<u8> {
    let mut m = b"ehiko tokens".to_vec();
    m.extend_from_slice(pubkey);
    m.extend_from_slice(&epoch.to_le_bytes());
    m.extend_from_slice(&window.to_le_bytes());
    for b in blinded {
        m.extend_from_slice(b);
    }
    m
}

#[derive(Clone, Debug)]
pub enum Resp {
    Ok,
    Err(String),
    Evaluated { evaluated: [u8; 32] },
    Login { evaluated: [u8; 32], envelope: Vec<u8>, m_kib: u32, t_cost: u32 },
    Accepted { height: u64 },
    Blocks(Vec<Vec<u8>>),
    Head { height: u64, block: Option<Vec<u8>> },
    Tokens { evaluated: Vec<[u8; 32]>, c: [u8; 32], z: [u8; 32] },
    Mesh(Vec<u8>),
    Model(Vec<u8>),
}

impl Req {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            Req::RegisterStart { account, blinded } => {
                e.u8(1).str(account).raw(blinded);
            }
            Req::RegisterFinish { account, pubkey, envelope, m_kib, t_cost } => {
                e.u8(2).str(account).raw(pubkey).bytes(envelope).u32(*m_kib).u32(*t_cost);
            }
            Req::LoginStart { account, blinded } => {
                e.u8(3).str(account).raw(blinded);
            }
            Req::RecoverStart { account, blinded, sig } => {
                e.u8(4).str(account).raw(blinded).raw(sig);
            }
            Req::RecoverFinish { account, envelope, m_kib, t_cost, sig } => {
                e.u8(5).str(account).bytes(envelope).u32(*m_kib).u32(*t_cost).raw(sig);
            }
            Req::Submit { entry } => {
                e.u8(6).bytes(entry);
            }
            Req::Blocks { from, max } => {
                e.u8(7).u64(*from).u32(*max);
            }
            Req::Head => {
                e.u8(8);
            }
            Req::IssueTokens { pubkey, epoch, window, blinded, sig } => {
                e.u8(9).raw(pubkey).u64(*epoch).u64(*window).u32(blinded.len() as u32);
                for b in blinded {
                    e.raw(b);
                }
                e.raw(sig);
            }
            Req::Consensus { msg } => {
                e.u8(10).bytes(msg);
            }
            Req::Mesh { msg } => {
                e.u8(11).bytes(msg);
            }
            Req::Model { msg } => {
                e.u8(12).bytes(msg);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Req> {
        let mut d = Dec::new(b);
        let sig = |d: &mut Dec| -> Result<[u8; 64]> { Ok(d.raw(64)?.try_into().unwrap()) };
        let r = match d.u8()? {
            1 => Req::RegisterStart { account: d.str()?, blinded: d.arr32()? },
            2 => Req::RegisterFinish { account: d.str()?, pubkey: d.arr32()?, envelope: d.bytes()?, m_kib: d.u32()?, t_cost: d.u32()? },
            3 => Req::LoginStart { account: d.str()?, blinded: d.arr32()? },
            4 => Req::RecoverStart { account: d.str()?, blinded: d.arr32()?, sig: sig(&mut d)? },
            5 => Req::RecoverFinish { account: d.str()?, envelope: d.bytes()?, m_kib: d.u32()?, t_cost: d.u32()?, sig: sig(&mut d)? },
            6 => Req::Submit { entry: d.bytes()? },
            7 => Req::Blocks { from: d.u64()?, max: d.u32()? },
            8 => Req::Head,
            9 => {
                let pubkey = d.arr32()?;
                let epoch = d.u64()?;
                let window = d.u64()?;
                let n = d.u32()? as usize;
                if n > 256 {
                    bail!("too many tokens requested");
                }
                let blinded = (0..n).map(|_| d.arr32()).collect::<Result<_>>()?;
                Req::IssueTokens { pubkey, epoch, window, blinded, sig: sig(&mut d)? }
            }
            10 => Req::Consensus { msg: d.bytes()? },
            11 => Req::Mesh { msg: d.bytes()? },
            12 => Req::Model { msg: d.bytes()? },
            k => bail!("unknown request {k}"),
        };
        d.finish()?;
        Ok(r)
    }
}

impl Resp {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            Resp::Ok => {
                e.u8(1);
            }
            Resp::Err(m) => {
                e.u8(2).str(m);
            }
            Resp::Evaluated { evaluated } => {
                e.u8(3).raw(evaluated);
            }
            Resp::Login { evaluated, envelope, m_kib, t_cost } => {
                e.u8(4).raw(evaluated).bytes(envelope).u32(*m_kib).u32(*t_cost);
            }
            Resp::Accepted { height } => {
                e.u8(5).u64(*height);
            }
            Resp::Blocks(bs) => {
                e.u8(6).u32(bs.len() as u32);
                for b in bs {
                    e.bytes(b);
                }
            }
            Resp::Head { height, block } => {
                e.u8(7).u64(*height);
                match block {
                    Some(b) => {
                        e.u8(1).bytes(b);
                    }
                    None => {
                        e.u8(0);
                    }
                }
            }
            Resp::Tokens { evaluated, c, z } => {
                e.u8(8).u32(evaluated.len() as u32);
                for p in evaluated {
                    e.raw(p);
                }
                e.raw(c).raw(z);
            }
            Resp::Mesh(b) => {
                e.u8(9).bytes(b);
            }
            Resp::Model(b) => {
                e.u8(10).bytes(b);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Resp> {
        let mut d = Dec::new(b);
        let r = match d.u8()? {
            1 => Resp::Ok,
            2 => Resp::Err(d.str()?),
            3 => Resp::Evaluated { evaluated: d.arr32()? },
            4 => Resp::Login { evaluated: d.arr32()?, envelope: d.bytes()?, m_kib: d.u32()?, t_cost: d.u32()? },
            5 => Resp::Accepted { height: d.u64()? },
            6 => {
                let n = d.u32()? as usize;
                Resp::Blocks((0..n).map(|_| d.bytes()).collect::<Result<_>>()?)
            }
            7 => {
                let height = d.u64()?;
                let block = match d.u8()? {
                    0 => None,
                    _ => Some(d.bytes()?),
                };
                Resp::Head { height, block }
            }
            8 => {
                let n = d.u32()? as usize;
                if n > 256 {
                    bail!("too many tokens");
                }
                let evaluated = (0..n).map(|_| d.arr32()).collect::<Result<_>>()?;
                Resp::Tokens { evaluated, c: d.arr32()?, z: d.arr32()? }
            }
            9 => Resp::Mesh(d.bytes()?),
            10 => Resp::Model(d.bytes()?),
            k => bail!("unknown response {k}"),
        };
        d.finish()?;
        Ok(r)
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub server: String,
    pub relay: Option<String>,
    pub server_pub: [u8; 32],
}

const STALE: &[u8] = b"ehiko stale session";
const ROTATE: Duration = Duration::from_secs(600);
const CLIENT_TTL: Duration = Duration::from_secs(300);

struct SessionKey {
    xpub: [u8; 32],
    x: Scalar,
    ek: Vec<u8>,
    dk: Vec<u8>,
    sig: [u8; 64],
    made: std::time::Instant,
}

impl Drop for SessionKey {
    fn drop(&mut self) {
        for b in self.dk.iter_mut() {
            *b = 0;
        }
    }
}

#[derive(Default)]
pub struct Sessions {
    keys: std::sync::Mutex<Vec<SessionKey>>,
}

fn session_message(xpub: &[u8; 32], ek: &[u8]) -> Vec<u8> {
    [b"ehiko 2026 session key".as_slice(), xpub, ek].concat()
}

fn session_keys(dh: &Point, eph: &[u8; 32], xpub: &[u8; 32], kem_key: &[u8; 32], kem_ct: &[u8], server_pub: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let d = dh.compress();
    let parts: [&[u8]; 6] = [&d, eph, xpub, kem_key, kem_ct, server_pub];
    (crate::crypto::blake3::hash_parts("ehiko 2026 session request", &parts), crate::crypto::blake3::hash_parts("ehiko 2026 session response", &parts))
}

impl Sessions {
    fn fresh(key: &SigningKey) -> SessionKey {
        let x = Scalar::random();
        let xpub = Point::mul_base(&x).compress();
        let (ek, dk) = crate::crypto::mlkem::keygen_from_seed(&crate::crypto::rng::bytes64());
        let sig = key.sign(&session_message(&xpub, &ek));
        SessionKey { xpub, x, ek, dk, sig, made: std::time::Instant::now() }
    }

    fn rotate(&self, key: &SigningKey) {
        let mut k = self.keys.lock().unwrap();
        if k.first().map(|s| s.made.elapsed() >= ROTATE).unwrap_or(true) {
            k.insert(0, Sessions::fresh(key));
            k.truncate(2);
        }
    }

    pub fn serve(&self, key: &SigningKey, payload: &[u8], handle: impl FnOnce(Req) -> Resp) -> Result<Vec<u8>> {
        self.rotate(key);
        match payload.first() {
            Some(0) => {
                let k = self.keys.lock().unwrap();
                let s = &k[0];
                let mut e = Enc::new();
                e.raw(&s.xpub).bytes(&s.ek).raw(&s.sig);
                Ok(e.finish())
            }
            Some(1) => {
                let ct_len = crate::crypto::mlkem::CT_LEN;
                if payload.len() < 1 + 32 + ct_len + 32 + 24 + 16 {
                    bail!("request too short");
                }
                let xpub: [u8; 32] = payload[1..33].try_into().unwrap();
                let kem_ct = &payload[33..33 + ct_len];
                let rest = &payload[33 + ct_len..];
                let eph: [u8; 32] = rest[..32].try_into().unwrap();
                let nonce: [u8; 24] = rest[32..56].try_into().unwrap();
                let found = {
                    let k = self.keys.lock().unwrap();
                    k.iter().find(|s| s.xpub == xpub).map(|s| (s.x.clone(), s.dk.clone()))
                };
                let Some((x, dk)) = found else { return Ok(STALE.to_vec()) };
                let e = Point::decode_checked(&eph)?;
                let kem_key = crate::crypto::mlkem::decaps(&dk, kem_ct)?;
                let (k, rk) = session_keys(&e.mul(&x), &eph, &xpub, &kem_key, kem_ct, &key.public);
                let plain = crate::crypto::chacha::open(&k, &nonce, b"ehiko request", &rest[56..])?;
                let req = Req::decode(&plain)?;
                Ok(seal::sym_seal(&rk, b"ehiko response", &handle(req).encode()))
            }
            _ => bail!("old request format: update ehiko on both computers"),
        }
    }
}

static CLIENT_SESSIONS: std::sync::Mutex<Vec<(String, [u8; 32], [u8; 32], Vec<u8>, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn client_session(addr: &str, server_pub: &[u8; 32], fresh: bool) -> Result<([u8; 32], Vec<u8>)> {
    if !fresh {
        let c = CLIENT_SESSIONS.lock().unwrap();
        if let Some((_, _, x, ek, t)) = c.iter().find(|(a, k, _, _, t)| a == addr && k == server_pub && t.elapsed() < CLIENT_TTL) {
            let _ = t;
            return Ok((*x, ek.clone()));
        }
    }
    let b = exchange(addr, &[1u8, 0u8])?;
    let mut d = Dec::new(&b);
    let xpub = d.arr32()?;
    let ek = d.bytes()?;
    let sig: [u8; 64] = d.raw(64)?.try_into().map_err(|_| err!("bad session offer"))?;
    if !crate::crypto::ed25519::verify(server_pub, &session_message(&xpub, &ek), &sig) || ek.len() != crate::crypto::mlkem::EK_LEN {
        bail!("the server's session key isn't signed by its pinned key");
    }
    let mut c = CLIENT_SESSIONS.lock().unwrap();
    c.retain(|(a, k, _, _, _)| !(a == addr && k == server_pub));
    c.push((addr.to_string(), *server_pub, xpub, ek.clone(), std::time::Instant::now()));
    Ok((xpub, ek))
}

fn build_request(xpub: &[u8; 32], ek: &[u8], server_pub: &[u8; 32], body: &[u8]) -> Result<(Vec<u8>, [u8; 32])> {
    let x = Point::decode_checked(xpub)?;
    let (kem_key, kem_ct) = crate::crypto::mlkem::encaps(ek)?;
    let e = Scalar::random();
    let eph = Point::mul_base(&e).compress();
    let (k, rk) = session_keys(&x.mul(&e), &eph, xpub, &kem_key, &kem_ct, server_pub);
    let nonce = crate::crypto::rng::bytes24();
    let mut p = Vec::with_capacity(1 + 32 + kem_ct.len() + 56 + body.len() + 16);
    p.push(1u8);
    p.extend_from_slice(xpub);
    p.extend_from_slice(&kem_ct);
    p.extend_from_slice(&eph);
    p.extend_from_slice(&nonce);
    p.extend_from_slice(&crate::crypto::chacha::seal(&k, &nonce, b"ehiko request", body));
    Ok((p, rk))
}

impl Endpoint {
    pub fn call(&self, req: &Req, anonymous: bool) -> Result<Resp> {
        let addr = if anonymous { self.relay.as_deref().unwrap_or(&self.server) } else { &self.server };
        let body = req.encode();
        let mut fresh = false;
        loop {
            let (xpub, ek) = client_session(addr, &self.server_pub, fresh)?;
            let (payload, rk) = build_request(&xpub, &ek, &self.server_pub, &body)?;
            let mut frame = vec![1u8];
            frame.extend_from_slice(&payload);
            let resp = exchange(addr, &frame)?;
            if resp == STALE && !fresh {
                fresh = true;
                continue;
            }
            let plain = seal::sym_open(&rk, b"ehiko response", &resp).map_err(|_| err!("response failed authentication (wrong server key?)"))?;
            return match Resp::decode(&plain)? {
                Resp::Err(m) => bail!("server: {m}"),
                r => Ok(r),
            };
        }
    }
}

pub fn hello(addr: &str) -> Result<([u8; 32], String)> {
    let b = exchange(addr, &[0u8])?;
    let mut d = Dec::new(&b);
    Ok((d.arr32()?, d.str()?))
}

pub fn hello_reply(server_pub: &[u8; 32], org: &str) -> Vec<u8> {
    let mut e = Enc::new();
    e.raw(server_pub).str(org);
    e.finish()
}

pub fn run_relay(listen: &str, server: &str) -> Result<()> {
    crate::relay::run(listen, Some(server))
}

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn session_roundtrip_stale_and_wrong_signer() {
        let key = SigningKey::generate();
        let srv = Sessions::default();
        let offer = srv.serve(&key, &[0u8], |_| Resp::Err("x".into())).unwrap();
        let mut d = Dec::new(&offer);
        let xpub = d.arr32().unwrap();
        let ek = d.bytes().unwrap();
        let sig: [u8; 64] = d.raw(64).unwrap().try_into().unwrap();
        assert!(crate::crypto::ed25519::verify(&key.public, &session_message(&xpub, &ek), &sig));
        assert!(!crate::crypto::ed25519::verify(&SigningKey::generate().public, &session_message(&xpub, &ek), &sig));
        let (p, rk) = build_request(&xpub, &ek, &key.public, &Req::Head.encode()).unwrap();
        let resp = srv.serve(&key, &p, |r| if matches!(r, Req::Head) { Resp::Err("got head".into()) } else { Resp::Err("other".into()) }).unwrap();
        let plain = seal::sym_open(&rk, b"ehiko response", &resp).unwrap();
        assert!(matches!(Resp::decode(&plain).unwrap(), Resp::Err(m) if m == "got head"));
        let other = Point::mul_base(&Scalar::random()).compress();
        let (p2, _) = build_request(&other, &ek, &key.public, &Req::Head.encode()).unwrap();
        assert_eq!(srv.serve(&key, &p2, |_| Resp::Err("x".into())).unwrap(), STALE);
        let mut bad = p.clone();
        let n = bad.len();
        bad[n - 1] ^= 1;
        assert!(srv.serve(&key, &bad, |_| Resp::Err("x".into())).is_err());
        assert!(srv.serve(&key, &[7u8], |_| Resp::Err("x".into())).is_err());
    }
}
