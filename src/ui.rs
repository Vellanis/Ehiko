use crate::cli::{open_repo, Args};
use crate::crypto::rng;
use crate::util::{ct_eq, hex, Result};
use crate::err;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const PAGE: &str = include_str!("ui.html");
const CSP: &str = "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

fn open_at(root: &std::path::Path) -> Result<crate::repo::Repo> {
    crate::repo::Repo::open(root, crate::identity::load()?)
}

const ALLOWED: &[&str] = &[
    "save", "share", "sync", "undo", "idea", "switch", "combine", "keep", "discard", "approve", "comment", "like", "admit", "vote", "invite", "propose", "record",
    "delegate", "settings", "recovery-code", "access", "journal", "upgrade",
];

pub fn run(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let root = r.root.clone();
    drop(r);
    std::env::set_current_dir(&root)?;
    let port: u16 = a.get("--port").and_then(|p| p.parse().ok()).unwrap_or(0);
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| err!("can't open the local page on port {port}: {e}"))?;
    let port = l.local_addr()?.port();
    let token = hex(&rng::bytes32()[..16]);
    let url = format!("http://127.0.0.1:{port}/?t={token}");
    println!("ehiko is open in your browser:\n  {url}\n");
    println!("only this computer can use it, and only with that link. Ctrl-C closes it.");
    if !a.has("--no-open") {
        open_browser(&url);
    }
    for conn in l.incoming() {
        let Ok(c) = conn else { continue };
        let token = token.clone();
        let root = root.clone();
        std::thread::spawn(move || {
            let _ = handle(c, &token, port, &root);
        });
    }
    Ok(())
}

pub fn open_external(url: &str) -> bool {
    crate::util::private_std_handles();
    let r = if cfg!(windows) {
        Command::new("rundll32").stdin(Stdio::null()).args(["url.dll,FileProtocolHandler", url]).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    } else if cfg!(target_os = "macos") {
        Command::new("open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    } else {
        Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };
    r.is_ok()
}

fn open_browser(url: &str) {
    if !open_external(url) {
        println!("(couldn't open a browser by itself — copy the link above into one)");
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn read_request(c: &mut TcpStream) -> Result<Request> {
    c.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let head_end = loop {
        let n = c.read(&mut tmp)?;
        if n == 0 {
            return Err(err!("closed"));
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 64 * 1024 {
            return Err(err!("headers too large"));
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
    let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    if len > 1 << 20 {
        return Err(err!("body too large"));
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = c.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(len);
    Ok(Request { method, path, query, headers, body })
}

fn respond(c: &mut TcpStream, status: &str, ctype: &str, body: &[u8], extra: &str) -> Result<()> {
    write!(
        c,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Resource-Policy: same-origin\r\n{extra}Connection: close\r\n\r\n",
        body.len()
    )?;
    c.write_all(body)?;
    c.flush()?;
    Ok(())
}

fn query_param(q: &str, key: &str) -> Option<String> {
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| url_decode(v))
    })
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn parse_args(body: &str) -> Option<Vec<String>> {
    let s = body.trim();
    let i = s.find("\"args\"")?;
    let rest = &s[i + 6..];
    let start = rest.find('[')?;
    let chars: Vec<char> = rest[start + 1..].chars().collect();
    let mut out = Vec::new();
    let mut k = 0;
    loop {
        while k < chars.len() && (chars[k].is_whitespace() || chars[k] == ',') {
            k += 1;
        }
        if k >= chars.len() {
            return None;
        }
        if chars[k] == ']' {
            return Some(out);
        }
        if chars[k] != '"' {
            return None;
        }
        k += 1;
        let mut cur = String::new();
        loop {
            let ch = *chars.get(k)?;
            k += 1;
            match ch {
                '"' => break,
                '\\' => {
                    let e = *chars.get(k)?;
                    k += 1;
                    match e {
                        'n' => cur.push('\n'),
                        't' => cur.push('\t'),
                        'r' => cur.push('\r'),
                        'u' => {
                            let h: String = chars.get(k..k + 4)?.iter().collect();
                            k += 4;
                            cur.push(char::from_u32(u32::from_str_radix(&h, 16).ok()?).unwrap_or('?'));
                        }
                        other => cur.push(other),
                    }
                }
                other => cur.push(other),
            }
        }
        out.push(cur);
        if out.len() > 32 {
            return None;
        }
    }
}

fn handle(mut c: TcpStream, token: &str, port: u16, root: &PathBuf) -> Result<()> {
    let req = read_request(&mut c)?;
    let host = req.header("host").unwrap_or("");
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return respond(&mut c, "403 Forbidden", "text/plain", b"wrong host", "");
    }
    if req.method == "GET" && (req.path == "/" || req.path == "/index.html") {
        return respond(&mut c, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes(), CSP);
    }
    if !req.path.starts_with("/api/") {
        return respond(&mut c, "404 Not Found", "text/plain", b"not found", "");
    }
    let given = req.header("x-ehiko-token").unwrap_or("");
    if !ct_eq(given.as_bytes(), token.as_bytes()) {
        return respond(&mut c, "403 Forbidden", "application/json", b"{\"error\":\"open the link that ehiko ui printed\"}", "");
    }
    if let Some(origin) = req.header("origin") {
        if origin != format!("http://127.0.0.1:{port}") && origin != format!("http://localhost:{port}") {
            return respond(&mut c, "403 Forbidden", "application/json", b"{\"error\":\"cross-site request refused\"}", "");
        }
    }
    let json = |body: String| -> (String, Vec<u8>) { ("application/json".into(), body.into_bytes()) };
    let out: std::result::Result<(String, Vec<u8>), String> = match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/state") => match open_at(root).and_then(|mut r| crate::api::state(&mut r, true)) {
            Ok(s) => Ok(json(s)),
            Err(e) => Err(e.to_string()),
        },
        ("GET", "/api/diff") => {
            let path = query_param(&req.query, "path").unwrap_or_default();
            match open_at(root).and_then(|r| crate::api::file_diff(&r, &path)) {
                Ok(d) => Ok(("text/plain; charset=utf-8".into(), d.into_bytes())),
                Err(e) => Err(e.to_string()),
            }
        }
        ("GET", "/api/file-history") => {
            let path = query_param(&req.query, "path").unwrap_or_default();
            match open_at(root).and_then(|r| crate::api::file_history(&r, &path, 50)) {
                Ok(s) => Ok(json(s)),
                Err(e) => Err(e.to_string()),
            }
        }
        ("POST", "/api/run") => {
            let body = String::from_utf8_lossy(&req.body).to_string();
            match parse_args(&body) {
                Some(args) if args.first().is_some_and(|a| ALLOWED.contains(&a.as_str())) => {
                    let exe = std::env::current_exe().map_err(|e| e.to_string());
                    match exe {
                        Ok(exe) => {
                            let o = Command::new(exe).args(&args).current_dir(root).env_remove("EHIKO_INTERACTIVE").stdin(Stdio::null()).output();
                            match o {
                                Ok(o) => {
                                    let mut text = String::from_utf8_lossy(&o.stdout).to_string();
                                    text.push_str(&String::from_utf8_lossy(&o.stderr));
                                    Ok(json(format!("{{\"ok\":{},\"output\":{}}}", o.status.success(), crate::assist::json_escape(text.trim_end()))))
                                }
                                Err(e) => Err(e.to_string()),
                            }
                        }
                        Err(e) => Err(e),
                    }
                }
                Some(_) => Err("that command isn't available here — use the terminal".into()),
                None => Err("bad request".into()),
            }
        }
        _ => Err("not found".into()),
    };
    match out {
        Ok((ct, b)) => respond(&mut c, "200 OK", &ct, &b, ""),
        Err(e) => respond(&mut c, "400 Bad Request", "application/json", format!("{{\"error\":{}}}", crate::assist::json_escape(&e)).as_bytes(), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_argument_lists() {
        assert_eq!(parse_args("{\"args\":[\"save\",\"a \\\"b\\\" \\u00e9\"]}"), Some(vec!["save".to_string(), "a \"b\" é".to_string()]));
        assert_eq!(parse_args("{\"args\": []}"), Some(vec![]));
        assert_eq!(parse_args("{\"args\": [1]}"), None);
        assert_eq!(parse_args("nothing"), None);
        assert_eq!(url_decode("a%20b+c%2Fd"), "a b c/d");
    }
}
