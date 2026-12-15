use crate::cli::{cwd, Args};
use crate::crypto::blake3;
use crate::crypto::ed25519;
use crate::identity;
use crate::util::{hex, unhex, unhex32, Result};
use crate::{bail, err};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

const READ_ONLY: &[&str] = &[
    "help", "--help", "-h", "changes", "compare", "history", "review", "votes", "members", "validators", "journal", "api", "version", "--version", "-V", "sbom",
    "conflicts", "ideas", "ask", "heads", "witness", "bench", "show", "access", "status", "log", "diff", "update", "fetch", "pull",
];

const SECRET_FLAGS: &[&str] = &["--key", "--password", "--token", "--words"];

pub fn should_log(cmd: &str, args: &[String]) -> bool {
    if READ_ONLY.contains(&cmd) {
        return false;
    }
    match cmd {
        "settings" | "config" | "delegate" | "branch" | "recovery-code" | "undo" | "idea" => {
            !(args.is_empty() || (cmd == "undo" && args.iter().any(|a| a == "--list")) || (cmd == "recovery-code" && !args.iter().any(|a| a == "--file" || a == "--saved")))
        }
        _ => true,
    }
}

fn redact(cmd: &str, args: &[String]) -> String {
    let mut out = vec![cmd.to_string()];
    let mut hide_next = false;
    for (i, a) in args.iter().enumerate() {
        if hide_next {
            out.push("[hidden]".into());
            hide_next = false;
            continue;
        }
        if SECRET_FLAGS.contains(&a.as_str()) {
            out.push(a.clone());
            hide_next = true;
            continue;
        }
        if let Some((k, _)) = a.split_once('=') {
            if SECRET_FLAGS.contains(&k) {
                out.push(format!("{k}=[hidden]"));
                continue;
            }
        }
        let hexish: String = a.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hexish.len() >= 64 && a.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            out.push("[hidden]".into());
            continue;
        }
        if matches!(cmd, "join" | "clone") && i == 0 {
            out.push("[invite]".into());
            continue;
        }
        out.push(if a.contains(char::is_whitespace) { format!("\"{a}\"") } else { a.clone() });
    }
    out.join(" ").replace(['\t', '\n', '\r'], " ")
}

fn path() -> PathBuf {
    match crate::repo::find_root(&cwd()) {
        Ok(root) => root.join(".ehiko").join("journal"),
        Err(_) => identity::home().join("journal"),
    }
}

struct Entry {
    seq: u64,
    ms: u64,
    account: String,
    public: String,
    outcome: String,
    command: String,
    prev: String,
    sig: String,
}

impl Entry {
    fn body(&self) -> String {
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}", self.seq, self.ms, self.account, self.public, self.outcome, self.command, self.prev)
    }

    fn hash(&self) -> [u8; 32] {
        blake3::hash_parts("ehiko journal v1", &[self.body().as_bytes()])
    }

    fn parse(line: &str) -> Option<Entry> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 8 {
            return None;
        }
        Some(Entry { seq: f[0].parse().ok()?, ms: f[1].parse().ok()?, account: f[2].into(), public: f[3].into(), outcome: f[4].into(), command: f[5].into(), prev: f[6].into(), sig: f[7].into() })
    }
}

pub fn record(cmd: &str, args: &[String], outcome: &str) {
    let _ = (|| -> Result<()> {
        let p = path();
        let dir = p.parent().ok_or_else(|| err!("no folder"))?;
        if !dir.exists() {
            return Ok(());
        }
        let text = fs::read_to_string(&p).unwrap_or_default();
        let last = text.lines().rev().find_map(Entry::parse);
        let (seq, prev) = match &last {
            Some(e) => (e.seq + 1, hex(&e.hash())),
            None => (1, hex(&[0u8; 32])),
        };
        let id = identity::peek();
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let outcome: String = outcome.replace(['\t', '\n', '\r'], " ").chars().take(160).collect();
        let mut e = Entry {
            seq,
            ms,
            account: id.as_ref().map(|i| i.account.clone()).unwrap_or_else(|| "-".into()),
            public: id.as_ref().map(|i| hex(&i.public())).unwrap_or_else(|| "-".into()),
            outcome,
            command: redact(cmd, args),
            prev,
            sig: "-".into(),
        };
        if let Some(i) = &id {
            e.sig = hex(&i.sign(&e.hash()));
        }
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&p)?;
        writeln!(f, "{}\t{}", e.body(), e.sig)?;
        Ok(())
    })();
}

fn when(ms: u64) -> String {
    let secs = ms / 1000;
    let days = secs / 86400;
    let (h, m, s) = ((secs % 86400) / 3600, (secs % 3600) / 60, secs % 60);
    let (y, mo, d) = civil(days as i64);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}Z")
}

fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

pub fn verify_text(text: &str) -> std::result::Result<(usize, Vec<String>), String> {
    let mut prev = hex(&[0u8; 32]);
    let mut seq = 0u64;
    let mut signers: Vec<String> = Vec::new();
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let e = Entry::parse(line).ok_or_else(|| format!("line {} is damaged", i + 1))?;
        if e.seq != seq + 1 {
            return Err(format!("entry {} is out of order — entries were removed or inserted", e.seq));
        }
        if e.prev != prev {
            return Err(format!("entry {} doesn't follow entry {} — the journal was edited", e.seq, seq));
        }
        if e.sig != "-" {
            let pk = unhex32(&e.public).ok_or_else(|| format!("entry {} has a bad key", e.seq))?;
            let sig: [u8; 64] = unhex(&e.sig).and_then(|s| s.try_into().ok()).ok_or_else(|| format!("entry {} has a bad signature", e.seq))?;
            if !ed25519::verify(&pk, &e.hash(), &sig) {
                return Err(format!("entry {}'s signature doesn't match — the journal was edited", e.seq));
            }
            let who = format!("{} ({}…)", e.account, &e.public[..16]);
            if !signers.contains(&who) {
                signers.push(who);
            }
        }
        prev = hex(&e.hash());
        seq = e.seq;
        n += 1;
    }
    Ok((n, signers))
}

pub fn run(a: &Args) -> Result<()> {
    let p = path();
    let text = fs::read_to_string(&p).unwrap_or_default();
    if a.has("--verify") {
        match verify_text(&text) {
            Ok((n, signers)) => {
                println!("journal intact: {n} entries, every link and signature checks out");
                if !signers.is_empty() {
                    println!("signed by: {}", signers.join(", "));
                }
                if let Some(last) = text.lines().rev().find_map(Entry::parse) {
                    println!("latest entry fingerprint: {}  (write it down somewhere else to detect a rewrite of the whole file)", &hex(&last.hash())[..32]);
                }
                return Ok(());
            }
            Err(e) => bail!("journal check FAILED: {e}"),
        }
    }
    if let Some(out) = a.get("--export") {
        let mut s = String::new();
        for e in text.lines().filter_map(Entry::parse) {
            s.push_str(&format!(
                "{{\"seq\":{},\"time\":{},\"account\":{},\"key\":{},\"command\":{},\"outcome\":{},\"prev\":{},\"hash\":{},\"sig\":{}}}\n",
                e.seq,
                crate::assist::json_escape(&when(e.ms)),
                crate::assist::json_escape(&e.account),
                crate::assist::json_escape(&e.public),
                crate::assist::json_escape(&e.command),
                crate::assist::json_escape(&e.outcome),
                crate::assist::json_escape(&e.prev),
                crate::assist::json_escape(&hex(&e.hash())),
                crate::assist::json_escape(&e.sig)
            ));
        }
        fs::write(out, s)?;
        println!("exported the journal to {out} (one JSON object per line)");
        return Ok(());
    }
    let n = a.get("-n").and_then(|v| v.parse().ok()).unwrap_or(25usize);
    let entries: Vec<Entry> = text.lines().filter_map(Entry::parse).collect();
    if entries.is_empty() {
        println!("the journal is empty — actions that change something are recorded here");
        return Ok(());
    }
    println!("journal of actions taken on this computer ({}):", crate::util::display_path(&p));
    for e in entries.iter().skip(entries.len().saturating_sub(n)) {
        println!("  {:>4}  {}  {:<10} {}{}", e.seq, when(e.ms), e.account, e.command, if e.outcome == "ok" { String::new() } else { format!("  [{}]", e.outcome) });
    }
    println!("\ncheck nothing was changed or removed:  ehiko journal --verify");
    Ok(())
}
