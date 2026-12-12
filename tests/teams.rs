mod common;
use common::*;
use std::process::Command;
use std::time::{Duration, Instant};

fn invite_from(e: &Env, log: &str) -> String {
    let start = Instant::now();
    loop {
        let t = e.read(log);
        if let Some(line) = t.lines().map(|l| l.trim()).find(|l| l.starts_with("ehiko join ") || l.starts_with("ehiko vote-host ")) {
            if let Some(tok) = t.lines().map(|l| l.trim()).filter(|l| l.starts_with("ehiko join ") || l.starts_with("ehiko vote-host ")).filter_map(|l| l.split_whitespace().nth(2)).find(|x| x.contains('/')) {
                return tok.trim_end_matches(')').to_string();
            }
            return line.split_whitespace().nth(2).unwrap_or("").to_string();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no invite in {log}: {t}");
        std::thread::sleep(Duration::from_millis(50));
    }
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

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Real Name", "-c", "user.email=real@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .output()
        .unwrap();
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn simple_teams_moving_hosts_and_git() {
    let mut e = Env::new("teams");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));

    c.section("start and host in one line each");
    let o = e.run("alice", ".", &["start", "proj", "--account", "alice"]);
    c.check("start explains what to do next", o.contains("next:"), &o);
    e.write("proj/README.md", "hello\n");
    e.write("proj/.gitignore", "*.log\nbuild/\n");
    e.write("proj/debug.log", "noise\n");
    e.write("proj/build/out.bin", "noise\n");
    let o = e.run("alice", "proj", &[]);
    c.check("plain `ehiko` shows changes and the next step", o.contains("changed since your last record") && o.contains("ehiko save"), &o);
    let o = e.run("alice", "proj", &["status"]);
    c.check(".gitignore is honoured and git's `status` works", o.contains("README.md") && !o.contains("debug.log") && !o.contains("out.bin"), &o);
    let a1 = format!("127.0.0.1:{}", free_port());
    let host1 = e.spawn_listener("srv", &["host", "--data", "host1", "--listen", &a1, "--block-ms", "200"], &a1, "host1.log");
    let inv1 = invite_from(&e, "host1.log");
    c.check("host prints an invite with the key in it", inv1.starts_with(&a1) && inv1.len() > a1.len() + 30, &e.read("host1.log"));
    let o = e.run("alice", "proj", &["join", &inv1]);
    c.check("join founds a new team and uploads the project", o.contains("you founded") && o.contains("uploaded") && o.contains("ehiko join"), &o);
    let bad = format!("{a1}/{}", "0".repeat(32));
    let o = e.run("bob", ".", &["join", &bad, "--account", "bob"]);
    c.check("an invite with the wrong key is refused", o.contains("not the one in your invite"), &o);

    c.section("joining and admitting");
    let o = e.run("bob", ".", &["join", &inv1, "--account", "bob", "--no-wait"]);
    c.check("join registers and says who must let you in", o.contains("ehiko admit bob"), &o);
    let o = e.run("alice", "proj", &[]);
    c.check("plain `ehiko` tells the admin someone is waiting", o.contains("waiting to join: bob") && o.contains("ehiko admit bob"), &o);
    let o = e.run("alice", "proj", &["admit", "bob"]);
    c.check("admit lets them in", o.contains("done: add bob"), &o);
    let o = e.run("bob", ".", &["join", &inv1, "bob-proj"]);
    c.check("join again picks up and copies the project", o.contains("you're in") && e.exists("bob-proj/README.md"), &o);

    c.section("everyday commands");
    e.write("bob-proj/README.md", "hello\nfrom bob\n");
    let o = e.run("bob", "bob-proj", &["record", "Bob says hi"]);
    c.check("record takes the message without -m", o.contains("recorded") && o.contains("Bob says hi"), &o);
    let o = e.run("bob", "bob-proj", &["propose"]);
    c.check("propose tells others which number to approve", o.contains("ehiko approve 1"), &o);
    let o = e.run("alice", "proj", &["review"]);
    c.check("review numbers proposals", o.contains("#1"), &o);
    let o = e.run("alice", "proj", &["approve", "1"]);
    c.check("approve by number", o.contains("approved anonymously"), &o);
    let o = e.run("bob", "bob-proj", &["sync"]);
    c.check("sync brings the result back", o.contains("main is now") || o.contains("in sync"), &o);
    let o = e.run("bob", "bob-proj", &["checkout", "-b", "feature"]);
    c.check("git's checkout -b works", o.contains("made branch feature"), &o);
    e.write("bob-proj/notes.txt", "idea\n");
    let o = e.run("bob", "bob-proj", &["commit", "-m", "An idea"]);
    c.check("git's commit -m works", o.contains("recorded"), &o);
    let o = e.run("bob", "bob-proj", &["push"]);
    c.check("git's push shares the branch", o.contains("uploaded feature"), &o);
    let o = e.run("bob", "bob-proj", &["log"]);
    c.check("git's log works", o.contains("An idea") && o.contains("Bob says hi"), &o);
    e.run("bob", "bob-proj", &["switch", "main"]);

    c.section("decentralised decisions");
    let o = e.run("alice", "proj", &["settings"]);
    c.check("settings lists team and personal settings", o.contains("who-decides") && o.contains("admins") && o.contains("relay") && o.contains("model"), &o);
    let o = e.run("alice", "proj", &["settings", "who-decides", "everyone"]);
    c.check("the team can hand decisions to everyone", o.contains("done: team changes are decided by the whole team"), &o);
    let o = e.run("alice", "proj", &["settings", "ai-model", "qwen2.5-coder:14b"]);
    c.check("the team can agree on one AI model", o.contains("done: the team's AI model is qwen2.5-coder:14b"), &o);
    let o = e.run("bob", "bob-proj", &["settings"]);
    c.check("members see the team's model and use it by default", o.contains("ai-model") && o.contains("qwen2.5-coder:14b on this computer"), &o);
    let o = e.run("bob", "bob-proj", &["ai", "use", "llama3.2"]);
    let o2 = e.run("bob", "bob-proj", &["settings"]);
    c.check("each member can still use their own model", o.contains("you now use") && o2.contains("llama3.2 on this computer"), &format!("{o}{o2}"));
    let o = e.run("bob", "bob-proj", &["settings", "votes-needed", "2"]);
    c.check("a non-admin member can now vote on team rules", o.contains("done: team changes need 2 votes"), &o);
    e.run("carol", ".", &["join", &inv1, "--account", "carol", "--no-wait"]);
    let o = e.run("alice", "proj", &["admit", "carol"]);
    c.check("one vote is not enough any more", o.contains("1 of 2 votes"), &o);
    let o = e.run("bob", "bob-proj", &["votes"]);
    c.check("votes lists the waiting change with a number", o.contains("1. add carol"), &o);
    let o = e.run("bob", "bob-proj", &["vote", "1"]);
    c.check("the second vote applies it", o.contains("done: add carol"), &o);
    let o = e.run("carol", ".", &["join", &inv1, "carol-proj"]);
    c.check("carol gets in after the team voted", o.contains("you're in"), &o);

    c.section("moving the host without the old host's help");
    let a2 = format!("127.0.0.1:{}", free_port());
    let host2 = e.spawn("bob", "bob-proj", &["host", "--listen", &a2, "--block-ms", "200"], "host2.log");
    wait_listening(&a2);
    let inv2 = invite_from(&e, "host2.log");
    let log2 = e.read("host2.log");
    c.check("a member's project can host from its own copy (peer mode)", log2.contains("peer mode") && log2.contains("vote-host"), &log2);
    e.kill(host1);
    std::thread::sleep(Duration::from_millis(700));
    let o = e.run("alice", "proj", &["vote-host", &inv2]);
    c.check("alice votes to move hosting while the old host is gone", o.contains("voted"), &o);
    let o = e.run("bob", "bob-proj", &["vote-host", &inv2]);
    c.check("bob votes too", o.contains("voted") || o.contains("already hosts"), &o);
    let o = wait_for(&e, "alice", "proj", &["update"], "hosting moved");
    c.check("after enough votes the new host takes over and clients follow", o.contains("hosting moved"), &o);
    let log2 = e.read("host2.log");
    c.check("the new host announces it took over", log2.contains("now the team's host"), &log2);
    let o = e.run("carol", "carol-proj", &["vote-host", &inv2]);
    c.check("someone who didn't vote can still point to the new host", o.contains("already hosts this team"), &o);
    e.write("carol-proj/carol.txt", "hi\n");
    e.run("carol", "carol-proj", &["record", "Carol was here"]);
    let o = e.run("carol", "carol-proj", &["propose"]);
    c.check("work continues on the new host", o.contains("proposed"), &o);
    let o = e.run("alice", "proj", &["review"]);
    c.check("everyone sees it there", o.contains("Carol was here"), &o);

    let o = e.run("alice", "proj", &["password"]);
    c.check("password can be set on the new host", o.contains("password set"), &o);

    c.section("backup hosts take over on their own");
    let a3 = format!("127.0.0.1:{}", free_port());
    e.spawn("carol", "carol-proj", &["host", "--listen", &a3, "--block-ms", "200"], "host3.log");
    wait_listening(&a3);
    let inv3 = invite_from(&e, "host3.log");
    e.run("alice", "proj", &["settings", "backup-hosts", &inv3, "--after", "2s"]);
    let o = e.run("bob", "bob-proj", &["settings", "backup-hosts", &inv3, "--after", "2s"]);
    c.check("the team names a backup host", o.contains("done: backup hosts"), &o);
    let o = e.run("carol", "carol-proj", &["settings"]);
    c.check("settings show the backup host", o.contains("backup-hosts") && o.contains("after 2 seconds"), &o);
    for (u, d) in [("alice", "proj"), ("bob", "bob-proj"), ("carol", "carol-proj")] {
        e.run(u, d, &["update"]);
    }
    e.kill(host2);
    std::thread::sleep(Duration::from_millis(500));
    let mut oa = e.run("alice", "proj", &["update"]);
    let mut ob = e.run("bob", "bob-proj", &["update"]);
    std::thread::sleep(Duration::from_millis(2500));
    oa.push_str(&e.run("alice", "proj", &["update"]));
    ob.push_str(&e.run("bob", "bob-proj", &["update"]));
    let voted = "voted to move hosting to the backup host";
    c.check("members vote for the backup once the host has been offline long enough", oa.contains(voted) && ob.contains(voted), &format!("{oa}\n{ob}"));
    let moved = oa.contains("hosting moved") || wait_for(&e, "alice", "proj", &["update"], "hosting moved").contains("hosting moved");
    c.check("the backup takes over without anyone running vote-host", moved, &oa);
    e.write("proj/after-backup.txt", "still going\n");
    e.run("alice", "proj", &["record", "After the backup took over"]);
    let o = e.run("alice", "proj", &["propose"]);
    c.check("work continues on the backup host", o.contains("proposed"), &o);

    c.section("git import and export");
    let g = e.path("gitrepo");
    std::fs::create_dir_all(&g).unwrap();
    git(&g, &["init", "-q"]);
    e.write("gitrepo/a.txt", "one\n");
    git(&g, &["add", "."]);
    git(&g, &["commit", "-q", "-m", "First commit"]);
    e.write("gitrepo/b.sh", "#!/bin/sh\n");
    git(&g, &["add", "."]);
    git(&g, &["commit", "-q", "-m", "Add script\n\nWith a body"]);
    git(&g, &["checkout", "-q", "-b", "side"]);
    e.write("gitrepo/a.txt", "one\ntwo\n");
    git(&g, &["commit", "-q", "-am", "Side change"]);
    git(&g, &["checkout", "-q", "main"]);
    let o = e.run("gina", "gitrepo", &["init", "--account", "gina"]);
    c.check("start in a git folder imports its history", o.contains("imported 3 git commits") && o.contains("main") && o.contains("side"), &o);
    let o = e.run("gina", "gitrepo", &["log"]);
    c.check("imported history shows the git messages", o.contains("First commit") && o.contains("Add script"), &o);
    let o = e.run("gina", "gitrepo", &["changes"]);
    c.check("the imported project matches the files on disk", o.contains("no changes"), &o);
    e.run("gina", "gitrepo", &["switch", "side"]);
    c.check("imported branches can be switched to", e.read("gitrepo/a.txt").replace("\r\n", "\n") == "one\ntwo\n", &e.read("gitrepo/a.txt"));
    e.run("gina", "gitrepo", &["switch", "main"]);
    let out = e.path("exported");
    let o = e.run("gina", "gitrepo", &["export-git", out.to_str().unwrap()]);
    c.check("export-git writes a git repository", o.contains("wrote") && e.exists("exported/.git"), &o);
    let log = git(&out, &["log", "--all", "--format=%an|%s"]);
    c.check("the git copy has the history with anonymous authors", log.contains("anonymous|First commit") && log.contains("anonymous|Side change") && !log.contains("Real Name"), &log);
    c.check("the git copy has the files", e.read("exported/a.txt").replace("\r\n", "\n") == "one\n" && e.exists("exported/b.sh"), &e.read("exported/a.txt"));
    let blob = git(&out, &["cat-file", "-p", "HEAD:a.txt"]);
    c.check("the git copy stores plain LF line endings, like git itself", blob == "one\n", &format!("{blob:?}"));

    c.finish();
}
