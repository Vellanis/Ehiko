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
            .env_remove("EHIKO_INTERACTIVE")
            .env_remove("EHIKO_UNLOCK")
            .env_remove("XDG_RUNTIME_DIR");
        for (k, v) in &self.extra {
            c.env(k, v);
        }
        c
    }

    pub fn run(&self, user: &str, cwd: &str, args: &[&str]) -> String {
        self.run_pw(user, cwd, args, None)
    }

    pub fn run_split(&self, user: &str, cwd: &str, args: &[&str]) -> (bool, String, String) {
        let out = self.command(user, cwd, args, None).stdin(Stdio::null()).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())
    }

    pub fn spawn_piped(&self, user: &str, cwd: &str, args: &[&str]) -> Child {
        self.command(user, cwd, args, None).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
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

    pub fn run_limited(&self, user: &str, cwd: &str, args: &[&str], env: &[(&str, &str)], limit: Duration) -> (Option<i32>, String) {
        let mut c = self.command(user, cwd, args, None);
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let a = std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = so.read_to_end(&mut v);
            v
        });
        let b = std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = se.read_to_end(&mut v);
            v
        });
        let start = Instant::now();
        let code = loop {
            if let Ok(Some(st)) = child.try_wait() {
                break st.code();
            }
            if start.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut s = String::from_utf8_lossy(&a.join().unwrap_or_default()).to_string();
        s.push_str(&String::from_utf8_lossy(&b.join().unwrap_or_default()));
        (code, s)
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
    let mut w: Vec<(usize, String)> = Vec::new();
    for t in out.split_whitespace().collect::<Vec<_>>().windows(2) {
        if let Some(n) = t[0].strip_suffix('.').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=26).contains(n) && t[1].chars().all(|c| c.is_ascii_lowercase())) {
            w.push((n, t[1].to_string()));
        }
    }
    w.sort();
    w.dedup_by_key(|x| x.0);
    if w.len() != 26 {
        return String::new();
    }
    w.into_iter().map(|x| x.1).collect::<Vec<_>>().join(" ")
}

pub fn count(out: &str, needle: &str) -> usize {
    out.matches(needle).count()
}

fn mock_reply(path: &str, body: &str) -> String {
    use ehiko::json::{parse, Value};
    if path.ends_with("/api/tags") {
        return "{\"models\":[{\"name\":\"llama3.2:latest\"},{\"name\":\"coder\"}]}".into();
    }
    let v = parse(body).unwrap_or(Value::Null);
    let msgs = v.get("messages").arr().to_vec();
    let system = msgs.iter().find(|m| m.get("role").str() == Some("system")).map(|m| m.get("content").text()).unwrap_or_default();
    let first = msgs.iter().find(|m| m.get("role").str() == Some("user")).map(|m| m.get("content").text()).unwrap_or_default();
    let last = msgs.iter().rev().find(|m| m.get("role").str() == Some("user")).map(|m| m.get("content").text()).unwrap_or_default();
    let results = msgs.iter().filter(|m| m.get("role").str() == Some("user") && m.get("content").text().starts_with("Result:")).count();
    let run = first.lines().find_map(|l| l.strip_prefix("RUN: ")).unwrap_or("cargo --version").to_string();
    let q = ehiko::json::quote;
    let reply: String = if system.contains("You split programming tasks") {
        "{\"parts\":[{\"task\":\"part A: write a.txt\",\"files\":[\"a.txt\"]},{\"task\":\"part B: write b.txt\",\"files\":[\"b.txt\"]}]}".into()
    } else if system.contains("You review a code change") {
        "{\"verdict\":\"approve\",\"points\":[\"the change is small and clear\"]}".into()
    } else if system.contains("careful software engineer") {
        if first.contains("Your part: part A") {
            if results == 0 { "{\"tool\":\"write\",\"path\":\"a.txt\",\"content\":\"from helper A\\n\"}".into() } else { "{\"tool\":\"done\",\"title\":\"Write a\",\"summary\":\"wrote a.txt\"}".into() }
        } else if first.contains("Your part: part B") {
            if results == 0 { "{\"tool\":\"write\",\"path\":\"b.txt\",\"content\":\"from helper B\\n\"}".into() } else { "{\"tool\":\"done\",\"title\":\"Write b\",\"summary\":\"wrote b.txt\"}".into() }
        } else if let Some(script) = first.lines().find_map(|l| l.strip_prefix("Task: SCRIPT:")).map(|x| x.split_whitespace().next().unwrap_or("").to_string()) {
            let seen: Vec<String> = msgs
                .iter()
                .filter_map(|m| m.get("content").str().and_then(|c| c.strip_prefix("Result:\n")).map(|c| c.lines().next().unwrap_or("").chars().take(200).collect::<String>()))
                .collect();
            let done = format!("{{\"tool\":\"done\",\"title\":\"Scripted {script}\",\"summary\":{}}}", q(&format!("RESULTS: {}", seen.join(" | "))));
            let step = |list: &[&str]| -> String { list.get(results).map(|s| s.to_string()).unwrap_or_else(|| done.clone()) };
            match script.as_str() {
                "edits" => step(&[
                    "{\"tool\":\"replace\",\"path\":\"notes.txt\",\"old\":\"line\",\"new\":\"LINE\"}",
                    "{\"tool\":\"write\",\"path\":\"new/file.txt\",\"content\":\"brand new\\n\"}",
                    "{\"tool\":\"delete\",\"path\":\"old.txt\"}",
                    "{\"tool\":\"replace\",\"path\":\"crlf.txt\",\"old\":\"a\\nb\",\"new\":\"a\\nB\"}",
                    "{\"tool\":\"search\",\"text\":\"NEEDLE\"}",
                    "{\"tool\":\"read\",\"path\":\"notes.txt\",\"from\":2,\"to\":2}",
                    "{\"tool\":\"dance\"}",
                    "{\"path\":\"x\"}",
                    "{\"tool\":\"list\",\"path\":\"new\"}",
                ]),
                "escape" => step(&[
                    "{\"tool\":\"read\",\"path\":\"../outside.txt\"}",
                    "{\"tool\":\"write\",\"path\":\".ehiko/evil\",\"content\":\"x\"}",
                    "{\"tool\":\"write\",\"path\":\"../../evil.txt\",\"content\":\"x\"}",
                    "{\"tool\":\"delete\",\"path\":\".git/config\"}",
                ]),
                "readonly" => step(&["{\"tool\":\"write\",\"path\":\"x.txt\",\"content\":\"x\"}", "{\"tool\":\"read\",\"path\":\"notes.txt\"}"]),
                "run" => step(&[&format!("{{\"tool\":\"run\",\"command\":{}}}", q(&run))]),
                "newfile" => step(&["{\"tool\":\"write\",\"path\":\"from-ai.txt\",\"content\":\"made by the assistant\\n\"}"]),
                "noisy" => "I am not sure what you want me to do.".into(),
                "loop" => "{\"tool\":\"list\",\"path\":\"\"}".into(),
                _ => done,
            }
        } else if first.contains("Task: Check and finish") {
            "{\"tool\":\"done\",\"title\":\"Write both files\",\"summary\":\"both parts fit together\"}".into()
        } else {
            match results {
                0 => "Let me look first. {\"tool\":\"read\",\"path\":\"notes.txt\"}".into(),
                1 => "{\"tool\":\"replace\",\"path\":\"notes.txt\",\"old\":\"hello\",\"new\":\"hello world\"}".into(),
                2 => format!("{{\"tool\":\"run\",\"command\":{}}}", q(&run)),
                3 if last.contains("not allowed") => "{\"tool\":\"done\",\"title\":\"Greet the world\",\"summary\":\"Changed hello to hello world. The check command was not allowed.\"}".into(),
                _ => "{\"tool\":\"done\",\"title\":\"Greet the world\",\"summary\":\"Changed hello to hello world and the check passed.\"}".into(),
            }
        }
    } else if last.contains("commit title") {
        "TITLE: Add greeting line\nDESCRIPTION: The README now greets the reader.".into()
    } else if last.contains("merge conflict markers") {
        "LINE ONE\nline two (merged by model)\nline three\n".into()
    } else if last.contains("Rewrite the following comment") {
        "I think this change is correct.".into()
    } else if last.contains("Reply with the single word") {
        "ready".into()
    } else if last.contains("Files from the project:") {
        format!("I read {} project files.", last.matches("\n--- ").count() + usize::from(last.contains("Files from the project:\n--- ")))
    } else {
        "?".into()
    };
    let line = format!("{{\"message\":{{\"role\":\"assistant\",\"content\":{}}},\"done\":true}}\n", q(&reply));
    line
}

#[derive(Clone)]
pub enum Mock {
    Ollama,
    OpenAi(Option<String>),
    Broken,
}

pub fn mock_ollama() -> String {
    mock_model(Mock::Ollama)
}

pub fn mock_model(kind: Mock) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { continue };
            let kind = kind.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                let (head, body) = loop {
                    let n = c.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break (String::new(), String::new());
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    let s = String::from_utf8_lossy(&buf).to_string();
                    if let Some(split) = s.find("\r\n\r\n") {
                        let len: usize = s[..split]
                            .lines()
                            .find_map(|h| h.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                            .unwrap_or(0);
                        if buf.len() >= split + 4 + len {
                            break (s[..split].to_string(), s[split + 4..].to_string());
                        }
                    }
                };
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let plain = |c: &mut TcpStream, status: &str, body: &str| {
                    let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                };
                match &kind {
                    Mock::OpenAi(key) => {
                        if path.starts_with("/api/") {
                            return plain(&mut c, "404 Not Found", "404 page not found");
                        }
                        if let Some(k) = key {
                            if !head.lines().any(|h| h.eq_ignore_ascii_case(&format!("authorization: Bearer {k}"))) {
                                return plain(&mut c, "401 Unauthorized", "{\"error\":{\"message\":\"missing or wrong API key\"}}");
                            }
                        }
                        if path.ends_with("/models") {
                            return plain(&mut c, "200 OK", "{\"data\":[{\"id\":\"studio-coder\"}]}");
                        }
                        let line = mock_reply("/api/chat", &body);
                        let text = ehiko::json::parse(line.trim()).map(|v| v.path(&["message", "content"]).text()).unwrap_or_default();
                        let half = text.char_indices().nth(text.chars().count() / 2).map(|x| x.0).unwrap_or(0);
                        let ev = |t: &str| format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n", ehiko::json::quote(t));
                        let sse = format!("{}{}data: [DONE]\n\n", ev(&text[..half]), ev(&text[half..]));
                        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{sse}", sse.len());
                    }
                    Mock::Broken if path.ends_with("/api/chat") => plain(&mut c, "500 Internal Server Error", "{\"error\":\"the model crashed\"}"),
                    _ => {
                        let out = mock_reply(&path, &body);
                        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{out}\r\n0\r\n\r\n", out.len());
                    }
                }
            });
        }
    });
    addr
}

