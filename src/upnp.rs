use crate::util::Result;
use crate::{bail, err};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

const SSDP: &str = "239.255.255.250:1900";
const SERVICES: [&str; 3] = ["urn:schemas-upnp-org:service:WANIPConnection:2", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANPPPConnection:1"];

#[derive(Clone, Debug)]
pub struct Mapping {
    pub external_ip: String,
    pub port: u16,
    control: String,
    service: String,
}

pub fn enabled() -> bool {
    std::env::var("EHIKO_UPNP").map(|v| v != "off").unwrap_or(true) && crate::config::get("upnp").is_none_or(|v| v != "off")
}

pub fn is_public(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || (o[0] == 100 && (64..128).contains(&o[1])) || o[0] == 0 || o[0] >= 224)
        }
        IpAddr::V6(v) => !(v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80),
    }
}

fn discover(target: &str) -> Result<String> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_read_timeout(Some(Duration::from_millis(400)))?;
    let mut sts: Vec<&str> = SERVICES.to_vec();
    sts.push("urn:schemas-upnp-org:device:InternetGatewayDevice:1");
    for st in &sts {
        let msg = format!("M-SEARCH * HTTP/1.1\r\nHOST: {SSDP}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
        s.send_to(msg.as_bytes(), target)?;
    }
    let start = Instant::now();
    let mut buf = [0u8; 2048];
    while start.elapsed() < Duration::from_millis(2500) {
        let Ok((n, _)) = s.recv_from(&mut buf) else { continue };
        let text = String::from_utf8_lossy(&buf[..n]);
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("location") {
                    return Ok(v.trim().to_string());
                }
            }
        }
    }
    bail!("no router answered the port-opening request (UPnP is off or not supported)")
}

fn split_url(url: &str) -> Result<(String, String)> {
    let rest = url.strip_prefix("http://").ok_or_else(|| err!("router address isn't plain http: {url}"))?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = if host.contains(':') { host.to_string() } else { format!("{host}:80") };
    Ok((host, path.to_string()))
}

fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let Some(nl) = body[i..].windows(2).position(|w| w == b"\r\n") else { break };
        let size = usize::from_str_radix(String::from_utf8_lossy(&body[i..i + nl]).split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        i += nl + 2;
        if size == 0 || i + size > body.len() {
            break;
        }
        out.extend_from_slice(&body[i..i + size]);
        i += size + 2;
    }
    out
}

fn http(url: &str, method: &str, extra: &[(&str, String)], body: &str) -> Result<String> {
    let (host, path) = split_url(url)?;
    let addr = host.to_socket_addrs()?.next().ok_or_else(|| err!("can't find {host}"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in extra {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes())?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| err!("the router sent a broken reply"))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut body = raw[split + 4..].to_vec();
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    let status = head.split_whitespace().nth(1).unwrap_or("");
    let text = String::from_utf8_lossy(&body).to_string();
    if status != "200" {
        let why = tag(&text, "errorDescription").unwrap_or_else(|| format!("status {status}"));
        bail!("the router refused: {why}");
    }
    Ok(text)
}

fn tag(xml: &str, name: &str) -> Option<String> {
    let open = xml.find(&format!("<{name}>")).or_else(|| xml.find(&format!(":{name}>")).map(|i| xml[..i].rfind('<').unwrap_or(i)))?;
    let start = xml[open..].find('>')? + open + 1;
    let end = xml[start..].find("</")? + start;
    Some(xml[start..end].trim().to_string())
}

fn find_service(desc: &str, location: &str) -> Result<(String, String)> {
    for svc in SERVICES {
        let Some(i) = desc.find(&format!(">{svc}<")) else { continue };
        let block_end = desc[i..].find("</service>").map(|e| e + i).unwrap_or(desc.len());
        let Some(control) = tag(&desc[i..block_end], "controlURL") else { continue };
        let url = if control.starts_with("http://") {
            control
        } else {
            let base = tag(desc, "URLBase").unwrap_or_else(|| {
                let (host, _) = split_url(location).unwrap_or_default();
                format!("http://{host}")
            });
            format!("{}/{}", base.trim_end_matches('/'), control.trim_start_matches('/'))
        };
        return Ok((url, svc.to_string()));
    }
    bail!("the router doesn't offer port opening")
}

fn soap(control: &str, service: &str, action: &str, args: &[(&str, String)]) -> Result<String> {
    let mut inner = String::new();
    for (k, v) in args {
        inner.push_str(&format!("<{k}>{v}</{k}>"));
    }
    let body = format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{service}\">{inner}</u:{action}></s:Body></s:Envelope>");
    http(control, "POST", &[("Content-Type", "text/xml; charset=\"utf-8\"".into()), ("SOAPAction", format!("\"{service}#{action}\""))], &body)
}

pub fn map_port(port: u16, local_ip: &str) -> Result<Mapping> {
    let target = std::env::var("EHIKO_UPNP_TARGET").unwrap_or_else(|_| SSDP.into());
    map_port_via(&target, port, local_ip)
}

pub fn map_port_via(target: &str, port: u16, local_ip: &str) -> Result<Mapping> {
    let location = discover(target)?;
    let desc = http(&location, "GET", &[], "")?;
    let (control, service) = find_service(&desc, &location)?;
    soap(&control, &service, "AddPortMapping", &[
        ("NewRemoteHost", String::new()),
        ("NewExternalPort", port.to_string()),
        ("NewProtocol", "TCP".into()),
        ("NewInternalPort", port.to_string()),
        ("NewInternalClient", local_ip.to_string()),
        ("NewEnabled", "1".into()),
        ("NewPortMappingDescription", "ehiko".into()),
        ("NewLeaseDuration", "3600".into()),
    ])?;
    let r = soap(&control, &service, "GetExternalIPAddress", &[])?;
    let external_ip = tag(&r, "NewExternalIPAddress").ok_or_else(|| err!("the router didn't say its internet address"))?;
    let ip: IpAddr = external_ip.parse().map_err(|_| err!("the router reported a strange address: {external_ip}"))?;
    if !is_public(&ip) {
        bail!("the router opened a port, but it is itself behind another router (address {external_ip}) — teammates can still reach you through other members");
    }
    Ok(Mapping { external_ip, port, control, service })
}

pub fn unmap(m: &Mapping) {
    let _ = soap(&m.control, &m.service, "DeletePortMapping", &[("NewRemoteHost", String::new()), ("NewExternalPort", m.port.to_string()), ("NewProtocol", "TCP".into())]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn fake_router(external: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let http_l = TcpListener::bind("127.0.0.1:0").unwrap();
        let hp = http_l.local_addr().unwrap().port();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let target = udp.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                let Ok((n, from)) = udp.recv_from(&mut buf) else { break };
                if String::from_utf8_lossy(&buf[..n]).starts_with("M-SEARCH") {
                    let _ = udp.send_to(format!("HTTP/1.1 200 OK\r\nLOCATION: http://127.0.0.1:{hp}/rootDesc.xml\r\nST: x\r\n\r\n").as_bytes(), from);
                }
            }
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for c in http_l.incoming() {
                let Ok(mut c) = c else { continue };
                let mut buf = vec![0u8; 8192];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.starts_with("GET /rootDesc.xml") {
                    "<root><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></serviceList></device></root>".to_string()
                } else if req.contains("#AddPortMapping") {
                    s2.lock().unwrap().push(req.clone());
                    "<s:Envelope><s:Body><u:AddPortMappingResponse/></s:Body></s:Envelope>".to_string()
                } else if req.contains("#GetExternalIPAddress") {
                    format!("<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>{external}</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>")
                } else {
                    s2.lock().unwrap().push(req.clone());
                    String::new()
                };
                let chunked = format!("{:x}\r\n{body}\r\n0\r\n\r\n", body.len());
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunked}").as_bytes());
            }
        });
        (target, seen)
    }

    #[test]
    fn opens_a_port_on_a_router() {
        let (target, seen) = fake_router("203.0.113.7");
        let m = map_port_via(&target, 7070, "192.168.1.20").unwrap();
        assert_eq!(m.external_ip, "203.0.113.7");
        let reqs = seen.lock().unwrap().clone();
        assert!(reqs.iter().any(|r| r.contains("<NewExternalPort>7070</NewExternalPort>") && r.contains("<NewInternalClient>192.168.1.20</NewInternalClient>")));
        unmap(&m);
        assert!(seen.lock().unwrap().iter().any(|r| r.contains("#DeletePortMapping")));
    }

    #[test]
    fn notices_a_router_behind_another_router() {
        let (target, _) = fake_router("100.72.1.9");
        let e = map_port_via(&target, 7071, "192.168.1.20").unwrap_err();
        assert!(e.0.contains("behind another router"));
        assert!(is_public(&"8.8.8.8".parse().unwrap()) && !is_public(&"10.1.2.3".parse().unwrap()) && !is_public(&"fd00::1".parse().unwrap()));
    }
}
