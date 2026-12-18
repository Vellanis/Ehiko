use crate::crypto::argon2::{argon2id, Params};
use crate::crypto::blake3;
use crate::crypto::{rng, seal};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WORDS: &str = "acorn amber anchor apple arrow aspen atlas autumn badge bamboo banjo barley basil beacon bean bear beaver berry birch bison blaze bloom blue boat bolt bonsai brave breeze brick bridge brook bubble buffalo butter cabin cactus camel candle canoe canyon carrot castle cedar cello chalk cherry chess chili cider citrus clay cliff clover cobalt cocoa comet copper coral cotton cougar coyote crane crater cricket crystal cypress daisy dawn delta denim desert dingo dolphin dove dragon dune eagle ember emerald falcon fern fiddle field finch fjord flame flint forest fossil fox frost galaxy garden garlic gecko ginger glacier globe goose granite grape gravel harbor hazel heron hickory honey horizon husky iceberg igloo indigo iris island ivory jade jaguar jasmine jelly jungle juniper kayak kettle kiwi koala lagoon lantern lava lemon lily lime linen lion lotus lunar lynx magnet mango maple marble meadow melon mesa meteor mint mocha moose moss mountain nectar nickel nutmeg oak oasis ocean olive onyx orbit orchid otter owl panda papaya parrot peach pearl pebble pecan pepper pilot pine pixel planet plum polar pony poppy prairie pretzel puffin pumpkin quartz quill rabbit radar rain raven reef river robin rocket ruby saffron sage salmon sand sapphire satin sequoia shadow shell sierra silver slate snow sparrow spruce squid star stone storm sugar summit sunset swan tango thistle thunder tiger timber toast topaz tulip tundra turtle umber valley velvet violet volcano walnut wave whale willow wind wolf yarrow zebra zinc zephyr acrobat ballet cosmos domino feather harvest jigsaw marimba nebula origami quasar bagel cobra dahlia fig gopher";

const QUERY: &[u8; 4] = b"EHQ1";
const REPLY: &[u8; 4] = b"EHR1";
const DISCOVER: &[u8; 4] = b"EHD1";
const TEAM: &[u8; 4] = b"EHT1";

fn words() -> Vec<&'static str> {
    WORDS.split_whitespace().collect()
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn new_code() -> String {
    let w = words();
    let pick = || w[rng::below(w.len() as u64) as usize];
    format!("{}-{}-{}-{:04}", pick(), pick(), pick(), rng::below(10_000))
}

fn strip_link(input: &str) -> String {
    let mut s = input.trim().to_string();
    for p in ["ehiko://join/", "ehiko://", "ehiko:"] {
        if s.to_lowercase().starts_with(p) {
            s = s[p.len()..].to_string();
        }
    }
    s
}

pub fn hints(input: &str) -> Vec<String> {
    let s = strip_link(input);
    match s.split_once('@') {
        Some((_, h)) => h.trim_end_matches('/').split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && x.contains(':') && x.len() < 100).take(5).collect(),
        None => Vec::new(),
    }
}

pub fn with_hints(code: &str, hints: &[String]) -> String {
    if hints.is_empty() { code.to_string() } else { format!("{code}@{}", hints.join(",")) }
}

pub fn normalize(input: &str) -> Option<String> {
    let s = strip_link(input);
    let s = s.split('@').next().unwrap_or("").to_lowercase();
    let s = s.trim_end_matches('/');
    let parts: Vec<&str> = s.split(|c: char| c == '-' || c == ' ' || c == '_' || c == '.').filter(|p| !p.is_empty()).collect();
    if parts.len() != 4 {
        return None;
    }
    let w = words();
    if !parts[..3].iter().all(|p| w.contains(p)) {
        return None;
    }
    let n: u32 = parts[3].parse().ok()?;
    if parts[3].len() > 4 || n >= 10_000 {
        return None;
    }
    Some(format!("{}-{}-{}-{:04}", parts[0], parts[1], parts[2], n))
}

pub fn looks_like_code(input: &str) -> bool {
    normalize(input).is_some()
}

pub struct CodeKeys {
    pub lookup: [u8; 16],
    pub key: [u8; 32],
    pub owner: [u8; 32],
}

pub fn derive(code: &str) -> CodeKeys {
    let kib = std::env::var("EHIKO_INVITE_KIB").ok().and_then(|v| v.parse().ok()).unwrap_or(64 * 1024);
    let seed = argon2id(code.as_bytes(), b"ehiko invite code v2", &[], &[], &Params { t_cost: 3, m_kib: kib, lanes: 1 }, 32);
    let mut lookup = [0u8; 16];
    lookup.copy_from_slice(&blake3::derive_key("ehiko invite lookup v1", &seed)[..16]);
    CodeKeys { lookup, key: blake3::derive_key("ehiko invite key v1", &seed), owner: blake3::derive_key("ehiko invite owner v1", &seed) }
}

#[derive(Clone, Debug)]
pub struct Invite {
    pub org: String,
    pub key: [u8; 32],
    pub addrs: Vec<String>,
    pub expires: u64,
}

impl Invite {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        e.u8(1).str(&self.org).raw(&self.key).u64(self.expires).u32(self.addrs.len() as u32);
        for a in &self.addrs {
            e.str(a);
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Invite> {
        let mut d = Dec::new(b);
        if d.u8()? != 1 {
            bail!("unknown invite format");
        }
        let org = d.str()?;
        let key = d.arr32()?;
        let expires = d.u64()?;
        let n = d.u32()? as usize;
        if n > 16 {
            bail!("too many addresses");
        }
        let addrs = (0..n).map(|_| d.str()).collect::<Result<Vec<_>>>()?;
        Ok(Invite { org, key, addrs, expires })
    }

    pub fn seal(&self, k: &CodeKeys) -> Vec<u8> {
        seal::sym_seal(&k.key, b"ehiko invite", &self.encode())
    }

    pub fn open(k: &CodeKeys, blob: &[u8]) -> Result<Invite> {
        let plain = seal::sym_open(&k.key, b"ehiko invite", blob).map_err(|_| err!("that invite code didn't match"))?;
        Invite::decode(&plain)
    }
}

pub fn codes_path(data: &Path) -> PathBuf {
    data.join("invites")
}

pub fn add_code(data: &Path, code: &str, expires: u64) -> Result<()> {
    let p = codes_path(data);
    let mut t = fs::read_to_string(&p).unwrap_or_default();
    let now = now_secs();
    t = t.lines().filter(|l| l.split_whitespace().nth(1).and_then(|x| x.parse::<u64>().ok()).is_some_and(|e| e > now)).map(|l| format!("{l}\n")).collect();
    t.push_str(&format!("{code} {expires}\n"));
    fs::create_dir_all(data)?;
    fs::write(&p, t)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn read_codes(data: &Path) -> Vec<(String, u64)> {
    let now = now_secs();
    fs::read_to_string(codes_path(data))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let c = normalize(it.next()?)?;
            let e: u64 = it.next()?.parse().ok()?;
            (e > now).then_some((c, e))
        })
        .collect()
}

pub fn lan_port() -> u16 {
    std::env::var("EHIKO_LAN_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(7079)
}

pub fn lan_enabled() -> bool {
    std::env::var("EHIKO_LAN").map(|v| v != "off").unwrap_or(true) && crate::config::get("lan").map(|v| v != "off").unwrap_or(true)
}

fn lan_targets() -> Vec<String> {
    if let Ok(t) = std::env::var("EHIKO_LAN_TARGETS") {
        return t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    let p = lan_port();
    vec![format!("255.255.255.255:{p}"), format!("127.0.0.1:{p}")]
}

struct Known {
    lookup: [u8; 16],
    blob: Vec<u8>,
}

pub struct Announcer {
    pub org: String,
    pub key: [u8; 32],
    pub addrs: Arc<Mutex<Vec<String>>>,
    pub data: PathBuf,
}

fn load_known(a: &Announcer, cache: &mut Vec<(String, u64, [u8; 16], [u8; 32])>) -> Vec<Known> {
    let codes = read_codes(&a.data);
    cache.retain(|(c, _, _, _)| codes.iter().any(|(x, _)| x == c));
    for (c, e) in &codes {
        if !cache.iter().any(|(x, _, _, _)| x == c) {
            let k = derive(c);
            cache.push((c.clone(), *e, k.lookup, k.key));
        }
    }
    let addrs = a.addrs.lock().unwrap().clone();
    cache
        .iter()
        .map(|(_, e, lookup, key)| {
            let inv = Invite { org: a.org.clone(), key: a.key, addrs: addrs.clone(), expires: *e };
            Known { lookup: *lookup, blob: seal::sym_seal(key, b"ehiko invite", &inv.encode()) }
        })
        .collect()
}

pub fn announce(a: Announcer) {
    if !lan_enabled() {
        return;
    }
    let port = lan_port();
    let bind = std::env::var("EHIKO_LAN_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let sock = match UdpSocket::bind((bind.as_str(), port)) {
        Ok(s) => s,
        Err(_) => {
            println!("(another program uses port {port}, so teammates on this network can't find this host by code — they can still use the full invite line)");
            return;
        }
    };
    let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
    std::thread::spawn(move || {
        let mut cache = Vec::new();
        let mut known = load_known(&a, &mut cache);
        let mut stamp = fs::metadata(codes_path(&a.data)).and_then(|m| m.modified()).ok();
        let mut last = Instant::now();
        let mut buf = [0u8; 1500];
        loop {
            let s = fs::metadata(codes_path(&a.data)).and_then(|m| m.modified()).ok();
            if s != stamp || last.elapsed() > Duration::from_secs(60) {
                stamp = s;
                known = load_known(&a, &mut cache);
                last = Instant::now();
            }
            let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
            let p = &buf[..n];
            if n == 20 && &p[..4] == QUERY {
                if !known.iter().any(|k| k.lookup[..] == p[4..20]) {
                    known = load_known(&a, &mut cache);
                }
                if let Some(k) = known.iter().find(|k| k.lookup[..] == p[4..20]) {
                    let mut out = REPLY.to_vec();
                    out.extend_from_slice(&k.lookup);
                    out.extend_from_slice(&k.blob);
                    let _ = sock.send_to(&out, from);
                }
            } else if n == 4 && p == DISCOVER {
                let mut e = Enc::new();
                e.raw(TEAM).str(&a.org).str(&a.addrs.lock().unwrap().first().cloned().unwrap_or_default());
                let _ = sock.send_to(&e.finish(), from);
            }
        }
    });
}

fn ask_lan(packet: &[u8], wait: Duration, mut accept: impl FnMut(&[u8]) -> bool) {
    let bind = std::env::var("EHIKO_LAN_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let Ok(sock) = UdpSocket::bind((bind.as_str(), 0)) else { return };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let start = Instant::now();
    let mut sent = Instant::now() - Duration::from_secs(1);
    let mut buf = [0u8; 4096];
    while start.elapsed() < wait {
        if sent.elapsed() > Duration::from_millis(400) {
            for t in lan_targets() {
                let _ = sock.send_to(packet, t.as_str());
            }
            sent = Instant::now();
        }
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            if accept(&buf[..n]) {
                return;
            }
        }
    }
}

pub fn lan_lookup(lookup: &[u8; 16]) -> Option<Vec<u8>> {
    if !lan_enabled() {
        return None;
    }
    let mut q = QUERY.to_vec();
    q.extend_from_slice(lookup);
    let mut found = None;
    ask_lan(&q, Duration::from_millis(2500), |p| {
        if p.len() > 20 && &p[..4] == REPLY && p[4..20] == lookup[..] {
            found = Some(p[20..].to_vec());
            true
        } else {
            false
        }
    });
    found
}

pub fn lan_teams() -> Vec<(String, String)> {
    if !lan_enabled() {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    ask_lan(DISCOVER, Duration::from_millis(1200), |p| {
        if p.len() > 4 && &p[..4] == TEAM {
            let mut d = Dec::new(&p[4..]);
            if let (Ok(org), Ok(addr)) = (d.str(), d.str()) {
                if !out.iter().any(|(_, a)| *a == addr) {
                    out.push((org, addr));
                }
            }
        }
        false
    });
    out
}

pub fn relays(extra: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(e) = extra {
        v.push(e.to_string());
    }
    if let Ok(e) = std::env::var("EHIKO_RELAY") {
        v.extend(e.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    }
    if let Some(c) = crate::config::get("relay") {
        if c != "off" {
            v.push(c);
        }
    }
    v.dedup();
    v
}

pub fn publish(code: &str, inv: &Invite, relay: &str) -> Result<()> {
    let k = derive(code);
    let ttl = inv.expires.saturating_sub(now_secs()).min(u32::MAX as u64) as u32;
    crate::relay::put_code(relay, &k.lookup, &k.owner, ttl, &inv.seal(&k))
}

pub fn resolve(code: &str, relay: Option<&str>) -> Result<Invite> {
    let hinted = hints(code);
    let code = normalize(code).ok_or_else(|| err!("'{code}' isn't an invite code — codes look like tiger-maple-river-4821"))?;
    let k = derive(&code);
    let mut blob = lan_lookup(&k.lookup);
    let mut tried = Vec::new();
    if blob.is_none() {
        let mut places = hinted.clone();
        places.extend(relays(relay));
        places.dedup();
        for r in places {
            match crate::relay::get_code(&r, &k.lookup) {
                Ok(Some(b)) => {
                    blob = Some(b);
                    break;
                }
                Ok(None) => tried.push(format!("{r} doesn't know it")),
                Err(e) => tried.push(e.to_string()),
            }
        }
    }
    let Some(b) = blob else {
        let mut why = String::from("couldn't find the team for that code.");
        if lan_enabled() {
            why.push_str(" Nobody on this network answered.");
        }
        if tried.is_empty() {
            why.push_str(" The code has no hints for finding the team elsewhere, so from another network use the full link they were given (it looks like CODE@ADDRESS) or the full join line.");
        } else {
            why.push_str(&format!(" ({}).", tried.join("; ")));
        }
        why.push_str(" Check the code, or ask for a new one, since codes expire.");
        bail!("{why}");
    };
    let inv = Invite::open(&k, &b)?;
    if inv.expires <= now_secs() {
        bail!("that invite code has expired — ask for a new one (`ehiko invite` makes one)");
    }
    Ok(inv)
}

pub fn pick_address(inv: &Invite) -> Result<String> {
    let mut working = Vec::new();
    let mut last = None;
    for a in &inv.addrs {
        match crate::net::hello(a) {
            Ok((k, _)) if k == inv.key => working.push(a.clone()),
            Ok(_) => last = Some(err!("{a} answered with a different key — skipped")),
            Err(e) => last = Some(e),
        }
        if !working.is_empty() {
            break;
        }
    }
    if working.is_empty() {
        return Err(last.unwrap_or_else(|| err!("the invite has no addresses")));
    }
    let mut all = working;
    for a in &inv.addrs {
        if !all.contains(a) {
            all.push(a.clone());
        }
    }
    Ok(all.join("|"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_normalize_and_seal() {
        let c = new_code();
        assert_eq!(normalize(&c).as_deref(), Some(c.as_str()));
        assert_eq!(normalize("Tiger Maple River 42").as_deref(), Some("tiger-maple-river-0042"));
        assert_eq!(normalize("ehiko://join/tiger-maple-river-0042/").as_deref(), Some("tiger-maple-river-0042"));
        assert!(normalize("tiger-maple-notaword-0042").is_none());
        assert!(normalize("127.0.0.1:7070/abcdef").is_none());
        assert_eq!(WORDS.split_whitespace().count(), 256);
        let k = CodeKeys { lookup: [1; 16], key: [2; 32], owner: [3; 32] };
        let inv = Invite { org: "t".into(), key: [9; 32], addrs: vec!["a:1".into(), "r#k".into()], expires: 5 };
        let back = Invite::open(&k, &inv.seal(&k)).unwrap();
        assert_eq!(back.addrs, inv.addrs);
        let wrong = CodeKeys { lookup: [1; 16], key: [4; 32], owner: [3; 32] };
        assert!(Invite::open(&wrong, &inv.seal(&k)).is_err());
    }
}
