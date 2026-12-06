use crate::cli::{open_repo, Args};
use crate::diff::has_conflict_markers;
use crate::repo::Repo;
use crate::util::Result;
use crate::{bail, err};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

fn endpoint() -> Result<String> {
    let addr = std::env::var("EHIKO_OLLAMA").unwrap_or_else(|_| "127.0.0.1:11434".into());
    let loopback = addr.to_socket_addrs().map(|mut it| it.all(|a| a.ip().is_loopback())).unwrap_or(false);
    if !loopback && std::env::var("EHIKO_OLLAMA_ALLOW_REMOTE").is_err() {
        bail!("refusing to send plaintext to non-local model at {addr} (set EHIKO_OLLAMA_ALLOW_REMOTE=1 to override)");
    }
    Ok(addr)
}

pub fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn json_string_field(body: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\"");
    let mut i = body.find(&key)? + key.len();
    let b = body.as_bytes();
    while i < b.len() && (b[i] == b' ' || b[i] == b':') {
        i += 1;
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let mut out = String::new();
    let mut chars = body[i..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'u' => {
                    let h: String = (0..4).filter_map(|_| chars.next()).collect();
                    let cp = u32::from_str_radix(&h, 16).ok()?;
                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                }
                x => out.push(x),
            },
            c => out.push(c),
        }
    }
    None
}

fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") else { break };
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..pos]).unwrap_or("0").trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = pos + 2;
        if start + size > rest.len() {
            break;
        }
        out.extend_from_slice(&rest[start..start + size]);
        rest = &rest[(start + size + 2).min(rest.len())..];
    }
    out
}

pub fn generate(prompt: &str) -> Result<String> {
    let addr = endpoint()?;
    let model = current_model();
    let body = format!("{{\"model\":{},\"prompt\":{},\"stream\":false}}", json_escape(&model), json_escape(prompt));
    let mut s = TcpStream::connect(&addr).map_err(|_| err!("no local model at {addr} — start Ollama (`ollama serve`) or set EHIKO_OLLAMA"))?;
    s.set_read_timeout(Some(Duration::from_secs(300)))?;
    write!(s, "POST /api/generate HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut resp = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => resp.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if !resp.is_empty() && matches!(e.kind(), std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => break,
            Err(e) => return Err(e.into()),
        }
    }
    interpret_reply(&resp, &model)
}

pub fn interpret_reply(resp: &[u8], model: &str) -> Result<String> {
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| err!("bad reply from model"))?;
    let head = String::from_utf8_lossy(&resp[..split]).to_lowercase();
    let raw = &resp[split + 4..];
    let body = if head.contains("transfer-encoding: chunked") { dechunk(raw) } else { raw.to_vec() };
    let text = String::from_utf8_lossy(&body);
    let status = head.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("").to_string();
    if status != "200" {
        let why = json_string_field(&text, "error").unwrap_or_else(|| text.trim().chars().take(200).collect());
        if why.contains("not found") {
            bail!("the model '{model}' isn't installed in Ollama — run `ollama pull {model}`, or pick one listed by `ollama list` with `ehiko settings model NAME`");
        }
        bail!("model returned HTTP {status}: {why}");
    }
    json_string_field(&text, "response").map(|s| s.trim().to_string()).ok_or_else(|| err!("model reply had no response field"))
}

pub fn draft_title(r: &Repo) -> Result<(String, String)> {
    let mut diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("no changes to describe");
    }
    if diff.len() > 8000 {
        diff.truncate(8000);
        diff.push_str("\n[diff truncated]\n");
    }
    let prompt = format!(
        "Write a commit title and short description for this diff.\n\
         Title: imperative mood, under 60 characters, no trailing period.\n\
         Description: one or two plain sentences on what changed and why it matters.\n\
         Reply exactly in this form:\nTITLE: <title>\nDESCRIPTION: <description>\n\nDiff:\n{diff}"
    );
    let out = generate(&prompt)?;
    let title = out.lines().find_map(|l| l.strip_prefix("TITLE:")).map(|s| s.trim().to_string()).unwrap_or_else(|| out.lines().next().unwrap_or("").trim().to_string());
    let desc = out.lines().find_map(|l| l.strip_prefix("DESCRIPTION:")).map(|s| s.trim().to_string()).unwrap_or_default();
    if title.is_empty() {
        bail!("the model didn't produce a title");
    }
    Ok((title.chars().take(100).collect(), desc))
}

fn clip(mut diff: String, max: usize) -> String {
    if diff.len() > max {
        let mut cut = max;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
        diff.push_str("\n[diff truncated]\n");
    }
    diff
}

pub fn explain(r: &Repo) -> Result<String> {
    let diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("nothing changed since your last save");
    }
    generate(&format!(
        "Explain these unsaved changes to a teammate in plain language.\n\
         Write 2 to 5 short bullet points starting with \"- \". Say what changed and why it might matter. \
         No preamble, no code blocks.\n\nDiff:\n{}",
        clip(diff, 12000)
    ))
}

pub fn explain_file(path: &str) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| err!("can't read {path}: {e}"))?;
    if bytes.iter().take(4096).any(|b| *b == 0) {
        bail!("{path} isn't a text file, so the assistant can't read it");
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    if text.trim().is_empty() {
        bail!("{path} is empty");
    }
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    generate(&format!(
        "Explain the file {name} to someone opening it for the first time.\n\
         Start with one sentence on what it is for, then 2 to 5 short bullet points starting with \"- \" on its main parts. \
         Plain words, no code blocks, no preamble.\n\nFile:\n{}",
        clip(text, 14000)
    ))
}

pub fn check(r: &Repo) -> Result<String> {
    let diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("nothing changed since your last save");
    }
    generate(&format!(
        "Review these unsaved changes before they are saved. Look for: mistakes or likely bugs, typos, \
         leftover debugging or temporary code, unfinished parts (TODO), and passwords, keys or tokens that must not be shared.\n\
         List only real problems as short bullet points starting with \"- \", naming the file. \
         If there is nothing worth fixing, reply exactly: Looks good.\n\nDiff:\n{}",
        clip(diff, 12000)
    ))
}

pub fn summarize(r: &Repo, from: Option<&str>, to: &str) -> Result<String> {
    let diff = crate::ops::compare(r, from, Some(to))?;
    if diff.is_empty() {
        bail!("that proposal doesn't change any files");
    }
    generate(&format!(
        "A teammate proposed this change. Summarize it for a reviewer who has to decide whether to approve it.\n\
         Reply with: one sentence on what it does, then up to 4 bullet points starting with \"- \" on the important details, \
         then a final line starting with \"Worth checking:\" naming anything risky or unclear (or \"Worth checking: nothing stands out\").\n\nDiff:\n{}",
        clip(diff, 14000)
    ))
}

pub fn catchup(r: &Repo, n: usize) -> Result<String> {
    let hist = crate::api::history(r, n.max(1))?;
    let titles: Vec<String> = hist.split("\"title\":").skip(1).filter_map(|x| json_string_field(&format!("{{\"t\":{x}"), "t")).filter(|t| !t.is_empty()).collect();
    if titles.is_empty() {
        bail!("nothing has been saved yet");
    }
    generate(&format!(
        "These are the most recent saved versions of a project, newest first:\n{}\n\n\
         Tell someone coming back what has been happening, in 2 to 4 short bullet points starting with \"- \". \
         Group related work together. No preamble.",
        titles.iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n")
    ))
}

fn ollama_get(path: &str) -> Result<String> {
    let addr = endpoint()?;
    let sock = addr.to_socket_addrs()?.next().ok_or_else(|| err!("can't find {addr}"))?;
    let mut s = TcpStream::connect_timeout(&sock, Duration::from_millis(800)).map_err(|_| err!("Ollama isn't running"))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")?;
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp);
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| err!("bad reply from Ollama"))?;
    let head = String::from_utf8_lossy(&resp[..split]).to_lowercase();
    let raw = &resp[split + 4..];
    Ok(String::from_utf8_lossy(&if head.contains("transfer-encoding: chunked") { dechunk(raw) } else { raw.to_vec() }).to_string())
}

pub fn prompt(text: &str, file: Option<&str>, changes: Option<&Repo>) -> Result<String> {
    if text.trim().is_empty() {
        bail!("write what you want the model to do");
    }
    let mut ctx = String::new();
    if let Some(path) = file {
        let bytes = std::fs::read(path).map_err(|e| err!("can't read {path}: {e}"))?;
        if bytes.iter().take(4096).any(|b| *b == 0) {
            bail!("{path} isn't a text file");
        }
        ctx.push_str(&format!("\n\nFile {path}:\n{}", clip(String::from_utf8_lossy(&bytes).to_string(), 14000)));
    }
    if let Some(r) = changes {
        let diff = crate::ops::compare(r, None, None)?;
        if !diff.is_empty() {
            ctx.push_str(&format!("\n\nUnsaved changes (diff):\n{}", clip(diff, 12000)));
        }
    }
    generate(&format!("{}{ctx}\n\nAnswer briefly and plainly.", text.trim()))
}

pub fn pull(model: &str) -> Result<()> {
    let addr = endpoint()?;
    let body = format!("{{\"name\":{},\"stream\":false}}", json_escape(model));
    let mut s = TcpStream::connect(&addr).map_err(|_| err!("Ollama isn't running"))?;
    s.set_read_timeout(Some(Duration::from_secs(3600)))?;
    write!(s, "POST /api/pull HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp);
    let text = String::from_utf8_lossy(&resp).to_string();
    let head = text.lines().next().unwrap_or("").to_string();
    if !head.contains(" 200") {
        let why = json_string_field(&text, "error").unwrap_or(head);
        bail!("couldn't download {model}: {why}");
    }
    if let Some(e) = json_string_field(&text, "error") {
        bail!("couldn't download {model}: {e}");
    }
    Ok(())
}

pub fn status_json() -> String {
    let model = current_model();
    match ollama_get("/api/tags") {
        Ok(body) => {
            let models: Vec<String> = body.split("\"name\":").skip(1).filter_map(|x| json_string_field(&format!("{{\"n\":{x}"), "n")).collect();
            let installed = models.iter().any(|m| m == &model || m.split(':').next() == Some(model.as_str()));
            format!("{{\"running\":true,\"model\":{},\"installed\":{installed},\"models\":[{}]}}", json_escape(&model), models.iter().map(|m| json_escape(m)).collect::<Vec<_>>().join(","))
        }
        Err(e) => format!("{{\"running\":false,\"model\":{},\"installed\":false,\"models\":[],\"error\":{}}}", json_escape(&model), json_escape(&e.to_string())),
    }
}

pub fn suggest_resolution(content: &str) -> Result<String> {
    let prompt = format!(
        "This file has merge conflict markers. Each conflict shows the current branch's version, \
         then the original (base) after |||||||, then the other branch's version after =======.\n\
         Produce the fully resolved file that keeps the intent of both changes. \
         Output ONLY the file contents — no explanations, no code fences, no markers.\n\n{content}"
    );
    let mut out = generate(&prompt)?;
    if out.starts_with("```") {
        out = out.lines().skip(1).take_while(|l| !l.starts_with("```")).collect::<Vec<_>>().join("\n");
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

pub fn paraphrase(text: &str) -> Result<String> {
    let prompt = format!(
        "Rewrite the following comment in plain, neutral wording, keeping its meaning exactly. \
         Use simple sentences, no slang, no emoji, standard spelling and punctuation. \
         Output only the rewritten comment.\n\nComment: {text}"
    );
    generate(&prompt)
}

pub fn run(a: &Args) -> Result<()> {
    match a.arg(0, "assist subcommand (title, explain, check, file, prompt, summarize, pull, catchup, resolve, paraphrase, status, model)")? {
        "title" if a.has("--json") => {
            let r = open_repo()?;
            let (t, d) = draft_title(&r)?;
            println!("{{\"title\":{},\"description\":{}}}", json_escape(&t), json_escape(&d));
        }
        "explain" => println!("{}", explain(&open_repo()?)?),
        "check" => println!("{}", check(&open_repo()?)?),
        "file" => println!("{}", explain_file(a.arg(1, "the file to explain")?)?),
        "summarize" => {
            let r = open_repo()?;
            let to = a.arg(1, "the version to summarize")?;
            let given = a.pos.get(2).map(|s| s.to_string()).filter(|s| s != "-");
            let from = match given {
                Some(f) => Some(f),
                None => r.version(&r.resolve(to)?)?.parents.first().map(|p| crate::util::hex(p)),
            };
            println!("{}", summarize(&r, from.as_deref(), to)?);
        }
        "catchup" => {
            let n = a.pos.get(1).and_then(|v| v.parse().ok()).unwrap_or(15);
            println!("{}", catchup(&open_repo()?, n)?);
        }
        "status" => println!("{}", status_json()),
        "prompt" => {
            let text = a.pos[1..].join(" ");
            let repo = if a.has("--changes") { Some(open_repo()?) } else { None };
            println!("{}", prompt(&text, a.get("--file"), repo.as_ref())?);
        }
        "pull" => {
            let name = a.arg(1, "model name, like llama3.2 or qwen2.5:7b")?;
            pull(name)?;
            set_model(name)?;
            println!("downloaded {name} and switched to it");
        }
        "model" => {
            let name = a.arg(1, "model name")?;
            set_model(name)?;
            println!("ehiko now uses the model '{name}'");
        }
        "title" => {
            let r = open_repo()?;
            let (t, d) = draft_title(&r)?;
            println!("title:       {t}\ndescription: {d}\n\nto use it: ehiko record -m \"{}\" --desc \"{}\"", t.replace('"', "'"), d.replace('"', "'"));
        }
        "resolve" => {
            let path = a.arg(1, "file with conflict markers")?;
            let content = std::fs::read_to_string(path)?;
            if !has_conflict_markers(&content) {
                bail!("{path} has no conflict markers");
            }
            let fixed = suggest_resolution(&content)?;
            if has_conflict_markers(&fixed) {
                bail!("the model left conflict markers in place; resolve this one by hand");
            }
            if a.has("--write") {
                std::fs::write(path, &fixed)?;
                println!("wrote the suggested resolution to {path} — review it with `ehiko compare`, then record");
            } else {
                print!("{fixed}");
                eprintln!("(suggestion only — add --write to replace the file)");
            }
        }
        "paraphrase" => {
            let text = a.pos[1..].join(" ");
            println!("{}", paraphrase(&text)?);
        }
        other => bail!("unknown assist subcommand '{other}'"),
    }
    Ok(())
}

pub fn current_model() -> String {
    if let Ok(m) = std::env::var("EHIKO_MODEL") {
        return m;
    }
    std::fs::read_to_string(crate::identity::home().join("model")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "llama3.2".into())
}

pub fn set_model(name: &str) -> Result<()> {
    std::fs::create_dir_all(crate::identity::home())?;
    std::fs::write(crate::identity::home().join("model"), name)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn explains_missing_model() {
        let r = b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\n\r\n{\"error\":\"model \\\"llama3.2\\\" not found, try pulling it first\"}";
        let e = interpret_reply(r, "llama3.2").unwrap_err().0;
        assert!(e.contains("ollama pull llama3.2"), "{e}");
        let r = b"HTTP/1.1 500 Internal Server Error\r\n\r\n{\"error\":\"out of memory\"}";
        assert!(interpret_reply(r, "x").unwrap_err().0.contains("HTTP 500: out of memory"));
        let r = b"HTTP/1.1 200 OK\r\n\r\n{\"response\":\"hi\"}";
        assert_eq!(interpret_reply(r, "x").unwrap(), "hi");
    }

    #[test]
    fn json_roundtrip() {
        let s = "line \"one\"\n\ttab \\ back";
        let j = format!("{{\"model\":\"x\",\"response\":{},\"done\":true}}", json_escape(s));
        assert_eq!(json_string_field(&j, "response").unwrap(), s);
        assert_eq!(json_string_field("{\"response\":\"caf\\u00e9\"}", "response").unwrap(), "café");
    }

    #[test]
    fn talks_to_a_local_model_server() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = vec![0u8; 65536];
            loop {
                let n = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(i) = text.find("\r\n\r\n") {
                    let len = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if got.len() >= i + 4 + len || n == 0 {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&got).to_string();
            let body = "{\"response\":\"TITLE: Fix the parser\\nDESCRIPTION: Handles empty input.\",\"done\":true}";
            let chunked = format!("{:x}\r\n{body}\r\n0\r\n\r\n", body.len());
            write!(c, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunked}").unwrap();
            let _ = c.shutdown(std::net::Shutdown::Write);
            req
        });
        unsafe { std::env::set_var("EHIKO_OLLAMA", &addr) };
        let out = generate("hello").unwrap();
        let req = h.join().unwrap();
        assert!(req.contains("\"stream\":false"));
        assert!(out.starts_with("TITLE: Fix the parser"));
        unsafe { std::env::set_var("EHIKO_OLLAMA", "8.8.8.8:11434") };
        assert!(generate("x").unwrap_err().0.contains("refusing"));
        unsafe { std::env::remove_var("EHIKO_OLLAMA") };
    }
}
