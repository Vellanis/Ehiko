#![allow(dead_code)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_ehiko");

pub fn free_port() -> u16 {
    static USED: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    loop {
        let p = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut used = USED.lock().unwrap();
        if !used.contains(&p) {
            used.push(p);
            return p;
        }
    }
}

pub fn wait_listening(addr: &str) {
    let start = Instant::now();
    while TcpStream::connect(addr).is_err() {
        assert!(start.elapsed() < Duration::from_secs(30), "nothing listening on {addr}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub struct Env {
    pub dir: PathBuf,
    children: Vec<Child>,
    pub extra: Vec<(String, String)>,
}

impl Env {
    pub fn new(name: &str) -> Env {
        let dir = std::env::temp_dir().join(format!("ehiko-{name}-{}-{}", std::process::id(), free_port()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Env { dir, children: Vec::new(), extra: Vec::new() }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn write(&self, rel: &str, content: &str) {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, content).unwrap();
    }

    pub fn append(&self, rel: &str, content: &str) {
        let mut f = fs::OpenOptions::new().append(true).create(true).open(self.path(rel)).unwrap();
        f.write_all(content.as_bytes()).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap_or_default()
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.path(rel).exists()
    }

    fn command(&self, user: &str, cwd: &str, args: &[&str], password: Option<&str>) -> Command {
        let mut c = Command::new(BIN);
        c.args(args)
            .current_dir(self.path(cwd))
            .env("EHIKO_HOME", self.path(&format!("{user}-home")))
            .env("EHIKO_ARGON2_KIB", "1024")
            .env("EHIKO_PASSWORD", password.map(|p| p.to_string()).unwrap_or_else(|| format!("pw-{user}-123")))
            .env("EHIKO_LAN", "off")
            .env("EHIKO_INVITE_KIB", "1024")
            .env("EHIKO_UPNP", "off")
            .env("EHIKO_OLLAMA", "127.0.0.1:1")
            .env_remove("EHIKO_RELAY")
            .env_remove("EHIKO_INTERACTIVE");
        for (k, v) in &self.extra {
            c.env(k, v);
        }
        c
    }

    pub fn run(&self, user: &str, cwd: &str, args: &[&str]) -> String {
        self.run_pw(user, cwd, args, None)
    }

    pub fn run_pw(&self, user: &str, cwd: &str, args: &[&str], password: Option<&str>) -> String {
        let out = self.command(user, cwd, args, password).stdin(Stdio::null()).output().unwrap();
        let mut s = String::from_utf8_lossy(&out.stdout).to_string();
        s.push_str(&String::from_utf8_lossy(&out.stderr));
        s
    }

    pub fn run_input(&self, user: &str, cwd: &str, args: &[&str], env: &[(&str, &str)], input: &str) -> String {
        let mut c = self.command(user, cwd, args, None);
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let mut s = String::from_utf8_lossy(&out.stdout).to_string();
        s.push_str(&String::from_utf8_lossy(&out.stderr));
        s
    }

    pub fn run_env(&self, user: &str, cwd: &str, args: &[&str], env: &[(&str, &str)]) -> String {
        let mut c = self.command(user, cwd, args, None);
        for (k, v) in env {
            c.env(k, v);
        }
        let out = c.stdin(Stdio::null()).output().unwrap();
        let mut s = String::from_utf8_lossy(&out.stdout).to_string();
        s.push_str(&String::from_utf8_lossy(&out.stderr));
        s
    }

    pub fn spawn(&mut self, user: &str, cwd: &str, args: &[&str], log: &str) -> usize {
        let f = fs::File::create(self.path(log)).unwrap();
        let child = self.command(user, cwd, args, None).stdin(Stdio::null()).stdout(f.try_clone().unwrap()).stderr(f).spawn().unwrap();
        self.children.push(child);
        self.children.len() - 1
    }

    pub fn exited(&mut self, i: usize) -> bool {
        matches!(self.children[i].try_wait(), Ok(Some(_)))
    }

    pub fn spawn_listener(&mut self, user: &str, args: &[&str], addr: &str, log: &str) -> usize {
        for _ in 0..40 {
            let i = self.spawn(user, ".", args, log);
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(30) {
                if TcpStream::connect(addr).is_ok() {
                    return i;
                }
                if self.exited(i) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("could not start a listener on {addr}: {}", self.read(log));
    }

    pub fn kill(&mut self, i: usize) {
        let _ = self.children[i].kill();
        let _ = self.children[i].wait();
    }

    pub fn tree_contains(&self, rel: &str, needle: &str) -> bool {
        fn walk(p: &Path, needle: &[u8]) -> bool {
            let Ok(rd) = fs::read_dir(p) else { return false };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if walk(&p, needle) {
                        return true;
                    }
                } else if let Ok(b) = fs::read(&p) {
                    if b.windows(needle.len()).any(|w| w == needle) {
                        return true;
                    }
                }
            }
            false
        }
        walk(&self.path(rel), needle.as_bytes())
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for c in self.children.iter_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

pub struct Checks {
    pass: usize,
    failures: Vec<String>,
}

impl Checks {
    pub fn new() -> Checks {
        Checks { pass: 0, failures: Vec::new() }
    }

    pub fn section(&self, name: &str) {
        println!("== {name}");
    }

    pub fn check(&mut self, name: &str, ok: bool, context: &str) {
        if ok {
            println!("  PASS  {name}");
            self.pass += 1;
        } else {
            println!("  FAIL  {name}");
            for l in context.lines().take(40) {
                println!("        | {l}");
            }
            self.failures.push(name.to_string());
        }
    }

    pub fn finish(self) {
        println!("\n{} passed, {} failed", self.pass, self.failures.len());
        assert!(self.failures.is_empty(), "failed checks: {:#?}", self.failures);
    }
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub fn indented_id(out: &str, len: usize) -> String {
    out.lines()
        .find_map(|l| {
            let t = l.strip_prefix("  ")?;
            let t = match t.strip_prefix('#') {
                Some(x) => x.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start(),
                None => t,
            };
            let id = t.get(..len)?;
            let rest = &t[len..];
            (is_hex(id) && (rest.is_empty() || rest.starts_with(' '))).then(|| id.to_string())
        })
        .unwrap_or_default()
}

pub fn comment_ids(out: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = out;
    while let Some(i) = rest.find("c:") {
        let cand = rest.get(i + 2..i + 10).unwrap_or("");
        if cand.len() == 8 && is_hex(cand) {
            v.push(format!("c:{cand}"));
        }
        rest = &rest[i + 2..];
    }
    v
}

pub fn entry_id(out: &str, kind: &str) -> String {
    out.lines()
        .filter_map(|l| {
            let t = l.strip_prefix("  ")?;
            let (id, rest) = t.split_once("  ")?;
            (id.len() == 8 && is_hex(id) && rest.starts_with(kind)).then(|| id.to_string())
        })
        .last()
        .unwrap_or_default()
}

pub fn first_hex8(out: &str) -> String {
    out.split(|c: char| !c.is_ascii_hexdigit()).find(|w| w.len() == 8 && is_hex(w)).unwrap_or("").to_string()
}

pub fn recovery_code(out: &str) -> String {
    out.lines().map(|l| l.trim().replace('-', "")).find(|l| l.len() == 64 && is_hex(l)).unwrap_or_default()
}

pub fn count(out: &str, needle: &str) -> usize {
    out.matches(needle).count()
}

pub fn mock_ollama() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            let body = loop {
                let n = c.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break String::new();
                }
                buf.extend_from_slice(&tmp[..n]);
                let s = String::from_utf8_lossy(&buf).to_string();
                if let Some(split) = s.find("\r\n\r\n") {
                    let len: usize = s[..split]
                        .lines()
                        .find_map(|h| h.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                        .unwrap_or(0);
                    if buf.len() >= split + 4 + len {
                        break s[split + 4..].to_string();
                    }
                }
            };
            let prompt = ehiko::assist::json_string_field(&body, "prompt").unwrap_or_default();
            let reply = if prompt.contains("commit title") {
                "TITLE: Add greeting line\nDESCRIPTION: The README now greets the reader."
            } else if prompt.contains("merge conflict markers") {
                "LINE ONE\nline two (merged by model)\nline three\n"
            } else if prompt.contains("Rewrite the following comment") {
                "I think this change is correct."
            } else {
                "?"
            };
            let json = format!("{{\"response\":{},\"done\":true}}", ehiko::assist::json_escape(reply));
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}", json.len());
        }
    });
    addr
}

pub fn anon_sizes_per_block(blocks_dir: &Path) -> Vec<(u64, Vec<usize>)> {
    let mut names: Vec<u64> = fs::read_dir(blocks_dir).unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect();
    names.sort();
    let mut out = Vec::new();
    for h in names {
        let b = ehiko::chain::Block::decode(&fs::read(blocks_dir.join(format!("{h:012}"))).unwrap()).unwrap();
        let sizes: Vec<usize> = b.entries.iter().filter(|e| e.first() == Some(&1)).map(|e| e.len()).collect();
        if !sizes.is_empty() {
            out.push((h, sizes));
        }
    }
    out
}
