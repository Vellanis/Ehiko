mod common;
use common::*;
use std::time::{Duration, Instant};

#[test]
fn team_end_to_end() {
    let mut e = Env::new("e2e");
    let mut c = Checks::new();
    let s = format!("127.0.0.1:{}", free_port());
    let r = format!("127.0.0.1:{}", free_port());
    let srv = e.spawn_listener("ops", &["serve", "--data", "srv", "--listen", &s, "--org", "acme", "--block-ms", "250"], &s, "server.log");
    e.spawn_listener("ops", &["relay", "--listen", &r, "--server", &s], &r, "relay.log");

    c.section("founding");
    e.run("alice", ".", &["start", "alice-proj", "--account", "alice"]);
    let o = e.run("alice", ".", &["register", "alice", "--server", &s]);
    c.check("first account founds the org", o.contains("founded"), &o);
    e.write("alice-proj/README.md", "hello\n");
    e.write("alice-proj/src/payments/card.rs", "fn charge() {}\n");
    e.write("alice-proj/src/ui.rs", "fn ui() {}\n");
    e.write("alice-proj/ehiko.policy", "*                everyone  everyone  1\nsrc/payments/**  payments  payments  2\nehiko.policy     admins    admins    1\n");
    e.run("alice", "alice-proj", &["record", "-m", "Initial import"]);
    let o = e.run("alice", "alice-proj", &["connect", &s, "--relay", &r]);
    c.check("founder joins auditor setup automatically", o.contains("auditor key setup"), &o);
    let o = e.run("alice", "alice-proj", &["send", "--to", "main"]);
    c.check("founding import lands on main", o.contains("founding import"), &o);

    c.section("joining");
    e.run("bob", ".", &["register", "bob", "--server", &s]);
    let carol_reg = e.run("carol", ".", &["register", "carol", "--server", &s]);
    e.run("dave", ".", &["register", "dave", "--server", &s]);
    let o = e.run("alice", "alice-proj", &["members"]);
    c.check("registrations wait for admins", o.lines().any(|l| l.contains("bob") && l.contains("waiting")), &o);
    e.run("alice", "alice-proj", &["admin", "add", "bob", "--groups", "payments"]);
    e.run("alice", "alice-proj", &["admin", "add", "carol", "--groups", "payments"]);
    e.run("alice", "alice-proj", &["admin", "add", "dave"]);
    let o = e.run("alice", "alice-proj", &["members"]);
    let bob_line = o.lines().find(|l| l.trim_start().starts_with("bob")).unwrap_or("");
    let dave_line = o.lines().find(|l| l.trim_start().starts_with("dave")).unwrap_or("");
    c.check("members added with groups", bob_line.contains("payments") && dave_line.contains("everyone") && !dave_line.contains("payments"), &o);
    let o = e.run("alice", "alice-proj", &["update"]);
    let o2 = e.run("alice", "alice-proj", &["update"]);
    c.check("admin shares keys with new members", o.contains("shared team keys") || o2.contains("up to date"), &format!("{o}{o2}"));
    for u in ["bob", "carol", "dave"] {
        e.run(u, ".", &["copy", &s, &format!("{u}-proj"), "--relay", &r]);
    }
    c.check("members copy the project and see main", e.exists("bob-proj/src/payments/card.rs") && e.exists("dave-proj/README.md"), "");

    c.section("proposal, self-approval blocked, anonymous approval");
    e.write("bob-proj/README.md", "hello\nworld\n");
    e.run("bob", "bob-proj", &["record", "-m", "Say world"]);
    let o = e.run("bob", "bob-proj", &["send", "--to", "main"]);
    c.check("proposal needs 1 approval from everyone", o.contains("needs 1 approval from everyone"), &o);
    let o = e.run("bob", "bob-proj", &["approve", "@"]);
    c.check("author can't approve own change", o.contains("approvals must come from someone else"), &o);
    let prop = indented_id(&e.run("dave", "dave-proj", &["review"]), 12);
    let o = e.run("dave", "dave-proj", &["approve", &prop]);
    c.check("anonymous approval advances main", o.contains("main →"), &o);
    let o = e.run("dave", "dave-proj", &["approve", &prop]);
    c.check("approving a merged proposal refused", o.contains("open proposal"), &o);
    e.run("alice", "alice-proj", &["update"]);
    c.check("others catch up automatically", e.read("alice-proj/README.md").contains("world"), "");

    c.section("path policy");
    e.write("dave-proj/src/payments/card.rs", "fn charge() { /* dave */ }\n");
    e.run("dave", "dave-proj", &["record", "-m", "Dave touches payments"]);
    let o = e.run("dave", "dave-proj", &["send", "--to", "main"]);
    c.check("non-payments member can't propose payments changes", o.contains("not in the required group"), &o);
    e.run("dave", "dave-proj", &["undo"]);
    e.run("dave", "dave-proj", &["discard"]);
    e.run("bob", "bob-proj", &["update"]);
    e.write("bob-proj/src/payments/card.rs", "fn charge() { /* v2 */ }\n");
    e.run("bob", "bob-proj", &["record", "-m", "Payments v2"]);
    let o = e.run("bob", "bob-proj", &["send", "--to", "main"]);
    c.check("payments change needs 2 payments approvals", o.contains("needs 2 approvals from payments"), &o);
    let p2 = indented_id(&e.run("carol", "carol-proj", &["review"]), 12);
    let o = e.run("carol", "carol-proj", &["approve", &p2]);
    c.check("one payments approval is not enough", !o.contains("main →"), &o);
    let o = e.run("carol", "carol-proj", &["approve", &p2]);
    c.check("double approval refused", o.contains("already approved"), &o);
    let o = e.run("dave", "dave-proj", &["approve", &p2]);
    c.check("approval from outside the group refused", o.contains("not in any group"), &o);
    e.run("alice", "alice-proj", &["admin", "groups", "alice", "--groups", "admins,payments"]);
    let o = e.run("alice", "alice-proj", &["review"]);
    c.check("epoch change doesn't lose earlier approvals", o.contains("needs 2 approvals from payments — has 1"), &o);
    let o = e.run("alice", "alice-proj", &["approve", &p2]);
    c.check("second payments approval advances main", o.contains("main →"), &o);

    c.section("comments, pseudonyms, likes");
    e.run("carol", "carol-proj", &["comment", &p2, "Looks right to me"]);
    e.run("dave", "dave-proj", &["comment", &p2, "Should this have a test?"]);
    e.run("carol", "carol-proj", &["comment", &p2, "Agreed, adding one"]);
    let o = e.run("alice", "alice-proj", &["review"]);
    c.check("same person keeps one pseudonym in a thread", count(&o, "anon #1") == 2 && count(&o, "anon #2") == 1, &o);
    let c1 = comment_ids(&o).first().cloned().unwrap_or_default();
    e.run("bob", "bob-proj", &["like", &c1]);
    let o = e.run("bob", "bob-proj", &["like", &c1]);
    c.check("one like per member", o.contains("liked") || o.contains("duplicate"), &o);
    let o = e.run("alice", "alice-proj", &["review"]);
    c.check("like counted once", o.contains("(1 like)"), &o);

    c.section("logged unmasking (one auditor)");
    let entry = entry_id(&e.run("alice", "alice-proj", &["review", "--ids"]), "comment");
    let o = e.run("alice", "alice-proj", &["audit", "request", &entry, "--reason", "harassment report #12"]);
    let req = first_hex8(&o);
    let o = e.run("alice", "alice-proj", &["audit", "approve", &req]);
    c.check("auditor quorum reveals the author", o.contains("written by carol"), &o);
    let o = e.run("dave", "dave-proj", &["review"]);
    c.check("every member sees the unmask in the log", o.contains("RESULT: written by carol") && o.contains("harassment report"), &o);

    c.section("removal cuts off reading"); 
    let o = e.run("alice", "alice-proj", &["admin", "remove", "dave"]);
    c.check("removing a member is applied", o.contains("dave"), &o);
    e.run("carol", "carol-proj", &["comment", &p2, "secret after dave left"]);
    let o = e.run("dave", "dave-proj", &["review"]);
    c.check("removed member can't read new activity", !o.contains("secret after dave left"), &o);
    let o = e.run("bob", "bob-proj", &["review"]);
    c.check("remaining members can", o.contains("secret after dave left"), &o);
    let o = e.run("carol", "carol-proj", &["changes"]);
    c.check("removal doesn't make unchanged files look changed", o.contains("no changes"), &o);

    c.section("fork detection");
    let head = e.run("bob", "bob-proj", &["heads"]).lines().next().unwrap_or("").to_string();
    let o = e.run("carol", "carol-proj", &["witness", &head]);
    c.check("consistent heads verify", o.contains("consistent"), &o);
    let mut parts: Vec<String> = head.split_whitespace().map(|x| x.to_string()).collect();
    if parts.len() == 4 {
        let first = parts[2].remove(0);
        parts[2].insert(0, if first == '0' { '1' } else { '0' });
    }
    let o = e.run("carol", "carol-proj", &["witness", &parts.join(" ")]);
    c.check("forged head rejected", o.contains("signed by this server"), &o);

    c.section("password login, wrong password, rate limit");
    let _ = std::fs::remove_file(e.path("bob-home/identity"));
    let o = e.run_pw("bob", ".", &["login", "bob", "--server", &s], Some("wrong-pass-1"));
    c.check("wrong password fails", o.contains("wrong password"), &o);
    let o = e.run("bob", ".", &["login", "bob", "--server", &s]);
    c.check("right password unlocks identity", o.contains("logged in"), &o);
    let mut o = String::new();
    for i in 0..6 {
        o = e.run_pw("bob", ".", &["login", "bob", "--server", &s], Some(&format!("x-{i}-guess")));
    }
    c.check("guessing is rate-limited by the server", o.contains("too many"), &o);
    e.run("bob", ".", &["help"]);

    c.section("large saves travel whole and compressed");
    let big: String = (0..2500).map(|i| format!("line {i} {:016x}\n", (i as u64).wrapping_mul(0x9e3779b97f4a7c15))).collect();
    e.write("bob-proj/big.txt", &big);
    let o = e.run("bob", "bob-proj", &["record", "-m", "Big file"]);
    c.check("the large file is recorded", o.to_lowercase().contains("big file") || o.contains("recorded"), &o);
    let before = dir_size(&e.path("srv/blocks"));
    let o = e.run("bob", "bob-proj", &["send", "--to", "big"]);
    c.check("a large save goes out in one message", o.contains("added to block"), &o);
    let grew = dir_size(&e.path("srv/blocks")) - before;
    c.check("the host stores it compressed", grew < big.len() as u64 * 7 / 10, &format!("{grew} bytes for {} bytes of text", big.len()));
    e.run("carol", "carol-proj", &["update"]);
    let o = e.run("carol", "carol-proj", &["show", "server/big", "big.txt"]);
    c.check("teammates get the large save", o.trim_end() == big.trim_end(), &o[..o.len().min(300)]);

    c.section("local model helper (mock Ollama on loopback)");
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    e.write("carol-proj/README.md", "hello\nworld\ngreetings\n");
    let o = e.run("carol", "carol-proj", &["assist", "title"]);
    c.check("model drafts a title from the diff", o.contains("Add greeting line"), &o);
    let o = e.run("carol", "carol-proj", &["record", "--draft"]);
    c.check("record --draft needs --yes to record", o.contains("re-run with --yes") && !o.contains("recorded"), &o);
    let o = e.run("carol", "carol-proj", &["record", "--draft", "--yes"]);
    c.check("record --draft --yes records the draft", o.contains("recorded") && o.contains("Add greeting line"), &o);
    e.write("conflict.txt", "LINE ONE\n<<<<<<< main\nline two A\n||||||| base\nline two\n=======\nline two B\n>>>>>>> other\nline three\n");
    let conflict = e.path("conflict.txt").to_string_lossy().to_string();
    e.run("carol", "carol-proj", &["assist", "resolve", &conflict, "--write"]);
    let f = e.read("conflict.txt");
    c.check("model resolves conflict markers only on request", f.contains("merged by model") && !f.contains("<<<<<<<"), &f);
    let o = e.run("carol", "carol-proj", &["comment", &p2, "lol this is totally fine imo!!!", "--paraphrase"]);
    c.check("paraphrase is shown, not posted, without --yes", o.contains("re-run with --yes"), &o);
    let o = e.run_env("carol", "carol-proj", &["assist", "paraphrase", "hi"], &[("EHIKO_OLLAMA", "8.8.8.8:11434")]);
    c.check("plaintext never sent to a remote model", o.contains("another computer") && o.contains("--remote"), &o);
    let port = free_port();
    let share_addr = format!("127.0.0.1:{port}");
    let sh = e.spawn("carol", "carol-proj", &["ai", "share", "--port", &port.to_string(), "--public", &share_addr], "share.log");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) && !e.read("share.log").contains("--shared") && !e.exited(sh) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let log = e.read("share.log");
    let code = log.split_whitespace().find(|w| w.starts_with(&share_addr)).unwrap_or("").to_string();
    c.check("a member shares a model with a code", code.len() > share_addr.len() + 60, &log);
    e.extra.clear();
    let o = e.run("bob", "bob-proj", &["ai", "add", "carols", &code, "--shared"]);
    c.check("a teammate adds the shared model", o.contains("added carols"), &o);
    let o = e.run("bob", "bob-proj", &["ai", "test", "carols"]);
    c.check("the shared model answers a teammate over the network", o.contains("answered \"ready\""), &o);
    let o = e.run("ops", ".", &["ai", "test", "carols"]);
    c.check("outside the team's project it can't be used", !o.contains("answered"), &o);

    c.section("branches other than main, replies, liking proposals");
    e.run("carol", "carol-proj", &["update"]);
    e.run("carol", "carol-proj", &["branch", "idea"]);
    e.run("carol", "carol-proj", &["switch", "idea"]);
    e.write("carol-proj/idea.txt", "idea\n");
    e.run("carol", "carol-proj", &["record", "-m", "An idea"]);
    let o = e.run("carol", "carol-proj", &["send"]);
    c.check("send uploads a non-main branch", o.contains("to server/idea"), &o);
    e.run("bob", "bob-proj", &["update"]);
    let o = e.run("bob", "bob-proj", &["history", "-n", "1", "server/idea"]);
    c.check("server/<branch> references resolve", o.contains("An idea") && o.contains("server/idea"), &o);
    e.run("carol", "carol-proj", &["switch", "main"]);
    e.write("carol-proj/doc.md", "doc\n");
    e.run("carol", "carol-proj", &["record", "-m", "Docs"]);
    let o = e.run("carol", "carol-proj", &["send", "--to", "main"]);
    c.check("second proposal sent", o.contains("proposed"), &o);
    let p3 = indented_id(&e.run("bob", "bob-proj", &["review"]), 12);
    e.run("bob", "bob-proj", &["comment", &p3, "Needs a test?"]);
    let o = e.run("bob", "bob-proj", &["review"]);
    let first_on_p3 = comment_ids(&o).last().cloned().unwrap_or_default();
    let o = e.run("carol", "carol-proj", &["comment", &first_on_p3, "Adding one now"]);
    c.check("replying to a comment", o.contains("commented anonymously"), &o);
    let o = e.run("bob", "bob-proj", &["review"]);
    let docs_thread = o.split("change ").filter(|t| t.contains("Needs a test?")).last().unwrap_or("");
    c.check("reply lands in the same thread", docs_thread.contains("Adding one now"), &o);
    e.run("bob", "bob-proj", &["like", &p3]);
    let o = e.run("alice", "alice-proj", &["review"]);
    let docs_block: String = o.lines().skip_while(|l| !l.contains("\"Docs\"")).take(4).collect::<Vec<_>>().join("\n");
    c.check("liking a proposal", docs_block.contains("1 like"), &o);

    c.section("several admins and a two-auditor quorum");
    e.run("alice", "alice-proj", &["admin", "groups", "bob", "--groups", "admins,payments"]);
    let o = e.run("alice", "alice-proj", &["admin", "threshold", "2"]);
    c.check("admin threshold applies", o.contains("need 2 votes"), &o);
    e.run("alice", "alice-proj", &["admin", "auditors", "alice,bob", "--threshold", "2"]);
    let o = e.run("bob", "bob-proj", &["admin", "pending"]);
    c.check("admin changes wait for more approvals", o.contains("(1/2 approvals)"), &o);
    let op = first_hex8(&o);
    let o = e.run("bob", "bob-proj", &["admin", "approve", &op]);
    c.check("second admin approval applies the change", o.contains("applied: auditors alice, bob"), &o);
    e.run("alice", "alice-proj", &["update"]);
    e.run("bob", "bob-proj", &["update"]);
    let o = e.run("alice", "alice-proj", &["members"]);
    c.check("new auditor key set up without a dealer", o.contains("auditors (round 2): alice, bob — any 2"), &o);
    e.run("carol", "carol-proj", &["comment", &p3, "two auditors needed for me"]);
    let entry = entry_id(&e.run("alice", "alice-proj", &["review", "--ids"]), "comment");
    let o = e.run("alice", "alice-proj", &["audit", "request", &entry, "--reason", "report #13"]);
    let req = first_hex8(&o);
    let o = e.run("alice", "alice-proj", &["audit", "approve", &req]);
    c.check("one of two auditors can't unmask alone", o.contains("more must approve"), &o);
    let o = e.run("bob", "bob-proj", &["audit", "approve", &req]);
    c.check("two auditors together can", o.contains("written by carol"), &o);

    c.section("logout and recovery");
    c.check("recovery code kept out of captured output", carol_reg.contains("ehiko recovery-code") && recovery_code(&carol_reg).is_empty(), &carol_reg);
    let shown = e.run("carol", "carol-proj", &["recovery-code"]);
    let code = recovery_code(&shown);
    c.check("recovery-code shows it on request", code.split(' ').count() == 26 && shown.contains("Anyone who has them"), &shown);
    let o = e.run("carol", "carol-proj", &["logout"]);
    c.check("logout removes the identity", o.contains("logged out") && !e.exists("carol-home/identity"), &o);
    let o = e.run("carol", "carol-proj", &["changes"]);
    c.check("commands need a login afterwards", o.contains("no Ehiko identity"), &o);
    let o = e.run_pw("carol", ".", &["recover", "carol", "--server", &s, "--key", &code], Some("new-pass-999"));
    c.check("recovery code resets the password", o.contains("password reset"), &o);
    e.run("carol", "carol-proj", &["logout"]);
    let o = e.run("carol", ".", &["login", "carol", "--server", &s]);
    c.check("old password no longer works", o.contains("wrong password"), &o);
    let o = e.run_pw("carol", ".", &["login", "carol", "--server", &s], Some("new-pass-999"));
    c.check("new password works", o.contains("logged in"), &o);
    let o = e.run("carol", "carol-proj", &["changes"]);
    c.check("project opens again after login", o.contains("on main"), &o);
    let sentence = "erin keeps her own long recovery sentence";
    let o = e.run("erin", ".", &["recover", "--key", sentence]);
    c.check("a recovery password makes an identity", o.contains("your identity is back"), &o);
    let o = e.run("erin", ".", &["register", "erin", "--server", &s]);
    c.check("that identity registers on the host", o.contains("erin"), &o);
    e.run("erin", ".", &["logout"]);
    let o = e.run_pw("erin", ".", &["recover", "erin", "--server", &s, "--key", sentence], Some("erin-new-pass-1"));
    c.check("a recovery password resets the host password", o.contains("password reset"), &o);
    let o = e.run_pw("erin", ".", &["login", "erin", "--server", &s], Some("erin-new-pass-1"));
    c.check("the new password works after a recovery password reset", o.contains("logged in"), &o);
    let o = e.run_pw("erin", ".", &["recover", "erin", "--server", &s, "--key", "a different sentence entirely"], Some("erin-new-pass-2"));
    c.check("someone else's recovery password is refused", !o.contains("password reset"), &o);

    c.section("checkpoints");
    let before = e.run("bob", "bob-proj", &["review"]);
    let o = e.run("bob", "bob-proj", &["update", "--rebuild"]);
    c.check("update --rebuild re-verifies everything", o.contains("rebuilding from the first block") && !o.contains("ehiko:"), &o);
    let after = e.run("bob", "bob-proj", &["review"]);
    c.check("rebuilt history matches the checkpointed one", before == after, &format!("{before}\n----\n{after}"));

    c.section("server restart keeps state");
    e.kill(srv);
    e.spawn_listener("ops", &["serve", "--data", "srv", "--listen", &s, "--org", "acme", "--block-ms", "250"], &s, "server2.log");
    let o = e.run("bob", "bob-proj", &["update"]);
    c.check("chain continues after restart", !o.contains("FORK") && !o.contains("ehiko:"), &o);
    let o = e.run("bob", "bob-proj", &["review"]);
    c.check("history intact after restart", o.contains("RESULT: written by carol"), &o);

    c.section("the assistant in a team");
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    e.run("carol", "carol-proj", &["update"]);
    let o = e.run("carol", "carol-proj", &["ai", "allow", "propose"]);
    c.check("a member lets the assistant propose", o.contains("propose its idea to the team"), &o);
    let o = e.run("carol", "carol-proj", &["ai", "do", "SCRIPT:newfile"]);
    c.check("the assistant's idea is proposed to the team anonymously", o.contains("new idea: ai/scripted-newfile") && o.contains("proposed it to the team"), &o);
    e.run("bob", "bob-proj", &["update"]);
    let listed = e.run("bob", "bob-proj", &["review"]);
    let n = listed.lines().find(|l| l.contains("Scripted newfile")).and_then(|l| l.trim().trim_start_matches('#').split_whitespace().next()).unwrap_or("1").to_string();
    let o = e.run("bob", "bob-proj", &["ai", "review", &n, "--comment"]);
    c.check("models review a teammate's proposal", o.contains("would approve") && o.contains("posted the summary"), &format!("{listed}\n{o}"));
    e.run("bob", "bob-proj", &["update"]);
    let o = e.run("bob", "bob-proj", &["review"]);
    c.check("the AI review appears as an anonymous comment", o.contains("AI review"), &o);
    e.extra.clear();

    c.finish();
}

fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p).map(|d| d.filter_map(|f| f.ok()?.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}
