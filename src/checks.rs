use crate::cli::{open_repo, Args};
use crate::client::{self, Submitted};
use crate::repo::{vshort, Repo};
use crate::store::Id;
use crate::util::Result;
use crate::{bail, err};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const FILE: &str = "ehiko.checks";

pub fn parse(text: &str) -> Result<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, cmd) = line.split_once(':').ok_or_else(|| err!("{FILE} line {}: write it as  name: command", i + 1))?;
        let (name, cmd) = (name.trim(), cmd.trim());
        if name.is_empty() || name.len() > 30 || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            bail!("{FILE} line {}: a check name uses letters, digits, - _ and .", i + 1);
        }
        if cmd.is_empty() {
            bail!("{FILE} line {}: the command is missing", i + 1);
        }
        if out.iter().any(|(n, _)| n == name) {
            bail!("{FILE} line {}: {name} appears twice", i + 1);
        }
        out.push((name.to_string(), cmd.to_string()));
    }
    Ok(out)
}

fn team_checks(r: &Repo, main: Option<Id>) -> Result<Vec<(String, String)>> {
    let Some(main) = main else { return Ok(Vec::new()) };
    let flat = r.tree_flat(Some(&main))?;
    match flat.get(FILE) {
        Some((_, id)) => parse(&String::from_utf8_lossy(&r.store.read_file(id)?.1)),
        None => Ok(Vec::new()),
    }
}

fn write_version(r: &Repo, version: &Id, dir: &Path) -> Result<()> {
    for (path, (mode, id)) in r.tree_flat(Some(version))? {
        let target = dir.join(&path);
        if let Some(p) = target.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&target, r.store.read_file(&id)?.1)?;
        #[cfg(unix)]
        if mode == crate::store::objects::MODE_EXEC {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
        }
        let _ = mode;
    }
    Ok(())
}

pub fn run_one(dir: &Path, cmd: &str, limit: Duration) -> (bool, String) {
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let child = c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(ch) => ch,
        Err(e) => return (false, format!("couldn't start it: {e}")),
    };
    let mut out_pipe = child.stdout.take().unwrap();
    let mut err_pipe = child.stderr.take().unwrap();
    let out_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out_pipe.read_to_end(&mut b);
        b
    });
    let err_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err_pipe.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() > limit => {
                kill_tree(child.id());
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break None,
        }
    };
    let mut text = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).to_string();
    text.push_str(&String::from_utf8_lossy(&err_t.join().unwrap_or_default()));
    let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = tail[tail.len().saturating_sub(12)..].join("\n");
    let mut summary: String = tail.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
    match status {
        Some(s) if s.success() => (true, summary),
        Some(s) => {
            summary.push_str(&format!("\n(exit code {})", s.code().map(|c| c.to_string()).unwrap_or_else(|| "none".into())));
            (false, summary)
        }
        None => {
            summary.push_str(&format!("\n(stopped after {}s)", limit.as_secs()));
            (false, summary)
        }
    }
}

fn kill_tree(pid: u32) {
    let quiet = |c: &mut Command| {
        let _ = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    if cfg!(windows) {
        quiet(Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]));
    } else {
        quiet(Command::new("kill").args(["-s", "KILL", "--", &format!("-{pid}")]));
    }
}

fn mark(ok: bool) -> &'static str {
    if ok { "passed" } else { "FAILED" }
}

pub fn line_for(v: &client::View, version: &Id) -> Option<String> {
    let c = client::check_counts(v, version);
    if c.is_empty() {
        return None;
    }
    Some(c.iter().map(|(n, pass, fail, _)| format!("{n} {}", if *fail == 0 { format!("✓ {pass}") } else { format!("✗ {fail} of {}", pass + fail) })).collect::<Vec<_>>().join(", "))
}

pub fn check_cmd(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let checks = team_checks(&r, v.main)?;
    if checks.is_empty() {
        bail!("the team has no checks yet. Add a file named {FILE} to main with lines like\n  tests: cargo test");
    }
    let targets: Vec<(usize, Id)> = match a.pos.first() {
        Some(n) => {
            let n: usize = n.trim_start_matches('#').parse().map_err(|_| err!("give a proposal number from  ehiko review"))?;
            let p = v.pending.get(n.wrapping_sub(1)).ok_or_else(|| err!("there's no proposal #{n}"))?;
            vec![(n, p.version)]
        }
        None => v.pending.iter().enumerate().map(|(i, p)| (i + 1, p.version)).collect(),
    };
    if targets.is_empty() {
        println!("no proposals waiting, so there's nothing to check");
        return Ok(());
    }
    if !a.has("--yes") && !crate::guide::interactive() {
        bail!("checks run the proposal's code on this computer. Add --yes to run them");
    }
    if !a.has("--yes") && !crate::setup::yes(&format!("checks run the code of {} proposal{} on this computer. Go ahead? [y/N]: ", targets.len(), if targets.len() == 1 { "" } else { "s" }), false)? {
        return Ok(());
    }
    let limit = Duration::from_secs(a.get("--run-timeout").and_then(|t| client::parse_every(t).ok()).unwrap_or(900));
    let reported: Vec<(Id, String)> = r.read_local_opt("checked")?.map(|b| String::from_utf8_lossy(&b).lines().filter_map(|l| {
        let (h, n) = l.split_once(' ')?;
        Some((crate::util::unhex32(h)?, n.to_string()))
    }).collect()).unwrap_or_default();
    let mut done = reported.clone();
    for (n, version) in targets {
        let dir = std::env::temp_dir().join(format!("ehiko-check-{}-{}", vshort(&version), crate::crypto::rng::below(u64::MAX)));
        std::fs::create_dir_all(&dir)?;
        write_version(&r, &version, &dir)?;
        for (name, cmd) in &checks {
            if done.contains(&(version, name.clone())) && !a.has("--again") {
                println!("#{n} {name}: already reported from this computer (--again runs it once more, but the team counts each member once)");
                continue;
            }
            let _wait = crate::util::spin(&format!("#{n} {name}: {cmd}"));
            let (ok, summary) = run_one(&dir, cmd, limit);
            drop(_wait);
            println!("#{n} {name}: {}", mark(ok));
            if !ok {
                for l in summary.lines().take(12) {
                    println!("    {l}");
                }
            }
            match client::report_check(&mut r, version, name, ok, &summary) {
                Ok(Submitted::Included(h)) => println!("    reported anonymously (block #{h})"),
                Ok(Submitted::Queued) => println!("    {}", client::queued_note("handed to a teammate to send")),
                Err(e) if e.0.contains("already reported") => println!("    the team already has your result for this version, so it wasn't sent again"),
                Err(e) => return Err(e),
            }
            done.push((version, name.clone()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    let text: String = done.iter().map(|(h, n)| format!("{} {n}\n", crate::util::hex(h))).collect();
    r.write_local("checked", text.as_bytes())?;
    Ok(())
}

pub fn checks_cmd(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let defined = team_checks(&r, v.main)?;
    if defined.is_empty() {
        println!("the team has no checks yet. Add {FILE} to main with lines like  tests: cargo test");
    } else {
        println!("team checks (from {FILE} on main):");
        for (n, c) in &defined {
            println!("  {n}: {c}");
        }
    }
    let only: Option<usize> = a.pos.first().and_then(|n| n.trim_start_matches('#').parse().ok());
    for (i, p) in v.pending.iter().enumerate() {
        if only.is_some_and(|n| n != i + 1) {
            continue;
        }
        let title = r.version(&p.version).map(|x| x.title).unwrap_or_default();
        println!("\n#{} {title}", i + 1);
        let counts = client::check_counts(&v, &p.version);
        if counts.is_empty() {
            println!("  no results yet — run  ehiko check {}", i + 1);
        }
        for (name, pass, fail, last) in counts {
            println!("  {name}: {pass} passed, {fail} failed");
            if fail > 0 {
                for l in last.lines().take(6) {
                    println!("    {l}");
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_checks_file() {
        let c = parse("# team checks\ntests: cargo test\n\nlint : cargo clippy -- -D warnings\n").unwrap();
        assert_eq!(c, vec![("tests".into(), "cargo test".into()), ("lint".into(), "cargo clippy -- -D warnings".into())]);
        assert!(parse("no colon here").is_err());
        assert!(parse("bad name!: x").is_err());
        assert!(parse("a: x\na: y").is_err());
        assert!(parse("a:").is_err());
    }

    #[test]
    fn runs_a_command_and_keeps_its_tail() {
        let dir = std::env::temp_dir();
        let (ok, out) = run_one(&dir, "echo fine", Duration::from_secs(20));
        assert!(ok && out.contains("fine"));
        let (ok, out) = run_one(&dir, "echo broken && exit 3", Duration::from_secs(20));
        assert!(!ok && out.contains("broken") && out.contains("exit code 3"));
        if cfg!(unix) {
            let (ok, out) = run_one(&dir, "sleep 5", Duration::from_millis(300));
            assert!(!ok && out.contains("stopped after"));
        }
    }
}
