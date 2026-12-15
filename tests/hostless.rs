mod common;
use common::*;
use std::time::{Duration, Instant};

fn line_in(text: &str) -> Option<String> {
    text.lines().map(|l| l.trim()).filter(|l| l.starts_with("ehiko join ")).filter_map(|l| l.split_whitespace().nth(2)).find(|x| x.contains('/')).map(|x| x.trim_end_matches(')').to_string())
}

fn invite_from(e: &Env, log: &str) -> String {
    let start = Instant::now();
    loop {
        if let Some(l) = line_in(&e.read(log)) {
            return l;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no invite in {log}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn until(e: &Env, user: &str, proj: &str, args: &[&str], want: &str, secs: u64) -> String {
    let start = Instant::now();
    loop {
        e.run(user, proj, &["update"]);
        let o = e.run(user, proj, args);
        if o.contains(want) || start.elapsed() > Duration::from_secs(secs) {
            return o;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[test]
fn a_team_without_a_host() {
    let mut e = Env::new("hostless");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));
    let h = format!("127.0.0.1:{}", free_port());
    let host = e.spawn_listener("srv", &["host", "--data", "hostdata", "--listen", &h, "--block-ms", "150"], &h, "host.log");
    let inv = invite_from(&e, "host.log");

    c.section("a team with a host, then validators");
    e.run("alice", ".", &["start", "alice", "--account", "alice"]);
    e.write("alice/README.md", "hello\n");
    e.run("alice", "alice", &["join", &inv]);
    for u in ["bob", "carol"] {
        e.run(u, ".", &["join", &inv, "--account", u, "--no-wait"]);
        e.run("alice", "alice", &["admit", u]);
        e.run(u, ".", &["join", &inv, u]);
    }
    let o = e.run("alice", "alice", &["settings", "host", "none"]);
    c.check("going without a host needs validators first", o.contains("ordering validators"), &o);
    let mut nodes = Vec::new();
    for u in ["alice", "bob", "carol"] {
        let addr = format!("127.0.0.1:{}", free_port());
        nodes.push(e.spawn(u, u, &["validate", "--listen", &addr, "--block-ms", "400"], &format!("{u}-val.log")));
        wait_listening(&addr);
    }
    std::thread::sleep(Duration::from_millis(500));
    for u in ["alice", "bob", "carol"] {
        e.run(u, u, &["update"]);
    }
    let o = e.run("alice", "alice", &["settings", "ordering", "validators"]);
    c.check("validators agree on blocks", o.contains("done"), &o);

    c.section("one vote, and the host is no longer needed");
    let o = e.run("alice", "alice", &["settings", "host", "none"]);
    c.check("the team votes to run without a host", o.contains("run without a host"), &o);
    for u in ["bob", "carol"] {
        e.run(u, u, &["update"]);
    }
    let o = e.run("alice", "alice", &["settings", "host", "none"]);
    c.check("asking again says it's done", o.contains("already runs without a host"), &o);
    e.kill(host);
    let o = e.run("alice", "alice", &["settings", "ordering", "host"]);
    c.check("validators can't be switched off while there is no host", o.contains("has no host"), &o);

    c.section("work goes on with only members' computers");
    e.write("bob/b.txt", "from bob\n");
    e.run("bob", "bob", &["record", "Bob's change"]);
    let o = e.run("bob", "bob", &["propose"]);
    c.check("a proposal goes to the validators", o.contains("proposed"), &o);
    let r = until(&e, "alice", "alice", &["review"], "Bob's change", 30);
    c.check("teammates see it", r.contains("Bob's change"), &r);
    let o = e.run("alice", "alice", &["approve", "1"]);
    c.check("and approve it", o.contains("approved"), &o);
    let o = until(&e, "carol", "carol", &["history"], "Bob's change", 30);
    e.run("carol", "carol", &["sync"]);
    c.check("everyone gets the new main", e.read("carol/b.txt").contains("from bob"), &o);

    c.section("joining a team that has no host");
    let o = e.run("alice", "alice", &["invite"]);
    let line = line_in(&o).unwrap_or_default();
    c.check("invite points to a validator", !line.is_empty() && !line.starts_with(&h), &o);
    let o = e.run("dan", ".", &["join", &line, "--account", "dan", "--no-wait"]);
    c.check("a newcomer asks the validators to join", o.contains("asked to join") && o.contains("no host"), &o);
    let m = until(&e, "alice", "alice", &["members"], "dan", 30);
    c.check("members see the request", m.contains("dan"), &m);
    let o = e.run("alice", "alice", &["admit", "dan"]);
    c.check("a member lets them in", !o.contains("ehiko:"), &o);
    for _ in 0..3 {
        e.run("alice", "alice", &["update"]);
        std::thread::sleep(Duration::from_millis(500));
    }
    let o = e.run("dan", ".", &["join", &line, "dan"]);
    c.check("the newcomer gets the project from a validator", e.read("dan/README.md").contains("hello") && e.read("dan/b.txt").contains("from bob"), &o);
    let o = e.run("dan", "dan", &["config", "hide-sender", "on"]);
    c.check("sending through a teammate first can be turned on", o.contains("hide-sender is now on"), &o);
    e.write("dan/d.txt", "from dan\n");
    e.run("dan", "dan", &["record", "Dan's first"]);
    let o = e.run("dan", "dan", &["propose"]);
    c.check("the newcomer can propose", o.contains("propos"), &o);
    let r = until(&e, "alice", "alice", &["review"], "Dan's first", 40);
    c.check("and it arrives", r.contains("Dan's first"), &r);
    c.section("keeping a validator running in the background");
    let p = free_port().to_string();
    let public = format!("127.0.0.1:{p}");
    let o = e.run_env("dan", "dan", &["validate", "--background", "--listen", &public, "--public", &public, "--block-ms", "400"], &[("EHIKO_HOST_BIND", "127.0.0.1")]);
    c.check("validate --background starts it and returns", o.contains("validating in the background") && e.exists("dan/.ehiko/validator.pid"), &format!("{o}{}", e.read("dan/.ehiko/validator.log")));
    let o = e.run("dan", "dan", &["validate", "--background"]);
    c.check("starting it twice says it's running", o.contains("already runs"), &o);
    let o = e.run("dan", "dan", &["validate", "--stop"]);
    c.check("validate --stop stops it", o.contains("stopped the validator"), &o);
    let o = e.run("dan", "dan", &["validate", "--stop"]);
    c.check("stopping again says nothing runs", o.contains("no validator is running"), &o);
    for n in nodes {
        e.kill(n);
    }
    c.finish();
}
