use crate::util::Result;
use crate::{bail, err};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub addr: String,
    pub base: String,
}

pub fn parse_url(url: &str) -> Result<Target> {
    let u = url.trim();
    if u.starts_with("https://") {
        bail!("ehiko talks plain HTTP only, so it can't reach {u} directly. Run a local gateway (for example LiteLLM or an Ollama proxy) and add its local address instead");
    }
    let rest = u.strip_prefix("http://").unwrap_or(u);
    let (hostport, base) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].trim_end_matches('/').to_string()),
        None => (rest, String::new()),
    };
    if hostport.is_empty() {
        bail!("give an address like 127.0.0.1:11434 or http://127.0.0.1:1234");
    }
    let addr = if hostport.starts_with('[') {
        if hostport.contains("]:") { hostport.to_string() } else { format!("{hostport}:80") }
    } else if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{hostport}:80")
    };
    Ok(Target { addr, base })
}

pub fn is_local(addr: &str) -> bool {
    addr.to_socket_addrs().map(|mut it| it.all(|a| a.ip().is_loopback())).unwrap_or(false)
}

pub fn is_private(addr: &str) -> bool {
    addr.to_socket_addrs()
        .map(|mut it| {
            it.all(|a| match a.ip() {
                std::net::IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
                std::net::IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
            })
        })
        .unwrap_or(false)
}

enum Mode {
    Len(usize),
    Chunked { left: usize, done: bool },
    Close,
}

pub struct Response {
    pub status: u16,
    pub head: String,
    r: BufReader<TcpStream>,
    mode: Mode,
}

impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match &mut self.mode {
            Mode::Len(left) => {
                if *left == 0 {
                    return Ok(0);
                }
                let n = buf.len().min(*left);
                let got = self.r.read(&mut buf[..n])?;
                *left -= got;
                Ok(got)
            }
            Mode::Close => self.r.read(buf),
            Mode::Chunked { left, done } => {
                if *done {
                    return Ok(0);
                }
                if *left == 0 {
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if self.r.read_line(&mut line)? == 0 {
                            *done = true;
                            return Ok(0);
                        }
                        if !line.trim().is_empty() {
                            break;
                        }
                    }
                    let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
                    if size == 0 {
                        *done = true;
                        return Ok(0);
                    }
                    *left = size;
                }
                let n = buf.len().min(*left);
                let got = self.r.read(&mut buf[..n])?;
                if got == 0 {
                    *done = true;
                }
                *left -= got;
                if *left == 0 {
                    let mut crlf = [0u8; 2];
                    let _ = self.r.read_exact(&mut crlf);
                }
                Ok(got)
            }
        }
    }
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(mut self) -> Result<String> {
        let mut out = Vec::new();
        match self.read_to_end(&mut out) {
            Ok(_) => {}
            Err(e) if !out.is_empty() && matches!(e.kind(), std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn lines(&mut self, mut f: impl FnMut(&str) -> Result<bool>) -> Result<()> {
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = match self.read(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => 0,
                Err(e) => return Err(e.into()),
            };
            if n == 0 {
                let last = String::from_utf8_lossy(&pending).into_owned();
                if !last.trim().is_empty() {
                    f(last.trim_end_matches(['\r', '\n']))?;
                }
                return Ok(());
            }
            pending.extend_from_slice(&buf[..n]);
            while let Some(i) = pending.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = pending.drain(..=i).collect();
                let text = String::from_utf8_lossy(&line).into_owned();
                if !f(text.trim_end_matches(['\r', '\n']))? {
                    return Ok(());
                }
            }
        }
    }
}

pub fn request(t: &Target, method: &str, path: &str, headers: &[(String, String)], body: &[u8], timeout: Duration) -> Result<Response> {
    let sock = t.addr.to_socket_addrs().map_err(|_| err!("can't find {}", t.addr))?.next().ok_or_else(|| err!("can't find {}", t.addr))?;
    let s = TcpStream::connect_timeout(&sock, Duration::from_secs(5)).map_err(|_| err!("nothing answers at {}", t.addr))?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?;
    let _ = s.set_nodelay(true);
    let mut w = s.try_clone()?;
    let mut req = format!("{method} {}{path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\n", t.base, t.addr);
    for (k, v) in headers {
        if k.contains(['\r', '\n']) || v.contains(['\r', '\n']) {
            bail!("bad header");
        }
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if method != "GET" {
        req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    let mut out = req.into_bytes();
    out.extend_from_slice(body);
    w.write_all(&out)?;
    let mut r = BufReader::new(s);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            bail!("{} closed the connection without answering", t.addr);
        }
        if line == "\r\n" || line == "\n" {
            if head.starts_with("HTTP/1.1 100") || head.starts_with("HTTP/1.0 100") {
                head.clear();
                continue;
            }
            break;
        }
        head.push_str(&line);
        if head.len() > 64 * 1024 {
            bail!("reply headers too long");
        }
    }
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or_else(|| err!("{} didn't answer with HTTP", t.addr))?;
    let lower = head.to_ascii_lowercase();
    let mode = if lower.contains("transfer-encoding: chunked") {
        Mode::Chunked { left: 0, done: false }
    } else if let Some(len) = lower.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()) {
        Mode::Len(len)
    } else {
        Mode::Close
    };
    Ok(Response { status, head, r, mode })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve_once(reply: &'static str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf);
            c.write_all(reply.as_bytes()).unwrap();
        });
        addr
    }

    #[test]
    fn urls() {
        assert_eq!(parse_url("127.0.0.1:11434").unwrap(), Target { addr: "127.0.0.1:11434".into(), base: String::new() });
        assert_eq!(parse_url("http://localhost:1234/v1/").unwrap(), Target { addr: "localhost:1234".into(), base: "/v1".into() });
        assert!(parse_url("https://api.example.com").is_err());
        assert!(is_local("127.0.0.1:1"));
    }

    #[test]
    fn reads_chunked_lines_and_lengths() {
        let addr = serve_once("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\n{\"a\":1\r\n3\r\n}\n{\r\n6\r\n\"b\":2}\r\n0\r\n\r\n");
        let mut r = request(&parse_url(&addr).unwrap(), "POST", "/x", &[], b"{}", Duration::from_secs(5)).unwrap();
        let mut got = Vec::new();
        r.lines(|l| {
            got.push(l.to_string());
            Ok(true)
        })
        .unwrap();
        assert_eq!(got, vec!["{\"a\":1}", "{\"b\":2}"]);
        let addr = serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnopeEXTRA");
        let r = request(&parse_url(&addr).unwrap(), "GET", "/", &[], b"", Duration::from_secs(5)).unwrap();
        assert_eq!(r.status, 404);
        assert_eq!(r.text().unwrap(), "nope");
    }

    #[test]
    fn continue_close_extensions_and_headers() {
        let addr = serve_once("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nConnection: close\r\n\r\nuntil the end");
        let r = request(&parse_url(&addr).unwrap(), "GET", "/", &[], b"", Duration::from_secs(5)).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.text().unwrap(), "until the end");
        let addr = serve_once("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4;ext=1\r\nabcd\r\n0\r\n\r\n");
        let r = request(&parse_url(&addr).unwrap(), "GET", "/", &[], b"", Duration::from_secs(5)).unwrap();
        assert_eq!(r.text().unwrap(), "abcd");
        let addr = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        let bad = vec![("X-Test".to_string(), "a\r\nInjected: yes".to_string())];
        assert!(request(&parse_url(&addr).unwrap(), "GET", "/", &bad, b"", Duration::from_secs(5)).is_err());
        match request(&parse_url("127.0.0.1:1").unwrap(), "GET", "/", &[], b"", Duration::from_secs(2)) {
            Err(e) => assert!(e.0.contains("nothing answers"), "{}", e.0),
            Ok(_) => panic!("port 1 answered"),
        }
    }

    #[test]
    fn more_urls() {
        assert_eq!(parse_url("[::1]:11434").unwrap().addr, "[::1]:11434");
        assert_eq!(parse_url("http://gpu-box").unwrap().addr, "gpu-box:80");
        assert_eq!(parse_url("http://127.0.0.1:8080/api/v1").unwrap().base, "/api/v1");
        assert!(parse_url("").is_err());
        assert!(parse_url("http:///x").is_err());
        assert!(is_private("192.168.1.20:11434"));
        assert!(is_private("10.0.0.5:1"));
        assert!(!is_private("8.8.8.8:1"));
        assert!(!is_local("192.168.1.20:11434"));
    }
}
