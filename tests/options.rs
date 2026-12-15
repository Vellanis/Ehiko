mod common;
use common::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn source(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap().replace("\r\n", "\n")
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n"));
        }
    }
}

fn quoted_after(text: &str, marker: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find(marker) {
        rest = &rest[i + marker.len()..];
        if let Some(end) = rest.find('"') {
            let name = &rest[..end];
            if name.starts_with('-') && name.len() > 1 && name[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                out.insert(name.to_string());
            }
        }
    }
    out
}

fn tests_text() -> String {
    let mut all = Vec::new();
    rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"), &mut all);
    all.join("\n")
}

fn options_in_code() -> (BTreeSet<String>, BTreeSet<String>) {
    let mut files = Vec::new();
    rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let code = files.join("\n");
    let mut used = quoted_after(&code, "a.has(\"");
    used.extend(quoted_after(&code, "a.get(\""));
    let read_as_value = quoted_after(&code, "a.get(\"");
    (used, read_as_value)
}

fn value_flags() -> BTreeSet<String> {
    let cli = source("src/cli.rs");
    let start = cli.find("const VALUE_FLAGS").unwrap();
    let end = start + cli[start..].find("];").unwrap();
    cli[start..end].split('"').skip(1).step_by(2).map(|s| s.to_string()).collect()
}

#[test]
fn every_option_and_setting_has_a_test() {
    let (used, read_as_value) = options_in_code();
    assert!(used.len() > 50, "found only {} options", used.len());
    let values = value_flags();
    let lost: Vec<&String> = read_as_value.iter().filter(|f| !values.contains(*f)).collect();
    assert!(lost.is_empty(), "these options take a value but the parser treats them as switches, so the value gets lost: {lost:?}");
    let tests = tests_text();
    let untested: Vec<&String> = used.iter().filter(|f| !tests.contains(&format!("\"{f}\""))).collect();
    assert!(untested.is_empty(), "these options aren't used by any test: {untested:?}");
    let config = source("src/config.rs");
    let keys: Vec<&str> = config.lines().filter_map(|l| l.trim().strip_prefix("(\"")).filter_map(|l| l.split('"').next()).collect();
    assert!(keys.len() >= 5, "{keys:?}");
    let easy = source("src/easy.rs");
    let start = easy.find("const TEAM_SETTINGS").unwrap();
    let end = start + easy[start..].find("];").unwrap();
    let settings: Vec<&str> = easy[start..end].lines().filter_map(|l| l.trim().strip_prefix("(\"")).filter_map(|l| l.split('"').next()).collect();
    assert!(settings.len() >= 8, "{settings:?}");
    for k in keys.iter().chain(settings.iter()) {
        let needle_a = format!("[\"config\", \"{k}\"");
        let needle_b = format!("[\"settings\", \"{k}\"");
        assert!(tests.contains(&needle_a) || tests.contains(&needle_b), "no test changes the setting '{k}'");
    }
}

fn wait_log(e: &Env, log: &str, needle: &str, secs: u64) -> String {
    let start = Instant::now();
    loop {
        let t = e.read(log);
        if t.contains(needle) || start.elapsed() > Duration::from_secs(secs) {
            return t;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn invite_in(e: &Env, log: &str) -> String {
    let t = wait_log(e, log, "/", 20);
    t.lines()
        .map(|l| l.trim())
        .filter(|l| l.starts_with("ehiko join "))
        .filter_map(|l| l.split_whitespace().nth(2))
        .find(|x| x.contains('/'))
        .unwrap_or("")
        .trim_end_matches(')')
        .to_string()
}

fn blocks(e: &Env, dir: &str) -> usize {
    std::fs::read_dir(e.path(dir)).map(|d| d.flatten().filter(|f| !f.file_name().to_string_lossy().ends_with(".tmp")).count()).unwrap_or(0)
}

#[test]
fn options_on_your_own() {
    let mut e = Env::new("opt-solo");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    e.run("al", ".", &["start", "p", "--preset", "just-me"]);
    e.write("p/a.txt", "one\n");
    e.run("al", "p", &["save", "first"]);

    c.section("branches and saving");
    e.run("al", "p", &["branch", "side"]);
    let o = e.run("al", "p", &["branch", "--delete", "side"]);
    let list = e.run("al", "p", &["branch"]);
    c.check("branch --delete removes a branch", o.contains("deleted branch side") && !list.contains("side"), &format!("{o}{list}"));
    e.write("p/a.txt", "two\n");
    let o = e.run("al", "p", &["record", "Short title", "--desc", "A longer description of the change"]);
    let h = e.run("al", "p", &["api", "history", "1"]);
    c.check("record --desc keeps a description", o.contains("Short title") && h.contains("A longer description of the change"), &h);
    e.write("p/a.txt", "<<<<<<< ours\nx\n=======\ny\n>>>>>>> theirs\n");
    let o = e.run("al", "p", &["record", "-m", "With markers"]);
    c.check("record refuses leftover conflict markers", o.contains("conflict markers"), &o);
    let o = e.run("al", "p", &["record", "-m", "With markers", "--force"]);
    c.check("record --force saves them anyway", o.contains("With markers") && !o.contains("ehiko:"), &o);
    let o = e.run("al", "p", &["undo", "--force"]);
    c.check("undo --force takes it back", o.contains("undid"), &o);

    c.section("Git");
    let g = e.path("gitp");
    std::fs::create_dir_all(g.join(".git")).unwrap();
    e.write("gitp/x.txt", "x\n");
    let o = e.run("al", "gitp", &["start", "--no-git"]);
    let h = e.run("al", "gitp", &["history"]);
    c.check("start --no-git skips importing a Git folder", !o.contains("imported") && !h.contains("git"), &format!("{o}{h}"));
    let real = std::process::Command::new("git").arg("--version").output().is_ok();
    if real {
        let gr = e.path("gitr");
        std::fs::create_dir_all(&gr).unwrap();
        e.write("gitr/r.txt", "r\n");
        for args in [vec!["init", "-q"], vec!["add", "."], vec!["-c", "user.name=a", "-c", "user.email=a@b", "commit", "-q", "-m", "From git"]] {
            std::process::Command::new("git").arg("-C").arg(&gr).args(&args).output().unwrap();
        }
        let o = e.run("al", "p", &["import-git", gr.to_str().unwrap()]);
        c.check("import-git refuses a project that already has history", o.contains("--force"), &o);
        let o = e.run("al", "p", &["import-git", gr.to_str().unwrap(), "--force"]);
        c.check("import-git --force adds the Git branches alongside", o.contains("imported 1 git commit"), &o);
    }

    c.section("for editors and the assistant");
    let o = e.run("al", "p", &["api", "state", "--offline"]);
    c.check("api state --offline answers without the network", o.contains("\"history\""), &o);
    e.run("al", "p", &["ai", "allow", "read"]);
    e.write("p/a.txt", "changed for the question\n");
    let o = e.run("al", "p", &["ai", "ask", "what", "changed", "in", "a", "--changes", "--budget", "500"]);
    c.check("ai ask --changes --budget sends a small context with the unsaved change", o.contains("I read"), &o);
    let o = e.run("al", "p", &["assist", "prompt", "what changed", "--changes"]);
    c.check("assist prompt --changes includes unsaved changes", !o.contains("ehiko:"), &o);

    c.section("this computer's settings");
    let changes: [(&str, Vec<&str>, &str); 5] = [
        ("lan", vec!["config", "lan", "off"], "off"),
        ("mesh", vec!["config", "mesh", "off"], "off"),
        ("upnp", vec!["config", "upnp", "off"], "off"),
        ("autoshare", vec!["config", "autoshare", "off"], "off"),
        ("relay", vec!["config", "relay", "off"], "off"),
    ];
    for (k, args, v) in changes {
        let o = e.run("al", "p", &args);
        let now = e.run("al", "p", &["config", k]);
        c.check(&format!("config {k} can be changed"), o.contains(&format!("{k} is now {v}")) && now.trim() == v, &format!("{o}{now}"));
    }
    for k in ["lan", "mesh", "upnp", "autoshare"] {
        e.run("al", "p", &["config", k, "on"]);
    }
    c.finish();
}

#[test]
fn options_in_a_team() {
    let mut e = Env::new("opt-team");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));
    let a1 = format!("127.0.0.1:{}", free_port());
    let host1 = e.spawn_listener("srv", &["host", "--data", "h1", "--listen", &a1, "--block-ms", "200"], &a1, "h1.log");
    let inv = invite_in(&e, "h1.log");
    e.run("ann", ".", &["start", "t", "--account", "ann"]);
    e.write("t/README.md", "hi\n");
    e.run("ann", "t", &["join", &inv]);
    for u in ["ben", "cid"] {
        e.run(u, ".", &["join", &inv, "--account", u, "--no-wait"]);
        e.run("ann", "t", &["admit", u]);
        e.run(u, ".", &["join", &inv, &format!("{u}-p")]);
    }

    c.section("sharing when you save");
    e.run("ben", "ben-p", &["config", "autoshare", "off"]);
    e.write("ben-p/b.txt", "b\n");
    let o = e.run("ben", "ben-p", &["save", "Kept local"]);
    let r = e.run("ann", "t", &["review"]);
    c.check("with autoshare off, save keeps work local", !r.contains("Kept local"), &format!("{o}\n{r}"));
    e.write("ben-p/c.txt", "c\n");
    let o = e.run("ben", "ben-p", &["save", "Shared anyway", "--share"]);
    let r = e.run("ann", "t", &["review"]);
    c.check("save --share shares it anyway", r.contains("Shared anyway"), &format!("{o}\n{r}"));
    e.run("ben", "ben-p", &["config", "autoshare", "on"]);

    c.section("approving for a group");
    let o = e.run("cid", "cid-p", &["approve", "1", "--group", "everyone"]);
    c.check("approve --group approves on behalf of a group you're in", o.contains("approved anonymously"), &o);

    c.section("sending at once while cover traffic runs");
    let cv = e.spawn("ben", "ben-p", &["cover", "--every", "1m"], "cover.log");
    std::thread::sleep(Duration::from_millis(1500));
    e.write("ben-p/now.txt", "now\n");
    e.run("ben", "ben-p", &["record", "Right now"]);
    let o = e.run("ben", "ben-p", &["propose", "--now"]);
    c.check("--now skips the cover queue", o.contains("proposed") && !o.contains("queued"), &o);
    e.kill(cv);

    c.section("team settings");
    let o = e.run("ann", "t", &["settings", "auditors", "ann,ben", "--needs", "2"]);
    let m = e.run("ann", "t", &["members"]);
    c.check("settings auditors --needs sets how many must agree", o.contains("any 2 can unmask") && m.contains("auditor"), &format!("{o}\n{m}"));
    let o = e.run("ann", "t", &["settings", "unmask-needs", "1"]);
    c.check("settings unmask-needs changes it again", o.contains("done") && !o.contains("ehiko:"), &o);
    let o = e.run("ann", "t", &["settings", "ordering", "host"]);
    c.check("settings ordering host keeps the host in charge", o.contains("done"), &o);
    let o = e.run("ann", "t", &["settings", "host", &inv]);
    c.check("settings host with the current host changes nothing", o.contains("already hosts this team"), &o);
    let o = e.run("ann", "t", &["settings", "relay", "off"]);
    c.check("personal setting relay through settings", !o.contains("panicked"), &o);

    c.section("hosting options");
    let a2 = format!("127.0.0.1:{}", free_port());
    std::fs::create_dir_all(e.path("h2/blocks")).unwrap();
    let first = std::fs::read_dir(e.path("h1/blocks")).unwrap().flatten().map(|f| f.path()).min().unwrap();
    std::fs::copy(&first, e.path("h2/blocks").join(first.file_name().unwrap())).unwrap();
    let follower = e.spawn_listener("srv2", &["host", "--data", "h2", "--listen", &a2, "--block-ms", "200", "--follow", &a1], &a2, "h2.log");
    e.write("t/later.txt", "later\n");
    e.run("ann", "t", &["save", "After the follower started"]);
    let start = Instant::now();
    while blocks(&e, "h2/blocks") < blocks(&e, "h1/blocks") && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(200));
    }
    c.check("host --follow keeps a copy of another host's history", blocks(&e, "h2/blocks") >= blocks(&e, "h1/blocks") && blocks(&e, "h1/blocks") > 0, &format!("{} vs {}", blocks(&e, "h2/blocks"), blocks(&e, "h1/blocks")));
    e.kill(follower);
    e.kill(host1);
    let s = format!("127.0.0.1:{}", free_port());
    let quiet = e.spawn_listener("ops", &["serve", "--data", "quiet", "--listen", &s, "--block-ms", "150"], &s, "quiet.log");
    let s2 = format!("127.0.0.1:{}", free_port());
    let busy = e.spawn_listener("ops", &["serve", "--data", "sealed", "--listen", &s2, "--block-ms", "150", "--seal-empty"], &s2, "sealed.log");
    std::thread::sleep(Duration::from_millis(1500));
    c.check("serve --seal-empty seals blocks even when nothing happens", blocks(&e, "sealed/blocks") > blocks(&e, "quiet/blocks") + 2, &format!("{} vs {}", blocks(&e, "sealed/blocks"), blocks(&e, "quiet/blocks")));
    e.kill(quiet);
    e.kill(busy);
    c.finish();
}
