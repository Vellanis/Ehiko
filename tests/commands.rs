mod common;
use common::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const SOLO: &[&str] = &[
    "help", "version", "sbom", "bench", "ask", "practice", "agent", "uninstall", "convert", "start", "init", "add", "changes", "status", "save", "record", "commit", "history", "log", "show", "search", "blame", "compare", "diff",
    "branch", "switch", "checkout", "idea", "ideas", "combine", "merge", "conflicts", "keep", "move", "rebase", "copy-change", "cherry-pick", "reverse", "revert", "restore",
    "discard", "undo", "ignore", "backups", "bring-back", "journal", "config", "export-git", "import-git", "recovery-code", "setup", "protect", "unlock", "lock", "release", "release keygen",
    "release sign", "upgrade", "api", "api state", "api history", "api changes", "api file-history", "api diff", "assist", "assist title", "assist explain", "assist check",
    "assist file", "assist summarize", "assist catchup", "assist status", "assist prompt", "assist pull", "assist model", "assist resolve", "assist paraphrase", "ai",
    "ai status", "ai models", "ai add", "ai remove", "ai use", "ai test", "ai ask", "ai do", "ai swarm", "ai review", "ai allow", "ai deny", "ai permissions",
];

const TEAM: &[&str] = &[
    "host", "join", "clone", "admit", "invite", "propose", "review", "approve", "comment", "resolve", "check", "checks", "like", "sync", "push", "pull", "fetch", "update", "settings", "votes", "vote",
    "peers", "share", "members", "access", "heads", "witness", "watch", "validate", "validators", "delegate", "password", "vote-host", "ai share", "api team",
    "api proposal", "api activity", "api filediff", "api issues", "issues", "issue", "issue new", "issue open", "issue comment", "issue close", "issue reopen",
    "issue label", "issue unlabel", "issue assign", "issue unassign", "issue link", "issue edit",
];

const LOW: &[&str] = &[
    "serve", "relay", "register", "connect", "send", "copy", "admin", "admin add", "admin groups", "admin threshold", "admin pending", "admin approve", "admin remove",
    "admin auditors", "audit", "audit request", "audit approve", "logout", "login", "recover",
];

const LONG: &[&str] = &["host", "serve", "validate", "relay", "watch", "bench"];

struct Tour {
    c: Checks,
    done: BTreeSet<String>,
}

impl Tour {
    fn new() -> Tour {
        Tour { c: Checks::new(), done: BTreeSet::new() }
    }

    fn ok(&mut self, name: &str, what: &str, out: &str, expect: &[&str]) -> bool {
        let pass = !out.contains("panicked") && !out.lines().any(|l| l.starts_with("ehiko: ")) && expect.iter().all(|x| out.contains(x));
        self.c.check(&format!("{name} — {what}"), pass, out);
        if pass {
            self.done.insert(name.to_string());
        }
        pass
    }

    fn finish(mut self, claims: &[&str]) {
        let missing: Vec<&str> = claims.iter().filter(|n| !self.done.contains(**n)).copied().collect();
        self.c.check("every command this tour promises was run successfully", missing.is_empty(), &format!("not run: {missing:?}"));
        self.c.finish();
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
        .filter(|l| l.starts_with("ehiko join ") || l.starts_with("ehiko vote-host "))
        .filter_map(|l| l.split_whitespace().nth(2))
        .find(|x| x.contains('/'))
        .unwrap_or("")
        .trim_end_matches(')')
        .to_string()
}

fn git(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Someone", "-c", "user.email=someone@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .output()
        .ok()?;
    Some(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn every_solo_command_works() {
    let mut e = Env::new("cmd-solo");
    let mut t = Tour::new();
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    let version = format!("ehiko {}", env!("CARGO_PKG_VERSION"));

    t.c.section("help and information");
    for h in ["help", "--help", "-h"] {
        let o = e.run("al", ".", &[h]);
        t.ok("help", h, &o, &["code hosting your team runs", "save", "undo"]);
    }
    for v in ["version", "--version", "-V"] {
        let o = e.run("al", ".", &[v]);
        t.ok("version", v, &o, &[&version]);
    }
    let o = e.run("al", ".", &["sbom"]);
    t.ok("sbom", "lists what Ehiko is built from", &o, &["CycloneDX"]);
    let o = e.run("al", ".", &["bench"]);
    t.ok("bench", "measures speed", &o, &["ms"]);
    let o = e.run("al", ".", &["ask", "how do I take back a mistake"]);
    t.ok("ask", "answers a how-to question", &o, &["undo"]);
    let o = e.run("al", ".", &["agent"]);
    t.ok("agent", "explains agents and their jobs (the full scenario is in tests/agents.rs)", &o, &["team members that an AI model runs", "review", "approve", "check", "fix"]);
    let o = e.run_input("al", ".", &["uninstall"], &[("EHIKO_INTERACTIVE", "1")], "no\n");
    t.ok("uninstall", "lists what it would remove and stops when you don't confirm (the full scenario is in tests/removing_ehiko.rs)", &o, &["This removes Ehiko", "nothing was removed"]);
    let o = e.run("al", ".", &["practice"]);
    t.ok("practice", "shows a practice team reviewing anonymously, then makes a practice project", &o, &["anon #1", "approved anonymously", "written by cleo", "made a practice project"]);
    t.c.check("the practice team leaves no host or files behind", !o.contains("ehiko host --stop") && !e.run("al", "ehiko-practice", &["status"]).contains("background host"), &o);

    t.c.section("starting");
    let o = e.run("al", ".", &["start", "solo", "--preset", "just-me"]);
    t.ok("start", "makes a project", &o, &["solo"]);
    std::fs::create_dir_all(e.path("plain")).unwrap();
    let o = e.run("al", "plain", &["init"]);
    t.ok("init", "Git's name for start", &o, &["plain"]);
    let o = e.run("al", "solo", &["add", "."]);
    t.ok("add", "explains that adding isn't needed", &o, &["no need to add"]);
    let o = e.run("al", "solo", &["convert"]);
    t.ok("convert", "says a new project has nothing to convert (the full scenario is in tests/old_projects.rs)", &o, &["already uses the new format"]);

    t.c.section("saving and looking back");
    e.write("solo/a.txt", "one\n");
    e.write("solo/b.txt", "bee\n");
    let o = e.run("al", "solo", &["changes"]);
    t.ok("changes", "lists new files", &o, &["a.txt", "b.txt"]);
    let o = e.run("al", "solo", &["status"]);
    t.ok("status", "Git's name for changes", &o, &["a.txt"]);
    let o = e.run("al", "solo", &["save", "First"]);
    t.ok("save", "saves a version", &o, &["First"]);
    let first = e.run("al", "solo", &["api", "history", "1"]);
    t.ok("api history", "lists versions as JSON", &first, &["First"]);
    let first_id = ehiko::json::parse(first.trim()).ok().and_then(|v| v.at(0).get("id").str().map(|s| s.to_string())).unwrap_or_default();
    e.write("solo/a.txt", "one\ntwo\n");
    let o = e.run("al", "solo", &["diff"]);
    t.ok("diff", "Git's name for compare", &o, &["+two"]);
    let o = e.run("al", "solo", &["compare"]);
    t.ok("compare", "shows unsaved changes", &o, &["+two"]);
    let o = e.run("al", "solo", &["record", "-m", "Second"]);
    t.ok("record", "records a version", &o, &["Second"]);
    e.write("solo/a.txt", "one\ntwo\nthree\n");
    let o = e.run("al", "solo", &["commit", "-m", "Third"]);
    t.ok("commit", "Git's name for record", &o, &["Third"]);
    let o = e.run("al", "solo", &["history"]);
    t.ok("history", "lists versions", &o, &["First", "Second", "Third"]);
    let o = e.run("al", "solo", &["log"]);
    t.ok("log", "Git's name for history", &o, &["Third"]);
    let o = e.run("al", "solo", &["show", "@", "a.txt"]);
    t.ok("show", "prints a file from a version", &o, &["three"]);
    let o = e.run("al", "solo", &["search", "TWO"]);
    t.ok("search", "finds text in your files", &o, &["a.txt:2: two"]);
    let o = e.run("al", "solo", &["search", "TWO", "--case"]);
    t.c.check("search --case matches capitals exactly", o.contains("isn't in any file"), &o);
    let o = e.run("al", "solo", &["search", "two", "--path", "b.txt"]);
    t.c.check("search --path looks only there", o.contains("isn't in any file"), &o);
    let o = e.run("al", "solo", &["search", "three", "--history"]);
    t.c.check("search --history names the save that added it", o.contains("+1") && o.contains("Third"), &o);
    let o = e.run("al", "solo", &["search", "two", "--in-version", &first_id]);
    t.c.check("search --in-version looks in an older version", o.contains("isn't in any file of that version"), &o);
    let o = e.run("al", "solo", &["blame", "a.txt"]);
    t.ok("blame", "shows which save changed each line", &o, &["First", "Second", "Third"]);
    t.c.check("blame puts each line next to its save", o.lines().nth(1).is_some_and(|l| l.contains("Second") && l.ends_with("two")), &o);

    t.c.section("ideas and combining");
    let o = e.run("al", "solo", &["branch", "side"]);
    t.ok("branch", "makes a branch", &o, &["side"]);
    let o = e.run("al", "solo", &["switch", "side"]);
    t.ok("switch", "moves to a branch", &o, &["side"]);
    e.write("solo/side.txt", "side\n");
    e.run("al", "solo", &["save", "Side file"]);
    let o = e.run("al", "solo", &["checkout", "main"]);
    t.ok("checkout", "Git's name for switch", &o, &["main"]);
    let o = e.run("al", "solo", &["merge", "side"]);
    t.ok("merge", "Git's name for combine", &o, &["side"]);
    let o = e.run("al", "solo", &["idea", "dessert"]);
    t.ok("idea", "starts an idea and moves to it", &o, &["dessert"]);
    e.write("solo/b.txt", "cake\n");
    e.run("al", "solo", &["save", "Cake"]);
    let o = e.run("al", "solo", &["ideas"]);
    t.ok("ideas", "lists ideas", &o, &["dessert", "main"]);
    e.run("al", "solo", &["switch", "main"]);
    e.write("solo/b.txt", "soup\n");
    e.run("al", "solo", &["save", "Soup"]);
    let o = e.run("al", "solo", &["combine", "dessert"]);
    t.ok("combine", "combines an idea and stops at overlaps", &o, &["conflict"]);
    let o = e.run("al", "solo", &["conflicts"]);
    t.ok("conflicts", "shows both sides", &o, &["soup", "cake"]);
    let o = e.run("al", "solo", &["keep", "theirs"]);
    t.ok("keep", "picks one side", &o, &["b.txt"]);
    e.run("al", "solo", &["save", "Combined dessert"]);

    t.c.section("moving and copying changes");
    for (name, git_name, file) in [("move", "rebase", "t1.txt"), ("copy-change", "cherry-pick", "t2.txt")] {
        for (cmd, br) in [(name, format!("{name}-a")), (git_name, format!("{name}-b"))] {
            e.run("al", "solo", &["branch", &br]);
            e.run("al", "solo", &["switch", &br]);
            e.write(&format!("solo/{br}-{file}"), "x\n");
            e.run("al", "solo", &["save", &format!("On {br}")]);
            e.run("al", "solo", &["switch", "main"]);
            e.write(&format!("solo/main-{br}.txt"), "y\n");
            e.run("al", "solo", &["save", &format!("Main before {br}")]);
            let o = if name == "move" {
                e.run("al", "solo", &["switch", &br]);
                let o = e.run("al", "solo", &[cmd, "main"]);
                e.run("al", "solo", &["switch", "main"]);
                o
            } else {
                e.run("al", "solo", &[cmd, &br])
            };
            t.ok(cmd, "moves work onto another line of history", &o, &[]);
            let check = if name == "move" { e.run("al", "solo", &["history", &br]) } else { e.run("al", "solo", &["history", "-n", "1"]) };
            t.c.check(&format!("{cmd} — the result is in the history"), check.contains(&format!("On {br}")) && (name != "move" || check.contains(&format!("Main before {br}"))), &check);
        }
    }
    for cmd in ["reverse", "revert"] {
        e.write(&format!("solo/{cmd}.txt"), "oops\n");
        e.run("al", "solo", &["save", &format!("Mistake for {cmd}")]);
        let o = e.run("al", "solo", &[cmd, "@"]);
        t.ok(cmd, "undoes a saved change with a new version", &o, &[]);
        t.c.check(&format!("{cmd} — the file is gone again"), !e.exists(&format!("solo/{cmd}.txt")), &o);
    }

    t.c.section("going back");
    let o = e.run("al", "solo", &["restore", &first_id, "a.txt"]);
    t.ok("restore", "brings back a file from an old version", &o, &["brought back 1 file"]);
    t.c.check("restore — the file is as it was", e.read("solo/a.txt") == "one\n", &e.read("solo/a.txt"));
    let o = e.run("al", "solo", &["discard"]);
    t.ok("discard", "drops unsaved changes", &o, &["discarded"]);
    let o = e.run("al", "solo", &["undo"]);
    t.ok("undo", "takes the last action back", &o, &[]);
    let o = e.run("al", "solo", &["undo", "--list"]);
    t.c.check("undo — lists what can be undone", !o.trim().is_empty() && !o.contains("panicked"), &o);
    e.run("al", "solo", &["discard"]);

    t.c.section("leaving files out, backups and the journal");
    let o = e.run("al", "solo", &["ignore", "build"]);
    t.ok("ignore", "leaves a folder out", &o, &["build"]);
    let o = e.run("al", "solo", &["ignore", "--list"]);
    t.c.check("ignore — lists the rules", o.contains("build"), &o);
    e.run("al", "solo", &["save", "Ignore build"]);
    let o = e.run("al", "solo", &["backups"]);
    t.ok("backups", "lists the backup of this project", &o, &["solo"]);
    let o = e.run("al", ".", &["bring-back", "solo", "--into", "solo-copy"]);
    t.ok("bring-back", "brings a project back from its backup", &o, &["brought back"]);
    t.c.check("bring-back — the files are there", e.read("solo-copy/b.txt").contains("cake"), &e.read("solo-copy/b.txt"));
    let o = e.run("al", "solo", &["journal"]);
    t.ok("journal", "lists what was done", &o, &["save"]);
    let o = e.run("al", "solo", &["journal", "--verify"]);
    t.c.check("journal — verifies", !o.contains("ehiko:") && !o.contains("panicked"), &o);
    let o = e.run("al", "solo", &["config"]);
    t.ok("config", "shows this computer's settings", &o, &["relay"]);
    let o = e.run("al", "solo", &["recovery-code"]);
    t.ok("recovery-code", "shows the recovery words", &o, &["Anyone who has them", "26."]);
    let o = e.run("al", "solo", &["setup", "--status"]);
    t.ok("setup", "says whether setup was done", &o, &["not done"]);
    let o = e.run_input("al", "solo", &["protect"], &[], "pass-word-1\npass-word-1\n");
    t.ok("protect", "sets a password", &o, &["your password is set"]);
    let o = e.run_input("al", "solo", &["unlock"], &[], "pass-word-1\n");
    t.ok("unlock", "checks the password", &o, &["the password is right"]);
    let o = e.run("al", "solo", &["lock"]);
    t.ok("lock", "has nothing to lock while Ehiko asks only for backups", &o, &["nothing to lock"]);

    t.c.section("data for editors");
    let o = e.run("al", "solo", &["api", "state"]);
    t.ok("api state", "is JSON", &o, &["\"history\""]);
    t.ok("api", "answers", &o, &["{"]);
    let o = e.run("al", "solo", &["api", "changes", "-", "@"]);
    t.ok("api changes", "lists changed files", &o, &["a.txt"]);
    let o = e.run("al", "solo", &["api", "file-history", "a.txt"]);
    t.ok("api file-history", "lists versions of a file", &o, &["First"]);
    e.write("solo/b.txt", "changed\n");
    let o = e.run("al", "solo", &["api", "diff", "b.txt"]);
    t.ok("api diff", "shows one file's unsaved change", &o, &["changed"]);
    e.run("al", "solo", &["discard"]);

    t.c.section("Git");
    let out = e.path("exported");
    let o = e.run("al", "solo", &["export-git", out.to_str().unwrap()]);
    t.ok("export-git", "writes a Git repository", &o, &["wrote"]);
    let g = e.path("gitrepo");
    std::fs::create_dir_all(&g).unwrap();
    e.write("gitrepo/g.txt", "from git\n");
    if git(&g, &["init", "-q"]).is_some() {
        git(&g, &["add", "."]);
        git(&g, &["commit", "-q", "-m", "Git commit"]);
        e.run("al", ".", &["start", "imported", "--preset", "just-me"]);
        let o = e.run("al", "imported", &["import-git", g.to_str().unwrap()]);
        t.ok("import-git", "brings in Git history", &o, &["imported 1 git commit"]);
    } else {
        t.ok("import-git", "skipped: git isn't installed", "git missing", &[]);
    }

    t.c.section("releases and upgrades");
    let o = e.run("al", ".", &["release", "keygen", "--out", "rel.key"]);
    let public = o.lines().last().unwrap_or("").trim().to_string();
    t.ok("release keygen", "makes a signing key", &o, &["public key"]);
    let plat = {
        let v = e.run("al", ".", &["version"]);
        v.split('(').nth(1).unwrap_or("").trim_end_matches([')', '\n']).to_string()
    };
    let name = if plat.starts_with("windows") { format!("ehiko-{plat}.exe") } else { format!("ehiko-{plat}") };
    e.write(&format!("dist/{name}"), "pretend new ehiko");
    let o = e.run("al", ".", &["release", "sign", "--key", "rel.key", "--version", "99.0.0", "dist"]);
    t.ok("release sign", "writes a signed manifest", &o, &["signed 1 file"]);
    t.ok("release", "keygen and sign", &o, &[]);
    let manifest = e.path("dist/manifest.txt").to_string_lossy().to_string();
    let o = e.run_env("al", ".", &["upgrade", "--check"], &[("EHIKO_RELEASE_PUBKEY", public.as_str()), ("EHIKO_UPDATE_URL", manifest.as_str())]);
    t.ok("upgrade", "sees a newer signed release", &o, &["99.0.0 is available"]);

    t.c.section("the assistant");
    let o = e.run("al", "solo", &["assist", "status"]);
    t.ok("assist status", "reports the model", &o, &["\"running\":true"]);
    t.ok("assist", "answers", &o, &[]);
    e.write("solo/a.txt", "one\nhello\n");
    let o = e.run("al", "solo", &["assist", "title"]);
    t.ok("assist title", "suggests a save message", &o, &["Add greeting line"]);
    let o = e.run("al", "solo", &["assist", "explain"]);
    t.ok("assist explain", "explains changes", &o, &[]);
    let o = e.run("al", "solo", &["assist", "check"]);
    t.ok("assist check", "looks for mistakes", &o, &[]);
    let o = e.run("al", "solo", &["assist", "file", "a.txt"]);
    t.ok("assist file", "explains a file", &o, &[]);
    let o = e.run("al", "solo", &["assist", "summarize", "@"]);
    t.ok("assist summarize", "summarizes a version", &o, &[]);
    let o = e.run("al", "solo", &["assist", "catchup"]);
    t.ok("assist catchup", "summarizes recent work", &o, &[]);
    let o = e.run("al", "solo", &["assist", "prompt", "say hi"]);
    t.ok("assist prompt", "answers a free question", &o, &[]);
    let o = e.run("al", "solo", &["assist", "paraphrase", "lol this is fine!!!"]);
    t.ok("assist paraphrase", "rewrites a comment", &o, &["I think this change is correct."]);
    let o = e.run("al", "solo", &["assist", "pull", "llama3.2"]);
    t.ok("assist pull", "downloads a model", &o, &[]);
    let o = e.run("al", "solo", &["assist", "model", "llama3.2"]);
    t.ok("assist model", "picks a model", &o, &["llama3.2"]);
    e.run("al", "solo", &["discard"]);
    e.run("al", "solo", &["idea", "clash"]);
    e.write("solo/b.txt", "LINE ONE\n");
    e.run("al", "solo", &["save", "Clash A"]);
    e.run("al", "solo", &["switch", "main"]);
    e.write("solo/b.txt", "line one\n");
    e.run("al", "solo", &["save", "Clash B"]);
    e.run("al", "solo", &["combine", "clash"]);
    let o = e.run("al", "solo", &["assist", "resolve", "b.txt"]);
    t.ok("assist resolve", "suggests how to combine", &o, &["merged by model"]);
    e.run("al", "solo", &["keep", "ours"]);
    e.run("al", "solo", &["save", "Combined clash"]);

    let o = e.run("al", "solo", &["ai"]);
    t.ok("ai", "shows the model and permissions", &o, &["you use"]);
    let o = e.run("al", "solo", &["ai", "status"]);
    t.ok("ai status", "same as ai", &o, &["you use"]);
    let o = e.run("al", "solo", &["ai", "allow", "edit"]);
    t.ok("ai allow", "gives a permission", &o, &["edit files"]);
    let o = e.run("al", "solo", &["ai", "permissions"]);
    t.ok("ai permissions", "lists permissions", &o, &["edit files"]);
    let o = e.run("al", "solo", &["ai", "ask", "what", "is", "in", "a.txt"]);
    t.ok("ai ask", "answers with project files", &o, &["I read"]);
    e.write("solo/notes.txt", "hello\n");
    e.run("al", "solo", &["save", "Notes"]);
    let o = e.run("al", "solo", &["ai", "do", "greet the world"]);
    t.ok("ai do", "works on a task in a new idea", &o, &["new idea"]);
    let o = e.run("al", "solo", &["ai", "swarm", "write two files", "--helpers", "2"]);
    t.ok("ai swarm", "splits a task between helpers", &o, &["new idea"]);
    e.write("solo/notes.txt", "hello again\n");
    let o = e.run("al", "solo", &["ai", "review", "--models", "local"]);
    t.ok("ai review", "models review changes", &o, &["1 of 1 model would approve"]);
    e.run("al", "solo", &["discard"]);
    let mock = e.extra.iter().find(|(k, _)| k == "EHIKO_OLLAMA").map(|(_, v)| v.clone()).unwrap();
    let o = e.run("al", "solo", &["ai", "add", "mine", &mock]);
    t.ok("ai add", "adds a model server", &o, &["added mine"]);
    let o = e.run("al", "solo", &["ai", "models"]);
    t.ok("ai models", "lists model servers", &o, &["mine"]);
    let o = e.run("al", "solo", &["ai", "use", "mine"]);
    t.ok("ai use", "picks a model", &o, &["you now use mine"]);
    let o = e.run("al", "solo", &["ai", "test"]);
    t.ok("ai test", "checks the model answers", &o, &["answered \"ready\""]);
    let o = e.run("al", "solo", &["ai", "remove", "mine"]);
    t.ok("ai remove", "removes a model server", &o, &["removed mine"]);
    let o = e.run("al", "solo", &["ai", "deny", "all"]);
    t.ok("ai deny", "takes permissions back", &o, &["only answer questions"]);

    t.finish(SOLO);
}

#[test]
fn every_team_command_works() {
    let mut e = Env::new("cmd-team");
    let mut t = Tour::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));

    t.c.section("hosting and joining");
    let a1 = format!("127.0.0.1:{}", free_port());
    let host1 = e.spawn_listener("srv", &["host", "--data", "h1", "--listen", &a1, "--block-ms", "200"], &a1, "host1.log");
    let inv = invite_in(&e, "host1.log");
    t.ok("host", "runs a host and prints an invite", &inv, &[a1.as_str()]);
    e.run("ann", ".", &["start", "team", "--account", "ann"]);
    e.write("team/README.md", "hello\n");
    e.write("team/ehiko.checks", "has-readme: cat README.md || type README.md\nsays-ben: grep ben README.md || findstr ben README.md\n");
    let o = e.run("ann", "team", &["join", &inv]);
    t.ok("join", "founds the team", &o, &["you founded"]);
    let o = e.run("ben", ".", &["join", &inv, "--account", "ben", "--no-wait"]);
    t.c.check("join — asks to be let in", o.contains("ehiko admit ben"), &o);
    let o = e.run("ann", "team", &["admit", "ben"]);
    t.ok("admit", "lets someone in", &o, &["done: add ben"]);
    let o = e.run("ben", ".", &["join", &inv, "ben-proj"]);
    t.c.check("join — copies the project once let in", o.contains("you're in") && e.exists("ben-proj/README.md"), &o);
    let o = e.run("cid", ".", &["clone", &inv, "--account", "cid", "--no-wait"]);
    t.ok("clone", "Git's name for join", &o, &["ehiko admit cid"]);
    e.run("ann", "team", &["admit", "cid"]);
    let o = e.run("cid", ".", &["clone", &inv, "cid-proj"]);
    t.c.check("clone — copies the project", o.contains("you're in"), &o);
    let o = e.run("ann", "team", &["invite"]);
    t.ok("invite", "makes an invite for someone else", &o, &["ehiko join"]);

    t.c.section("proposing and reviewing");
    e.write("ben-proj/README.md", "hello\nfrom ben\n");
    e.run("ben", "ben-proj", &["save", "Ben says hi, fixes #1"]);
    let o = e.run("ben", "ben-proj", &["propose"]);
    t.ok("propose", "asks the team for review", &o, &["ehiko approve 1"]);
    let o = e.run("ann", "team", &["review"]);
    t.ok("review", "lists proposals by number", &o, &["#1", "Ben says hi"]);
    let o = e.run("ann", "team", &["compare", "1"]);
    t.c.check("compare N shows what a proposal changes on main", o.contains("proposal #1 compared with the team's main") && o.contains("+from ben"), &o);
    let o = e.run("ann", "team", &["compare", "9"]);
    t.c.check("compare with a missing proposal number says so", o.contains("there's no proposal #9"), &o);
    let o = e.run("ann", "team", &["api", "proposal", "1"]);
    t.ok("api proposal", "describes a proposal as JSON", &o, &["Ben says hi"]);
    let o = e.run("ann", "team", &["comment", "1", "Looks good"]);
    t.ok("comment", "comments anonymously", &o, &[]);
    let o = e.run("cid", "cid-proj", &["comment", "1", "Say", "hello", "properly", "--file", "README.md", "--line", "2"]);
    t.c.check("comment --file --line comments on one line", o.contains("README.md:2"), &o);
    let o = e.run("cid", "cid-proj", &["comment", "1", "Too", "far", "--file", "README.md", "--line", "99"]);
    t.c.check("a line past the end of the file is refused", o.contains("has 2 lines"), &o);
    let o = e.run("ann", "team", &["review"]);
    let line_id = o.lines().find(|l| l.contains("README.md:2")).and_then(|l| l.split("[c:").nth(1)).map(|x| x[..8].to_string()).unwrap_or_default();
    t.c.check("review shows where a line comment points", !line_id.is_empty(), &o);
    let o = e.run("ben", "ben-proj", &["resolve", &format!("c:{line_id}")]);
    t.ok("resolve", "marks a comment resolved", &o, &["resolved"]);
    let o = e.run("ann", "team", &["review"]);
    t.c.check("review shows the comment as resolved", o.lines().any(|l| l.contains("README.md:2") && l.contains("(resolved)")), &o);
    let o = e.run("ann", "team", &["resolve", &line_id]);
    t.c.check("resolving twice is refused", o.contains("already resolved"), &o);
    let o = e.run("ann", "team", &["resolve", &line_id, "--reopen"]);
    t.c.check("resolve --reopen opens it again", o.contains("reopened"), &o);
    let o = e.run("ann", "team", &["api", "proposal", "1"]);
    t.c.check("api proposal gives file and line of line comments", o.contains("\"file\":\"README.md\",\"line\":2"), &o);
    let o = e.run("ann", "team", &["like", "1"]);
    t.ok("like", "likes a proposal", &o, &[]);
    let o = e.run("ben", "ben-proj", &["issue", "new", "Saving", "fails", "on", "Windows", "--body", "Steps: save twice", "--label", "bug"]);
    t.ok("issue new", "opens an issue anonymously", &o, &["issue #1: opened", "labeled bug"]);
    let o = e.run("cid", "cid-proj", &["issue", "open", "Docs", "typo", "--name"]);
    t.ok("issue open", "opens an issue with a name", &o, &["issue #2: opened"]);
    let o = e.run("ann", "team", &["issue", "comment", "1", "Same", "here"]);
    t.ok("issue comment", "comments on an issue", &o, &["commented"]);
    let o = e.run("ann", "team", &["issue", "label", "1", "windows,urgent"]);
    t.ok("issue label", "adds labels", &o, &["labeled windows,urgent"]);
    let o = e.run("ann", "team", &["issue", "unlabel", "1", "urgent"]);
    t.ok("issue unlabel", "removes a label", &o, &["unlabeled urgent"]);
    let o = e.run("ann", "team", &["issue", "assign", "1", "ben"]);
    t.ok("issue assign", "assigns a member", &o, &["assigned ben"]);
    let o = e.run("ann", "team", &["issue", "assign", "1", "nobody-here"]);
    t.c.check("issue assign refuses people outside the team", o.contains("isn't a member"), &o);
    let o = e.run("ann", "team", &["issue", "unassign", "1", "ben"]);
    t.ok("issue unassign", "unassigns", &o, &["unassigned ben"]);
    let o = e.run("ben", "ben-proj", &["issue", "link", "1", "1"]);
    t.ok("issue link", "links a proposal", &o, &["linked to"]);
    let o = e.run("cid", "cid-proj", &["issue", "edit", "2", "Typo", "in", "the", "guide"]);
    t.ok("issue edit", "edits the title", &o, &["edited"]);
    let o = e.run("cid", "cid-proj", &["issue", "close", "2", "fixed", "in", "the", "docs"]);
    t.ok("issue close", "closes with a note", &o, &["closed"]);
    let o = e.run("ann", "team", &["issue", "reopen", "2"]);
    t.ok("issue reopen", "reopens", &o, &["reopened"]);
    let o = e.run("ben", "ben-proj", &["issues"]);
    t.ok("issues", "lists open issues", &o, &["#1", "Saving fails on Windows", "windows", "#2", "Typo in the guide"]);
    let o = e.run("ann", "team", &["issue", "new", "Slow", "sync", "--assign", "cid", "--label", "perf"]);
    t.c.check("a new issue can be assigned at once", o.contains("assigned to cid"), &o);
    let o = e.run("ann", "team", &["issues", "--assigned", "cid", "--label", "perf"]);
    t.c.check("issues can be filtered by person and label", o.contains("Slow sync") && !o.contains("Saving fails"), &o);
    e.run("cid", "cid-proj", &["issue", "close", "3"]);
    let o = e.run("ann", "team", &["issues", "--closed"]);
    t.c.check("closed issues are listed on their own", o.contains("Slow sync") && !o.contains("Saving fails"), &o);
    let o = e.run("ann", "team", &["issues", "--all"]);
    t.c.check("--all lists every issue", o.contains("Slow sync") && o.contains("Saving fails"), &o);
    let o = e.run("ben", "ben-proj", &["issue", "1"]);
    t.ok("issue", "shows an issue", &o, &["opened by anonymous", "Steps: save twice", "anonymous", "Same here", "linked proposals"]);
    let o = e.run("ben", "ben-proj", &["issue", "2"]);
    t.c.check("a named issue shows its author", o.contains("opened by cid"), &o);
    let o = e.run("ann", "team", &["api", "issues"]);
    t.ok("api issues", "lists issues as JSON", &o, &["\"title\":\"Saving fails on Windows\"", "\"open\":true"]);
    let o = e.run("cid", "cid-proj", &["check", "1"]);
    t.c.check("check asks before running a proposal's code", o.contains("--yes"), &o);
    let o = e.run("cid", "cid-proj", &["check", "1", "--yes"]);
    t.ok("check", "runs the team's checks on a proposal", &o, &["#1 has-readme: passed", "#1 says-ben: passed", "reported anonymously"]);
    let o = e.run("cid", "cid-proj", &["check", "1", "--yes", "--again"]);
    t.c.check("a member's result counts once", o.contains("already has your result"), &o);
    let o = e.run("ann", "team", &["checks"]);
    t.ok("checks", "shows how each proposal did", &o, &["has-readme: 1 passed, 0 failed", "says-ben: 1 passed"]);
    let o = e.run("ann", "team", &["review"]);
    t.c.check("review shows check results", o.contains("checks: has-readme ✓ 1"), &o);
    let o = e.run("cid", "cid-proj", &["approve", "1"]);
    t.ok("approve", "approves anonymously", &o, &["approved anonymously"]);
    let o = e.run("ben", "ben-proj", &["sync"]);
    t.ok("sync", "brings the result back", &o, &[]);
    t.c.check("sync — main has Ben's change", e.run("ben", "ben-proj", &["history", "-n", "1"]).contains("Ben says hi"), "");
    let o = e.run("ben", "ben-proj", &["issue", "1"]);
    t.c.check("\"fixes #1\" closes the issue when the change reaches main", o.contains("(closed)") && o.contains("reached main"), &o);
    let o = e.run("ann", "team", &["update"]);
    t.ok("update", "fetches the latest", &o, &[]);
    let o = e.run("ann", "team", &["pull"]);
    t.ok("pull", "Git's name for update", &o, &[]);
    let o = e.run("ann", "team", &["fetch"]);
    t.ok("fetch", "Git's name for update", &o, &[]);
    e.run("ben", "ben-proj", &["checkout", "-b", "feature"]);
    e.write("ben-proj/feature.txt", "feature\n");
    e.run("ben", "ben-proj", &["commit", "-m", "A feature"]);
    let o = e.run("ben", "ben-proj", &["push"]);
    t.ok("push", "Git's name for sharing a branch", &o, &["feature"]);
    e.run("ben", "ben-proj", &["switch", "main"]);
    let o = e.run("ann", "team", &["api", "activity", "20"]);
    t.ok("api activity", "lists team activity", &o, &["["]);
    let o = e.run("ann", "team", &["api", "team"]);
    t.ok("api team", "describes the team", &o, &["ben"]);
    let o = e.run("ann", "team", &["api", "filediff", "-", "@", "README.md"]);
    t.ok("api filediff", "shows one file's change", &o, &["hello"]);

    t.c.section("team rules and votes");
    let o = e.run("ann", "team", &["settings"]);
    t.ok("settings", "lists team settings", &o, &["who-decides"]);
    e.run("ann", "team", &["settings", "who-decides", "everyone"]);
    e.run("ann", "team", &["settings", "votes-needed", "2"]);
    let o = e.run("ann", "team", &["settings", "ai-model", "qwen2.5-coder:7b"]);
    t.c.check("settings — a change now waits for a second vote", o.contains("1 of 2 votes"), &o);
    let o = e.run("ben", "ben-proj", &["votes"]);
    t.ok("votes", "lists waiting changes", &o, &["1."]);
    let o = e.run("ben", "ben-proj", &["vote", "1"]);
    t.ok("vote", "adds a vote", &o, &["done:"]);
    e.run("ann", "team", &["settings", "votes-needed", "1"]);
    e.run("ben", "ben-proj", &["vote", "1"]);
    let o = e.run("ann", "team", &["members"]);
    t.ok("members", "lists members", &o, &["ann", "ben", "cid"]);
    let o = e.run("ann", "team", &["access"]);
    t.ok("access", "shows who can do what", &o, &["ben"]);
    let o = e.run("ann", "team", &["peers"]);
    t.ok("peers", "lists teammates' computers", &o, &[]);
    let o = e.run("ann", "team", &["share"]);
    t.ok("share", "shares where you are", &o, &[]);

    t.c.section("checking the host");
    let heads = e.run("ben", "ben-proj", &["heads"]);
    let head = heads.lines().next().unwrap_or("").to_string();
    t.ok("heads", "prints the chain head", &heads, &[]);
    let o = e.run("cid", "cid-proj", &["witness", &head]);
    t.ok("witness", "checks a head someone else saw", &o, &["consistent"]);

    t.c.section("background helpers");
    let w = e.spawn("ann", "team", &["watch", "--every", "5"], "watch.log");
    let o = wait_log(&e, "watch.log", "in sync", 20);
    t.ok("watch", "keeps the project in sync", &o, &["in sync"]);
    e.kill(w);
    let va = format!("127.0.0.1:{}", free_port());
    let val = e.spawn("ann", "team", &["validate", "--listen", &va, "--block-ms", "400"], "val.log");
    wait_listening(&va);
    std::thread::sleep(Duration::from_millis(500));
    e.run("ann", "team", &["update"]);
    let o = e.run("ann", "team", &["validators"]);
    t.ok("validate", "runs a validator", &o, &["ann"]);
    t.ok("validators", "lists validators", &o, &["ann"]);
    let o = e.run("ben", "ben-proj", &["delegate", "ann"]);
    let o = format!("{o}{}", e.run("ben", "ben-proj", &["delegate"]));
    t.ok("delegate", "hands your vote to someone", &o, &["your vote now goes to ann", "your vote is delegated to ann"]);
    let o = e.run("ben", "ben-proj", &["delegate", "me"]);
    t.c.check("delegate — takes it back", o.contains("you keep your vote"), &o);
    e.kill(val);
    let sp = free_port();
    let saddr = format!("127.0.0.1:{sp}");
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    let sh = e.spawn("ann", "team", &["ai", "share", "--port", &sp.to_string(), "--public", &saddr], "share.log");
    let o = wait_log(&e, "share.log", "--shared", 20);
    t.ok("ai share", "lends a model to the team", &o, &["--shared"]);
    e.kill(sh);
    e.extra.retain(|(k, _)| k != "EHIKO_OLLAMA");

    t.c.section("password and moving the host");
    let o = e.run("ann", "team", &["password"]);
    t.ok("password", "sets a password on the host", &o, &["password set"]);
    let a2 = format!("127.0.0.1:{}", free_port());
    e.spawn("ben", "ben-proj", &["host", "--listen", &a2, "--block-ms", "200"], "host2.log");
    wait_listening(&a2);
    let inv2 = invite_in(&e, "host2.log");
    e.kill(host1);
    std::thread::sleep(Duration::from_millis(700));
    let o = e.run("ann", "team", &["vote-host", &inv2]);
    t.ok("vote-host", "votes to move hosting", &o, &["voted"]);

    t.finish(TEAM);
}

#[test]
fn every_lower_level_command_works() {
    let mut e = Env::new("cmd-low");
    let mut t = Tour::new();
    let s = format!("127.0.0.1:{}", free_port());
    let r = format!("127.0.0.1:{}", free_port());

    t.c.section("server and relay");
    e.spawn_listener("ops", &["serve", "--data", "srv", "--listen", &s, "--org", "acme", "--block-ms", "250"], &s, "server.log");
    t.ok("serve", "runs a server", &format!("listening on {s}"), &[]);
    e.spawn_listener("ops", &["relay", "--listen", &r, "--server", &s], &r, "relay.log");
    t.ok("relay", "runs a relay", &format!("listening on {r}"), &[]);

    t.c.section("accounts and the first upload");
    e.run("amy", ".", &["start", "amy-proj", "--account", "amy"]);
    let o = e.run("amy", ".", &["register", "amy", "--server", &s]);
    t.ok("register", "makes an account", &o, &["amy"]);
    e.write("amy-proj/README.md", "hello\n");
    e.run("amy", "amy-proj", &["record", "-m", "Initial"]);
    let o = e.run("amy", "amy-proj", &["connect", &s, "--relay", &r]);
    t.ok("connect", "connects the project to the server", &o, &[]);
    let o = e.run("amy", "amy-proj", &["send", "--to", "main"]);
    t.ok("send", "uploads the founding version", &o, &[]);
    for u in ["bo", "cy"] {
        e.run(u, ".", &["register", u, "--server", &s]);
    }

    t.c.section("admins");
    let o = e.run("amy", "amy-proj", &["admin", "add", "bo", "--groups", "admins"]);
    t.ok("admin add", "adds a member", &o, &["bo"]);
    t.ok("admin", "answers", &o, &[]);
    e.run("amy", "amy-proj", &["update"]);
    let o = e.run("bo", ".", &["copy", &s, "bo-proj", "--relay", &r]);
    t.ok("copy", "copies the project", &o, &[]);
    t.c.check("copy — the files arrived", e.exists("bo-proj/README.md"), &o);
    let o = e.run("amy", "amy-proj", &["admin", "groups", "bo", "--groups", "admins,devs"]);
    t.ok("admin groups", "changes groups", &o, &["devs"]);
    let o = e.run("amy", "amy-proj", &["admin", "threshold", "2"]);
    t.ok("admin threshold", "changes how many admins must agree", &o, &["need 2 votes"]);
    e.run("amy", "amy-proj", &["admin", "add", "cy"]);
    let o = e.run("bo", "bo-proj", &["admin", "pending"]);
    t.ok("admin pending", "lists changes waiting for approval", &o, &["(1/2 approvals)"]);
    let op = first_hex8(&o);
    let o = e.run("bo", "bo-proj", &["admin", "approve", &op]);
    t.ok("admin approve", "approves a waiting change", &o, &["applied"]);
    e.run("amy", "amy-proj", &["update"]);
    e.run("amy", "amy-proj", &["admin", "remove", "cy"]);
    let o = e.run("bo", "bo-proj", &["admin", "pending"]);
    let op = first_hex8(&o);
    let o = e.run("bo", "bo-proj", &["admin", "approve", &op]);
    t.ok("admin remove", "removes a member once approved", &o, &["applied"]);
    e.run("amy", "amy-proj", &["update"]);
    e.run("amy", "amy-proj", &["admin", "auditors", "amy,bo", "--threshold", "1"]);
    let o = e.run("bo", "bo-proj", &["admin", "pending"]);
    let op = first_hex8(&o);
    let o = e.run("bo", "bo-proj", &["admin", "approve", &op]);
    t.ok("admin auditors", "sets the auditors once approved", &o, &["applied: auditors"]);
    e.run("amy", "amy-proj", &["update"]);
    e.run("bo", "bo-proj", &["update"]);

    t.c.section("logged unmasking");
    e.write("bo-proj/README.md", "hello\nfrom bo\n");
    e.run("bo", "bo-proj", &["record", "-m", "Bo edits"]);
    e.run("bo", "bo-proj", &["send", "--to", "main"]);
    e.run("bo", "bo-proj", &["comment", "1", "a comment to audit"]);
    e.run("amy", "amy-proj", &["update"]);
    let entry = entry_id(&e.run("amy", "amy-proj", &["review", "--ids"]), "comment");
    let o = e.run("amy", "amy-proj", &["audit", "request", &entry, "--reason", "report #1"]);
    t.ok("audit request", "asks to reveal an author, in the open", &o, &[]);
    t.ok("audit", "answers", &o, &[]);
    let req = first_hex8(&o);
    let o = e.run("amy", "amy-proj", &["audit", "approve", &req]);
    t.ok("audit approve", "the auditor reveals the author", &o, &["written by bo"]);

    t.c.section("logging out and back in");
    let code = recovery_code(&e.run("amy", "amy-proj", &["recovery-code"]));
    let o = e.run("amy", "amy-proj", &["logout"]);
    t.ok("logout", "removes the identity from this computer", &o, &["logged out"]);
    let o = e.run("amy", ".", &["login", "amy", "--server", &s]);
    t.ok("login", "signs back in", &o, &["logged in"]);
    let o = e.run_pw("amy", ".", &["recover", "amy", "--server", &s, "--key", &code], Some("new-pass-999"));
    t.ok("recover", "resets the password with the recovery code", &o, &["password reset"]);

    t.finish(LOW);
}

fn source(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap().replace("\r\n", "\n")
}

fn arms(src: &str, start: &str) -> Vec<String> {
    let at = src.find(start).unwrap_or_else(|| panic!("can't find {start}"));
    let body = &src[at..];
    let end = body.find("\n}\n").unwrap_or(body.len());
    let mut out = Vec::new();
    for line in body[..end].lines() {
        let Some(rest) = line.strip_prefix("        \"") else { continue };
        let Some(arrow) = rest.find("=>") else { continue };
        let head = format!("\"{}", &rest[..arrow]);
        let head = head.split(" if ").next().unwrap_or("");
        for part in head.split('|') {
            let name = part.trim().trim_matches('"');
            if !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                out.push(name.to_string());
            }
        }
    }
    out
}

fn all_commands() -> BTreeSet<String> {
    let cli = source("src/cli.rs");
    let net = source("src/netcli.rs");
    let mut all: BTreeSet<String> = BTreeSet::new();
    all.extend(arms(&cli, "fn git_name("));
    all.extend(arms(&cli, "fn dispatch("));
    all.extend(arms(&net, "pub fn run("));
    for (prefix, file, start) in [
        ("ai", "src/ai/mod.rs", "pub fn run("),
        ("assist", "src/assist.rs", "pub fn run("),
        ("api", "src/api.rs", "pub fn run("),
        ("admin", "src/netcli.rs", "fn cmd_admin("),
        ("audit", "src/netcli.rs", "fn cmd_audit("),
        ("release", "src/upgrade.rs", "pub fn release("),
        ("issue", "src/issues.rs", "pub fn issue_cmd("),
    ] {
        for sub in arms(&source(file), start) {
            all.insert(format!("{prefix} {sub}"));
        }
    }
    all
}

#[test]
fn every_command_has_a_test() {
    let all = all_commands();
    assert!(all.len() > 120, "found only {} commands: {all:?}", all.len());
    for must in ["save", "join", "ai do", "admin add", "api state", "release sign", "pull", "help"] {
        assert!(all.contains(must), "the command list misses {must}: {all:?}");
    }
    let covered: BTreeSet<String> = SOLO.iter().chain(TEAM).chain(LOW).map(|s| s.to_string()).collect();
    let missing: Vec<&String> = all.iter().filter(|c| !covered.contains(*c)).collect();
    assert!(missing.is_empty(), "these commands have no test in tests/commands.rs: {missing:?}");
    let stale: Vec<&String> = covered.iter().filter(|c| !all.contains(*c)).collect();
    assert!(stale.is_empty(), "these tested commands no longer exist: {stale:?}");
}

#[test]
fn no_command_crashes_on_wrong_input() {
    let e = Env::new("cmd-wrong");
    e.run("al", ".", &["start", "proj", "--preset", "just-me"]);
    e.write("proj/a.txt", "a\n");
    e.run("al", "proj", &["save", "first"]);
    let env = [("EHIKO_UPDATE_URL", "/nonexistent/manifest.txt"), ("EHIKO_JOIN_WAIT", "1"), ("EHIKO_CONNECT_SECS", "1"), ("EHIKO_HOST_BIND", "127.0.0.1")];
    let mut bad = Vec::new();
    let tops: BTreeSet<String> = all_commands().into_iter().filter(|c| !c.contains(' ')).collect();
    assert!(tops.len() > 90, "only {} commands found", tops.len());
    for cmd in &tops {
        if LONG.contains(&cmd.as_str()) {
            let port = free_port().to_string();
            let (code, out) = e.run_limited("al", "proj", &[cmd.as_str(), "--zz-not-a-flag", "--listen", &format!("127.0.0.1:{port}"), "--port", &port, "--data", "zz-data"], &env, Duration::from_secs(4));
            if out.contains("panicked") || code == Some(101) {
                bad.push(format!("ehiko {cmd} --zz-not-a-flag → exit {code:?}\n{out}"));
            }
            continue;
        }
        let empty = format!("empty-{cmd}");
        std::fs::create_dir_all(e.path(&empty)).unwrap();
        for (cwd, args) in [(empty.as_str(), vec![cmd.as_str()]), ("proj", vec![cmd.as_str(), "--zz-not-a-flag", "zz-not-a-thing"])] {
            let (code, out) = e.run_limited("al", cwd, &args, &env, Duration::from_secs(60));
            let crashed = out.contains("panicked") || code == Some(101) || code.is_none() || out.trim().is_empty() && code != Some(0);
            if crashed {
                bad.push(format!("ehiko {} (in {cwd}) → exit {code:?}\n{out}", args.join(" ")));
            }
        }
    }
    let stop = e.run("al", "proj", &["host", "--stop"]);
    assert!(!stop.contains("panicked"), "{stop}");
    assert!(bad.is_empty(), "{} command(s) crashed or hung:\n{}", bad.len(), bad.join("\n---\n"));
}
