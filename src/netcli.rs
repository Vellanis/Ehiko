use crate::chain::GovOp;
use crate::cli::{cwd, open_repo, Args};
use crate::client::{self, Remote, Submitted, UpdateReport, View};
use crate::identity;
use crate::repo::{cshort, vshort, Repo};
use crate::store::Id;
use crate::util::{hex, Result};
use crate::{bail, err};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;

pub(crate) fn password(prompt: &str) -> Result<Vec<u8>> {
    if let Ok(p) = std::env::var("EHIKO_PASSWORD") {
        return Ok(p.into_bytes());
    }
    let p = hidden_line(prompt)?;
    if p.len() < 8 {
        bail!("use at least 8 characters");
    }
    Ok(p.into_bytes())
}

pub(crate) fn hidden_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    let hidden = set_echo(false);
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if hidden {
        set_echo(true);
        eprintln!();
    }
    read?;
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

#[cfg(windows)]
fn set_echo(on: bool) -> bool {
    use core::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetConsoleMode(handle: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut c_void, mode: u32) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const ENABLE_ECHO_INPUT: u32 = 0x0004;
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0u32;
        if h.is_null() || GetConsoleMode(h, &mut mode) == 0 {
            return false;
        }
        let new = if on { mode | ENABLE_ECHO_INPUT } else { mode & !ENABLE_ECHO_INPUT };
        SetConsoleMode(h, new) != 0
    }
}

#[cfg(not(windows))]
fn set_echo(on: bool) -> bool {
    let Ok(tty) = std::fs::File::open("/dev/tty") else { return false };
    std::process::Command::new("stty").arg(if on { "echo" } else { "-echo" }).stdin(tty).status().map(|s| s.success()).unwrap_or(false)
}

fn report(rep: &UpdateReport) {
    if rep.new_blocks > 0 {
        println!("verified {} new block{}", rep.new_blocks, if rep.new_blocks == 1 { "" } else { "s" });
    }
    for (h, e) in &rep.events {
        println!("  #{h}  {e}");
    }
    for d in &rep.duties {
        println!("  (automatic) {d}");
    }
    for (h, e) in &rep.invalid {
        println!("  #{h}  IGNORED: {e}");
    }
    if let Some(m) = rep.caught_up {
        println!("caught up: main is now {}", vshort(&m));
    }
}

fn submitted(s: &Submitted, what: &str) {
    match s {
        Submitted::Included(h) => println!("{what} — added to block #{h}"),
        Submitted::Queued => println!("{what} — {}", client::queued_note("handed to a teammate to send")),
    }
}

pub fn run(cmd: &str, a: &Args) -> Result<()> {
    match cmd {
        "host" => crate::easy::host(a)?,
        "join" => crate::easy::join(a)?,
        "vote-host" => crate::easy::vote_host(a)?,
        "password" => crate::easy::set_password(a)?,
        "admit" => crate::easy::admit(a)?,
        "votes" => crate::easy::votes(a)?,
        "vote" => crate::easy::vote(a)?,
        "settings" => crate::easy::settings(a)?,
        "propose" => crate::easy::propose(a)?,
        "sync" => crate::easy::sync(a)?,
        "delegate" => crate::easy::delegate(a)?,
        "validators" => crate::easy::validators(a)?,
        "validate" => crate::easy::validate(a)?,
        "serve" => {
            let data = PathBuf::from(a.get("--data").unwrap_or("ehiko-server"));
            let listen = a.get("--listen").unwrap_or("127.0.0.1:7070");
            let ms = a.get("--block-ms").and_then(|v| v.parse().ok()).unwrap_or(2000);
            crate::server::run(&data, a.get("--org").unwrap_or("ehiko"), listen, ms, !a.has("--seal-empty"))?;
        }
        "relay" => {
            let server = a.get("--server").ok_or_else(|| err!("--server ADDR required"))?;
            crate::net::run_relay(a.get("--listen").unwrap_or("127.0.0.1:7071"), server)?;
        }
        "register" => {
            let account = a.arg(0, "account name")?;
            let server = a.get("--server").ok_or_else(|| err!("--server ADDR required"))?;
            let pw = password("choose a password: ")?;
            let (id, org, founder) = client::register(server, account, &pw)?;
            println!("registered '{account}' with {org}");
            if founder {
                println!("you founded this organisation — you're its first admin and auditor");
            } else {
                println!("an admin needs to add you: `ehiko admin add {account} --groups everyone`");
            }
            if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                println!("\nRECOVERY WORDS (shown once — store them offline; they are your identity key):\n\n{}", crate::words::grid(&id.key.seed()));
            } else {
                println!("recovery code not shown because output is going to a file or another program — run `ehiko recovery-code` in a terminal to see it");
            }
        }
        "login" => {
            let account = a.arg(0, "account name")?;
            let server = a.get("--server").ok_or_else(|| err!("--server ADDR required"))?;
            client::login(server, account, &password("password: ")?)?;
            println!("logged in as {account} (identity unlocked on this machine until `ehiko logout`)");
        }
        "logout" => {
            identity::remove()?;
            println!("logged out — identity removed from this machine");
        }
        "recover" if a.get("--server").is_none() => crate::setup::recover_local(&a)?,
        "recover" => {
            let account = a.arg(0, "account name")?;
            let server = a.get("--server").ok_or_else(|| err!("--server ADDR required"))?;
            let key = a.get("--key").ok_or_else(|| err!("--key \"RECOVERY WORDS OR PASSWORD\" required"))?;
            let (seed, _) = crate::identity::recovery_from(key)?;
            client::recover(server, account, &seed, &password("new password: ")?)?;
            println!("password reset for {account}");
        }
        "connect" => {
            let server = a.arg(0, "server address")?;
            let mut r = open_repo()?;
            let (pk, org) = client::server_key(server)?;
            client::save_remote(&r, &Remote { server: server.into(), relay: a.get("--relay").map(|s| s.to_string()), server_pub: pk, candidate: None })?;
            println!("connected to {org} at {server}{}", a.get("--relay").map(|x| format!(" (anonymous traffic via relay {x})")).unwrap_or_default());
            let (_, rep) = client::update(&mut r)?;
            report(&rep);
        }
        "copy" => {
            let server = a.arg(0, "server address")?;
            let dir = a.pos.get(1).map(PathBuf::from).unwrap_or_else(|| cwd().join("project"));
            let r = client::copy(server, a.get("--relay"), &dir)?;
            println!("copied into {}{}", crate::util::display_path(&r.root), r.state.head.map(|h| format!(" at {}", vshort(&h))).unwrap_or_default());
        }
        "update" => {
            let mut r = open_repo()?;
            if a.has("--rebuild") {
                let _ = std::fs::remove_file(r.dot.join("checkpoint"));
                println!("rebuilding from the first block (re-verifying every proof)");
            }
            let (_, rep) = client::update(&mut r)?;
            if rep.new_blocks == 0 && rep.events.is_empty() {
                println!("up to date");
            }
            report(&rep);
        }
        "send" => {
            let mut r = open_repo()?;
            let (s, branch, head) = client::send(&mut r, a.get("--to"))?;
            let what = if branch == "main" { format!("proposed {} for main", vshort(&head)) } else { format!("sent {} to server/{branch}", vshort(&head)) };
            submitted(&s, &what);
            if let Submitted::Included(_) = s {
                let (v, rep) = client::update(&mut r)?;
                report(&rep);
                if branch == "main" {
                    if let Some(p) = v.proposal(&head) {
                        print_needs(&r, &v, p)?;
                    }
                }
            }
        }
        "review" => cmd_review(a)?,
        "approve" => {
            let mut r = open_repo()?;
            let target = crate::easy::resolve_number(&mut r, a.arg(0, "proposal (its number from `ehiko review`)")?)?;
            let out = client::approve(&mut r, &target, a.get("--group"))?;
            for (g, s) in out {
                submitted(&s, &format!("approved anonymously as a member of {g}"));
            }
            let (_, rep) = client::update(&mut r)?;
            report(&rep);
        }
        "comment" => {
            let mut r = open_repo()?;
            let target = crate::easy::resolve_number(&mut r, a.arg(0, "what to comment on")?)?;
            let target = target.as_str();
            let mut text = a.pos[1..].join(" ");
            if text.trim().is_empty() {
                bail!("write the comment after the target");
            }
            if a.has("--paraphrase") {
                let p = crate::assist::paraphrase(&text)?;
                println!("paraphrased by the local model (hides writing style):\n  {p}");
                if !a.has("--yes") {
                    println!("re-run with --yes to post the paraphrased version");
                    return Ok(());
                }
                text = p;
            }
            match (a.get("--file"), a.get("--line")) {
                (Some(file), Some(line)) => {
                    let line: u32 = line.parse().map_err(|_| err!("--line takes a line number, like 12"))?;
                    let (s, thread) = client::line_comment(&mut r, target, file, line, &text)?;
                    submitted(&s, &format!("commented anonymously on {file}:{line} in change {}", cshort(&thread)));
                }
                (None, None) => {
                    let (s, thread) = client::comment(&mut r, target, &text)?;
                    submitted(&s, &format!("commented anonymously on change {}", cshort(&thread)));
                }
                _ => bail!("a line comment needs both --file and --line"),
            }
        }
        "resolve" => {
            let mut r = open_repo()?;
            let id = a.arg(0, "comment id (like c:1a2b3c4d from  ehiko review)")?;
            let reopen = a.has("--reopen");
            let s = client::resolve_comment(&mut r, id, reopen)?;
            submitted(&s, if reopen { "reopened the comment" } else { "marked the comment resolved" });
        }
        "like" => {
            let mut r = open_repo()?;
            let target = crate::easy::resolve_number(&mut r, a.arg(0, "what to like")?)?;
            let s = client::like(&mut r, &target)?;
            submitted(&s, "liked anonymously");
        }
        "members" => cmd_members()?,
        "admin" => cmd_admin(a)?,
        "audit" => cmd_audit(a)?,
        "heads" => {
            let mut r = open_repo()?;
            client::update(&mut r)?;
            println!("{}", client::signed_head(&r)?.to_line());
            println!("(give this line to another member; they run `ehiko witness \"<line>\"`)");
        }
        "witness" => {
            let mut r = open_repo()?;
            client::update(&mut r)?;
            let src = a.arg(0, "signed head line or file")?;
            let line = std::fs::read_to_string(src).unwrap_or_else(|_| a.pos.join(" "));
            println!("{}", client::witness(&r, line.trim())?);
        }
        "assist" => crate::assist::run(a)?,
        "ai" => crate::ai::run(a)?,
        other if ["ui", "gui", "web", "browser"].contains(&other) => bail!("Ehiko works in the terminal and has no browser page. For buttons and panels, install the Ehiko extension in VS Code. All commands: ehiko help"),
        other => match crate::guide::suggest(other) {
            Some(c) => bail!("unknown command '{other}' — did you mean  ehiko {c} ?  (all commands: ehiko help)"),
            None => bail!("unknown command '{other}' — try `ehiko help`, or ask:  ehiko ask \"what I want to do\""),
        },
    }
    Ok(())
}

fn print_needs(r: &Repo, v: &View, p: &client::Proposal) -> Result<()> {
    let ev = v.evaluate(r, p)?;
    if ev.requirements.approvals.is_empty() {
        println!("  needs no approvals under the current policy");
    }
    for (g, need) in &ev.requirements.approvals {
        println!("  needs {need} approval{} from {g} — has {}", if *need == 1 { "" } else { "s" }, ev.counts.get(g).unwrap_or(&0));
    }
    if ev.stale {
        println!("  main has changed since this was proposed: the author runs  ehiko move server/main  and  ehiko propose  again");
    }
    Ok(())
}

fn cmd_review(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    println!("server/main: {}", v.main.map(|m| format!("{} \"{}\"", vshort(&m), r.version(&m).map(|x| x.title).unwrap_or_default())).unwrap_or_else(|| "(empty)".into()));
    for (b, id) in &v.branches {
        println!("server/{b}: {}", vshort(id));
    }
    println!("\nopen proposals:");
    if v.pending.is_empty() {
        println!("  none");
    }
    for (i, p) in v.pending.iter().enumerate() {
        let ver = r.version(&p.version)?;
        println!("  #{}  {}  change {}  \"{}\"  (block #{})", i + 1, vshort(&p.version), cshort(&ver.change), ver.title, p.height);
        print_needs(&r, &v, p)?;
        let likes = v.likes.get(&p.version).map(|s| s.len()).unwrap_or(0);
        if likes > 0 {
            println!("    {likes} like{}", if likes == 1 { "" } else { "s" });
        }
        if let Some(c) = crate::checks::line_for(&v, &p.version) {
            println!("    checks: {c}");
        }
    }
    for (id, why) in &v.rejected {
        println!("  rejected {}: {why}", vshort(id));
    }
    let mut threads: Vec<Id> = Vec::new();
    for c in &v.comments {
        if !threads.contains(&c.thread) {
            threads.push(c.thread);
        }
    }
    if !threads.is_empty() {
        println!("\ncomments (each thread gives every member one stable pseudonym):");
    }
    for t in threads {
        println!("  change {}:", cshort(&t));
        for c in v.comments.iter().filter(|c| c.thread == t) {
            let likes = v.likes.get(&c.entry).map(|s| s.len()).unwrap_or(0);
            let at = c.at.as_ref().map(|(_, p, l)| format!("{p}:{l} ")).unwrap_or_default();
            let done = if c.resolved { " (resolved)" } else { "" };
            println!("    [c:{}] {at}{}: {}{}{done}", &hex(&c.entry)[..8], v.pseudonym(&t, &c.pseudonym), c.text, if likes > 0 { format!("  ({likes} like{})", if likes == 1 { "" } else { "s" }) } else { String::new() });
        }
    }
    if !v.unmasks.is_empty() {
        println!("\nunmask requests (logged for every member):");
        for u in &v.unmasks {
            println!("  [{}] by {} for entry {}: {}", &hex(&u.id)[..8], u.requester, &hex(&u.target)[..8], u.reason);
            println!("      approved by: {}", if u.approvals.is_empty() { "nobody yet".into() } else { u.approvals.join(", ") });
            if let Some(res) = &u.result {
                println!("      RESULT: written by {res}");
            }
        }
    }
    if a.has("--ids") {
        println!("\nanonymous entries (for audit requests):");
        let mut list: Vec<(&[u8; 32], &client::AnonRec)> = v.anon.iter().collect();
        list.sort_by_key(|(_, x)| x.height);
        for (id, x) in list {
            println!("  {}  {} in block #{}", &hex(&id[..])[..8], x.kind, x.height);
        }
    }
    Ok(())
}

fn cmd_members() -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    println!("epoch {} — team changes are decided by {} and need {} vote{}", v.org.epoch, crate::chain::group_label(&v.org.gov_group()), v.org.admin_threshold, if v.org.admin_threshold == 1 { "" } else { "s" });
    for (a, m) in &v.org.members {
        let mut g: Vec<String> = m.groups.iter().cloned().collect();
        g.insert(0, "everyone".into());
        println!("  {a:<16} {}", g.join(", "));
    }
    for a in v.org.pending.keys() {
        println!("  {a:<16} (registered, waiting to be added)");
    }
    match v.org.audit_round() {
        Some(rd) => println!("auditors (round {}): {} — any {} together can unmask", rd.round, rd.accounts.join(", "), rd.threshold),
        None => println!("auditors: key setup not finished"),
    }
    if let Some(l) = v.org.latest_round() {
        if !l.complete() {
            println!("auditor key setup for round {} in progress ({}/{} dealt)", l.round, l.deals.len(), l.accounts.len());
        }
    }
    Ok(())
}

fn groups_arg(a: &Args) -> Vec<String> {
    a.get("--groups").unwrap_or("everyone").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn cmd_admin(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let rem = client::require_remote(&r)?;
    let sub = a.arg(0, "admin subcommand (add, remove, groups, auditors, threshold, pending, approve)")?;
    let op = match sub {
        "add" => {
            let acct = a.arg(1, "account")?;
            let pk = *v.org.pending.get(acct).ok_or_else(|| err!("{acct} hasn't registered (or is already a member)"))?;
            GovOp::AddMember { account: acct.into(), pubkey: pk, groups: groups_arg(a) }
        }
        "remove" => GovOp::RemoveMember { account: a.arg(1, "account")?.into() },
        "groups" => GovOp::SetGroups { account: a.arg(1, "account")?.into(), groups: groups_arg(a) },
        "auditors" => GovOp::SetAuditors {
            accounts: a.arg(1, "comma-separated auditors")?.split(',').map(|s| s.trim().to_string()).collect(),
            threshold: a.get("--threshold").and_then(|t| t.parse().ok()).ok_or_else(|| err!("--threshold N required"))?,
        },
        "threshold" => GovOp::SetAdminThreshold { n: a.arg(1, "number")?.parse().map_err(|_| err!("not a number"))? },
        "pending" => {
            let mut any = false;
            for ((id, epoch), votes) in &v.org.gov_votes {
                if *epoch == v.org.epoch && !v.org.applied_ops.iter().any(|(_, o)| o.id() == *id) {
                    if let Some(op) = v.org.gov_ops.get(id) {
                        println!("  {}  {}  ({}/{} approvals)", &hex(id)[..8], op.describe(), votes.len(), v.org.admin_threshold);
                        any = true;
                    }
                }
            }
            if !any {
                println!("no pending admin changes");
            }
            return Ok(());
        }
        "approve" => {
            let p = a.arg(1, "change id from `ehiko admin pending`")?;
            v.org.gov_ops.iter().find(|(id, _)| hex(&id[..]).starts_with(p)).map(|(_, o)| o.clone()).ok_or_else(|| err!("no pending admin change {p}"))?
        }
        other => bail!("unknown admin subcommand '{other}'"),
    };
    let desc = op.describe();
    let h = client::submit_gov(&r, &rem, &v, op)?;
    println!("voted anonymously: {desc} — block #{h}");
    let (_, rep) = client::update(&mut r)?;
    report(&rep);
    Ok(())
}

fn cmd_audit(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    match a.arg(0, "audit subcommand (request, approve)")? {
        "request" => {
            let target = a.arg(1, "entry id (see `ehiko review --ids`)")?;
            let reason = a.get("--reason").ok_or_else(|| err!("--reason is required and is logged for everyone"))?;
            let id = client::audit_request(&mut r, target, reason)?;
            println!("unmask request {} logged for every member to see", &hex(&id)[..8]);
        }
        "approve" => {
            let req = a.arg(1, "request id")?;
            let vote = client::reveal_vote(&mut r, req)?;
            let (who, need) = if vote.majority { ("members", format!("a majority is {}", vote.needed)) } else { ("auditors", format!("{} are needed", vote.needed)) };
            let agreed = if vote.result.is_some() { vote.agreed.max(vote.needed as usize) } else { vote.agreed };
            match vote.result {
                Some(name) => println!("{agreed} of {} {who} agreed — the entry was written by {name} (this result is visible to every member)", vote.total),
                None => println!("your vote to reveal is posted: {agreed} of {} {who} agree so far, {need}, so more must approve", vote.total),
            }
        }
        other => bail!("unknown audit subcommand '{other}'"),
    }
    Ok(())
}

pub fn history_labels(r: &Repo) -> Result<HashMap<Id, String>> {
    let mut m = HashMap::new();
    if client::load_remote(r)?.is_none() || client::stored_height(r) == 0 {
        return Ok(m);
    }
    let mut r2 = Repo::open(&r.root, identity::load()?)?;
    let v = client::replay(&mut r2)?;
    if let Some(x) = v.main {
        m.insert(x, "server/main".to_string());
    }
    for (b, x) in &v.branches {
        m.entry(*x).or_insert(format!("server/{b}"));
    }
    for p in &v.pending {
        m.entry(p.version).or_insert("proposed for main".to_string());
    }
    Ok(m)
}
