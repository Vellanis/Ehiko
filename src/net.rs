use crate::crypto::ed25519::SigningKey;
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
    let why = match last {
        Some(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => "nothing is listening there".to_string(),
        Some(e) if e.kind() == std::io::ErrorKind::TimedOut => "no answer".to_string(),
        Some(e) => e.to_string(),
        None => "no address".to_string(),
    };
    Err(err!("can't reach {addr}: {why}"))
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

const CLOCK_SLACK: u64 = 24 * 3600;

static READER: std::sync::Mutex<Option<SigningKey>> = std::sync::Mutex::new(None);

pub fn set_reader(key: &SigningKey) {
    *READER.lock().unwrap() = Some(key.clone());
}

pub fn reader() -> Option<SigningKey> {
    READER.lock().unwrap().clone()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn request_message(server_pub: &[u8; 32], time: u64, nonce: &[u8; 16], body: &[u8]) -> [u8; 32] {
    crate::crypto::blake3::hash_parts("ehiko 2026 request", &[server_pub, &time.to_le_bytes(), nonce, body])
}

fn response_message(server_pub: &[u8; 32], nonce: &[u8; 16], resp: &[u8]) -> [u8; 32] {
    crate::crypto::blake3::hash_parts("ehiko 2026 response", &[server_pub, nonce, resp])
}

fn is_read(req: &Req) -> bool {
    matches!(req, Req::Blocks { .. } | Req::Head | Req::Mesh { .. })
}

pub fn build_request(server_pub: &[u8; 32], body: &[u8], reader: Option<&SigningKey>) -> ([u8; 16], Vec<u8>) {
    let nonce: [u8; 16] = crate::crypto::rng::bytes32()[..16].try_into().unwrap();
    let time = now_secs();
    let (who, sig) = match reader {
        Some(k) => (k.public, k.sign(&request_message(server_pub, time, &nonce, body))),
        None => ([0u8; 32], [0u8; 64]),
    };
    let mut p = Vec::with_capacity(1 + 16 + 8 + 32 + 64 + body.len());
    p.push(2u8);
    p.extend_from_slice(&nonce);
    p.extend_from_slice(&time.to_le_bytes());
    p.extend_from_slice(&who);
    p.extend_from_slice(&sig);
    p.extend_from_slice(body);
    (nonce, p)
}

pub fn serve(key: &SigningKey, payload: &[u8], handle: impl FnOnce(Req, Option<[u8; 32]>) -> Resp) -> Result<Vec<u8>> {
    match payload.first() {
        Some(2) => {
            if payload.len() < 1 + 16 + 8 + 32 + 64 {
                bail!("request too short");
            }
            let nonce: [u8; 16] = payload[1..17].try_into().unwrap();
            let time = u64::from_le_bytes(payload[17..25].try_into().unwrap());
            let who: [u8; 32] = payload[25..57].try_into().unwrap();
            let sig: [u8; 64] = payload[57..121].try_into().unwrap();
            let body = &payload[121..];
            let reader = if who == [0u8; 32] {
                None
            } else {
                if now_secs().abs_diff(time) > CLOCK_SLACK {
                    bail!("this computer's clock is more than a day off from the host's");
                }
                if !crate::crypto::ed25519::verify(&who, &request_message(&key.public, time, &nonce, body), &sig) {
                    bail!("request signature invalid");
                }
                Some(who)
            };
            let resp = handle(Req::decode(body)?, reader).encode();
            let mut out = key.sign(&response_message(&key.public, &nonce, &resp)).to_vec();
            out.extend_from_slice(&resp);
            Ok(out)
        }
        _ => bail!("old request format: update ehiko on both computers"),
    }
}

pub fn open_response(server_pub: &[u8; 32], nonce: &[u8; 16], resp: &[u8]) -> Result<Resp> {
    if resp.len() < 64 {
        bail!("response too short");
    }
    let sig: [u8; 64] = resp[..64].try_into().unwrap();
    if !crate::crypto::ed25519::verify(server_pub, &response_message(server_pub, nonce, &resp[64..]), &sig) {
        bail!("response isn't signed by the expected host (wrong server key?)");
    }
    Resp::decode(&resp[64..])
}

impl Endpoint {
    pub fn call(&self, req: &Req, anonymous: bool) -> Result<Resp> {
        let reader = if is_read(req) { reader() } else { None };
        self.send(req, anonymous, reader.as_ref())
    }

    pub fn call_as(&self, req: &Req, key: &SigningKey) -> Result<Resp> {
        self.send(req, false, Some(key))
    }

    fn send(&self, req: &Req, anonymous: bool, reader: Option<&SigningKey>) -> Result<Resp> {
        let _wait = crate::util::spin("talking to your team's host");
        let addr = if anonymous && reader.is_none() { self.relay.as_deref().unwrap_or(&self.server) } else { &self.server };
        let (nonce, payload) = build_request(&self.server_pub, &req.encode(), reader);
        let mut frame = vec![1u8];
        frame.extend_from_slice(&payload);
        let resp = exchange(addr, &frame)?;
        match open_response(&self.server_pub, &nonce, &resp)? {
            Resp::Err(m) => bail!("server: {m}"),
            r => Ok(r),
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
    fn plain_requests_are_signed_both_ways() {
        let host = SigningKey::generate();
        let me = SigningKey::generate();
        let (nonce, p) = build_request(&host.public, &Req::Head.encode(), Some(&me));
        let resp = serve(&host, &p, |r, who| if matches!(r, Req::Head) && who == Some(me.public) { Resp::Err("got head".into()) } else { Resp::Err("other".into()) }).unwrap();
        assert!(matches!(open_response(&host.public, &nonce, &resp).unwrap(), Resp::Err(m) if m == "got head"));
        assert!(open_response(&SigningKey::generate().public, &nonce, &resp).is_err());
        assert!(open_response(&host.public, &[9; 16], &resp).is_err());
        let (n2, anon) = build_request(&host.public, &Req::Head.encode(), None);
        let r2 = serve(&host, &anon, |_, who| Resp::Err(format!("{}", who.is_some()))).unwrap();
        assert!(matches!(open_response(&host.public, &n2, &r2).unwrap(), Resp::Err(m) if m == "false"));
        let mut bad = p.clone();
        let n = bad.len();
        bad[n - 1] ^= 1;
        assert!(serve(&host, &bad, |_, _| Resp::Ok).is_err());
        let (_, other_host) = build_request(&SigningKey::generate().public, &Req::Head.encode(), Some(&me));
        assert!(serve(&host, &other_host, |_, _| Resp::Ok).is_err());
        assert!(serve(&host, &[7u8], |_, _| Resp::Ok).is_err());
    }
}
