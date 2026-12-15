mod common;
use common::*;
use std::time::{Duration, Instant};

fn has_git() -> bool {
    std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Real Name", "-c", "user.email=real@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .output()
        .unwrap();
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn random_ms(max: u64) -> u64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as u64;
    n.wrapping_mul(2654435761) % max
}

fn version_of(history: &str, title: &str) -> String {
    history.lines().find(|l| l.contains(title)).and_then(|l| l.split_whitespace().next()).unwrap_or("").to_string()
}

fn proposal_number(review: &str, title: &str) -> String {
    review
        .lines()
        .filter(|l| l.contains(title))
        .filter_map(|l| l.trim().strip_prefix('#'))
        .filter_map(|l| l.split_whitespace().next())
        .last()
        .unwrap_or("")
        .to_string()
}

fn no_errors(o: &str) -> bool {
    !o.contains("panicked") && !o.lines().any(|l| l.starts_with("ehiko: "))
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
        .to_string()
}

#[test]
fn a_first_day_on_your_own() {
    let e = Env::new("wf-day");
    let mut c = Checks::new();

    c.section("starting");
    let o = e.run_input("me", ".", &[], &[("EHIKO_INTERACTIVE", "1")], "1\nshop\n1\n");
    c.check("the guided start makes a project", e.exists("shop/.ehiko"), &o);
    let o = e.run("me", "shop", &[]);
    c.check("inside a project, ehiko says what to do next", no_errors(&o) && o.contains("next:"), &o);

    c.section("saving and taking back");
    e.write("shop/index.html", "<h1>Shop</h1>\n");
    e.write("shop/style.css", "h1 { color: red }\n");
    let o = e.run("me", "shop", &["save", "First page"]);
    c.check("save keeps the first version", o.contains("saved \"First page\""), &o);
    e.write("shop/style.css", "h1 { color: blue }\n");
    let o = e.run("me", "shop", &["changes"]);
    c.check("changes lists the edited file", o.contains("style.css") && !o.contains("index.html"), &o);
    let o = e.run("me", "shop", &["compare"]);
    c.check("compare shows the changed line", o.contains("color: blue") && o.contains("color: red"), &o);
    let o = e.run("me", "shop", &["discard", "style.css"]);
    c.check("discard throws the edit away", e.read("shop/style.css").contains("red"), &o);
    e.write("shop/style.css", "h1 { color: green }\n");
    e.run("me", "shop", &["save", "Green title"]);
    let o = e.run("me", "shop", &["undo"]);
    c.check("undo takes back the last save and keeps the file", e.read("shop/style.css").contains("green") && !e.run("me", "shop", &["history"]).contains("Green title"), &o);
    e.run("me", "shop", &["save", "Green title"]);

    c.section("trying an idea");
    let o = e.run("me", "shop", &["idea", "dark-mode"]);
    c.check("idea starts a side idea", no_errors(&o), &o);
    e.write("shop/style.css", "body { background: black }\nh1 { color: white }\n");
    e.run("me", "shop", &["save", "Dark mode"]);
    let o = e.run("me", "shop", &["switch", "main"]);
    c.check("going back to main brings back main's files", e.read("shop/style.css").contains("green"), &o);
    e.write("shop/style.css", "h1 { color: purple }\n");
    e.run("me", "shop", &["save", "Purple title"]);
    let o = e.run("me", "shop", &["combine", "dark-mode"]);
    c.check("combining two edits of the same line reports a conflict", o.to_lowercase().contains("conflict"), &o);
    let o = e.run("me", "shop", &["conflicts"]);
    c.check("conflicts shows both sides", o.contains("purple") && o.contains("white"), &o);
    let o = e.run("me", "shop", &["keep", "theirs"]);
    c.check("keep theirs picks the idea's version", e.read("shop/style.css").contains("white") && !e.read("shop/style.css").contains("<<<<"), &o);
    let o = e.run("me", "shop", &["save", "Combined dark mode"]);
    c.check("the combined result saves", o.contains("saved"), &o);
    let o = e.run("me", "shop", &["ideas"]);
    c.check("ideas lists the idea", o.contains("dark-mode"), &o);

    c.section("going back in time");
    let first = version_of(&e.run("me", "shop", &["history"]), "First page");
    let o = e.run("me", "shop", &["show", &first, "style.css"]);
    c.check("show prints a file as it was", o.contains("red"), &format!("{first}\n{o}"));
    std::fs::remove_file(e.path("shop/index.html")).unwrap();
    let o = e.run("me", "shop", &["restore", &first, "index.html"]);
    c.check("restore brings a deleted file back", e.read("shop/index.html").contains("Shop"), &o);
    e.run("me", "shop", &["save", "Back again"]);

    c.section("leaving files alone");
    let o = e.run("me", "shop", &["ignore", "*.log"]);
    e.write("shop/debug.log", "noise\n");
    let ch = e.run("me", "shop", &["changes"]);
    c.check("ignored files don't show up as changes", !ch.contains("debug.log"), &format!("{o}{ch}"));

    c.section("when the folder is deleted");
    std::fs::remove_dir_all(e.path("shop")).unwrap();
    let o = e.run("me", ".", &["backups"]);
    c.check("backups lists the deleted project", o.contains("shop"), &o);
    let o = e.run("me", ".", &["bring-back", "1", "--into", "shop-again"]);
    c.check("bring-back restores the files and the history", e.read("shop-again/style.css").contains("white") && e.run("me", "shop-again", &["history"]).contains("Combined dark mode"), &o);
    c.finish();
}

#[test]
fn moving_from_git() {
    if !has_git() {
        return;
    }
    let e = Env::new("wf-git");
    let mut c = Checks::new();
    let g = e.path("app");
    std::fs::create_dir_all(&g).unwrap();
    git(&g, &["init", "-q"]);
    e.write("app/main.rs", "fn main() {}\n");
    git(&g, &["add", "."]);
    git(&g, &["commit", "-q", "-m", "First commit"]);
    e.write("app/lib.rs", "pub fn f() {}\n");
    git(&g, &["add", "."]);
    git(&g, &["commit", "-q", "-m", "Add lib"]);

    c.section("bringing the history in");
    let o = e.run("dev", "app", &["start"]);
    let h = e.run("dev", "app", &["history"]);
    c.check("start in a Git folder imports its commits", h.contains("First commit") && h.contains("Add lib"), &format!("{o}{h}"));
    let st = git(&g, &["status", "--porcelain"]);
    c.check("Ehiko's own files stay out of Git", !st.contains(".ehiko") && !st.contains("ehiko.policy"), &st);

    c.section("using the Git names");
    e.write("app/main.rs", "fn main() { println!(\"hi\"); }\n");
    let o = e.run("dev", "app", &["status"]);
    c.check("status works like changes", o.contains("main.rs"), &o);
    let o = e.run("dev", "app", &["diff"]);
    c.check("diff works like compare", o.contains("println"), &o);
    let o = e.run("dev", "app", &["commit", "-m", "Say hi"]);
    c.check("commit -m saves", o.contains("Say hi"), &o);
    let o = e.run("dev", "app", &["checkout", "-b", "feature"]);
    c.check("checkout -b starts a branch", no_errors(&o), &o);
    e.write("app/feature.rs", "pub fn g() {}\n");
    e.run("dev", "app", &["commit", "-m", "Feature"]);
    e.run("dev", "app", &["checkout", "main"]);
    let o = e.run("dev", "app", &["merge", "feature"]);
    c.check("merge brings the branch in", e.exists("app/feature.rs"), &o);
    let o = e.run("dev", "app", &["log"]);
    c.check("log lists the history", o.contains("Say hi") && o.contains("First commit"), &o);

    c.section("taking it back out");
    let o = e.run("dev", "app", &["export-git", e.path("out").to_str().unwrap()]);
    let log = git(&e.path("out"), &["log", "--all", "--format=%an %s"]);
    c.check("export-git writes a plain Git copy", log.contains("Say hi") && log.contains("First commit"), &format!("{o}{log}"));
    c.check("the copy doesn't carry author names", !log.contains("Real Name"), &log);
    c.finish();
}

#[test]
fn a_week_in_a_team() {
    let mut e = Env::new("wf-team");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));
    let a1 = format!("127.0.0.1:{}", free_port());
    let host = e.spawn_listener("srv", &["host", "--data", "h1", "--listen", &a1, "--block-ms", "200"], &a1, "h1.log");
    let inv = invite_in(&e, "h1.log");
    let names = ["ann", "ben", "cid", "dee", "eve", "fay"];

    c.section("monday: the team forms");
    e.run("ann", ".", &["start", "web", "--account", "ann"]);
    e.write("web/README.md", "team site\n");
    e.run("ann", "web", &["join", &inv]);
    for u in &names[1..] {
        e.run(u, ".", &["join", &inv, "--account", u, "--no-wait"]);
        e.run("ann", "web", &["admit", u]);
        let o = e.run(u, ".", &["join", &inv, &format!("{u}-web")]);
        c.check(&format!("{u} joins and gets the files"), e.read(&format!("{u}-web/README.md")).contains("team site"), &o);
    }
    let m = e.run("ann", "web", &["members"]);
    c.check("members lists all six", names.iter().all(|n| m.contains(n)), &m);

    c.section("tuesday: everyone works on an idea");
    for u in &names[1..] {
        let p = format!("{u}-web");
        e.run(u, &p, &["idea", &format!("{u}-page")]);
        e.write(&format!("{p}/{u}.html"), &format!("<p>{u}</p>\n"));
        e.run(u, &p, &["save", &format!("Page by {u}")]);
        let o = e.run(u, &p, &["share"]);
        c.check(&format!("{u} shares the idea with the team"), o.contains("shared"), &o);
        let o = e.run(u, &p, &["propose"]);
        c.check(&format!("{u} proposes it for main"), no_errors(&o), &o);
    }
    let r = e.run("ann", "web", &["review"]);
    c.check("review shows five proposals", count(&r, "Page by") >= 5, &r);
    c.check("proposals don't show who wrote them", !names[1..].iter().any(|n| r.contains(&format!(" {n} "))), &r);

    c.section("wednesday: feedback");
    let o = e.run("cid", "cid-web", &["comment", "1", "Looks good, fix the title"]);
    c.check("anyone can comment", no_errors(&o), &o);
    let o = e.run("dee", "dee-web", &["like", "1"]);
    c.check("anyone can like", no_errors(&o), &o);
    let r = e.run("ben", "ben-web", &["review"]);
    c.check("the comment reaches the author", r.contains("fix the title"), &r);

    c.section("thursday: approvals and main");
    let o = e.run("ann", "web", &["approve", "1"]);
    c.check("the first approval puts that page on main", no_errors(&o), &o);
    let r = e.run("ann", "web", &["review"]);
    c.check("review says which proposals need bringing up to date", r.contains("main has changed since this was proposed"), &r);
    for u in &names[2..] {
        let p = format!("{u}-web");
        let o = e.run(u, &p, &["sync"]);
        let m = e.run(u, &p, &["move", "server/main"]);
        let pr = e.run(u, &p, &["propose"]);
        c.check(&format!("{u} brings the idea up to date with main and proposes again"), no_errors(&m) && no_errors(&pr), &format!("{o}\n{m}\n{pr}"));
        let r = e.run("ann", "web", &["review"]);
        let n = proposal_number(&r, &format!("Page by {u}"));
        let o = e.run("ann", "web", &["approve", &n]);
        c.check(&format!("the updated proposal by {u} gets approved"), no_errors(&o), &format!("{r}\n{o}"));
    }
    let r = e.run("ann", "web", &["review"]);
    c.check("no proposals are left waiting, and the outdated copies are gone", r.contains("open proposals:\n  none"), &r);
    let o = e.run("ann", "web", &["sync"]);
    let all = names[1..].iter().all(|u| e.exists(&format!("web/{u}.html")));
    c.check("after sync, main has every approved page", all, &o);
    let o = e.run("fay", "fay-web", &["switch", "main"]);
    e.run("fay", "fay-web", &["sync"]);
    c.check("teammates get the same main", names[1..].iter().all(|u| e.exists(&format!("fay-web/{u}.html"))), &o);

    c.section("friday: a teammate hosts a copy");
    let a2 = format!("127.0.0.1:{}", free_port());
    let peer = e.spawn("ben", "ben-web", &["host", "--listen", &a2, "--block-ms", "200"], "peer.log");
    let t = wait_log(&e, "peer.log", "peer mode", 20);
    c.check("hosting from a project starts in peer mode", t.contains("peer mode"), &t);
    let t = wait_log(&e, "peer.log", "isn't its host", 20);
    c.check("the copy knows it isn't the host", t.contains("isn't its host"), &t);
    e.kill(peer);
    e.kill(host);
    c.finish();
}

#[test]
fn an_older_project_after_an_upgrade() {
    let e = Env::new("wf-upgrade");
    let mut c = Checks::new();
    e.run("me", ".", &["start", "p", "--preset", "just-me"]);
    e.write("p/a.txt", "a\n");
    e.run("me", "p", &["save", "Before the upgrade"]);
    std::fs::remove_file(e.path("p/.ehiko/.gitignore")).unwrap();
    let _ = std::fs::remove_file(e.path("p/.ehiko/stat"));
    std::fs::remove_dir_all(e.path("me-home/backups")).unwrap();
    let o = e.run("me", "p", &[]);
    c.check("an older project still opens", no_errors(&o), &o);
    e.write("p/b.txt", "b\n");
    let o = e.run("me", "p", &["save", "After the upgrade"]);
    c.check("it still saves", o.contains("saved"), &o);
    c.check("the files that keep it out of Git come back", e.exists("p/.ehiko/.gitignore"), "");
    let o = e.run("me", ".", &["backups"]);
    c.check("its backup comes back", o.contains("  1  p  "), &o);
    let h = e.run("me", "p", &["history"]);
    c.check("the old history is still there", h.contains("Before the upgrade") && h.contains("After the upgrade"), &h);
    c.finish();
}

#[test]
fn a_crash_in_the_middle_of_saving() {
    let mut e = Env::new("wf-crash");
    let mut c = Checks::new();
    e.run("me", ".", &["start", "p", "--preset", "just-me"]);
    for i in 0..200 {
        e.write(&format!("p/src/f{i}.txt"), &format!("{i}\n"));
    }
    e.run("me", "p", &["save", "Base"]);
    for round in 0..8 {
        for i in 0..200 {
            e.write(&format!("p/src/f{i}.txt"), &format!("{i} round {round}\n"));
        }
        let i = e.spawn("me", "p", &["save", &format!("Round {round}")], &format!("crash{round}.log"));
        std::thread::sleep(Duration::from_millis(random_ms(80) + 5));
        e.kill(i);
        let o = e.run("me", "p", &["changes"]);
        c.check(&format!("after crash {round}, the project still opens"), no_errors(&o), &format!("{o}{}", e.read(&format!("crash{round}.log"))));
    }
    let o = e.run("me", "p", &["save", "After the crashes"]);
    c.check("a save after the crashes works", no_errors(&o), &o);
    let o = e.run("me", "p", &["show", "main", "src/f7.txt"]);
    c.check("the saved files have the last content", o.contains("7 round 7"), &o);
    let o = e.run("me", "p", &["journal", "--verify"]);
    c.check("the journal still checks out", no_errors(&o), &o);
    let o = e.run("me", "p", &["switch", "main"]);
    c.check("switching still works", no_errors(&o), &o);
    c.finish();
}

#[test]
fn two_things_at_once() {
    let mut e = Env::new("wf-same-time");
    let mut c = Checks::new();
    e.run("me", ".", &["start", "p", "--preset", "just-me"]);
    e.write("p/a.txt", "a\n");
    e.run("me", "p", &["save", "Base"]);
    e.write("p/b.txt", "b\n");
    e.write("p/c.txt", "c\n");
    let one = e.spawn("me", "p", &["save", "From the terminal"], "one.log");
    let two = e.spawn("me", "p", &["save", "From the editor"], "two.log");
    let mut states = Vec::new();
    for _ in 0..5 {
        states.push(e.run("me", "p", &["api", "state", "--offline"]));
    }
    let start = Instant::now();
    while !(e.exited(one) && e.exited(two)) && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let logs = format!("{}\n{}", e.read("one.log"), e.read("two.log"));
    c.check("two saves at the same time don't crash", !logs.contains("panicked"), &logs);
    c.check("reading the state while saving works", states.iter().all(|s| s.contains("\"history\"")), &states.join("\n"));
    let o = e.run("me", "p", &["save", "Anything left"]);
    let h = e.run("me", "p", &["history"]);
    c.check("afterwards the history is in one piece", no_errors(&o) && no_errors(&h) && h.contains("Base"), &format!("{o}{h}"));
    let ch = e.run("me", "p", &["changes"]);
    c.check("both files ended up saved", !ch.contains("b.txt") && !ch.contains("c.txt"), &ch);
    c.finish();
}

#[test]
fn a_big_project() {
    let e = Env::new("wf-big");
    let mut c = Checks::new();
    e.run("me", ".", &["start", "p", "--preset", "just-me"]);
    for d in 0..30 {
        for f in 0..100 {
            e.write(&format!("p/m{d}/s{f}/file.txt"), &format!("module {d} file {f}\n"));
        }
    }
    let t = Instant::now();
    let o = e.run("me", "p", &["save", "Three thousand files"]);
    let first = t.elapsed();
    c.check("saving 3000 files works", o.contains("saved"), &o);
    e.write("p/m17/s42/file.txt", "changed\n");
    let t = Instant::now();
    let ch = e.run("me", "p", &["changes"]);
    let look = t.elapsed();
    c.check("changes finds the one edited file", ch.contains("m17/s42/file.txt") && count(&ch, "file.txt") == 1, &ch);
    let t = Instant::now();
    let o = e.run("me", "p", &["save", "One change"]);
    let second = t.elapsed();
    c.check("saving one change in a big project works", o.contains("saved"), &o);
    c.check("finding changes is quick", look < Duration::from_secs(10), &format!("{look:?}"));
    c.check("a small save is quicker than the first", second < first + Duration::from_secs(2), &format!("{second:?} vs {first:?}"));
    let o = e.run("me", "p", &["show", "main", "m29/s99/file.txt"]);
    c.check("the last file is there", o.contains("module 29 file 99"), &o);
    c.finish();
}

#[test]
fn remote_git_branches_come_too() {
    if !has_git() {
        return;
    }
    let e = Env::new("wf-git-remote");
    let mut c = Checks::new();
    let up = e.path("up");
    std::fs::create_dir_all(&up).unwrap();
    git(&up, &["init", "-q"]);
    e.write("up/a.txt", "a\n");
    git(&up, &["add", "."]);
    git(&up, &["commit", "-q", "-m", "Base"]);
    git(&up, &["checkout", "-q", "-b", "feature"]);
    e.write("up/f.txt", "f\n");
    git(&up, &["add", "."]);
    git(&up, &["commit", "-q", "-m", "Feature work"]);
    git(&up, &["checkout", "-q", "-b", "fix/login"]);
    e.write("up/l.txt", "l\n");
    git(&up, &["add", "."]);
    git(&up, &["commit", "-q", "-m", "Login fix"]);
    git(&up, &["checkout", "-q", "main"]);
    e.write("up/b.txt", "b\n");
    git(&up, &["add", "."]);
    git(&up, &["commit", "-q", "-m", "Main moved"]);
    git(&e.path("."), &["clone", "-q", "up", "down"]);
    let down = e.path("down");
    git(&down, &["reset", "-q", "--hard", "HEAD~1"]);
    e.write("down/c.txt", "c\n");
    git(&down, &["add", "."]);
    git(&down, &["commit", "-q", "-m", "Local work"]);

    let o = e.run("dev", "down", &["start"]);
    let b = e.run("dev", "down", &["branch"]);
    c.check("branches that only exist on the remote come in", b.contains("feature") && b.contains("fix/login"), &format!("{o}{b}"));
    c.check("a local branch that differs from its remote keeps both", b.contains("* main") && b.contains("origin-main"), &b);
    c.check("the import says how many came from remotes", o.contains("3 of these branches came from remote branches"), &o);
    let o = e.run("dev", "down", &["switch", "fix/login"]);
    c.check("a remote branch can be switched to", e.exists("down/l.txt"), &o);
    let o = e.run("dev", "down", &["show", "origin-main", "b.txt"]);
    c.check("the remote's own commits are there", o.trim() == "b", &o);
    c.finish();
}
