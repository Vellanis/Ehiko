mod common;
use common::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

struct StopHost {
    home: std::path::PathBuf,
    dir: std::path::PathBuf,
}

impl StopHost {
    fn new(e: &Env, user: &str, dir: &str) -> StopHost {
        StopHost { home: e.path(&format!("{user}-home")), dir: e.path(dir) }
    }
}

impl Drop for StopHost {
    fn drop(&mut self) {
        let _ = std::process::Command::new(BIN).args(["host", "--stop"]).current_dir(&self.dir).env("EHIKO_HOME", &self.home).output();
    }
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

fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    let body = out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
    (status, body)
}

fn wait_for(e: &Env, user: &str, cwd: &str, args: &[&str], needle: &str) -> String {
    let start = Instant::now();
    loop {
        let o = e.run(user, cwd, args);
        if o.contains(needle) || start.elapsed() > Duration::from_secs(30) {
            return o;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
fn everyday_commands_and_safety() {
    let e = Env::new("everyday");
    let mut c = Checks::new();
    let v = |args: &[&str]| e.run("me", "p", args);

    c.section("start with a preset and save");
    e.write("p/notes.txt", "one\n");
    let o = v(&["start", "--preset", "small-team"]);
    c.check("start takes a preset", o.contains("small-team preset") && e.read("p/ehiko.policy").contains("everyone everyone 1"), &o);
    let o = v(&["start", "x", "--preset", "nonsense"]);
    c.check("unknown presets are refused with the list", o.contains("just-me, small-team, company, open-source"), &o);
    let o = v(&["save", "first"]);
    c.check("save records on a solo project", o.contains("saved \"first\"") && o.contains("this computer only"), &o);
    let o = v(&["save"]);
    c.check("save with nothing new says so", o.contains("nothing new to save"), &o);
    e.write("p/notes.txt", "one\ntwo\n");
    let o = v(&["save"]);
    c.check("save without a message asks for one", o.contains("say what you changed"), &o);
    let o = v(&[]);
    c.check("status points to save", o.contains("ehiko save"), &o);

    c.section("ideas and overlapping changes");
    v(&["save", "second"]);
    let o = v(&["idea", "colour"]);
    c.check("idea starts a branch and moves to it", o.contains("started the idea 'colour'"), &o);
    e.write("p/notes.txt", "one\ntheirs\n");
    v(&["save", "on the idea"]);
    let o = v(&["ideas"]);
    c.check("ideas lists branches", o.contains("* colour") && o.contains("main"), &o);
    v(&["switch", "main"]);
    e.write("p/notes.txt", "one\nmine\n");
    v(&["save", "on main"]);
    let o = v(&["combine", "colour"]);
    c.check("combine points to the conflict helpers", o.contains("ehiko conflicts") && o.contains("keep mine|theirs|both"), &o);
    let o = v(&["conflicts"]);
    c.check("conflicts shows both sides next to each other", o.contains("mine (main)") && o.contains("theirs (colour)") && o.contains("│"), &o);
    let o = v(&["keep", "theirs"]);
    c.check("keep theirs resolves the file", o.contains("kept theirs in 1 place") && e.read("p/notes.txt") == "one\ntheirs\n", &e.read("p/notes.txt"));
    let o = v(&["save", "combine"]);
    c.check("save finishes the combine", o.contains("saved \"combine\""), &o);
    let o = v(&["history", "-n", "1"]);
    c.check("the combine has two parents", o.contains("(combine)"), &o);

    c.section("help when you're stuck");
    let o = v(&["recrod"]);
    c.check("typos get a suggestion", o.contains("did you mean  ehiko record"), &o);
    let o = v(&["ask", "how", "do", "I", "undo", "a", "mistake"]);
    c.check("ask works without a local model", o.contains("ehiko undo") && o.contains("not run"), &o);
    let o = e.run("me", ".", &["changes"]);
    c.check("errors come with a fix", o.contains("not inside a ehiko project") && o.contains("→"), &o);
    let o = v(&["show", "@", "notes.txt"]);
    c.check("show prints a file from a version", o == "one\ntheirs\n", &o);

    c.section("data for editors");
    let o = v(&["api", "history", "50"]);
    c.check("api history lists versions with parents and labels", o.starts_with("[{\"id\":") && o.contains("\"labels\":[\"main\"]") && o.contains("\"title\":\"on the idea\"") && o.contains("\"head\":true"), &o);
    let o = v(&["api", "changes", "-", "@"]);
    c.check("api changes lists files between versions", o.contains("\"path\":\"notes.txt\",\"kind\":\"added\""), &o);
    let o = v(&["api", "file-history", "notes.txt"]);
    c.check("api file-history lists versions that touched a file", o.matches("\"id\":").count() >= 4 && o.contains("\"kind\":\"added\""), &o);
    let o = v(&["api", "state"]);
    c.check("api state is JSON with ideas and history", o.starts_with("{\"project\":") && o.contains("\"ideas\":[") && o.contains("\"history\":["), &o);
    let o = e.run("me", ".", &["practice"]);
    c.check("practice works as a plain command", o.contains("practice project") && e.exists("ehiko-practice/.ehiko"), &o);

    c.section("tamper-evident journal");
    let o = v(&["journal"]);
    c.check("journal lists actions", o.contains("save first") && o.contains("keep theirs") && !o.contains("recrod"), &o);
    let o = v(&["journal", "--verify"]);
    c.check("journal verifies", o.contains("journal intact") && o.contains("signed by"), &o);
    let jp = "p/.ehiko/journal";
    let original = e.read(jp);
    e.write(jp, &original.replacen("save first", "save fake!", 1));
    let o = v(&["journal", "--verify"]);
    c.check("an edited entry is detected", o.contains("FAILED"), &o);
    let lines: Vec<&str> = original.lines().collect();
    e.write(jp, &(lines[..2].join("\n") + "\n" + &lines[3..].join("\n") + "\n"));
    let o = v(&["journal", "--verify"]);
    c.check("a removed entry is detected", o.contains("FAILED"), &o);
    e.write(jp, &original);
    v(&["recover", "x", "--server", "127.0.0.1:1", "--key", "aaaa-bbbb"]);
    c.check("secrets are kept out of the journal", !e.read(jp).contains("aaaa-bbbb") && e.read(jp).contains("--key [hidden]"), &e.read(jp));
    let o = v(&["journal", "--export", "j.json"]);
    c.check("journal exports JSON lines", o.contains("exported") && e.read("p/j.json").lines().all(|l| l.starts_with("{\"seq\":")), &e.read("p/j.json"));

    c.section("bill of materials and version");
    let o = v(&["sbom"]);
    c.check("sbom is CycloneDX with no dependencies", o.contains("\"bomFormat\": \"CycloneDX\"") && o.contains("\"components\": []") && o.contains("BLAKE3"), &o);
    let o = v(&["version"]);
    c.check("version prints", o.starts_with("ehiko 0."), &o);

    c.section("guided start");
    let o = e.run_input("me", ".", &[], &[("EHIKO_INTERACTIVE", "1")], "3\n");
    c.check("practice makes a safe project", o.contains("practice project") && e.exists("ehiko-practice-2/.ehiko") && e.exists("ehiko-practice-2/README.md"), &o);
    let o = e.run_input("me", ".", &[], &[("EHIKO_INTERACTIVE", "1")], "1\nwiz\n1\n");
    c.check("start asks for a folder and who it's for", o.contains("started an encrypted project") && e.exists("wiz/.ehiko") && e.read("wiz/ehiko.policy").contains("everyone everyone 0"), &o);
    let o = e.run_input("me", ".", &[], &[], "");
    c.check("without a terminal it prints the options instead", o.contains("ehiko join CODE"), &o);

    c.finish();
}

#[test]
fn invite_codes_ui_and_access() {
    let mut e = Env::new("invite");
    let lan = free_port().to_string();
    let host_port = free_port().to_string();
    e.extra.push(("EHIKO_LAN".into(), "on".into()));
    e.extra.push(("EHIKO_LAN_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_LAN_PORT".into(), lan.clone()));
    e.extra.push(("EHIKO_LAN_TARGETS".into(), format!("127.0.0.1:{lan}")));
    e.extra.push(("EHIKO_HOST_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_HOST_PORT".into(), host_port.clone()));
    let mut c = Checks::new();

    c.section("one command makes a team and a code");
    e.write("alice/README.md", "hello\n");
    e.run("alice", "alice", &["start", "--preset", "small-team"]);
    let _stop = StopHost::new(&e, "alice", "alice");
    let o = e.run_env("alice", "alice", &["invite"], &[("EHIKO_ACCOUNT", "alice")]);
    let code = code_in(&o);
    c.check("invite hosts in the background and prints a code", o.contains("in the background") && o.contains("you founded") && !code.is_empty() && o.contains("host --stop"), &o);
    c.check("the full line is offered too", o.contains("ehiko join 127.0.0.1:") || o.contains("ehiko join "), &o);
    let o = e.run("alice", "alice", &[]);
    c.check("status shows the background host", o.contains("in the background"), &o);

    c.section("joining with the code");
    let o = e.run("bob", ".", &["join"]);
    c.check("join with no code lists teams on the network", o.contains("alice") && o.contains("ask the team for an invite code"), &o);
    let o = e.run_env("bob", ".", &["join", &code.to_uppercase().replace('-', " "), "--no-wait"], &[("EHIKO_ACCOUNT", "bob")]);
    c.check("the code finds the team (any case, spaces fine)", o.contains("found 'alice'") && o.contains("registered as 'bob'"), &o);
    let o = e.run("bob", ".", &["join", "tiger-maple-river-0001"]);
    c.check("a wrong code explains what to do", o.contains("couldn't find the team") && o.contains("ask for a new one"), &o);
    let o = e.run("alice", "alice", &["admit", "bob"]);
    c.check("alice lets bob in", o.contains("done: add bob"), &o);
    let o = e.run("bob", ".", &["join", &format!("ehiko://join/{code}")]);
    c.check("an ehiko:// link works and the project arrives", o.contains("you're in") && e.exists("alice-2/README.md"), &o);

    c.section("save shares for review");
    e.write("alice-2/README.md", "hello from bob\n");
    let o = e.run("bob", "alice-2", &["save", "bob's change"]);
    c.check("save records and shares for review", o.contains("saved \"bob's change\"") && o.contains("shared for review as #1"), &o);
    let o = e.run("bob", "alice-2", &["share"]);
    c.check("sharing again says it's already waiting", o.contains("already waiting"), &o);
    let o = e.run("bob", "alice-2", &["comment", "1", "please look at the wording"]);
    c.check("bob comments on his proposal", o.to_lowercase().contains("comment"), &o);
    let o = e.run("alice", "alice", &["api", "proposal", "1"]);
    c.check("api proposal shows who needs to agree", o.starts_with("{\"n\":1,") && o.contains("\"title\":\"bob's change\"") && o.contains("\"group\":\"everyone\"") && o.contains("\"need\":1,\"has\":0,\"eligible\":2") && o.contains("\"ready\":false"), &o);
    c.check("api proposal lists files, comments and how you can approve", o.contains("\"path\":\"README.md\"") && o.contains("please look at the wording") && o.contains("\"can_approve_as\":[\"everyone\"]") && !o.contains("\"who\":\"bob"), &o);
    let full = o.split("\"full\":\"").nth(1).unwrap_or("").split('"').next().unwrap_or("").to_string();
    let main = o.split("\"main_full\":").nth(1).unwrap_or("").split(',').next().unwrap_or("").trim_matches('"').to_string();
    let o = e.run("alice", "alice", &["api", "filediff", if main == "null" { "-" } else { &main }, &full, "README.md"]);
    c.check("api filediff gives a unified diff", o.contains("+hello from bob"), &o);
    let o = e.run("alice", "alice", &["approve", "1"]);
    c.check("alice approves", o.contains("approved anonymously"), &o);
    let o = wait_for(&e, "bob", "alice-2", &["sync"], "everything is in sync");
    c.check("bob is in sync afterwards", o.contains("everything is in sync") || o.contains("main is now"), &o);
    let o = e.run("alice", "alice", &["api", "team"]);
    c.check("api team has the org chart", o.starts_with("{\"online\":") && o.contains("\"governance\":{\"group\":\"admins\"") && o.contains("{\"name\":\"admins\",\"members\":[\"alice\"]") && o.contains("\"name\":\"bob\",\"groups\":[\"everyone\"]"), &o);
    c.check("api team has rules and recent changes", o.contains("\"rules\":[{\"pattern\":\"*\"") && o.contains("add bob to everyone") && o.contains("\"decider\":true"), &o);
    let o = e.run("alice", "alice", &["api", "activity", "20"]);
    c.check("api activity lists what went into main", o.contains("\"merged\":[") && o.contains("bob's change") && o.contains("\"events\":["), &o);
    let o = e.run("alice", "alice", &["api", "proposal", "1"]);
    c.check("a merged proposal is no longer open", o.contains("no proposal #1"), &o);

    c.section("access review");
    let o = e.run("alice", "alice", &["access", "--export", "review.csv"]);
    c.check("access lists members with roles", o.contains("alice") && o.contains("bob") && o.contains("founder") && o.contains("findings"), &o);
    c.check("access flags a single decider", o.contains("only one person decides"), &o);
    let csv = e.read("alice/review.csv");
    c.check("access exports CSV", csv.starts_with("account,groups,") && csv.contains("bob,everyone,false"), &csv);

    c.section("recovery code reminders");
    let o = e.run("bob", "alice-2", &[]);
    c.check("members are reminded to store their recovery code", o.contains("recovery code"), &o);
    let o = e.run("bob", "alice-2", &["recovery-code", "--file", "rc.txt"]);
    let rc = e.read("alice-2/rc.txt");
    c.check("a printable copy is written", o.contains("printable copy") && rc.contains("account: bob") && rc.matches('-').count() >= 15, &rc);
    e.run("bob", "alice-2", &["recovery-code", "--saved"]);
    let o = e.run("bob", "alice-2", &[]);
    c.check("confirming stops the reminder", !o.contains("recovery code"), &o);

    c.section("browser UI");
    let ui_port = free_port();
    let i = e.spawn("alice", "alice", &["ui", "--no-open", "--port", &ui_port.to_string()], "ui.log");
    let start = Instant::now();
    while !e.read("ui.log").contains("?t=") {
        assert!(start.elapsed() < Duration::from_secs(20) && !e.exited(i), "ui didn't start: {}", e.read("ui.log"));
        std::thread::sleep(Duration::from_millis(50));
    }
    let token = e.read("ui.log").split("?t=").nth(1).unwrap().split_whitespace().next().unwrap().to_string();
    let (s, body) = http(ui_port, "GET", "/", &[], "");
    c.check("the page loads", s == 200 && body.contains("<title>ehiko</title>"), &body);
    let (s, _) = http(ui_port, "GET", "/", &[("Host", "attacker.example")], "");
    c.check("other host names are refused", s == 403, "");
    let (s, _) = http(ui_port, "GET", "/api/state", &[], "");
    c.check("the API needs the token", s == 403, "");
    let (s, body) = http(ui_port, "GET", "/api/state", &[("X-Ehiko-Token", &token)], "");
    c.check("state has the project, team and members", s == 200 && body.contains("\"branch\":\"main\"") && body.contains("\"name\":\"bob\""), &body);
    let (s, _) = http(ui_port, "POST", "/api/run", &[("X-Ehiko-Token", &token), ("Origin", "http://evil.example")], "{\"args\":[\"undo\"]}");
    c.check("cross-site requests are refused", s == 403, "");
    let (s, body) = http(ui_port, "POST", "/api/run", &[("X-Ehiko-Token", &token)], "{\"args\":[\"logout\"]}");
    c.check("only everyday commands can run", s == 400 && body.contains("isn't available"), &body);
    e.write("alice/README.md", "hello from the browser\n");
    let (s, body) = http(ui_port, "GET", "/api/diff?path=README.md", &[("X-Ehiko-Token", &token)], "");
    c.check("diff shows the change", s == 200 && body.contains("+hello from the browser"), &body);
    let (s, body) = http(ui_port, "POST", "/api/run", &[("X-Ehiko-Token", &token)], "{\"args\":[\"save\",\"from the \\\"browser\\\"\"]}");
    c.check("save runs from the browser", s == 200 && body.contains("\"ok\":true") && body.contains("from the \\\"browser\\\""), &body);
    e.kill(i);

    c.section("more codes and stopping");
    let o = e.run("alice", "alice", &["invite", "--hours", "2"]);
    c.check("another code with a shorter life", !code_in(&o).is_empty() && o.contains("2 hours"), &o);
    let o = e.run("alice", "alice", &["host", "--stop"]);
    c.check("host --stop stops the background host", o.contains("stopped hosting"), &o);
    let o = e.run("bob", "alice-2", &["sync"]);
    c.check("a stopped host gives a clear message", o.contains("can't reach") && o.contains("→"), &o);

    c.finish();
}

#[test]
fn relay_codes_and_signed_upgrade() {
    let mut e = Env::new("relay");
    let relay = format!("127.0.0.1:{}", free_port());
    e.extra.push(("EHIKO_HOST_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_HOST_PORT".into(), free_port().to_string()));
    e.extra.push(("EHIKO_CONNECT_SECS".into(), "1".into()));
    let mut c = Checks::new();

    c.section("a relay connects teammates who can't reach the host");
    e.spawn_listener("ops", &["relay", "--listen", &relay], &relay, "relay.log");
    e.write("dan/a.txt", "one\n");
    e.run("dan", "dan", &["start"]);
    let o = e.run("dan", "dan", &["config", "relay", &relay]);
    c.check("config relay checks and saves the relay", o.contains("relay is now"), &o);
    let o = e.run("dan", "dan", &["config", "relay", "127.0.0.1:1"]);
    c.check("a wrong relay address is refused", o.contains("can't reach"), &o);
    let _stop = StopHost::new(&e, "dan", "dan");
    let o = e.run("dan", "dan", &["host", "--background", "--public", "10.255.255.1:9"]);
    c.check("host --background starts", o.contains("hosting in the background"), &o);
    let start = Instant::now();
    while !e.read("dan/.ehiko/host.log").contains("connected to the relay") && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let o = e.run_env("dan", "dan", &["invite"], &[("EHIKO_ACCOUNT", "dan")]);
    let code = code_in(&o);
    c.check("the code is published through the relay", !code.is_empty() && o.contains("through the relay"), &o);
    let o = e.run_env("eve", ".", &["join", &code, "--relay", &relay, "--no-wait"], &[("EHIKO_ACCOUNT", "eve")]);
    c.check("eve finds the team through the relay", o.contains("found 'dan'") && o.contains("registered as 'eve'"), &o);
    c.check("the relay is remembered", e.read("eve-home/config").contains(&relay), &e.read("eve-home/config"));
    e.run("dan", "dan", &["admit", "eve"]);
    let o = e.run("eve", ".", &["join", &code]);
    c.check("eve's copy arrives through the relay", o.contains("you're in") && e.exists("dan-2/a.txt"), &o);
    let o = e.run("eve", "dan-2", &[]);
    c.check("status says the host is reached through the relay", o.contains("through the relay"), &o);
    e.write("dan-2/a.txt", "one\ntwo\n");
    let o = e.run("eve", "dan-2", &["save", "via relay"]);
    c.check("work is shared through the relay", o.contains("shared for review"), &o);

    c.section("signed upgrades");
    let o = e.run("ops", ".", &["release", "keygen", "--out", "rel.key"]);
    let public = o.lines().last().unwrap_or("").trim().to_string();
    c.check("keygen prints a public key", public.len() == 64, &o);
    let o = e.run("ops", ".", &["release", "keygen", "--out", "rel.key"]);
    c.check("keygen won't overwrite a key", o.contains("refusing to overwrite"), &o);
    let plat = {
        let v = e.run("ops", ".", &["version"]);
        v.split('(').nth(1).unwrap_or("").trim_end_matches([')', '\n']).to_string()
    };
    let name = if plat.starts_with("windows") { format!("ehiko-{plat}.exe") } else { format!("ehiko-{plat}") };
    e.write(&format!("dist/{name}"), "pretend new ehiko");
    let o = e.run("ops", ".", &["release", "sign", "--key", "rel.key", "--version", "99.0.0", "dist"]);
    c.check("release sign writes a manifest", o.contains("signed 1 file") && e.read("dist/manifest.txt").contains("version 99.0.0"), &o);
    e.write("inst/ehiko-installed", "old ehiko");
    let manifest = e.path("dist/manifest.txt").to_string_lossy().to_string();
    let target = e.path("inst/ehiko-installed").to_string_lossy().to_string();
    let env = [("EHIKO_RELEASE_PUBKEY", public.as_str()), ("EHIKO_UPDATE_URL", manifest.as_str()), ("EHIKO_UPGRADE_TARGET", target.as_str())];
    let o = e.run_env("ops", ".", &["upgrade", "--check"], &env);
    c.check("upgrade --check sees the new version", o.contains("99.0.0 is available"), &o);
    let o = e.run_env("ops", ".", &["upgrade"], &env);
    c.check("upgrade installs it and keeps the old one", o.contains("updated ehiko") && e.read("inst/ehiko-installed") == "pretend new ehiko" && e.read("inst/ehiko-installed.old") == "old ehiko", &o);
    e.write("inst/ehiko-installed", "old ehiko");
    e.write(&format!("dist/{name}"), "tampered ehiko!!!");
    let o = e.run_env("ops", ".", &["upgrade"], &env);
    c.check("a tampered download is refused", o.contains("doesn't match the signed release") && e.read("inst/ehiko-installed") == "old ehiko", &o);
    let m = e.read("dist/manifest.txt");
    e.write("dist/manifest.txt", &m.replace("version 99.0.0", "version 99.0.1"));
    let o = e.run_env("ops", ".", &["upgrade"], &env);
    c.check("an edited manifest is refused", o.contains("signature doesn't match"), &o);
    let o = e.run_env("ops", ".", &["upgrade"], &[("EHIKO_UPDATE_URL", manifest.as_str())]);
    c.check("without a release key nothing is trusted", o.contains("without a release key") || o.contains("signature doesn't match"), &o);

    c.finish();
}
