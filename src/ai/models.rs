use super::http::{self, Target};
use crate::json::{self, n, obj, s, Value};
use crate::util::Result;
use crate::{bail, err};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ollama,
    OpenAi,
    Shared,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Ollama => "ollama",
            Kind::OpenAi => "openai",
            Kind::Shared => "shared",
        }
    }

    fn from(s: &str) -> Option<Kind> {
        match s {
            "ollama" => Some(Kind::Ollama),
            "openai" | "openai-compatible" | "lmstudio" | "llama.cpp" | "vllm" => Some(Kind::OpenAi),
            "shared" | "team" => Some(Kind::Shared),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    pub kind: Kind,
    pub url: String,
    pub model: String,
    pub remote: bool,
    pub key_env: String,
}

impl Model {
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Shared => format!("{} (shared by a teammate)", self.name),
            _ if self.name == self.model => format!("{} on {}", self.name, self.where_()),
            _ => format!("{} ({} on {})", self.name, self.model, self.where_()),
        }
    }

    fn where_(&self) -> String {
        if self.url.contains("127.0.0.1") || self.url.contains("localhost") {
            "this computer".into()
        } else {
            self.url.clone()
        }
    }

    fn to_value(&self) -> Value {
        obj(vec![("name", s(&self.name)), ("kind", s(self.kind.name())), ("url", s(&self.url)), ("model", s(&self.model)), ("remote", Value::Bool(self.remote)), ("key_env", s(&self.key_env))])
    }

    fn from_value(v: &Value) -> Option<Model> {
        Some(Model {
            name: v.get("name").str()?.to_string(),
            kind: Kind::from(v.get("kind").str()?)?,
            url: v.get("url").str()?.to_string(),
            model: v.get("model").str().unwrap_or("").to_string(),
            remote: v.get("remote").bool().unwrap_or(false),
            key_env: v.get("key_env").str().unwrap_or("").to_string(),
        })
    }
}

pub struct Config {
    pub default: String,
    pub models: Vec<Model>,
}

fn config_path() -> PathBuf {
    crate::identity::home().join("ai").join("models.json")
}

pub fn load() -> Config {
    let v = std::fs::read_to_string(config_path()).ok().and_then(|t| json::parse(&t).ok()).unwrap_or(Value::Null);
    Config { default: v.get("default").str().unwrap_or("").to_string(), models: v.get("models").arr().iter().filter_map(Model::from_value).collect() }
}

pub fn store(c: &Config) -> Result<()> {
    let p = config_path();
    std::fs::create_dir_all(p.parent().unwrap())?;
    let v = obj(vec![("default", s(&c.default)), ("models", Value::Arr(c.models.iter().map(Model::to_value).collect()))]);
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, v.to_json())?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

pub fn local_tag() -> String {
    if let Ok(m) = std::env::var("EHIKO_MODEL") {
        return m;
    }
    std::fs::read_to_string(crate::identity::home().join("model")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "llama3.2".into())
}

fn chose_local_tag() -> bool {
    std::env::var("EHIKO_MODEL").is_ok() || crate::identity::home().join("model").is_file()
}

pub fn local(tag: &str) -> Model {
    let url = std::env::var("EHIKO_OLLAMA").unwrap_or_else(|_| "127.0.0.1:11434".into());
    Model { name: "local".into(), kind: Kind::Ollama, url, model: tag.to_string(), remote: std::env::var("EHIKO_OLLAMA_ALLOW_REMOTE").is_ok(), key_env: String::new() }
}

pub fn find(name: &str) -> Option<Model> {
    if name == "local" {
        return Some(local(&local_tag()));
    }
    load().models.into_iter().find(|m| m.name == name)
}

pub fn pick(name: Option<&str>, team_model: Option<&str>) -> Model {
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        return find(n).unwrap_or_else(|| local(n));
    }
    if std::env::var("EHIKO_MODEL").is_ok() {
        return local(&local_tag());
    }
    let c = load();
    if !c.default.is_empty() {
        if let Some(m) = find(&c.default) {
            return m;
        }
    }
    if chose_local_tag() {
        return local(&local_tag());
    }
    if let Some(t) = team_model.filter(|t| !t.is_empty()) {
        if let Some(m) = c.models.iter().find(|m| m.name == t || m.model == t) {
            return m.clone();
        }
        return local(t);
    }
    local(&local_tag())
}

pub fn set_default(name: &str) -> Result<()> {
    let mut c = load();
    if name == "local" || c.models.iter().any(|m| m.name == name) {
        c.default = name.to_string();
    } else {
        std::fs::create_dir_all(crate::identity::home())?;
        std::fs::write(crate::identity::home().join("model"), name)?;
        c.default = "local".into();
    }
    store(&c)
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub role: String,
    pub content: String,
}

pub fn msg(role: &str, content: impl Into<String>) -> Msg {
    Msg { role: role.into(), content: content.into() }
}

#[derive(Clone, Debug)]
pub struct Opts {
    pub temperature: f64,
    pub json: bool,
    pub max_tokens: u32,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { temperature: 0.2, json: false, max_tokens: 2048 }
    }
}

fn target(m: &Model) -> Result<Target> {
    let t = http::parse_url(&m.url)?;
    if !m.remote && !http::is_local(&t.addr) {
        bail!("{} is on another computer ({}). It would receive your code, so ehiko only uses it if you add it with --remote", m.name, t.addr);
    }
    Ok(t)
}

fn key_headers(m: &Model) -> Vec<(String, String)> {
    if m.key_env.is_empty() {
        return Vec::new();
    }
    match std::env::var(&m.key_env) {
        Ok(k) if !k.trim().is_empty() => vec![("Authorization".into(), format!("Bearer {}", k.trim()))],
        _ => Vec::new(),
    }
}

fn openai_path(t: &Target, p: &str) -> String {
    if t.base.ends_with("/v1") { p.to_string() } else { format!("/v1{p}") }
}

pub fn context_size(msgs: &[Msg], o: &Opts) -> u32 {
    let chars: usize = msgs.iter().map(|m| m.content.len()).sum();
    let need = (chars / 3) as u32 + o.max_tokens + 256;
    let cap = std::env::var("EHIKO_AI_CTX").ok().and_then(|v| v.parse().ok()).unwrap_or(32768u32);
    [8192u32, 16384, 32768, 65536, 131072].into_iter().find(|b| *b >= need).unwrap_or(131072).min(cap.max(2048))
}

#[derive(Default)]
struct ThinkFilter {
    inside: bool,
    hold: String,
}

impl ThinkFilter {
    fn feed(&mut self, piece: &str) -> String {
        self.hold.push_str(piece);
        let mut out = String::new();
        loop {
            if self.inside {
                match self.hold.find("</think>") {
                    Some(i) => {
                        self.hold.drain(..i + 8);
                        self.inside = false;
                    }
                    None => {
                        let keep = self.hold.len().saturating_sub(8);
                        let keep = (0..=keep).rev().find(|k| self.hold.is_char_boundary(*k)).unwrap_or(0);
                        self.hold.drain(..keep);
                        return out;
                    }
                }
            } else {
                match self.hold.find("<think>") {
                    Some(i) => {
                        out.push_str(&self.hold[..i]);
                        self.hold.drain(..i + 7);
                        self.inside = true;
                    }
                    None => {
                        let mut safe = self.hold.len();
                        if let Some(lt) = self.hold.rfind('<') {
                            if "<think>".starts_with(&self.hold[lt..]) {
                                safe = lt;
                            }
                        }
                        out.push_str(&self.hold[..safe]);
                        self.hold.drain(..safe);
                        return out;
                    }
                }
            }
        }
    }

    fn finish(&mut self) -> String {
        if self.inside { String::new() } else { std::mem::take(&mut self.hold) }
    }
}

pub fn chat(m: &Model, msgs: &[Msg], o: &Opts, on: &mut dyn FnMut(&str)) -> Result<String> {
    let mut wait = Some(crate::util::spin("waiting for the model"));
    let mut first = |piece: &str| {
        wait.take();
        on(piece)
    };
    chat_inner(m, msgs, o, &mut first)
}

fn chat_inner(m: &Model, msgs: &[Msg], o: &Opts, on: &mut dyn FnMut(&str)) -> Result<String> {
    if m.kind == Kind::Shared {
        let text = super::share::call(m, msgs, o)?;
        let clean = strip_think(&text);
        on(&clean);
        return Ok(clean);
    }
    let t = target(m)?;
    let mut filter = ThinkFilter::default();
    let mut full = String::new();
    let mut emit = |piece: &str, full: &mut String| {
        let shown = filter.feed(piece);
        if !shown.is_empty() {
            on(&shown);
            full.push_str(&shown);
        }
    };
    let messages = Value::Arr(msgs.iter().map(|x| obj(vec![("role", s(&x.role)), ("content", s(&x.content))])).collect());
    let timeout = Duration::from_secs(std::env::var("EHIKO_AI_TIMEOUT").ok().and_then(|v| v.parse().ok()).unwrap_or(600));
    match m.kind {
        Kind::Ollama => {
            let mut fields = vec![
                ("model", s(&m.model)),
                ("messages", messages),
                ("stream", Value::Bool(true)),
                ("keep_alive", s(&std::env::var("EHIKO_AI_KEEP").unwrap_or_else(|_| "30m".into()))),
                ("options", obj(vec![("temperature", n(o.temperature)), ("num_ctx", n(context_size(msgs, o) as f64)), ("num_predict", n(o.max_tokens as f64))])),
            ];
            if o.json {
                fields.push(("format", s("json")));
            }
            let mut r = http::request(&t, "POST", "/api/chat", &[], obj(fields).to_json().as_bytes(), timeout).map_err(|_| err!("no model server at {} — start Ollama (`ollama serve`) or add another with `ehiko ai add`", t.addr))?;
            if !r.ok() {
                let status = r.status;
                let body = r.text()?;
                let why = json::parse(&body).ok().and_then(|v| v.get("error").str().map(|x| x.to_string())).unwrap_or_else(|| body.trim().chars().take(200).collect());
                if why.contains("not found") {
                    bail!("the model '{}' isn't installed in Ollama — run `ollama pull {}`, or pick another with `ehiko ai use NAME`", m.model, m.model);
                }
                bail!("model returned HTTP {status}: {why}");
            }
            let mut failed = None;
            r.lines(|line| {
                if line.trim().is_empty() {
                    return Ok(true);
                }
                let v = json::parse(line)?;
                if let Some(e) = v.get("error").str() {
                    failed = Some(e.to_string());
                    return Ok(false);
                }
                if let Some(piece) = v.path(&["message", "content"]).str() {
                    emit(piece, &mut full);
                }
                Ok(!v.get("done").bool().unwrap_or(false))
            })?;
            if let Some(e) = failed {
                bail!("the model stopped: {e}");
            }
        }
        Kind::OpenAi => {
            let mut fields = vec![("model", s(&m.model)), ("messages", messages), ("stream", Value::Bool(true)), ("temperature", n(o.temperature)), ("max_tokens", n(o.max_tokens as f64))];
            if o.json {
                fields.push(("response_format", obj(vec![("type", s("json_object"))])));
            }
            let path = openai_path(&t, "/chat/completions");
            let body = obj(fields).to_json();
            let mut r = http::request(&t, "POST", &path, &key_headers(m), body.as_bytes(), timeout).map_err(|_| err!("no model server at {}", t.addr))?;
            if !r.ok() && o.json {
                let status = r.status;
                let first = r.text()?;
                if status == 400 && first.contains("response_format") {
                    let o2 = Opts { json: false, ..o.clone() };
                    return chat(m, msgs, &o2, on);
                }
                bail!("model returned HTTP {status}: {}", error_of(&first));
            }
            if !r.ok() {
                let status = r.status;
                bail!("model returned HTTP {status}: {}", error_of(&r.text()?));
            }
            let streaming = r.head.to_ascii_lowercase().contains("text/event-stream");
            if streaming {
                r.lines(|line| {
                    let Some(data) = line.strip_prefix("data:") else { return Ok(true) };
                    let data = data.trim();
                    if data == "[DONE]" {
                        return Ok(false);
                    }
                    if let Ok(v) = json::parse(data) {
                        if let Some(piece) = v.path(&["choices", "0", "delta", "content"]).str() {
                            emit(piece, &mut full);
                        }
                    }
                    Ok(true)
                })?;
            } else {
                let v = json::parse(&r.text()?)?;
                if let Some(text) = v.path(&["choices", "0", "message", "content"]).str() {
                    emit(text, &mut full);
                }
            }
        }
        Kind::Shared => unreachable!(),
    }
    let rest = filter.finish();
    if !rest.is_empty() {
        on(&rest);
        full.push_str(&rest);
    }
    Ok(full.trim().to_string())
}

fn error_of(body: &str) -> String {
    json::parse(body)
        .ok()
        .and_then(|v| v.path(&["error", "message"]).str().or(v.get("error").str()).map(|x| x.to_string()))
        .unwrap_or_else(|| body.trim().chars().take(200).collect())
}

pub fn strip_think(text: &str) -> String {
    let mut f = ThinkFilter::default();
    let mut out = f.feed(text);
    out.push_str(&f.finish());
    out.trim().to_string()
}

pub fn ask(m: &Model, system: &str, user: &str, o: &Opts) -> Result<String> {
    let mut msgs = Vec::new();
    if !system.is_empty() {
        msgs.push(msg("system", system));
    }
    msgs.push(msg("user", user));
    chat(m, &msgs, o, &mut |_| {})
}

pub fn available(m: &Model) -> Result<Vec<String>> {
    if m.kind == Kind::Shared {
        return Ok(vec![m.model.clone()]);
    }
    let t = target(m)?;
    match m.kind {
        Kind::Ollama => {
            let r = http::request(&t, "GET", "/api/tags", &[], b"", Duration::from_secs(5)).map_err(|_| err!("Ollama isn't running"))?;
            let v = json::parse(&r.text()?)?;
            Ok(v.get("models").arr().iter().filter_map(|x| x.get("name").str().map(|s| s.to_string())).collect())
        }
        _ => {
            let r = http::request(&t, "GET", &openai_path(&t, "/models"), &key_headers(m), b"", Duration::from_secs(5)).map_err(|_| err!("nothing answers at {}", t.addr))?;
            let v = json::parse(&r.text()?)?;
            Ok(v.get("data").arr().iter().filter_map(|x| x.get("id").str().map(|s| s.to_string())).collect())
        }
    }
}

pub fn detect(url: &str, key_env: &str) -> Result<Kind> {
    let t = http::parse_url(url)?;
    if let Ok(r) = http::request(&t, "GET", "/api/tags", &[], b"", Duration::from_secs(4)) {
        if r.ok() && r.text().map(|b| b.contains("\"models\"")).unwrap_or(false) {
            return Ok(Kind::Ollama);
        }
    }
    let probe = Model { name: String::new(), kind: Kind::OpenAi, url: url.into(), model: String::new(), remote: true, key_env: key_env.into() };
    if let Ok(r) = http::request(&t, "GET", &openai_path(&t, "/models"), &key_headers(&probe), b"", Duration::from_secs(4)) {
        if r.ok() {
            return Ok(Kind::OpenAi);
        }
    }
    bail!("couldn't find a model server at {url} (tried Ollama and OpenAI-compatible APIs)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn server(reply: String) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 65536];
            loop {
                let k = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..k]);
                let t = String::from_utf8_lossy(&got).to_string();
                if let Some(i) = t.find("\r\n\r\n") {
                    let len = t.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if got.len() >= i + 4 + len {
                        break;
                    }
                }
                if k == 0 {
                    break;
                }
            }
            c.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&got).to_string()
        });
        (addr, h)
    }

    fn chunked(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/x-ndjson\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", body.len())
    }

    #[test]
    fn ollama_streams_and_hides_thinking() {
        let body = "{\"message\":{\"content\":\"<thi\"},\"done\":false}\n{\"message\":{\"content\":\"nk>plan</think>Hel\"},\"done\":false}\n{\"message\":{\"content\":\"lo\"},\"done\":true}\n";
        let (addr, h) = server(chunked(body));
        let m = Model { name: "t".into(), kind: Kind::Ollama, url: addr, model: "qwen".into(), remote: false, key_env: String::new() };
        let mut seen = String::new();
        let out = chat(&m, &[msg("user", "hi")], &Opts::default(), &mut |p| seen.push_str(p)).unwrap();
        let req = h.join().unwrap();
        assert_eq!(out, "Hello");
        assert_eq!(seen, "Hello");
        assert!(req.contains("/api/chat") && req.contains("\"keep_alive\"") && req.contains("\"num_ctx\":8192"), "{req}");
    }

    #[test]
    fn openai_compatible_sse() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"there\"}}]}\n\ndata: [DONE]\n\n";
        let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let (addr, h) = server(reply);
        let m = Model { name: "lm".into(), kind: Kind::OpenAi, url: format!("http://{addr}/v1"), model: "qwen".into(), remote: false, key_env: String::new() };
        let out = chat(&m, &[msg("system", "be brief"), msg("user", "hi")], &Opts::default(), &mut |_| {}).unwrap();
        let req = h.join().unwrap();
        assert_eq!(out, "Hi there");
        assert!(req.starts_with("POST /v1/chat/completions"), "{req}");
    }

    #[test]
    fn refuses_other_computers_unless_allowed() {
        let m = Model { name: "far".into(), kind: Kind::Ollama, url: "8.8.8.8:11434".into(), model: "x".into(), remote: false, key_env: String::new() };
        assert!(chat(&m, &[msg("user", "x")], &Opts::default(), &mut |_| {}).unwrap_err().0.contains("--remote"));
    }

    #[test]
    fn context_buckets_stay_stable() {
        let o = Opts::default();
        assert_eq!(context_size(&[msg("user", "short")], &o), 8192);
        assert_eq!(context_size(&[msg("user", &"x".repeat(30000))], &o), 16384);
        assert_eq!(strip_think("<think>a</think> b "), "b");
    }

    fn servers(replies: Vec<String>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut c, _) = l.accept().unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let k = c.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..k]);
                    let t = String::from_utf8_lossy(&got).to_string();
                    if let Some(i) = t.find("\r\n\r\n") {
                        let len = t.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        if got.len() >= i + 4 + len {
                            break;
                        }
                    }
                    if k == 0 {
                        break;
                    }
                }
                c.write_all(reply.as_bytes()).unwrap();
                seen.push(String::from_utf8_lossy(&got).to_string());
            }
            seen
        });
        (addr, h)
    }

    fn plain(status: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    fn model(kind: Kind, url: String) -> Model {
        Model { name: "m".into(), kind, url, model: "coder".into(), remote: false, key_env: String::new() }
    }

    #[test]
    fn thinking_is_hidden_however_it_is_split() {
        let text = "a <thing> b<think>secret plan</think>visible <th";
        let whole = strip_think(text);
        let mut f = ThinkFilter::default();
        let mut pieces = String::new();
        for ch in text.chars() {
            pieces.push_str(&f.feed(&ch.to_string()));
        }
        pieces.push_str(&f.finish());
        assert_eq!(pieces.trim(), whole);
        assert_eq!(whole, "a <thing> bvisible <th");
        assert_eq!(strip_think("<think>never closed"), "");
    }

    #[test]
    fn ollama_errors_are_explained() {
        let (addr, _) = servers(vec![plain("404 Not Found", "{\"error\":\"model 'coder' not found\"}")]);
        let e = chat(&model(Kind::Ollama, addr), &[msg("user", "x")], &Opts::default(), &mut |_| {}).unwrap_err().0;
        assert!(e.contains("ollama pull coder"), "{e}");
        let body = "{\"message\":{\"content\":\"par\"},\"done\":false}\n{\"error\":\"out of memory\"}\n";
        let (addr, _) = servers(vec![chunked(body)]);
        let e = chat(&model(Kind::Ollama, addr), &[msg("user", "x")], &Opts::default(), &mut |_| {}).unwrap_err().0;
        assert!(e.contains("out of memory"), "{e}");
        let (addr, h) = servers(vec![chunked("{\"message\":{\"content\":\"{}\"},\"done\":true}\n")]);
        chat(&model(Kind::Ollama, addr), &[msg("user", "x")], &Opts { json: true, ..Opts::default() }, &mut |_| {}).unwrap();
        assert!(h.join().unwrap()[0].contains("\"format\":\"json\""));
    }

    #[test]
    fn openai_plain_replies_errors_and_json_fallback() {
        let (addr, h) = servers(vec![plain("200 OK", "{\"choices\":[{\"message\":{\"content\":\"whole answer\"}}]}")]);
        let out = chat(&model(Kind::OpenAi, format!("http://{addr}")), &[msg("user", "x")], &Opts::default(), &mut |_| {}).unwrap();
        assert_eq!(out, "whole answer");
        assert!(h.join().unwrap()[0].starts_with("POST /v1/chat/completions"));
        let (addr, _) = servers(vec![plain("401 Unauthorized", "{\"error\":{\"message\":\"bad key\"}}")]);
        let e = chat(&model(Kind::OpenAi, addr), &[msg("user", "x")], &Opts::default(), &mut |_| {}).unwrap_err().0;
        assert!(e.contains("401") && e.contains("bad key"), "{e}");
        let (addr, h) = servers(vec![plain("400 Bad Request", "{\"error\":{\"message\":\"response_format is not supported\"}}"), plain("200 OK", "{\"choices\":[{\"message\":{\"content\":\"{\\\"ok\\\":1}\"}}]}")]);
        let out = chat(&model(Kind::OpenAi, addr), &[msg("user", "x")], &Opts { json: true, ..Opts::default() }, &mut |_| {}).unwrap();
        let reqs = h.join().unwrap();
        assert_eq!(out, "{\"ok\":1}");
        assert!(reqs[0].contains("response_format") && !reqs[1].contains("response_format"));
    }

    #[test]
    fn keys_come_from_the_named_variable() {
        unsafe { std::env::set_var("EHIKO_TEST_MODEL_KEY_7", "secret-7") };
        let (addr, h) = servers(vec![plain("200 OK", "{\"data\":[{\"id\":\"a\"},{\"id\":\"b\"}]}")]);
        let mut m = model(Kind::OpenAi, addr);
        m.key_env = "EHIKO_TEST_MODEL_KEY_7".into();
        assert_eq!(available(&m).unwrap(), vec!["a", "b"]);
        assert!(h.join().unwrap()[0].contains("Authorization: Bearer secret-7"));
        let (addr, h) = servers(vec![plain("200 OK", "{\"data\":[]}")]);
        let mut m = model(Kind::OpenAi, addr);
        m.key_env = "EHIKO_TEST_MODEL_KEY_UNSET".into();
        available(&m).unwrap();
        assert!(!h.join().unwrap()[0].contains("Authorization"));
    }

    #[test]
    fn finds_out_which_kind_of_server_it_is() {
        let (addr, _) = servers(vec![plain("200 OK", "{\"models\":[{\"name\":\"llama3.2:latest\"}]}")]);
        assert_eq!(detect(&addr, "").unwrap(), Kind::Ollama);
        let (addr, _) = servers(vec![plain("404 Not Found", "nope"), plain("200 OK", "{\"data\":[{\"id\":\"x\"}]}")]);
        assert_eq!(detect(&format!("http://{addr}/v1"), "").unwrap(), Kind::OpenAi);
        let (addr, _) = servers(vec![plain("404 Not Found", "nope"), plain("404 Not Found", "nope")]);
        assert!(detect(&addr, "").is_err());
        let (addr, _) = servers(vec![plain("200 OK", "{\"models\":[{\"name\":\"a\"},{\"name\":\"b:7b\"}]}")]);
        assert_eq!(available(&model(Kind::Ollama, addr)).unwrap(), vec!["a", "b:7b"]);
    }

    #[test]
    fn saved_models_and_sizes() {
        let m = Model { name: "box".into(), kind: Kind::OpenAi, url: "http://10.0.0.2:8000".into(), model: "qwen".into(), remote: true, key_env: "K".into() };
        let back = Model::from_value(&crate::json::parse(&m.to_value().to_json()).unwrap()).unwrap();
        assert_eq!((back.name, back.kind, back.url, back.model, back.remote, back.key_env), (m.name, m.kind, m.url, m.model, m.remote, m.key_env));
        assert_eq!(Kind::from("lmstudio"), Some(Kind::OpenAi));
        assert_eq!(Kind::from("team"), Some(Kind::Shared));
        assert_eq!(Kind::from("cloud"), None);
        assert_eq!(context_size(&[msg("user", &"x".repeat(2_000_000))], &Opts::default()), 32768);
        assert!(local("tiny").label().contains("tiny on this computer"));
    }
}
