mod common;
use common::*;
use std::time::{Duration, Instant};

struct StopHost {
    home: std::path::PathBuf,
    dir: std::path::PathBuf,
}

impl Drop for StopHost {
    fn drop(&mut self) {
        let _ = std::process::Command::new(BIN).args(["host", "--stop"]).current_dir(&self.dir).env("EHIKO_HOME", &self.home).output();
    }
}

fn stop_host(e: &Env, user: &str, dir: &str) -> StopHost {
    StopHost { home: e.path(&format!("{user}-home")), dir: e.path(dir) }
}

fn code_in(out: &str) -> String {
    out.split_whitespace()
        .find(|w| {
            let p: Vec<&str> = w.split('-').collect();
            p.len() == 4 && p[3].len() == 4 && p[3].chars().all(|c| c.is_ascii_digit()) && p[..3].iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_lowercase()))
        })
        .unwrap_or("")
        .to_string()
}

fn wait_file(e: &Env, rel: &str, needle: &str, secs: u64) -> String {
    let start = Instant::now();
    loop {
        let t = if e.exists(rel) { e.read(rel) } else { String::new() };
        if t.contains(needle) || start.elapsed() > Duration::from_secs(secs) {
            return t;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wait_out(e: &Env, user: &str, cwd: &str, args: &[&str], needle: &str, secs: u64) -> String {
    let start = Instant::now();
    loop {
        let o = e.run(user, cwd, args);
        if o.contains(needle) || start.elapsed() > Duration::from_secs(secs) {
            return o;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[test]
fn teammates_on_different_networks() {
    let mut e = Env::new("mesh");
    let alice_port = free_port().to_string();
    let carol_port = free_port().to_string();
    e.extra.push(("EHIKO_HOST_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_MESH_TUNNEL_LAN".into(), "1".into()));
    e.extra.push(("EHIKO_MESH_MS".into(), "300".into()));
    e.extra.push(("EHIKO_CONNECT_SECS".into(), "1".into()));
    let mut c = Checks::new();

    c.section("alice's computer can't be reached from outside");
    e.write("alice/notes.txt", "first\n");
    e.run("alice", "alice", &["start", "--preset", "small-team"]);
    let _a = stop_host(&e, "alice", "alice");
    let o = e.run_env("alice", "alice", &["host", "--background", "--public", "10.255.255.1:9"], &[("EHIKO_HOST_PORT", &alice_port)]);
    c.check("alice hosts in the background", o.contains("hosting in the background"), &o);
    let o = e.run_env("alice", "alice", &["invite"], &[("EHIKO_ACCOUNT", "alice"), ("EHIKO_HOST_PORT", &alice_port)]);
    let prefix = o.split("10.255.255.1:9/").nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string();
    c.check("alice founds the team (no hints yet: nobody to pass through)", o.contains("you founded") && prefix.len() == 32 && !o.contains("ehiko://join/"), &o);

    c.section("carol joins on alice's network and takes part in the peer network");
    let line = format!("127.0.0.1:{alice_port}/{prefix}");
    e.run_env("carol", ".", &["join", &line, "--no-wait"], &[("EHIKO_ACCOUNT", "carol")]);
    e.run("alice", "alice", &["admit", "carol"]);
    let o = e.run("carol", ".", &["join", &line]);
    c.check("carol's copy arrives", o.contains("you're in") && e.exists("alice-2/notes.txt"), &o);
    let _c = stop_host(&e, "carol", "alice-2");
    let o = e.run_env("carol", "alice-2", &["host", "--background", "--public", &format!("127.0.0.1:{carol_port}")], &[("EHIKO_HOST_PORT", &carol_port)]);
    c.check("carol's computer keeps a copy and relays", o.contains("hosting in the background"), &o);
    let t = wait_file(&e, "alice/.ehiko/host/addresses", &format!("127.0.0.1:{carol_port}#"), 40);
    c.check("alice's computer finds carol and is reachable through her", t.contains(&format!("127.0.0.1:{carol_port}#")), &t);
    let o = wait_out(&e, "alice", "alice", &["peers"], "teammates reach this computer through", 20);
    c.check("ehiko peers explains how alice is reached", o.contains("teammates reach this computer through") && o.contains("teammates' computers known: 1"), &o);

    c.section("dan, on another network, joins with a link — no server");
    let o = e.run_env("alice", "alice", &["invite"], &[("EHIKO_ACCOUNT", "alice"), ("EHIKO_HOST_PORT", &alice_port)]);
    let link = o.split_whitespace().find(|w| w.starts_with("ehiko://join/") && w.contains('@')).unwrap_or("").to_string();
    let code = code_in(&o);
    c.check("the invite gives a link that says where to look", link.contains(&code) && link.contains(&format!("@127.0.0.1:{carol_port}")), &o);
    let o = e.run_env("dan", ".", &["join", &link, "--no-wait"], &[("EHIKO_ACCOUNT", "dan")]);
    c.check("dan finds the team through carol's computer", o.contains("found 'alice'") && o.contains("registered as 'dan'"), &o);
    e.run("alice", "alice", &["admit", "dan"]);
    let o = e.run("dan", ".", &["join", &link]);
    c.check("dan's copy arrives through carol", o.contains("you're in") && e.exists("alice-3/notes.txt"), &o);
    e.write("alice-3/notes.txt", "first\nfrom far away\n");
    let o = e.run("dan", "alice-3", &["save", "from far away"]);
    c.check("dan's work reaches alice through carol", o.contains("shared for review"), &o);
    let o = wait_out(&e, "alice", "alice", &["review"], "from far away", 20);
    c.check("alice sees dan's proposal", o.contains("from far away"), &o);

    c.section("the host goes offline — teammates keep going");
    e.run("alice", "alice", &["host", "--stop"]);
    let o = e.run("dan", "alice-3", &["sync"]);
    c.check("dan still syncs, from carol's copy", !o.contains("can't reach") && !o.to_lowercase().contains("error"), &o);
    e.write("alice-3/notes.txt", "first\nfrom far away\nwhile the host is away\n");
    let o = e.run("dan", "alice-3", &["save", "while the host is away"]);
    c.check("saving while the host is away passes the change to teammates", o.contains("passed to teammates' computers"), &o);

    c.section("the host comes back and picks it up");
    let o = e.run_env("alice", "alice", &["host", "--background", "--public", "10.255.255.1:9"], &[("EHIKO_HOST_PORT", &alice_port)]);
    c.check("alice hosts again", o.contains("hosting in the background"), &o);
    let o = wait_out(&e, "alice", "alice", &["review"], "while the host is away", 60);
    c.check("the change dan made while the host was away arrives", o.contains("while the host is away"), &o);
    let o = wait_out(&e, "dan", "alice-3", &["review"], "while the host is away", 30);
    c.check("dan sees it went in", o.contains("while the host is away"), &o);

    c.finish();
}
