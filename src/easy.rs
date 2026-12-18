use crate::chain::{group_label, GovOp, OrgState};
use crate::cli::{cwd, open_repo, Args};
use crate::client::{self, Remote, Submitted, View};
use crate::identity::{self, Identity};
use crate::repo::{vshort, Repo};
use crate::server::HostOptions;
use crate::util::{display_path, hex, Result};
use crate::{bail, err};
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub static QUIET_FOUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn lan_ip() -> String {
    let probe = || -> Option<String> {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("10.254.254.254:1").ok()?;
        let ip = s.local_addr().ok()?.ip();
        if ip.is_unspecified() { None } else { Some(ip.to_string()) }
    };
    probe().unwrap_or_else(|| "127.0.0.1".into())
}

fn ask(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let v = line.trim().to_string();
    if v.is_empty() {
        bail!("no answer given");
    }
    Ok(v)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn host(a: &Args) -> Result<()> {
    if a.has("--stop") {
        let root = crate::repo::find_root(&cwd())?;
        if crate::guide::host_stop(&root)? {
            println!("stopped hosting from this computer");
        } else {
            println!("this project isn't hosting in the background");
        }
        return Ok(());
    }
    if a.has("--background") {
        let root = crate::repo::find_root(&cwd()).map_err(|_| err!("--background works inside a project; for a dedicated server, run  ehiko host --data DIR  under a service manager"))?;
        let mut extra = Vec::new();
        for f in ["--relay", "--block-ms", "--public"] {
            if let Some(v) = a.get(f) {
                extra.push(f.to_string());
                extra.push(v.to_string());
            }
        }
        let addr = crate::guide::host_background(&root, &extra)?;
        println!("hosting in the background at {addr}");
        println!("log: {}   stop:  ehiko host --stop", display_path(&root.join(".ehiko").join("host.log")));
        println!("invite teammates:  ehiko invite");
        return Ok(());
    }
    let listen = a.get("--listen").unwrap_or("0.0.0.0:7070").to_string();
    let port = listen.rsplit(':').next().unwrap_or("7070").to_string();
    let public = match a.get("--public") {
        Some(p) => p.to_string(),
        None if listen.starts_with("0.0.0.0") => format!("{}:{port}", lan_ip()),
        None => listen.clone(),
    };
    let block_ms = a.get("--block-ms").and_then(|v| v.parse().ok()).unwrap_or(1000);
    let mut follow = a.get("--follow").map(|s| s.to_string());
    let mut seeds: Vec<(String, [u8; 32])> = Vec::new();
    let (data, org) = if let Some(d) = a.get("--data") {
        (PathBuf::from(d), a.get("--org").unwrap_or("team").to_string())
    } else if let Ok(root) = crate::repo::find_root(&cwd()) {
        let dot = root.join(".ehiko");
        let data = dot.join("host");
        fs::create_dir_all(data.join("blocks"))?;
        let chain = dot.join("chain");
        if chain.exists() {
            for e in fs::read_dir(&chain)?.flatten() {
                let dst = data.join("blocks").join(e.file_name());
                if !dst.exists() && !e.file_name().to_string_lossy().ends_with(".tmp") {
                    fs::copy(e.path(), dst)?;
                }
            }
        }
        if follow.is_none() && identity::exists() {
            if let Ok(r) = open_repo() {
                if let Ok(Some(rem)) = client::load_remote(&r) {
                    seeds.push((rem.server.clone(), rem.server_pub));
                    follow = Some(rem.server);
                }
                seeds.extend(client::load_peers(&r));
            }
        }
        let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "team".into());
        println!("hosting from this project's own copy of the history (peer mode)");
        (data, a.get("--org").unwrap_or(&name).to_string())
    } else {
        println!("hosting as a dedicated server (data in {})", display_path(&cwd().join("ehiko-host")));
        (cwd().join("ehiko-host"), a.get("--org").unwrap_or("team").to_string())
    };
    let relay = a.get("--relay").map(|s| s.to_string()).or_else(|| crate::invite::relays(None).into_iter().next());
    crate::server::run_host(&data, &org, HostOptions { listen, block_ms, skip_empty: !a.has("--seal-empty"), follow, invite_address: Some(public), relay, seeds })
}

fn account_name(a: &Args, existing: Option<&Identity>) -> Result<String> {
    if let Some(n) = a.get("--account") {
        return Ok(n.to_string());
    }
    if let Some(id) = existing {
        if id.account != "local" && !id.account.is_empty() {
            return Ok(id.account.clone());
        }
    }
    if let Ok(n) = std::env::var("EHIKO_ACCOUNT") {
        return Ok(n);
    }
    if !crate::guide::interactive() {
        bail!("Ehiko needs your name on the team. Run this in a terminal, or add  --account NAME");
    }
    let guess: String = ["USER", "USERNAME"].iter().filter_map(|v| std::env::var(v).ok()).next().unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    if guess.is_empty() {
        return ask("your name on the team (letters, digits, - _ .): ");
    }
    eprint!("your name on the team (letters, digits, - _ .) [{guess}]: ");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let v = line.trim();
    Ok(if v.is_empty() { guess } else { v.to_string() })
}

fn show_recovery(id: &Identity) {
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        println!("\nRECOVERY WORDS (write them down and keep them offline; they are your identity key):\n\n{}", crate::words::grid(&id.key.seed()));
        if crate::guide::interactive() {
            if let Ok(a) = crate::guide::ask("save a printable copy to a file? [y/N]: ") {
                if a.eq_ignore_ascii_case("y") || a.eq_ignore_ascii_case("yes") {
                    let name = format!("ehiko-recovery-{}.txt", id.account);
                    if let Ok(args) = Args::parse(&["--file".to_string(), name]) {
                        let _ = crate::guide::recovery_code(&args);
                    }
                }
            }
        }
        println!("when it's stored safely, run  ehiko recovery-code --saved  to stop the reminders");
    } else {
        println!("recovery words not shown because output is going to a file or another program — run `ehiko recovery-code` in a terminal to see them");
    }
}

pub fn resolve_invite(invite: &str, relay: Option<&str>) -> Result<(String, [u8; 32], String)> {
    if crate::invite::looks_like_code(invite) {
        eprintln!("looking for the team…");
        let inv = crate::invite::resolve(invite, relay)?;
        let addr = crate::invite::pick_address(&inv)?;
        client::pin(&addr, &inv.key)?;
        if let Some(r) = relay {
            if crate::config::get("relay").is_none() {
                let _ = crate::config::set("relay", r);
            }
        }
        eprintln!("found '{}'", inv.org);
        return Ok((addr, inv.key, inv.org));
    }
    client::invited_key(invite)
}

fn list_lan_teams() -> Result<()> {
    let teams = crate::invite::lan_teams();
    if teams.is_empty() {
        println!("no teams found on this network.");
    } else {
        println!("teams hosting on this network:");
        for (org, addr) in &teams {
            println!("  {org:<20} {addr}");
        }
    }
    println!("\nto join, ask the team for an invite code and run:\n  ehiko join tiger-maple-river-4821");
    Ok(())
}

pub fn join(a: &Args) -> Result<()> {
    let Some(invite) = a.pos.first().cloned() else { return list_lan_teams() };
    let by_code = crate::invite::looks_like_code(&invite);
    let (addr, key, org_name) = resolve_invite(&invite, a.get("--relay"))?;
    let relay = if by_code { None } else { a.get("--relay").map(|s| s.to_string()) };
    let existing = if identity::exists() { Some(identity::load()?) } else { None };
    let org = client::peek_team(&addr, key)?;
    if !org.founded {
        return found(a, &invite, &addr, key, relay, existing);
    }
    if existing.as_ref().is_some_and(|id| org.account_of(&id.public()).is_some()) {
        return arrive(a, &addr, key, &org_name, relay);
    }
    let account = account_name(a, existing.as_ref())?;
    let registered = existing.as_ref().is_some_and(|id| org.pending.get(&account) == Some(&id.public()) || org.account_of(&id.public()).is_some());
    if !registered && org.hostless() {
        let seed = existing.as_ref().map(|i| i.key.seed()).unwrap_or_else(crate::crypto::rng::bytes32);
        let id = Identity::from_seed(&account, &seed);
        identity::save(&id)?;
        client::request_join(&addr, key, &id)?;
        println!("asked to join {org_name} as '{account}' (the team has no host; your request went to its validators)");
        show_recovery(&id);
    } else if !registered {
        let pw = crate::netcli::password("choose a password: ")?;
        let (id, _, _) = client::register(&addr, &account, &pw)?;
        println!("registered as '{account}' with {org_name}");
        show_recovery(&id);
    }
    let id = identity::load()?;
    if a.has("--no-wait") {
        println!("next: someone who manages the team runs  ehiko admit {account}");
        println!("then run this again:  ehiko join {invite}");
        return Ok(());
    }
    println!("waiting for the team to let you in — ask someone who manages the team to run:\n  ehiko admit {account}");
    println!("(Ctrl-C stops waiting; running `ehiko join {invite}` again picks up where you left off)");
    let limit = std::env::var("EHIKO_JOIN_WAIT").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(86_400);
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(1500));
        let o = client::peek_team(&addr, key)?;
        if o.account_of(&id.public()).is_some() {
            break;
        }
        if start.elapsed().as_secs() > limit {
            bail!("still not let in — run `ehiko join {invite}` again later");
        }
    }
    arrive(a, &addr, key, &org_name, relay)
}

fn safe_dir_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    if n.trim_matches(['-', '.']).is_empty() { "team".into() } else { n }
}

fn arrive(a: &Args, addr: &str, key: [u8; 32], org_name: &str, relay: Option<String>) -> Result<()> {
    if let Ok(mut r) = open_repo() {
        if let Ok(Some(rem)) = client::load_remote(&r) {
            if rem.server_pub == key {
                let (_, rep) = client::update(&mut r)?;
                println!("you're in — this project is already connected ({} new blocks)", rep.new_blocks);
                return Ok(());
            }
        }
    }
    let dir = match a.pos.get(1) {
        Some(d) => PathBuf::from(d),
        None => {
            let base = safe_dir_name(org_name);
            let mut d = cwd().join(&base);
            let mut n = 2;
            while d.exists() && fs::read_dir(&d).map(|mut x| x.next().is_some()).unwrap_or(true) {
                d = cwd().join(format!("{base}-{n}"));
                n += 1;
            }
            d
        }
    };
    let r = client::copy(addr, relay.as_deref(), &dir)?;
    println!("you're in! the project is in {}", display_path(&r.root));
    println!("next:  cd {}   then just run  ehiko  to see what to do", display_path(&r.root));
    Ok(())
}

fn found(a: &Args, invite: &str, addr: &str, key: [u8; 32], relay: Option<String>, existing: Option<Identity>) -> Result<()> {
    let account = account_name(a, existing.as_ref())?;
    let root = match crate::repo::find_root(&cwd()) {
        Ok(r) => r,
        Err(_) => {
            let id = match &existing {
                Some(i) => Identity::from_seed(&i.account, &i.key.seed()),
                None => {
                    let i = Identity::generate(&account);
                    identity::save(&i)?;
                    i
                }
            };
            let r = Repo::create(&cwd(), id)?;
            println!("started a project in {}", display_path(&r.root));
            r.root.clone()
        }
    };
    let pw = crate::netcli::password("choose a password: ")?;
    let (id, org_name, founder) = client::register(addr, &account, &pw)?;
    if !founder {
        bail!("someone else founded this team a moment ago — run `ehiko join {invite}` again to join it");
    }
    println!("you founded '{org_name}' — you decide on team changes until you invite others");
    show_recovery(&id);
    let mut r = Repo::open(&root, id)?;
    client::save_remote(&r, &Remote { server: addr.into(), relay, server_pub: key, candidate: None })?;
    client::update(&mut r)?;
    if client::reveal_by_majority(&mut r).unwrap_or(false) {
        println!("revealing who wrote an anonymous entry takes a majority vote of all members (change with  ehiko settings auditors)");
    }
    if r.state.head.is_none() {
        let c = crate::ops::changes(&r)?;
        if c.added.is_empty() {
            println!("the project is empty — add files, then  ehiko save \"first version\"");
            if !QUIET_FOUND.load(std::sync::atomic::Ordering::SeqCst) {
                println!("\nteammates join with:\n  ehiko join {invite}");
            }
            return Ok(());
        }
        crate::ops::record(&mut r, "First version", "", false, false)?;
        println!("recorded your files as \"First version\"");
    }
    let (s, _, head) = client::send(&mut r, Some("main"))?;
    if let Submitted::Included(_) = s {
        client::update(&mut r)?;
    }
    println!("uploaded {} as the team's main", vshort(&head));
    if !QUIET_FOUND.load(std::sync::atomic::Ordering::SeqCst) {
        println!("\nteammates join with:\n  ehiko join {invite}");
    }
    Ok(())
}

pub fn vote_host(a: &Args) -> Result<()> {
    let invite = a.arg(0, "invite of the computer that should host (HOST:PORT/KEY)")?;
    let mut r = open_repo()?;
    let (addr, done) = client::vote_host(&mut r, invite)?;
    if done {
        println!("{addr} already hosts this team — this project now talks to it");
        return Ok(());
    }
    println!("voted (anonymously) to move hosting to {addr}");
    println!("once enough people vote, that computer takes over; `ehiko update` then switches to it automatically");
    Ok(())
}

pub fn set_password(_a: &Args) -> Result<()> {
    let r = open_repo()?;
    let pw = crate::netcli::password("new password: ")?;
    client::set_password(&r, &pw)?;
    println!("password set on the team's current host — use it with `ehiko login` on other computers");
    Ok(())
}

pub fn admit(a: &Args) -> Result<()> {
    let name = a.arg(0, "who to let in (their account name)")?;
    let mut groups: Vec<String> = a.pos[1..].iter().flat_map(|g| g.split(',')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if let Some(g) = a.get("--groups") {
        groups.extend(g.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    }
    if groups.is_empty() {
        groups.push("everyone".into());
    }
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let pk = *v.org.pending.get(name).ok_or_else(|| err!("{name} hasn't asked to join yet (they run `ehiko join` with your invite) — or is already in"))?;
    vote_on(&mut r, &v, GovOp::AddMember { account: name.into(), pubkey: pk, groups })
}

fn vote_on(r: &mut Repo, v: &View, op: GovOp) -> Result<()> {
    let rem = client::require_remote(r)?;
    let desc = op.describe();
    let id = op.id();
    v.org.check_op(&op)?;
    client::submit_gov(r, &rem, v, op)?;
    let (v2, _) = client::update(r)?;
    if v2.org.applied_ops.iter().any(|(_, o)| o.id() == id) {
        println!("done: {desc}");
    } else {
        let have = v2.org.gov_votes.get(&(id, v2.org.epoch)).map(|s| s.len()).unwrap_or(0);
        println!("voted for: {desc} ({have} of {} votes — others see it with `ehiko votes`)", v2.org.admin_threshold);
    }
    Ok(())
}

pub fn pending_votes(org: &OrgState) -> Vec<(String, GovOp, usize)> {
    let mut out: Vec<(String, GovOp, usize)> = Vec::new();
    for ((id, epoch), votes) in &org.gov_votes {
        if *epoch == org.epoch && !org.applied_ops.iter().any(|(_, o)| o.id() == *id) {
            if let Some(op) = org.gov_ops.get(id) {
                out.push((hex(&id[..]), op.clone(), votes.len()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn votes(_a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let list = pending_votes(&v.org);
    println!("team changes are decided by {} — each needs {}", group_label(&v.org.gov_group()), plural(v.org.admin_threshold as usize, "vote"));
    if list.is_empty() {
        println!("nothing waiting for votes");
        return Ok(());
    }
    for (i, (_, op, n)) in list.iter().enumerate() {
        println!("  {}. {}  ({n}/{})", i + 1, op.describe(), v.org.admin_threshold);
    }
    println!("vote with:  ehiko vote NUMBER");
    Ok(())
}

pub fn vote(a: &Args) -> Result<()> {
    let which = a.arg(0, "which change (its number from `ehiko votes`)")?;
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let list = pending_votes(&v.org);
    let op = match which.parse::<usize>() {
        Ok(n) if n >= 1 && n <= list.len() => list[n - 1].1.clone(),
        _ => list.iter().find(|(id, _, _)| id.starts_with(which)).map(|x| x.1.clone()).ok_or_else(|| err!("no waiting change {which} — see `ehiko votes`"))?,
    };
    vote_on(&mut r, &v, op)
}

const TEAM_SETTINGS: &[(&str, &str)] = &[
    ("who-decides", "who votes on team changes: admins, any group, or everyone"),
    ("votes-needed", "how many of them must agree"),
    ("auditors", "who can reveal the author of an abusive entry: majority (every member votes) or a list of names"),
    ("unmask-needs", "how many must agree (with majority: more than half of all members)"),
    ("host", "which computer orders the team's messages (HOST:PORT/KEY)"),
    ("ordering", "host: the host orders blocks · validators: vote holders agree, host is the fallback"),
    ("backup-hosts", "computers that take over if the host stays offline (HOST:PORT/KEY,…  --after 10m)"),
    ("ai-model", "the AI model the team agreed on (anyone can still pick their own with  ehiko ai use)"),
];

pub fn settings(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let Some(name) = a.pos.first().map(|s| s.as_str()) else {
        let (v, _) = client::update(&mut r)?;
        let rem = client::require_remote(&r)?;
        let auditors = if v.org.reveal_majority {
            ("majority of all members".into(), crate::chain::OrgState::majority(v.org.members.len()))
        } else {
            v.org.audit_round().map(|x| (x.accounts.join(", "), x.threshold)).unwrap_or(("(not set up)".into(), 0))
        };
        println!("team settings — changing one takes {} from {}", plural(v.org.admin_threshold as usize, "vote"), group_label(&v.org.gov_group()));
        let host = if v.org.host == rem.server_pub { rem.server.clone() } else { v.org.host_address.clone() };
        let vals = [v.org.gov_group(), v.org.admin_threshold.to_string(), auditors.0, auditors.1.to_string(), format!("{host}  (key {})", &hex(&v.org.host)[..16]), if v.org.consensus { "validators".into() } else { "host".into() }, if v.org.backup_hosts.is_empty() { "none".into() } else { format!("{} after {}", v.org.backup_hosts.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>().join(", "), crate::chain::describe_wait(v.org.backup_after_secs)) }, if v.org.team_model.is_empty() { "none".into() } else { v.org.team_model.clone() }];
        for ((k, help), val) in TEAM_SETTINGS.iter().zip(vals.iter()) {
            println!("  {k:<14} {val:<28} {help}");
        }
        println!("\nyour settings (this computer only)");
        println!("  {:<14} {:<28} {}", "relay", rem.relay.clone().unwrap_or_else(|| "off".into()), "connect to the host through this relay");
        println!("  {:<14} {:<28} {}", "model", crate::ai::models::pick(None, Some(&v.org.team_model)).label(), "the AI model you use (change with  ehiko ai use NAME)");
        let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).unwrap_or_default();
        let vote = match client::where_is_my_vote(&r, &v) {
            Some(t) if t == me => "you keep it".to_string(),
            Some(t) => format!("delegated to {t}"),
            None => "not confirmed yet".to_string(),
        };
        println!("  {:<14} {:<28} {}", "vote", vote, "change with  ehiko delegate NAME  or  ehiko delegate me");
        println!("  {:<14} {:<28} {}", "login", "password or file", "set a password on a host with  ehiko password, or keep your recovery password or recovery words");
        println!("\nchange one with:  ehiko settings NAME VALUE");
        return Ok(());
    };
    let value = a.pos.get(1).map(|s| s.as_str()).ok_or_else(|| err!("give a value: ehiko settings {name} VALUE"))?;
    match name {
        "relay" => {
            let mut rem = client::require_remote(&r)?;
            rem.relay = if value == "off" { None } else { Some(value.to_string()) };
            client::save_remote(&r, &rem)?;
            println!("relay {}", if value == "off" { "turned off".into() } else { format!("set to {value}") });
            return Ok(());
        }
        "model" => {
            crate::ai::models::set_default(value)?;
            println!("you now use the AI model '{value}'");
            return Ok(());
        }
        "host" if matches!(value, "none" | "off") => {
            let (v, _) = client::update(&mut r)?;
            if v.org.hostless() {
                println!("the team already runs without a host");
                return Ok(());
            }
            if !v.org.consensus {
                bail!("first let validators agree on blocks:  ehiko settings ordering validators  (each member who holds votes keeps  ehiko validate --background  running)");
            }
            return vote_on(&mut r, &v, GovOp::MoveHost { pubkey: [0u8; 32], address: String::new() });
        }
        "host" => {
            let (addr, done) = client::vote_host(&mut r, value)?;
            if done {
                println!("{addr} already hosts this team");
            } else {
                println!("voted (anonymously) to move hosting to {addr}");
            }
            return Ok(());
        }
        _ => {}
    }
    let (v, _) = client::update(&mut r)?;
    let num = || value.parse::<u32>().map_err(|_| err!("{name} needs a number"));
    let op = match name {
        "who-decides" => GovOp::SetGovernance { group: value.to_string() },
        "votes-needed" => GovOp::SetAdminThreshold { n: num()? },
        "auditors" if matches!(value, "majority" | "everyone" | "all") => GovOp::SetRevealByMajority { on: true },
        "auditors" => {
            let accounts: Vec<String> = value.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let keep = v.org.audit_round().map(|x| x.threshold).unwrap_or(1).min(accounts.len() as u32).max(1);
            GovOp::SetAuditors { accounts, threshold: a.get("--needs").and_then(|n| n.parse().ok()).unwrap_or(keep) }
        }
        "ordering" => match value {
            "validators" | "consensus" => GovOp::SetOrdering { consensus: true },
            "host" => GovOp::SetOrdering { consensus: false },
            other => bail!("ordering is either host or validators, not '{other}'"),
        },
        "backup-hosts" => {
            let after = match a.get("--after") {
                Some(t) => client::parse_every(t)? as u32,
                None => 600,
            };
            let mut hosts = Vec::new();
            if value != "off" && value != "none" {
                for inv in value.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let (addr, key, _) = client::invited_key(inv)?;
                    hosts.push((key, addr));
                }
            }
            GovOp::SetBackupHosts { hosts, after_secs: after }
        }
        "ai-model" => GovOp::SetTeamModel { name: if value == "none" || value == "off" { String::new() } else { value.to_string() } },
        "unmask-needs" if v.org.reveal_majority => bail!("revealing takes a majority vote of all members. To choose a number, name the auditors first:  ehiko settings auditors NAME,NAME"),
        "unmask-needs" => {
            let accounts = v.org.audit_round().map(|x| x.accounts.clone()).ok_or_else(|| err!("set auditors first"))?;
            GovOp::SetAuditors { accounts, threshold: num()? }
        }
        other => bail!("unknown setting '{other}' — run `ehiko settings` to see them all"),
    };
    vote_on(&mut r, &v, op)
}

pub fn propose(_a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (s, _, head) = client::send(&mut r, Some("main"))?;
    match s {
        Submitted::Included(_) => {
            let (v, _) = client::update(&mut r)?;
            println!("proposed {} for main", vshort(&head));
            if let Some(n) = v.pending.iter().position(|p| p.version == head) {
                let ev = v.evaluate(&r, &v.pending[n])?;
                for (g, need) in &ev.requirements.approvals {
                    println!("  needs {} from {g} — has {}", plural(*need as usize, "approval"), ev.counts.get(g).unwrap_or(&0));
                }
                println!("teammates approve it with:  ehiko approve {}", n + 1);
            } else if v.main == Some(head) {
                println!("  it needed no approvals — main is now {}", vshort(&head));
            }
        }
        Submitted::Queued => println!("proposal {}", client::queued_note("handed to a teammate to send")),
    }
    Ok(())
}

pub fn sync(_a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, rep) = client::update(&mut r)?;
    if rep.new_blocks > 0 {
        println!("downloaded and verified {}", plural(rep.new_blocks, "new block"));
    }
    if let Some(m) = rep.caught_up {
        println!("main is now {}", vshort(&m));
    }
    let branch = r.state.current.clone();
    let head = r.state.head;
    if branch != "main" {
        if head.is_some() && v.branches.get(&branch).copied() != head {
            let (s, _, h) = client::send(&mut r, None)?;
            match s {
                Submitted::Included(_) => println!("uploaded {branch} ({})", vshort(&h)),
                Submitted::Queued => println!("upload of {branch}: {}", client::queued_note("queued for the next block")),
            }
        } else {
            println!("{branch} is up to date on the team's host");
        }
    } else if let (Some(h), Some(m)) = (head, v.main) {
        if h != m && !r.is_ancestor(&h, &m)? {
            println!("you have work on main that the team doesn't have yet — run  ehiko share  to send it for review");
        } else {
            println!("everything is in sync");
        }
    } else {
        println!("everything is in sync");
    }
    Ok(())
}

pub fn resolve_number(r: &mut Repo, s: &str) -> Result<String> {
    if let Ok(n) = s.trim_start_matches('#').parse::<usize>() {
        if n >= 1 && n < 1000 && client::load_remote(r)?.is_some() {
            let v = match client::update(r) {
                Ok((v, _)) => v,
                Err(_) => client::replay(r)?,
            };
            let p = v.pending.get(n - 1).ok_or_else(|| err!("there's no proposal #{n} — see `ehiko review`"))?;
            return Ok(hex(&p.version));
        }
    }
    Ok(s.to_string())
}

pub fn status() -> Result<()> {
    let Ok(mut r) = open_repo() else {
        println!("ehiko — code hosting your team runs, with anonymous reviews\n");
        println!("not inside a project. To begin:");
        println!("  ehiko start myproject      a new project on this computer");
        println!("  ehiko join CODE            join a team with the code someone sent you");
        println!("  ehiko invite               (inside a project) get a code for teammates");
        println!("\nall commands: ehiko help    buttons and panels: the Ehiko extension for VS Code");
        return Ok(());
    };
    if crate::guide::recovery_reminder_needed() {
        if crate::guide::old_words_confirmed() {
            println!("! recovery words now have 26 words with a stronger check against typos. If you wrote down 24 words, write down the new list:  ehiko recovery-code");
            println!("  If you use a recovery password, you don't need the words:  ehiko recovery-code --password  hides this\n");
        } else {
            println!("! keep your recovery words safe: run  ehiko recovery-code  (then  ehiko recovery-code --saved)\n");
        }
    }
    let c = crate::ops::changes(&r)?;
    let n = c.added.len() + c.changed.len() + c.removed.len();
    println!("{} — on {}{}", r.root.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), r.state.current, r.state.head.map(|h| format!(" at {}", vshort(&h))).unwrap_or_default());
    let mut next: Vec<String> = Vec::new();
    if r.state.merging.is_some() {
        next.push("finish combining: fix the marked files, then  ehiko record \"combine\"  (or  ehiko combine --abort)".into());
    } else if r.state.moving.is_some() {
        next.push("finish moving: fix the marked files, then  ehiko move --continue  (or  ehiko move --abort)".into());
    } else if n > 0 {
        println!("  {} changed since your last record", plural(n, "file"));
        next.push("save them:  ehiko save \"what you did\"   (see them:  ehiko changes)".into());
    }
    match client::load_remote(&r)? {
        None => {
            if r.state.head.is_some() && n == 0 {
                next.push("work with others:  ehiko invite   (gives you a short code to send)".into());
            }
        }
        Some(rem) => {
            let online = client::fetch(&mut r, &rem).is_ok();
            let v = client::replay(&mut r)?;
            if let Some(addr) = client::follow_host(&mut r, &v)? {
                println!("  hosting moved to {addr} — switched to it");
            }
            if !online {
                println!("  (couldn't reach the team's host — showing what this computer last saw)");
            }
            println!("  team host {}{}", crate::net::describe(&rem.server), if v.org.host == rem.server_pub { "" } else { "  (hosting has moved — run ehiko update)" });
            if let Some(pid) = crate::guide::background_pid(&r.root) {
                println!("  this computer hosts the team in the background (process {pid})");
            }
            let me = r.id.public();
            let account = v.org.account_of(&me).map(|s| s.to_string());
            if !v.pending.is_empty() {
                println!("  {} open", plural(v.pending.len(), "proposal"));
                next.push("look at proposals:  ehiko review   approve one:  ehiko approve NUMBER".into());
            }
            if account.as_ref().is_some_and(|acc| v.org.in_group(acc, &v.org.gov_group())) {
                let p = pending_votes(&v.org).len();
                if p > 0 {
                    println!("  {} waiting for votes", plural(p, "team change"));
                    next.push("vote:  ehiko votes".into());
                }
                if !v.org.pending.is_empty() {
                    let names: Vec<&String> = v.org.pending.keys().collect();
                    println!("  waiting to join: {}", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
                    next.push(format!("let them in:  ehiko admit {}", names[0]));
                }
            }
            if r.state.current == "main" {
                if let (Some(h), Some(m)) = (r.state.head, v.main) {
                    if h != m && n == 0 && !r.is_ancestor(&h, &m)? {
                        next.push("share your work with the team:  ehiko share".into());
                    }
                }
            } else if n == 0 && r.state.head.is_some() && v.branches.get(&r.state.current).copied() != r.state.head {
                next.push("share this idea:  ehiko share   bring it into main:  ehiko switch main  then  ehiko combine IDEA".into());
            }
            next.push("get the team's latest:  ehiko sync".into());
        }
    }
    if next.is_empty() {
        println!("  nothing to do");
    } else {
        println!("\nnext:");
        for x in next {
            println!("  {x}");
        }
    }
    Ok(())
}

pub fn delegate(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let Some(target) = a.pos.first() else {
        let (v, _) = client::update(&mut r)?;
        let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).unwrap_or_default();
        match client::where_is_my_vote(&r, &v) {
            Some(t) if t == me => println!("you keep your own vote"),
            Some(t) => println!("your vote is delegated to {t}"),
            None => println!("your vote hasn't been confirmed for this period yet — `ehiko update` does it"),
        }
        let w = v.org.weights();
        println!("you currently hold {} (yours plus any delegated to you)", plural(w.get(&me).copied().unwrap_or(0) as usize, "vote"));
        println!("change it:  ehiko delegate NAME   take it back:  ehiko delegate me");
        return Ok(());
    };
    let (v, _) = client::update(&mut r)?;
    let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).ok_or_else(|| err!("you're not a member of this team yet"))?;
    let to = if target == "me" || target == "--revoke" { me.clone() } else { target.clone() };
    client::delegate(&mut r, &to)?;
    if to == me {
        println!("you keep your vote — it counts while you run  ehiko validate");
    } else {
        println!("your vote now goes to {to}, so {to} holds one more");
    }
    Ok(())
}

pub fn validators(_a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let w = v.org.weights();
    let total: u64 = w.values().sum();
    println!("{}", if v.org.in_consensus() { "validators agree on every block; the host only steps in as a fallback" } else if v.org.consensus { "validators are switched on, but no votes are confirmed yet — the host orders blocks" } else { "the host orders blocks (switch with  ehiko settings ordering validators)" });
    if total == 0 {
        println!("no votes confirmed yet");
        return Ok(());
    }
    println!("\n  {:<16} {:>6}  {}", "member", "votes", "validator node");
    for (acc, n) in &w {
        let node = v.org.validators.get(acc).map(|(a, _)| a.clone()).unwrap_or_else(|| "not running — these votes can't help agree".into());
        println!("  {acc:<16} {n:>6}  {node}");
    }
    if let Ok(b) = client::load_block(&r, client::stored_height(&r)) {
        let how = match &b.cert {
            crate::chain::Cert::Commit { sigs, .. } => format!("agreed by validators ({} signed)", sigs.len()),
            crate::chain::Cert::Fallback { sigs } => format!("signed by the host as a fallback ({} asked for it)", plural(sigs.len(), "validator")),
            crate::chain::Cert::None => "signed by the host".into(),
        };
        println!("latest block #{}: {how}", b.height);
    }
    let online: u64 = w.iter().filter(|(a, _)| v.org.validators.contains_key(*a)).map(|(_, n)| n).sum();
    println!("\n{} in all; a block needs at least {} — members with a validator hold {online}", plural(total as usize, "vote"), total * 2 / 3 + 1);
    if let Some((big, n)) = w.iter().max_by_key(|(_, n)| **n) {
        if *n * 3 >= total && w.len() > 1 {
            println!("note: {big} holds a third or more of the votes; if they go offline the team can't even fall back to the host");
        }
    }
    Ok(())
}

fn validator_pid(root: &std::path::Path) -> Option<u32> {
    let pid: u32 = fs::read_to_string(root.join(".ehiko").join("validator.pid")).ok()?.trim().parse().ok()?;
    let alive = if cfg!(windows) {
        std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string())).unwrap_or(false)
    } else {
        std::path::Path::new(&format!("/proc/{pid}")).exists() || std::process::Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    };
    alive.then_some(pid)
}

fn validate_background(a: &Args) -> Result<()> {
    let root = crate::repo::find_root(&cwd())?;
    let log = root.join(".ehiko").join("validator.log");
    if a.has("--stop") {
        match validator_pid(&root) {
            Some(pid) => {
                if cfg!(windows) {
                    std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status()?;
                } else {
                    std::process::Command::new("kill").arg(pid.to_string()).status()?;
                }
                let _ = fs::remove_file(root.join(".ehiko").join("validator.pid"));
                println!("stopped the validator on this computer");
            }
            None => println!("no validator is running in the background for this project"),
        }
        return Ok(());
    }
    if let Some(pid) = validator_pid(&root) {
        println!("the validator already runs in the background (process {pid})");
        return Ok(());
    }
    let data = root.join(".ehiko").join("validator");
    fs::create_dir_all(&data)?;
    let port = match a.get("--listen").and_then(|l| l.rsplit(':').next()).and_then(|p| p.parse::<u16>().ok()) {
        Some(p) => p,
        None => match fs::read_to_string(data.join("port")).ok().and_then(|p| p.trim().parse::<u16>().ok()) {
            Some(p) => p,
            None => std::net::TcpListener::bind("0.0.0.0:0")?.local_addr()?.port(),
        },
    };
    fs::write(data.join("port"), port.to_string())?;
    let bind = std::env::var("EHIKO_HOST_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.arg("validate").arg("--listen").arg(format!("{bind}:{port}"));
    for f in ["--public", "--block-ms"] {
        if let Some(v) = a.get(f) {
            c.arg(f).arg(v);
        }
    }
    let f = fs::File::create(&log)?;
    c.current_dir(&root).stdin(std::process::Stdio::null()).stdout(f.try_clone()?).stderr(f);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    crate::util::private_std_handles();
    let child = c.spawn()?;
    fs::write(root.join(".ehiko").join("validator.pid"), child.id().to_string())?;
    let wait = crate::util::spin("starting the validator");
    let start = Instant::now();
    loop {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            bail!("the validator didn't start — see {}", display_path(&log));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    wait.done();
    println!("validating in the background on port {port}");
    println!("log: {}   stop:  ehiko validate --stop", display_path(&log));
    Ok(())
}

pub fn validate(a: &Args) -> Result<()> {
    if a.has("--background") || a.has("--stop") {
        return validate_background(a);
    }
    let mut r = open_repo()?;
    client::require_remote(&r)?;
    let listen = a.get("--listen").unwrap_or("0.0.0.0:7090").to_string();
    let port = listen.rsplit(':').next().unwrap_or("7090").to_string();
    let public = match a.get("--public") {
        Some(p) => p.to_string(),
        None if listen.starts_with("0.0.0.0") => format!("{}:{port}", lan_ip()),
        None => listen.clone(),
    };
    let data = r.dot.join("validator");
    fs::create_dir_all(data.join("blocks"))?;
    let nk = crate::consensus::node_key(&data)?;
    let v = match client::update(&mut r) {
        Ok((v, _)) => v,
        Err(e) => {
            println!("couldn't reach the team right now ({}); starting from the history on this computer", e.0);
            client::replay(&mut r)?
        }
    };
    let rem = client::require_remote(&r)?;
    let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).ok_or_else(|| err!("you're not a member of this team yet"))?;
    if v.org.validators.get(&me) != Some(&(public.clone(), nk.public)) {
        match client::submit_signed(&rem, &r.id.key, crate::chain::SignedBody::ValidatorAddress { address: public.clone(), node_key: nk.public }) {
            Ok(_) => println!("published your validator address {public}"),
            Err(e) => println!("couldn't publish your validator address yet ({}); run this again when teammates are online", e.0),
        }
    }
    let v = client::update(&mut r).map(|(v, _)| v).or_else(|_| client::replay(&mut r))?;
    let chain = r.dot.join("chain");
    for e in fs::read_dir(&chain)?.flatten() {
        let dst = data.join("blocks").join(e.file_name());
        if !dst.exists() && !e.file_name().to_string_lossy().ends_with(".tmp") {
            fs::copy(e.path(), dst)?;
        }
    }
    let held = v.org.weights().get(&me).copied().unwrap_or(0);
    let rem = client::require_remote(&r)?;
    println!("validator for '{me}' listening on {listen} — you hold {}", plural(held as usize, "vote"));
    if !v.org.consensus {
        println!("the team still lets the host order blocks; switch with  ehiko settings ordering validators");
    }
    println!("keep this running; Ctrl-C stops it (your votes then can't help agree until you start it again)");
    let base = a.get("--block-ms").and_then(|v| v.parse().ok()).unwrap_or(1000);
    let key = crate::crypto::ed25519::SigningKey::from_seed(&r.id.key.seed());
    crate::consensus::run_validator(key, crate::consensus::ValidatorOptions { data, listen, host: Some(rem.server.clone()), base_ms: base, org: me })
}

pub fn watch(a: &Args) -> Result<()> {
    let every = a.get("--every").and_then(|v| v.parse::<u64>().ok()).unwrap_or(30).max(5);
    let mut r = open_repo()?;
    client::require_remote(&r)?;
    println!("keeping {} in sync every {every}s — Ctrl-C stops", r.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let mut last_open = usize::MAX;
    loop {
        if let Err(e) = r.reload() {
            eprintln!("couldn't read the project: {e} — will retry");
            std::thread::sleep(Duration::from_secs(every));
            continue;
        }
        match client::update(&mut r) {
            Ok((v, rep)) => {
                if rep.new_blocks > 0 {
                    println!("verified {}", plural(rep.new_blocks, "new block"));
                }
                if let Some(m) = rep.caught_up {
                    println!("main is now {}", vshort(&m));
                }
                if v.pending.len() != last_open {
                    if v.pending.len() > 0 {
                        println!("{} waiting for review (ehiko review)", plural(v.pending.len(), "proposal"));
                    }
                    last_open = v.pending.len();
                }
            }
            Err(e) => eprintln!("couldn't reach the team: {e} — will retry"),
        }
        std::thread::sleep(Duration::from_secs(every));
    }
}
