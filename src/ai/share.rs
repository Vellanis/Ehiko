use super::models::{chat, msg, Kind, Model, Msg, Opts};
use crate::crypto::blake3::hash_parts;
use crate::crypto::ed25519::SigningKey;
use crate::crypto::ring::{self, RingProof};
use crate::crypto::Point;
use crate::json::{self, n, obj, s, Value};
use crate::net::{self, Endpoint, Req, Resp, Sessions};
use crate::repo::Repo;
use crate::util::{hex, unhex32, Dec, Enc, Result};
use crate::{bail, err};
use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FRESH_SECS: u64 = 300;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn signed_message(server: &[u8; 32], ts: u64, nonce: &[u8], body: &[u8]) -> Vec<u8> {
    hash_parts("ehiko 2026 shared model request", &[server, &ts.to_le_bytes(), nonce, body]).to_vec()
}

pub fn parse_code(code: &str) -> Result<(String, [u8; 32])> {
    let (addr, key) = code.trim().rsplit_once('/').ok_or_else(|| err!("a share code looks like 192.168.1.20:7290/KEY"))?;
    let key = unhex32(key).ok_or_else(|| err!("the key part of the share code isn't right"))?;
    Ok((addr.to_string(), key))
}

fn request_body(msgs: &[Msg], o: &Opts) -> String {
    obj(vec![
        ("messages", Value::Arr(msgs.iter().map(|x| obj(vec![("role", s(&x.role)), ("content", s(&x.content))])).collect())),
        ("temperature", n(o.temperature)),
        ("json", Value::Bool(o.json)),
        ("max_tokens", n(o.max_tokens as f64)),
    ])
    .to_json()
}

pub fn build(r: &Repo, ring_keys: &[Point], server: &[u8; 32], body: &[u8]) -> Result<Vec<u8>> {
    let me = Point::mul_base(&r.id.secret());
    let idx = ring_keys.iter().position(|p| p.eq(&me)).ok_or_else(|| err!("you aren't a member of this team, so you can't use its shared models"))?;
    let ts = now();
    let nonce = crate::crypto::rng::bytes32();
    let m = signed_message(server, ts, &nonce[..16], body);
    let proof = ring::sign(&m, ring_keys, idx, &r.id.secret(), &[], None)?;
    let mut e = Enc::new();
    e.u64(ts).raw(&nonce[..16]).bytes(body);
    proof.encode(&mut e);
    Ok(e.finish())
}

pub fn call(m: &Model, msgs: &[Msg], o: &Opts) -> Result<String> {
    let (addr, key) = parse_code(&m.url)?;
    let mut r = crate::cli::open_repo().map_err(|_| err!("{} is shared inside a team. Run this inside that team's project folder", m.name))?;
    let v = crate::client::replay(&mut r)?;
    let everyone = v.org.ring(&[crate::chain::EVERYONE.to_string()]);
    let body = request_body(msgs, o);
    let payload = build(&r, &everyone, &key, body.as_bytes())?;
    let ep = Endpoint { server: addr.clone(), relay: None, server_pub: key };
    match ep.call(&Req::Model { msg: payload }, false).map_err(|e| err!("the shared model at {addr} didn't answer: {}", e.0))? {
        Resp::Model(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        _ => bail!("unexpected answer from the shared model"),
    }
}

pub struct ShareServer {
    pub key: SigningKey,
    sessions: Sessions,
    model: Model,
    ring: Box<dyn Fn() -> Vec<Point> + Send + Sync>,
    seen: Mutex<HashMap<[u8; 16], u64>>,
    turn: Mutex<()>,
    pub served: Mutex<u64>,
}

impl ShareServer {
    pub fn new(key: SigningKey, model: Model, ring: Box<dyn Fn() -> Vec<Point> + Send + Sync>) -> ShareServer {
        ShareServer { key, sessions: Sessions::default(), model, ring, seen: Mutex::new(HashMap::new()), turn: Mutex::new(()), served: Mutex::new(0) }
    }

    fn check(&self, payload: &[u8]) -> Result<Value> {
        let mut d = Dec::new(payload);
        let ts = d.u64()?;
        let nonce: [u8; 16] = d.raw(16)?.try_into().map_err(|_| err!("bad request"))?;
        let body = d.bytes()?;
        let proof = RingProof::decode(&mut d)?;
        let t = now();
        if ts + FRESH_SECS < t || ts > t + FRESH_SECS {
            bail!("the request is too old; check the clocks of both computers");
        }
        {
            let mut seen = self.seen.lock().unwrap();
            seen.retain(|_, when| *when + 2 * FRESH_SECS > t);
            if seen.contains_key(&nonce) {
                bail!("this request was already answered");
            }
            seen.insert(nonce, t);
        }
        let ring_keys = (self.ring)();
        if ring_keys.is_empty() || !ring::verify(&signed_message(&self.key.public, ts, &nonce, &body), &ring_keys, &[], None, &proof) {
            bail!("only members of the team can use this model");
        }
        json::parse(&String::from_utf8_lossy(&body))
    }

    pub fn answer(&self, payload: &[u8]) -> Result<String> {
        let v = self.check(payload)?;
        let msgs: Vec<Msg> = v.get("messages").arr().iter().map(|m| msg(m.get("role").str().unwrap_or("user"), m.get("content").text())).collect();
        if msgs.is_empty() {
            bail!("empty request");
        }
        let o = Opts { temperature: v.get("temperature").num().unwrap_or(0.2).clamp(0.0, 2.0), json: v.get("json").bool().unwrap_or(false), max_tokens: v.get("max_tokens").num().unwrap_or(2048.0).clamp(16.0, 8192.0) as u32 };
        let _turn = self.turn.lock().unwrap();
        let out = chat(&self.model, &msgs, &o, &mut |_| {})?;
        *self.served.lock().unwrap() += 1;
        Ok(out)
    }

    pub fn handle_frame(&self, frame: &[u8]) -> Result<Vec<u8>> {
        match frame.first() {
            Some(1) => self.sessions.serve(&self.key, &frame[1..], |req| match req {
                Req::Model { msg } => match self.answer(&msg) {
                    Ok(t) => Resp::Model(t.into_bytes()),
                    Err(e) => Resp::Err(e.0),
                },
                _ => Resp::Err("this computer only shares an AI model".into()),
            }),
            _ => bail!("bad frame"),
        }
    }
}

pub fn lan_address() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("10.255.255.255:1").ok()?;
    let ip = s.local_addr().ok()?.ip();
    if ip.is_unspecified() || ip.is_loopback() { None } else { Some(ip.to_string()) }
}

pub fn share_key(r: &Repo) -> Result<SigningKey> {
    if let Some(b) = r.read_secret_opt("ai-share-key")? {
        if b.len() == 32 {
            return Ok(SigningKey::from_seed(&b[..32].try_into().unwrap()));
        }
    }
    let k = SigningKey::generate();
    r.write_secret("ai-share-key", &k.seed())?;
    Ok(k)
}

pub fn serve(r: &Repo, model: Model, listen: &str, public: Option<&str>) -> Result<()> {
    if model.kind == Kind::Shared {
        bail!("share a model that runs on this computer, not one shared by someone else");
    }
    super::models::available(&model).map_err(|e| err!("can't reach {}: {}", model.label(), e.0))?;
    let key = share_key(r)?;
    let root = r.root.clone();
    let cache: Arc<Mutex<(Vec<Point>, u64)>> = Arc::new(Mutex::new((Vec::new(), 0)));
    let ring_fn: Box<dyn Fn() -> Vec<Point> + Send + Sync> = Box::new(move || {
        let mut c = cache.lock().unwrap();
        if c.1 + 60 < now() || c.0.is_empty() {
            if let Ok(id) = crate::identity::load() {
                if let Ok(mut rr) = Repo::open(&root, id) {
                    let fresh = crate::client::update(&mut rr).map(|x| x.0).or_else(|_| crate::client::replay(&mut rr));
                    if let Ok(v) = fresh {
                        *c = (v.org.ring(&[crate::chain::EVERYONE.to_string()]), now());
                    }
                }
            }
        }
        c.0.clone()
    });
    let label = model.label();
    let srv = Arc::new(ShareServer::new(key, model, ring_fn));
    let l = TcpListener::bind(listen).map_err(|e| err!("can't listen on {listen}: {e}"))?;
    let port = l.local_addr()?.port();
    let host = public.map(|p| p.to_string()).or_else(|| lan_address().map(|ip| format!("{ip}:{port}"))).unwrap_or_else(|| format!("127.0.0.1:{port}"));
    let code = format!("{host}/{}", hex(&srv.key.public));
    println!("sharing {label} with your team");
    println!("teammates add it with:\n  ehiko ai add NAME {code} --shared");
    println!("only members of this team can use it, and you don't see which member asks. Press Ctrl+C to stop.");
    for conn in l.incoming() {
        let Ok(mut c) = conn else { continue };
        let srv = srv.clone();
        std::thread::spawn(move || {
            let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
            if let Ok(f) = net::read_frame(&mut c) {
                let _ = c.set_read_timeout(None);
                if let Ok(resp) = srv.handle_frame(&f) {
                    let _ = net::write_frame(&mut c, &resp);
                }
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Scalar;

    #[test]
    fn only_members_get_answers() {
        let members: Vec<Scalar> = (0..3).map(|_| Scalar::random()).collect();
        let ring_keys: Vec<Point> = members.iter().map(Point::mul_base).collect();
        let outsider = Scalar::random();
        let key = SigningKey::generate();
        let model = Model { name: "x".into(), kind: Kind::Ollama, url: "127.0.0.1:1".into(), model: "m".into(), remote: false, key_env: String::new() };
        let rk = ring_keys.clone();
        let srv = ShareServer::new(key, model, Box::new(move || rk.clone()));
        let body = request_body(&[msg("user", "hi")], &Opts::default());
        let sign_as = |secret: &Scalar, idx: usize, ts: u64, tag: u8| {
            let nonce = [tag; 16];
            let m = signed_message(&srv.key.public, ts, &nonce, body.as_bytes());
            let mut keys = ring_keys.clone();
            keys[idx] = Point::mul_base(secret);
            let proof = ring::sign(&m, &keys, idx, secret, &[], None).unwrap();
            let mut e = Enc::new();
            e.u64(ts).raw(&nonce).bytes(body.as_bytes());
            proof.encode(&mut e);
            e.finish()
        };
        let good = srv.check(&sign_as(&members[1], 1, now(), 1)).unwrap();
        assert_eq!(good.path(&["messages", "0", "content"]).str(), Some("hi"));
        assert!(srv.check(&sign_as(&members[2], 2, now(), 1)).unwrap_err().0.contains("already"));
        let out = sign_as(&outsider, 0, now(), 2);
        let mut tampered = out.clone();
        tampered[8] ^= 1;
        assert!(srv.check(&tampered).is_err());
        assert!(srv.check(&out).unwrap_err().0.contains("only members"));
        assert!(srv.check(&sign_as(&members[0], 0, now() - 1000, 3)).unwrap_err().0.contains("too old"));
        assert!(parse_code("10.0.0.5:7290/zz").is_err());
        let k = hex(&[9u8; 32]);
        assert_eq!(parse_code(&format!("10.0.0.5:7290/{k}")).unwrap(), ("10.0.0.5:7290".to_string(), [9u8; 32]));
    }

    fn setup() -> (Vec<Scalar>, Vec<Point>, ShareServer) {
        let members: Vec<Scalar> = (0..4).map(|_| Scalar::random()).collect();
        let ring_keys: Vec<Point> = members.iter().map(Point::mul_base).collect();
        let model = Model { name: "x".into(), kind: Kind::Ollama, url: "127.0.0.1:1".into(), model: "m".into(), remote: false, key_env: String::new() };
        let rk = ring_keys.clone();
        (members, ring_keys, ShareServer::new(SigningKey::generate(), model, Box::new(move || rk.clone())))
    }

    fn signed(server: &[u8; 32], ring_keys: &[Point], secret: &Scalar, idx: usize, ts: u64, nonce: [u8; 16], body: &[u8]) -> Vec<u8> {
        let m = signed_message(server, ts, &nonce, body);
        let proof = ring::sign(&m, ring_keys, idx, secret, &[], None).unwrap();
        let mut e = Enc::new();
        e.u64(ts).raw(&nonce).bytes(body);
        proof.encode(&mut e);
        e.finish()
    }

    #[test]
    fn requests_are_bound_to_body_server_and_time() {
        let (members, ring_keys, srv) = setup();
        let body = request_body(&[msg("user", "hi")], &Opts::default());
        let ok = signed(&srv.key.public, &ring_keys, &members[2], 2, now(), [1; 16], body.as_bytes());
        let mut swapped = ok.clone();
        let at = swapped.windows(2).position(|w| w == b"hi").unwrap();
        swapped[at] = b'H';
        let mut fresh = swapped.clone();
        fresh[8] = 9;
        assert!(srv.check(&fresh).unwrap_err().0.contains("only members"));
        let other = SigningKey::generate();
        let elsewhere = signed(&other.public, &ring_keys, &members[2], 2, now(), [2; 16], body.as_bytes());
        assert!(srv.check(&elsewhere).unwrap_err().0.contains("only members"));
        let future = signed(&srv.key.public, &ring_keys, &members[0], 0, now() + 3600, [3; 16], body.as_bytes());
        assert!(srv.check(&future).unwrap_err().0.contains("too old"));
        assert!(srv.check(&ok).is_ok());
        assert!(srv.check(&ok[..20]).is_err());
        let empty = request_body(&[], &Opts::default());
        let e = srv.answer(&signed(&srv.key.public, &ring_keys, &members[1], 1, now(), [4; 16], empty.as_bytes())).unwrap_err().0;
        assert!(e.contains("empty request"), "{e}");
        assert!(srv.handle_frame(&[0]).is_err());
        assert!(srv.handle_frame(&[]).is_err());
    }

    #[test]
    fn a_team_without_members_gets_nothing() {
        let (members, ring_keys, _) = setup();
        let model = Model { name: "x".into(), kind: Kind::Ollama, url: "127.0.0.1:1".into(), model: "m".into(), remote: false, key_env: String::new() };
        let srv = ShareServer::new(SigningKey::generate(), model, Box::new(Vec::new));
        let body = request_body(&[msg("user", "hi")], &Opts::default());
        let req = signed(&srv.key.public, &ring_keys, &members[0], 0, now(), [5; 16], body.as_bytes());
        assert!(srv.check(&req).unwrap_err().0.contains("only members"));
    }
}
