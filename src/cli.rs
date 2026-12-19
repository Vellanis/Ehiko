use crate::identity::{self, Identity};
use crate::ops::{self, CombineOutcome, MoveOutcome};
use crate::repo::{cshort, vshort, Repo};
use crate::util::Result;
use crate::{bail, err};
use std::collections::BTreeMap;
use std::path::PathBuf;

const VALUE_FLAGS: &[&str] = &[
    "-m", "--message", "--desc", "-n", "--server", "--relay", "--account", "--to", "--groups", "--threshold",
    "--reason", "--model", "--listen", "--data", "--block-ms", "--org", "--on", "--group", "--key",
    "--preset", "--hours", "--port", "--every", "--after", "--export", "--file", "--out", "--version", "--public", "--folder", "--remove", "--into", "--models", "--steps", "--helpers", "--kind", "--key-env", "--budget", "--run-timeout", "--delete", "--follow", "--needs", "--from", "--words", "--body", "--label", "--assign", "--assigned", "--line", "--path", "--in-version",
];

pub struct Args {
    pub pos: Vec<String>,
    flags: BTreeMap<String, Option<String>>,
}

impl Args {
    pub fn parse(argv: &[String]) -> Result<Args> {
        let mut pos = Vec::new();
        let mut flags = BTreeMap::new();
        let mut i = 0;
        while i < argv.len() {
            let a = &argv[i];
            if a.starts_with('-') && a.len() > 1 && a.parse::<f64>().is_err() {
                if let Some((k, v)) = a.split_once('=') {
                    flags.insert(k.to_string(), Some(v.to_string()));
                } else if VALUE_FLAGS.contains(&a.as_str()) {
                    let v = argv.get(i + 1).ok_or_else(|| err!("{a} needs a value"))?;
                    flags.insert(a.clone(), Some(v.clone()));
                    i += 1;
                } else {
                    flags.insert(a.clone(), None);
                }
            } else {
                pos.push(a.clone());
            }
            i += 1;
        }
        Ok(Args { pos, flags })
    }

    pub fn has(&self, f: &str) -> bool {
        self.flags.contains_key(f)
    }

    pub fn get(&self, f: &str) -> Option<&str> {
        self.flags.get(f).and_then(|v| v.as_deref())
    }

    pub fn get2(&self, a: &str, b: &str) -> Option<&str> {
        self.get(a).or_else(|| self.get(b))
    }

    pub fn arg(&self, i: usize, what: &str) -> Result<&str> {
        self.pos.get(i).map(|s| s.as_str()).ok_or_else(|| err!("missing {what}"))
    }
}

pub fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn open_repo() -> Result<Repo> {
    Repo::open(&cwd(), identity::load()?)
}

const HELP: &str = "ehiko — code hosting your team runs, with anonymous reviews

Everyday
  ehiko                      where you are and what to do next (a guided start outside a project)
  save \"what you did\"        save a version and share it with your team
  undo                       take back the last thing you did
  idea NAME / ideas          work on a side idea without touching main / list ideas
  share                      send your work to the team for review
  sync                       get the team's latest
  conflicts / keep mine|theirs|both     see overlapping changes side by side / pick one
  ask \"question\"             suggests the command for what you want (doesn't run it)
  practice [--alone]         watch a practice team review your change anonymously, then get a sample project
  agent add|allow|run|list   team members that an AI model runs: review, approve, run checks, fix issues

Start and join
  start [dir] [--preset P]   begin a project (presets: just-me, small-team, company, open-source)
  invite [--hours N]         a short code for teammates (starts hosting in the background if needed)
  join CODE                  join a team with a code like tiger-maple-river-4821 (or the full HOST:PORT/KEY line)
  host [--background|--stop] let teammates reach this computer (--relay ADDR for teammates outside your network)

Save your work
  changes                    what you changed
  compare [N]                the exact lines that changed (N: what proposal N changes on main)
  record \"message\"           save a snapshot without sharing (--amend replaces the last one)
  history                    past snapshots
  show [VERSION] FILE        a file as it was in a version
  search TEXT                find text in your files (--history: which saves added or removed it, --path DIR, --case)
  blame FILE                 which save last changed each line (saves carry no names)
  discard [files]            throw away unsaved edits
  restore VERSION [files]    put files back to how they were in a version (as changes you can save)
  backups [--from FOLDER]    the copies ehiko keeps of each project, in case a folder is deleted
  bring-back N [--into DIR]  bring a project back with your password (--from FOLDER, --words on a new computer)
  ignore PATTERN...          files ehiko leaves alone (--list, --remove PATTERN; kept in .ehikoignore)

Side branches
  branch NAME / switch NAME  make a branch / go to it
  combine NAME               bring a branch into this one (--abort)
  move NAME                  replay your work on top of NAME (--continue, --abort)
  copy-change REF / reverse REF   take one change / undo an old one

With your team
  propose                    suggest your work for main (share does this for you)
  review                     proposals (numbered) and comments
  approve N / comment N TEXT / like N    anonymous; N is the number from review
  comment N TEXT --file PATH --line L    comment on one line of a proposal
  resolve c:ID [--reopen]    mark a comment thread done (or open it again)
  check [N] [--yes]          run the team's checks (from ehiko.checks on main) on proposals and report the result anonymously
  checks [N]                 the team's checks and how each proposal did
  admit NAME [groups]        let someone in who ran `ehiko join`
  votes / vote N             team changes waiting for votes
  settings [NAME VALUE]      who decides, votes needed, auditors, host, ordering, relay, model
  config [NAME VALUE]        this computer's settings: password, backups, sharing, network
  members / access           people and groups / an access review with findings (--export FILE.csv)

Issues (anonymous unless you add --name)
  issues [--all|--closed]    open issues (--label L, --assigned NAME to filter)
  issue new \"title\"          open one (--body TEXT, --label a,b, --assign NAME)
  issue N                    an issue with its comments and history
  issue comment N TEXT       comment on it
  issue close N / reopen N   close or reopen it; \"fixes #N\" in a save message closes it when it reaches main
  issue label N a,b / unlabel N a / assign N NAME / unassign N NAME / link N PROPOSAL / edit N \"title\"

Agreeing without a single host
  delegate NAME | me         give your vote to someone anonymously, or keep it
  validators                 who holds how many votes
  validate                   run a validator so your votes help agree on blocks
  settings ordering validators   let vote holders agree on every block (host becomes the fallback)

Moving the team
  vote-host HOST:PORT/KEY    vote to move hosting to another computer
  password                   set your password on the current host
  relay [--listen ADDR]      run a relay: hosts behind routers connect through it, codes are found through it

Git
  import-git [PATH]          bring a git repository's history in (start does it automatically)
  export-git DIR             write a plain git copy (leaves out authors and times)
  git names work too: init, status, diff, commit, log, checkout, merge, rebase,
  cherry-pick, revert, clone, pull, push, fetch

Security and upkeep
  setup                      choose how Ehiko works for you: recovery password, password, backups
  protect                    set or change your password
  unlock / lock              type your password to start working / lock Ehiko now
  recover [--key TEXT]       get your identity back with your recovery password or recovery words
  journal [--verify|--export FILE]   signed, tamper-evident record of actions on this computer
  recovery-code [--file F|--saved|--password]   your 26 recovery words, a printable copy, confirm they're stored, or say you use a recovery password
  upgrade [--check]          install the newest ehiko (signature-checked)
  convert                    bring a project made by ehiko 0.14 or older to the new format, keeping its history
  uninstall [--keep-data]    remove Ehiko from this computer (keeps projects and the VS Code extension)
  sbom [--out FILE]          software bill of materials (CycloneDX)
  version                    which ehiko this is

Peer network
  peers                      teammates' computers this one knows, and how others reach it

More
  login NAME / logout / recover NAME
  audit request ID --reason TEXT / audit approve ID    logged unmasking
  heads / witness LINE       check the host shows everyone the same history
  ai ask QUESTION            ask about your project; with  ai allow read  it finds the right files itself
  ai do TASK                 let the assistant work on a task; its changes land in a new idea you review
  ai swarm TASK              several helpers split a task, work at once, and a checker combines their work
  ai review [N]              several models review a proposal or your unsaved changes  [--models a,b] [--comment]
  ai models | add | use      connect Ollama, LM Studio, llama.cpp, vLLM or a teammate's shared model
  ai allow | deny WHAT       what the assistant may do here: read, edit, run CMD, propose
  ai share                   lend your model to your team; only members can use it
  assist title | explain | check      local AI: a save message, your changes in plain words, mistakes before saving
  assist prompt TEXT [--file PATH] [--changes] | pull MODEL | file PATH | summarize VERSION [BASE] | catchup [N] | resolve FILE | paraphrase TEXT | status | model NAME
  watch [--every SECONDS]    keep this project in sync until you stop it
  serve, register, connect, copy, send, update, admin, api   (lower-level forms)
  bench                      speed test

References: a branch name, @ (where you are), a number from review, a version id (hex) or a change id (letters k–z).
";

pub fn help_text() -> &'static str {
    HELP
}

fn git_name(cmd: &str) -> &str {
    match cmd {
        "init" => "start",
        "status" => "changes",
        "diff" => "compare",
        "commit" => "record",
        "log" => "history",
        "checkout" => "switch",
        "merge" => "combine",
        "rebase" => "move",
        "cherry-pick" => "copy-change",
        "revert" => "reverse",
        "clone" => "join",
        "pull" | "fetch" => "update",
        "push" => "sync",
        other => other,
    }
}

pub fn run(argv: Vec<String>) -> Result<()> {
    if argv.is_empty() {
        crate::setup::offer("");
        if crate::repo::find_root(&cwd()).is_err() && crate::guide::interactive() {
            return crate::guide::wizard();
        }
        return crate::easy::status();
    }
    let cmd = git_name(argv[0].as_str()).to_string();
    let rest = argv[1..].to_vec();
    crate::setup::offer(&cmd);
    let log = crate::guide::COMMANDS.contains(&cmd.as_str()) && crate::journal::should_log(&cmd, &rest);
    let long_running = (matches!(cmd.as_str(), "host" | "serve" | "validate" | "relay" | "watch") && !rest.iter().any(|a| a == "--background" || a == "--stop")) || (cmd == "agent" && rest.first().is_some_and(|a| a == "run") && !rest.iter().any(|a| a == "--once"));
    if log && long_running {
        crate::journal::record(&cmd, &rest, "started");
    }
    let out = dispatch(&argv);
    if log && !long_running {
        let outcome = match &out {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("error: {e}"),
        };
        crate::journal::record(&cmd, &rest, &outcome);
    }
    out
}

fn dispatch(argv: &[String]) -> Result<()> {
    let cmd = git_name(argv[0].as_str());
    let mut a = Args::parse(&argv[1..])?;
    if matches!(argv[0].as_str(), "push" | "pull" | "fetch") {
        a.pos.retain(|p| p != "origin");
    }
    if cmd == "switch" && (a.has("-b") || a.has("-c")) {
        let name = a.arg(0, "branch name")?.to_string();
        let mut r = open_repo()?;
        ops::branch_create(&mut r, &name)?;
        ops::switch(&mut r, &name)?;
        println!("made branch {name} and moved to it");
        return Ok(());
    }
    match cmd {
        "add" => println!("no need to add files — ehiko saves everything in the folder when you run  ehiko save \"message\""),
        "version" | "--version" | "-V" => println!("ehiko {} ({})", crate::upgrade::VERSION, crate::upgrade::platform()),
        "save" => crate::guide::save(&a)?,
        "issues" => crate::issues::issues_cmd(&a)?,
        "search" => crate::search::search_cmd(&a)?,
        "check" => crate::checks::check_cmd(&a)?,
        "checks" => crate::checks::checks_cmd(&a)?,
        "blame" => crate::search::blame_cmd(&a)?,
        "issue" => crate::issues::issue_cmd(&a)?,
        "share" => crate::guide::share(&a)?,
        "idea" => crate::guide::idea(&a)?,
        "ideas" => crate::guide::ideas(&a)?,
        "practice" => crate::practice::practice(&a)?,
        "agent" => crate::agent::cmd(&a)?,
        "uninstall" => crate::uninstall::uninstall(&a)?,
        "convert" => crate::legacy::convert_cmd(&a)?,
        "peers" => crate::guide::peers(&a)?,
        "invite" => crate::guide::invite(&a)?,
        "conflicts" => crate::guide::conflicts(&a)?,
        "keep" => crate::guide::keep(&a)?,
        "ask" => crate::guide::ask_cmd(&a)?,
        "recovery-code" => crate::guide::recovery_code(&a)?,
        "config" => cmd_config(&a)?,
        "access" => crate::access::run(&a)?,
        "journal" => crate::journal::run(&a)?,
        "api" => crate::api::run(&a)?,
        "show" => crate::api::show(&a)?,
        "upgrade" => crate::upgrade::run(&a)?,
        "release" => crate::upgrade::release(&a)?,
        "sbom" => crate::upgrade::sbom(&a)?,
        "watch" => crate::easy::watch(&a)?,
        "relay" if a.get("--server").is_none() => crate::relay::run(a.get("--listen").unwrap_or("0.0.0.0:7071"), None)?,
        "import-git" => crate::gitio::import_cmd(&a)?,
        "export-git" => crate::gitio::export_cmd(&a)?,
        "help" | "--help" | "-h" => print!("{HELP}"),
        "start" => cmd_start(&a)?,
        "changes" => cmd_changes()?,
        "compare" => {
            let mut r = open_repo()?;
            let one = a.pos.first().filter(|s| a.pos.len() == 1 && !s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_digit()));
            if let Some(n) = one.and_then(|s| s.parse::<usize>().ok()) {
                let (v, _) = crate::client::update(&mut r)?;
                let p = v.pending.get(n.wrapping_sub(1)).ok_or_else(|| err!("there's no proposal #{n} — see `ehiko review`"))?;
                let base = v.main.map(|m| vshort(&m));
                println!("proposal #{n} compared with the team's main:");
                print!("{}", ops::compare(&r, base.as_deref(), Some(&vshort(&p.version)))?);
            } else {
                print!("{}", ops::compare(&r, a.pos.first().map(|s| s.as_str()), a.pos.get(1).map(|s| s.as_str()))?);
            }
        }
        "record" => cmd_record(&a)?,
        "history" => cmd_history(&a)?,
        "branch" => cmd_branch(&a)?,
        "switch" => {
            let mut r = open_repo()?;
            let n = a.arg(0, "branch name")?;
            ops::switch(&mut r, n)?;
            println!("on {n}");
        }
        "combine" => cmd_combine(&a)?,
        "move" => cmd_move(&a)?,
        "copy-change" => {
            let mut r = open_repo()?;
            report_delta(ops::copy_change(&mut r, a.arg(0, "reference")?)?, "copied");
        }
        "reverse" => {
            let mut r = open_repo()?;
            report_delta(ops::reverse(&mut r, a.arg(0, "reference")?)?, "reversed");
        }
        "restore" => {
            let mut r = open_repo()?;
            let version = a.arg(0, "the version to bring files back from (see ehiko history)")?.to_string();
            let paths: Vec<String> = a.pos[1..].to_vec();
            let n = ops::restore(&mut r, &version, &paths)?;
            if n == 0 {
                println!("your files already match that version");
            } else {
                println!("brought back {n} file{} as they were in {} — save to keep {}, or  ehiko undo  to go back", if n == 1 { "" } else { "s" }, &version[..version.len().min(12)], if n == 1 { "it" } else { "them" });
            }
        }
        "ignore" => crate::guide::ignore(&a)?,
        "backups" => crate::backup::show(&a)?,
        "setup" => crate::setup::run(&a)?,
        "protect" => crate::setup::protect(&a)?,
        "unlock" => crate::setup::unlock(&a)?,
        "lock" => crate::setup::lock(&a)?,
        "bring-back" => crate::backup::bring_back(&a)?,
        "discard" => {
            let mut r = open_repo()?;
            let n = ops::discard(&mut r, &a.pos)?;
            if n == 0 {
                println!("nothing to discard");
            } else {
                println!("discarded {n} file change{} (undo brings {} back)", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" });
            }
        }
        "undo" => cmd_undo(&a)?,
        "bench" => crate::bench::run()?,
        other => crate::netcli::run(other, &a)?,
    }
    Ok(())
}

fn cmd_config(a: &Args) -> Result<()> {
    match (a.pos.first(), a.pos.get(1)) {
        (Some(k), Some(v)) => {
            if k == "relay" && v != "off" {
                crate::relay::check(v)?;
            }
            let mut v = v.clone();
            if k == "backup-folder" && v != "off" {
                v = crate::backup::check_folder(&v)?;
            }
            if k == "ask-password" && v == "session" && !identity::has_password() {
                bail!("set a password first with  ehiko protect");
            }
            let before = crate::config::get_or_default(k);
            crate::config::set(k, &v)?;
            if k == "ask-password" && before != v {
                if let Err(e) = identity::apply_mode() {
                    crate::config::set(k, &before)?;
                    return Err(e);
                }
            }
            println!("{k} is now {v} on this computer");
        }
        (Some(k), None) => println!("{}", crate::config::get_or_default(k)),
        _ => {
            println!("this computer's settings");
            for (k, _, help) in crate::config::KEYS {
                println!("  {k:<13} {:<10} {help}", crate::config::get_or_default(k));
            }
            println!("\nchange one with:  ehiko config NAME VALUE");
        }
    }
    Ok(())
}

fn cmd_start(a: &Args) -> Result<()> {
    if let Some(p) = a.get("--preset") {
        crate::guide::preset_policy(p)?;
    }
    let dir = a.pos.first().map(PathBuf::from).unwrap_or_else(cwd);
    std::fs::create_dir_all(&dir)?;
    let id = if identity::exists() {
        identity::load()?
    } else {
        let acct = a.get("--account").unwrap_or("local");
        let id = Identity::generate(acct);
        identity::save(&id)?;
        println!("created your identity on this computer");
        id
    };
    let mut r = Repo::create(&dir, id)?;
    println!("started a project in {}", crate::util::display_path(&r.root));
    if dir.join(".git").exists() && !a.has("--no-git") {
        match crate::gitio::import(&mut r, &dir) {
            Ok(out) => crate::gitio::print_import(&out),
            Err(e) => println!("found a git repository but couldn't import it: {e}"),
        }
    }
    if let Some(p) = a.get("--preset") {
        crate::guide::apply_preset(&r.root, p)?;
        println!("using the {p} preset (rules are in ehiko.policy)");
    }
    println!("next: ehiko save \"message\" to save a version, or just run  ehiko  to see where you are");
    Ok(())
}

fn cmd_changes() -> Result<()> {
    let r = open_repo()?;
    let c = ops::changes(&r)?;
    println!("on {}{}", r.state.current, r.state.head.map(|h| format!(" at {}", vshort(&h))).unwrap_or_else(|| " (nothing recorded yet)".into()));
    if let Some((_, label)) = &r.state.merging {
        println!("combining {label} — pick a side with  ehiko keep mine|theirs|both  or edit the files, then  ehiko save \"combine\"  (or  ehiko combine --abort)");
    }
    if r.state.moving.is_some() {
        println!("move in progress — resolve conflicts, then `ehiko move --continue` (or `--abort`)");
    }
    if c.added.is_empty() && c.changed.is_empty() && c.removed.is_empty() {
        println!("no changes");
    }
    for p in &c.added {
        println!("  added    {p}");
    }
    for p in &c.changed {
        println!("  changed  {p}");
    }
    for p in &c.removed {
        println!("  removed  {p}");
    }
    Ok(())
}

fn cmd_record(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (title, desc) = match a.get2("-m", "--message") {
        Some(t) => (t.to_string(), a.get("--desc").unwrap_or("").to_string()),
        None if a.has("--draft") => {
            let d = crate::assist::draft_title(&r)?;
            println!("drafted by the local model:\n  title: {}\n  description: {}", d.0, d.1);
            if !a.has("--yes") {
                println!("re-run with --yes to record with this draft, or pass -m to write your own");
                return Ok(());
            }
            d
        }
        None if !a.pos.is_empty() => (a.pos.join(" "), a.get("--desc").unwrap_or("").to_string()),
        None => bail!("say what changed: ehiko record \"what you did\" (or --draft to have the local model suggest a title)"),
    };
    let id = ops::record(&mut r, &title, &desc, a.has("--amend"), a.has("--force"))?;
    let v = r.version(&id)?;
    println!("recorded {} (change {}) on {}: {}", vshort(&id), cshort(&v.change), r.state.current, title);
    Ok(())
}

fn cmd_history(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let n = a.get("-n").and_then(|v| v.parse().ok()).unwrap_or(20);
    let start = match a.pos.first() {
        Some(x) => Some(r.resolve(x)?),
        None => None,
    };
    let labels = crate::netcli::history_labels(&r)?;
    let rows = ops::history(&r, start, n)?;
    if rows.is_empty() {
        println!("nothing recorded yet");
    }
    for (id, v) in rows {
        let mut tags: Vec<String> = r.state.branches.iter().filter(|(_, x)| **x == id).map(|(b, _)| b.clone()).collect();
        if let Some(l) = labels.get(&id) {
            tags.push(l.clone());
        }
        let tags = if tags.is_empty() { String::new() } else { format!(" [{}]", tags.join(", ")) };
        let kind = if v.parents.len() > 1 { " (combine)" } else { "" };
        println!("{}  {}  {}{}{}", vshort(&id), cshort(&v.change), v.title, kind, tags);
        if !v.note.is_empty() {
            println!("              {}", v.note);
        }
    }
    Ok(())
}

fn cmd_branch(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    if let Some(d) = a.get("--delete") {
        ops::branch_delete(&mut r, d)?;
        println!("deleted branch {d}");
    } else if let Some(name) = a.pos.first() {
        ops::branch_create(&mut r, name)?;
        println!("made branch {name} at {} (use `ehiko switch {name}` to move to it)", vshort(&r.state.head.unwrap()));
    } else {
        for (b, id) in &r.state.branches {
            let mark = if *b == r.state.current { "*" } else { " " };
            println!("{mark} {b}  {}", vshort(id));
        }
        if r.state.branches.is_empty() {
            println!("* {} (nothing recorded yet)", r.state.current);
        }
    }
    Ok(())
}

fn cmd_combine(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    if a.has("--abort") {
        ops::combine_abort(&mut r)?;
        println!("combine aborted");
        return Ok(());
    }
    let reference = a.arg(0, "what to combine")?;
    match ops::combine(&mut r, reference)? {
        CombineOutcome::AlreadyContains => println!("{} already contains {reference}", r.state.current),
        CombineOutcome::FastForward(id) => println!("caught up to {reference} ({})", vshort(&id)),
        CombineOutcome::Combined(id) => println!("combined {reference} into {} ({})", r.state.current, vshort(&id)),
        CombineOutcome::Conflicts(c) => {
            println!("overlapping changes in {} file{}:", c.len(), if c.len() == 1 { "" } else { "s" });
            for x in c {
                println!("  {x}");
            }
            println!("see both sides:  ehiko conflicts    pick one:  ehiko keep mine|theirs|both    then  ehiko save \"combine\"");
        }
    }
    Ok(())
}

fn cmd_move(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let out = if a.has("--abort") {
        ops::move_abort(&mut r)?;
        println!("move aborted");
        return Ok(());
    } else if a.has("--continue") {
        ops::move_continue(&mut r)?
    } else {
        ops::move_onto(&mut r, a.arg(0, "where to move onto")?)?
    };
    match out {
        MoveOutcome::Nothing => println!("already on top — nothing to move"),
        MoveOutcome::Moved(id, n) => println!("moved {n} change{} — now at {}", if n == 1 { "" } else { "s" }, vshort(&id)),
        MoveOutcome::Conflicts(title, c) => {
            println!("stopped at \"{title}\" — overlapping changes in:");
            for x in c {
                println!("  {x}");
            }
            println!("fix the files, then `ehiko move --continue` (or `ehiko move --abort`)");
        }
    }
    Ok(())
}

fn report_delta(r: std::result::Result<crate::store::Id, Vec<String>>, verb: &str) {
    match r {
        Ok(id) => println!("{verb} as new change at {}", vshort(&id)),
        Err(c) => {
            println!("overlapping changes in:");
            for x in c {
                println!("  {x}");
            }
            println!("see both sides with  ehiko conflicts, pick one with  ehiko keep mine|theirs|both  or edit the files, then  ehiko save \"what you did\"");
        }
    }
}

fn cmd_undo(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    if a.has("--list") {
        for o in r.ops()?.iter().rev().take(20) {
            println!("{} {}", if o.undone { "(undone)" } else { "        " }, o.name);
        }
        return Ok(());
    }
    let name = r.undo(a.has("--force"))?;
    println!("undid: {name}");
    Ok(())
}
