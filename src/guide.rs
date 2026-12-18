use crate::cli::{cwd, open_repo, Args};
use crate::client::{self, Submitted};
use crate::identity::{self, Identity};
use crate::repo::{vshort, Repo};
use crate::util::{display_path, Result};
use crate::{bail, err};
use std::fs;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn interactive() -> bool {
    std::env::var("EHIKO_INTERACTIVE").is_ok_and(|v| v == "1") || (std::io::stdin().is_terminal() && std::io::stdout().is_terminal())
}

pub fn ask(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn choose(prompt: &str, options: &[&str]) -> Result<usize> {
    for (i, o) in options.iter().enumerate() {
        eprintln!("  {}  {o}", i + 1);
    }
    for _ in 0..3 {
        let a = ask(prompt)?;
        if let Ok(n) = a.parse::<usize>() {
            if n >= 1 && n <= options.len() {
                return Ok(n - 1);
            }
        }
        if a.is_empty() {
            bail!("no answer given");
        }
        eprintln!("type a number from 1 to {}", options.len());
    }
    bail!("no valid answer");
}

pub const PRESETS: &[(&str, &str, &str)] = &[
    ("just-me", "Just me", "* everyone everyone 0\n"),
    ("small-team", "Small team — any teammate can approve a change", "* everyone everyone 1\n"),
    ("company", "Company — 2 approvals, admins decide team changes", "* everyone everyone 2\nehiko.policy admins admins 2\n"),
    ("open-source", "Open source — everyone votes on team changes", "* everyone everyone 1\nehiko.policy everyone everyone 3\n"),
];

pub fn preset_policy(name: &str) -> Result<&'static str> {
    PRESETS.iter().find(|(n, _, _)| *n == name).map(|(_, _, p)| *p).ok_or_else(|| {
        let names: Vec<&str> = PRESETS.iter().map(|(n, _, _)| *n).collect();
        err!("unknown preset '{name}' — pick one of: {}", names.join(", "))
    })
}

pub fn apply_preset(root: &Path, name: &str) -> Result<()> {
    let pol = preset_policy(name)?;
    let p = root.join(crate::policy::FILE);
    if !p.exists() {
        fs::write(&p, pol)?;
    }
    fs::write(root.join(".ehiko").join("preset"), name)?;
    Ok(())
}

pub fn start_project(dir: &Path, preset: Option<&str>) -> Result<Repo> {
    fs::create_dir_all(dir)?;
    let id = if identity::exists() {
        identity::load()?
    } else {
        let id = Identity::generate("local");
        identity::save(&id)?;
        id
    };
    let mut r = Repo::create(dir, id)?;
    if dir.join(".git").exists() {
        if let Ok(out) = crate::gitio::import(&mut r, dir) {
            crate::gitio::print_import(&out);
        }
    }
    if let Some(p) = preset {
        apply_preset(&r.root, p)?;
    }
    Ok(r)
}

pub fn wizard() -> Result<()> {
    eprintln!("ehiko — code hosting your team runs, with anonymous reviews\n");
    eprintln!("What do you want to do?");
    let pick = choose("choose 1, 2 or 3: ", &["Start a new project", "Join a team (you got a code like tiger-maple-river-4821)", "Practice first (watch a practice team review a change on this computer, then try things yourself)"])?;
    match pick {
        0 => wizard_start(),
        1 => {
            let code = ask("paste the code: ")?;
            if code.is_empty() {
                bail!("no code given");
            }
            let a = Args::parse(&[code])?;
            crate::easy::join(&a)
        }
        _ => {
            crate::practice::team_tour()?;
            practice()
        }
    }
}

fn wizard_start() -> Result<()> {
    let here = cwd();
    let here_name = here.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = ask(&format!("folder for the project (Enter = this folder, {here_name}): "))?;
    let dir = if name.is_empty() { here.clone() } else { here.join(&name) };
    eprintln!("\nWho will work on it?");
    let options: Vec<&str> = PRESETS.iter().map(|(_, label, _)| *label).collect();
    let p = choose("choose 1-4: ", &options)?;
    let preset = PRESETS[p].0;
    let mut r = start_project(&dir, Some(preset))?;
    println!("started a project in {}", display_path(&r.root));
    let c = crate::ops::changes(&r)?;
    if r.state.head.is_none() && !c.added.is_empty() {
        crate::ops::record(&mut r, "First version", "", false, false)?;
        println!("saved your files as \"First version\"");
    }
    if preset == "just-me" {
        println!("\nnext: edit your files, then  ehiko save \"what you did\"   (just  ehiko  shows where you are)");
        return Ok(());
    }
    let go = ask("\ninvite teammates now? [Y/n]: ")?;
    if go.eq_ignore_ascii_case("n") || go.eq_ignore_ascii_case("no") {
        println!("next: when you're ready, run  ehiko invite  in {}", display_path(&r.root));
        return Ok(());
    }
    std::env::set_current_dir(&r.root)?;
    invite(&Args::parse(&[])?)
}

pub fn practice() -> Result<()> {
    let mut dir = cwd().join("ehiko-practice");
    let mut n = 2;
    while dir.exists() {
        dir = cwd().join(format!("ehiko-practice-{n}"));
        n += 1;
    }
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("README.md"), "# My practice project\n\nChange this line, then run: ehiko save \"my first change\"\n")?;
    fs::write(dir.join("notes.txt"), "ideas:\n- \n")?;
    let mut r = start_project(&dir, Some("just-me"))?;
    crate::ops::record(&mut r, "First version", "", false, false)?;
    let folder = dir.file_name().unwrap().to_string_lossy().to_string();
    println!("made a practice project in {folder} — nothing in it is shared.\n");
    println!("try these, one at a time:");
    println!("  cd {folder}");
    println!("  (change README.md in any editor)");
    println!("  ehiko                          see what changed and what to do next");
    println!("  ehiko save \"my first change\"   save a version");
    println!("  ehiko history                  see every saved version");
    println!("  ehiko undo                     take back the last thing you did");
    println!("  ehiko idea try-something       work on a side idea without touching main");
    println!("\ndelete the folder when you're done.");
    Ok(())
}

fn pid_alive(pid: u32) -> bool {
    if cfg!(windows) {
        Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string())).unwrap_or(false)
    } else {
        Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }
}

fn host_dir(root: &Path) -> PathBuf {
    root.join(".ehiko").join("host")
}

pub fn ignore(a: &Args) -> Result<()> {
    let root = crate::repo::find_root(&crate::cli::cwd())?;
    let file = root.join(".ehikoignore");
    let mut lines: Vec<String> = fs::read_to_string(&file).unwrap_or_default().lines().map(|l| l.to_string()).collect();
    if a.has("--list") || (a.pos.is_empty() && a.get("--remove").is_none()) {
        let pats: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).collect();
        if pats.is_empty() {
            println!("ehiko doesn't skip anything yet (besides editor lock files and .gitignore entries)");
            println!("add some with:  ehiko ignore node_modules/ \"*.log\"");
        } else {
            println!("ehiko leaves these alone (from .ehikoignore):");
            for p in pats {
                println!("  {p}");
            }
        }
        return Ok(());
    }
    if let Some(gone) = a.get("--remove") {
        let before = lines.len();
        lines.retain(|l| l.trim() != gone.trim());
        if lines.len() == before {
            bail!("'{gone}' isn't in .ehikoignore");
        }
        fs::write(&file, lines.join("\n") + if lines.is_empty() { "" } else { "\n" })?;
        println!("ehiko tracks {gone} again");
        return Ok(());
    }
    let mut added = Vec::new();
    for p in &a.pos {
        let p = p.trim().replace('\\', "/");
        if p.is_empty() || p.contains('\n') {
            continue;
        }
        if !lines.iter().any(|l| l.trim() == p) {
            lines.push(p.clone());
            added.push(p);
        }
    }
    fs::write(&file, lines.join("\n") + "\n")?;
    if added.is_empty() {
        println!("those are already ignored");
    } else {
        println!("ehiko will leave {} alone (saved in .ehikoignore){}", added.join(", "), if open_repo().ok().and_then(|r| r.head_flat().ok()).is_some_and(|h| h.keys().any(|k| added.iter().any(|p| k == p || k.starts_with(&format!("{}/", p.trim_end_matches('/')))))) { " — it was saved before, so your next save stops tracking it; the files stay on your computer" } else { "" });
    }
    Ok(())
}

pub fn peers(_a: &Args) -> Result<()> {
    let root = crate::repo::find_root(&crate::cli::cwd())?;
    let hd = host_dir(&root);
    if !crate::mesh::enabled() {
        println!("the peer network is off on this computer (turn it on with  ehiko config mesh on)");
        return Ok(());
    }
    let host_key = open_repo().ok().and_then(|r| client::load_remote(&r).ok().flatten()).map(|r| r.server_pub);
    let running = background_pid(&root).is_some();
    println!("peer network: {}", if running { "this computer takes part (it keeps a copy of the history and passes things on)" } else { "this computer isn't taking part right now — start it with  ehiko host --background" });
    let st = crate::mesh::read_reach(&hd);
    match st.reachable {
        Some(true) => println!("reachable from the internet at {}{}", st.public.join(", "), if st.upnp.as_deref().is_some_and(|u| !u.starts_with("not")) { " (your router opened the port automatically)" } else { "" }),
        Some(false) if !st.via.is_empty() => println!("not reachable directly — teammates reach this computer through {} ({} the router can't open a port{})", st.via.join(" and "), plural(st.via.len(), "teammate's computer"), st.upnp.as_deref().filter(|u| u.starts_with("not")).map(|u| format!(": {}", u.trim_start_matches("not available: "))).unwrap_or_default()),
        Some(false) => println!("not reachable from other networks yet — it will pass through a teammate's computer once one that is reachable comes online"),
        None if running => println!("checking whether teammates elsewhere can reach this computer…"),
        None => {}
    }
    let mut peers = crate::mesh::saved_peers(&hd);
    if peers.is_empty() {
        if let Ok(r) = open_repo() {
            peers = client::load_peers(&r);
        }
    }
    if peers.is_empty() {
        println!("no teammates' computers known yet — they appear after syncing with a team");
        return Ok(());
    }
    println!("teammates' computers known: {}", peers.len());
    for (a, k) in peers.iter().take(20) {
        let label = if Some(*k) == host_key { "  (the team's host)" } else { "" };
        println!("  {}{label}", crate::net::describe(a));
    }
    Ok(())
}

fn plural(n: usize, w: &str) -> String {
    if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") }
}

pub fn background_pid(root: &Path) -> Option<u32> {
    let pid: u32 = fs::read_to_string(root.join(".ehiko").join("host.pid")).ok()?.trim().parse().ok()?;
    pid_alive(pid).then_some(pid)
}

fn choose_port(root: &Path) -> u16 {
    let pf = host_dir(root).join("port");
    if let Some(p) = fs::read_to_string(&pf).ok().and_then(|s| s.trim().parse().ok()) {
        return p;
    }
    let p = if std::net::TcpListener::bind("0.0.0.0:7070").is_ok() { 7070 } else { std::net::TcpListener::bind("0.0.0.0:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(7070) };
    let _ = fs::create_dir_all(host_dir(root));
    let _ = fs::write(&pf, p.to_string());
    p
}

pub fn host_background(root: &Path, extra: &[String]) -> Result<String> {
    let port = std::env::var("EHIKO_HOST_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| choose_port(root));
    let _ = fs::create_dir_all(host_dir(root));
    let _ = fs::write(host_dir(root).join("port"), port.to_string());
    let public = format!("{}:{port}", crate::easy::lan_ip());
    if let Some(pid) = background_pid(root) {
        return Ok(format!("{public} (already running, process {pid})"));
    }
    let log = root.join(".ehiko").join("host.log");
    let f = fs::File::create(&log)?;
    let mut c = Command::new(std::env::current_exe()?);
    let bind = std::env::var("EHIKO_HOST_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    c.arg("host").arg("--listen").arg(format!("{bind}:{port}")).args(extra).current_dir(root).stdin(Stdio::null()).stdout(f.try_clone()?).stderr(f);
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
    fs::write(root.join(".ehiko").join("host.pid"), child.id().to_string())?;
    let start = Instant::now();
    loop {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        if start.elapsed() > Duration::from_secs(20) {
            bail!("the host didn't start — see {}", display_path(&log));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(public)
}

pub fn host_stop(root: &Path) -> Result<bool> {
    let Some(pid) = background_pid(root) else { return Ok(false) };
    if cfg!(windows) {
        Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    } else {
        Command::new("kill").arg(pid.to_string()).status()?;
    }
    let _ = fs::remove_file(root.join(".ehiko").join("host.pid"));
    Ok(true)
}

fn server_public(root: &Path) -> Result<[u8; 32]> {
    let b = fs::read(host_dir(root).join("server.key")).map_err(|_| err!("this computer doesn't host the team"))?;
    let seed: [u8; 32] = b.get(..32).and_then(|s| s.try_into().ok()).ok_or_else(|| err!("bad server.key"))?;
    Ok(crate::crypto::ed25519::SigningKey::from_seed(&seed).public)
}

pub fn invite(a: &Args) -> Result<()> {
    let root = crate::repo::find_root(&cwd())?;
    let hours: u64 = a.get("--hours").and_then(|h| h.parse().ok()).unwrap_or(7 * 24).clamp(1, 7 * 24);
    let relay = a.get("--relay").map(|s| s.to_string()).or_else(|| crate::invite::relays(None).into_iter().next());
    let has_remote = { let r = open_repo()?; client::load_remote(&r)?.is_some() };
    let (org, key, addrs) = if !has_remote {
        let mut extra = Vec::new();
        if let Some(r) = &relay {
            extra.push("--relay".to_string());
            extra.push(r.clone());
        }
        let public = host_background(&root, &extra)?;
        let addr = public.split(' ').next().unwrap_or(&public).to_string();
        println!("hosting the team from this computer in the background ({addr})");
        let key = server_public(&root)?;
        let mut addrs = vec![addr.clone()];
        if let Some(r) = &relay {
            addrs.push(crate::relay::route(r, &key));
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Ok(t) = fs::read_to_string(host_dir(&root).join("addresses")) {
                let list: Vec<String> = t.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    let mut merged = vec![format!("127.0.0.1:{}", addr.rsplit(':').next().unwrap_or("7070"))];
                    merged.extend(list.clone());
                    let reach = merged.join("|");
                    let line = crate::server::invite_line(&reach, &key);
                    crate::easy::QUIET_FOUND.store(true, std::sync::atomic::Ordering::SeqCst);
                    crate::easy::join(&Args::parse(&[line])?)?;
                    apply_team_preset(&root)?;
                    let org = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "team".into());
                    return finish_invite(&root, hours, relay, org, key, list);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let line = crate::server::invite_line(&addrs.join("|"), &key);
        crate::easy::QUIET_FOUND.store(true, std::sync::atomic::Ordering::SeqCst);
        crate::easy::join(&Args::parse(&[line])?)?;
        apply_team_preset(&root)?;
        let org = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "team".into());
        (org, key, addrs)
    } else {
        let r = open_repo()?;
        let rem = client::require_remote(&r)?;
        let mine = host_dir(&root).join("server.key").exists() && server_public(&root).ok() == Some(rem.server_pub);
        if mine && background_pid(&root).is_none() && crate::net::hello(&rem.server).is_err() {
            let mut extra = Vec::new();
            if let Some(rl) = &relay {
                extra.push("--relay".to_string());
                extra.push(rl.clone());
            }
            let public = host_background(&root, &extra)?;
            println!("this computer hosts the team, so it started hosting again in the background ({})", public.split(' ').next().unwrap_or(&public));
        }
        let (k, org) = crate::net::hello(&rem.server).unwrap_or((rem.server_pub, "team".into()));
        let mut addrs: Vec<String> = match fs::read_to_string(host_dir(&root).join("addresses")) {
            Ok(t) if host_dir(&root).join("server.key").exists() && server_public(&root).ok() == Some(k) => t.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            _ => rem.server.split('|').filter(|s| !s.starts_with("127.0.0.1:")).map(|s| s.to_string()).collect(),
        };
        if addrs.is_empty() {
            addrs = rem.server.split('|').map(|s| s.to_string()).collect();
        }
        if let Some(rl) = &relay {
            let route = crate::relay::route(rl, &k);
            if host_dir(&root).join("server.key").exists() && !addrs.contains(&route) {
                addrs.push(route);
            }
        }
        (org, k, addrs)
    };
    finish_invite(&root, hours, relay, org, key, addrs)
}

fn finish_invite(root: &Path, hours: u64, relay: Option<String>, org: String, key: [u8; 32], addrs: Vec<String>) -> Result<()> {
    let root = root.to_path_buf();
    let code = crate::invite::new_code();
    let expires = crate::invite::now_secs() + hours * 3600;
    let inv = crate::invite::Invite { org: org.clone(), key, addrs: addrs.clone(), expires };
    let mut ways = Vec::new();
    if host_dir(&root).join("server.key").exists() && server_public(&root).ok() == Some(key) {
        crate::invite::add_code(&host_dir(&root), &code, expires)?;
        if crate::invite::lan_enabled() {
            ways.push("on this network".to_string());
        } else {
            ways.push("by asking this computer".to_string());
        }
    }
    if let Some(r) = &relay {
        match crate::invite::publish(&code, &inv, r) {
            Ok(()) => ways.push(format!("through the relay {r}")),
            Err(e) => eprintln!("couldn't publish the code to the relay: {e}"),
        }
    }
    let mut hinted = Vec::new();
    if host_dir(&root).join("server.key").exists() && server_public(&root).ok() == Some(key) {
        let hd = host_dir(&root);
        if let Ok(port) = fs::read_to_string(hd.join("port")) {
            let _ = crate::invite::publish(&code, &inv, &format!("127.0.0.1:{}", port.trim()));
        }
        for hub in crate::mesh::public_hubs(&hd) {
            if crate::invite::publish(&code, &inv, &hub).is_ok() {
                hinted.push(hub);
            }
        }
    }
    let line = crate::server::invite_line(&addrs.join("|"), &key);
    if !hinted.is_empty() {
        let link = crate::invite::with_hints(&code, &hinted);
        println!("\nteammates join with:\n\n    ehiko join {code}\n");
        println!("from another network, send them this link instead (it says where to find the team — no server needed):\n\n    ehiko://join/{link}\n");
        println!("or the same as a command:  ehiko join {link}");
        println!("the code works for {}.", if hours % 24 == 0 { format!("{} day{}", hours / 24, if hours / 24 == 1 { "" } else { "s" }) } else { format!("{hours} hours") });
        if background_pid(&root).is_some() {
            println!("\nthis computer keeps hosting in the background — stop with  ehiko host --stop");
        }
        return Ok(());
    }
    if ways.is_empty() {
        println!("\nteammates join with:\n  ehiko join {line}");
        println!("\n(short codes need this computer to be the host, or a relay: ehiko config relay ADDRESS)");
        return Ok(());
    }
    println!("\nteammates join with:\n\n    ehiko join {code}\n");
    println!("the code works for {} {}.", if hours % 24 == 0 { format!("{} day{}", hours / 24, if hours / 24 == 1 { "" } else { "s" }) } else { format!("{hours} hours") }, ways.join(" and "));
    println!("if it can't be found, they can use the full line instead:\n  ehiko join {line}");
    if background_pid(&root).is_some() {
        println!("\nthis computer keeps hosting in the background — stop with  ehiko host --stop");
    }
    Ok(())
}

fn apply_team_preset(root: &Path) -> Result<()> {
    let preset = fs::read_to_string(root.join(".ehiko").join("preset")).unwrap_or_default();
    if preset.trim() != "open-source" {
        return Ok(());
    }
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let rem = client::require_remote(&r)?;
    client::submit_gov(&r, &rem, &v, crate::chain::GovOp::SetGovernance { group: "everyone".into() })?;
    client::update(&mut r)?;
    println!("team changes are decided by everyone (open-source preset)");
    Ok(())
}

pub fn save(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let mut msg = a.get2("-m", "--message").map(|s| s.to_string()).unwrap_or_else(|| a.pos.join(" "));
    let c = crate::ops::changes(&r)?;
    let n = c.added.len() + c.changed.len() + c.removed.len();
    let merging = r.state.merging.is_some();
    if n > 0 || merging {
        if msg.trim().is_empty() {
            if interactive() {
                msg = ask("what did you change? ")?;
            }
            if msg.trim().is_empty() {
                bail!("say what you changed: ehiko save \"what you did\"");
            }
        }
        let id = crate::ops::record(&mut r, &msg, "", false, false)?;
        println!("saved \"{msg}\" ({})", vshort(&id));
    }
    let Some(_) = client::load_remote(&r)? else {
        if n == 0 && !merging {
            println!("nothing new to save");
        } else {
            println!("(saved on this computer only — run  ehiko invite  to work with others)");
        }
        return Ok(());
    };
    if crate::config::get_or_default("autoshare") == "off" && !a.has("--share") {
        if n > 0 || merging {
            println!("(saved on this computer — share it with  ehiko share)");
        } else {
            println!("nothing new to save");
        }
        return Ok(());
    }
    match share_current(&mut r) {
        Ok(msg) => println!("{msg}"),
        Err(e) => {
            if n == 0 && !merging {
                println!("nothing new to save");
            } else {
                println!("saved on this computer, but couldn't share it yet: {e}\n(run  ehiko share  later)");
            }
        }
    }
    Ok(())
}

fn share_current(r: &mut Repo) -> Result<String> {
    let branch = r.state.current.clone();
    let (v, _) = client::update(r)?;
    let Some(head) = r.state.head else { return Ok("nothing to share yet".into()) };
    if branch == "main" {
        if v.main == Some(head) || v.main.is_some_and(|m| r.is_ancestor(&head, &m).unwrap_or(false)) {
            return Ok("everything is shared".into());
        }
        if v.pending.iter().any(|p| p.version == head) {
            return Ok("already waiting for review (see  ehiko review)".into());
        }
        let (s, _, head) = client::send(r, Some("main"))?;
        if let Submitted::Queued = s {
            return Ok(client::queued_note("handed to a teammate to send"));
        }
        let (v, _) = client::update(r)?;
        if v.main == Some(head) {
            return Ok("shared — it's on the team's main now".into());
        }
        if let Some(i) = v.pending.iter().position(|p| p.version == head) {
            let ev = v.evaluate(r, &v.pending[i])?;
            let need: Vec<String> = ev.requirements.approvals.iter().map(|(g, n)| format!("{n} from {g}")).collect();
            return Ok(format!("shared for review as #{} — needs {} (teammates approve with  ehiko approve {})", i + 1, if need.is_empty() { "nothing".into() } else { need.join(", ") }, i + 1));
        }
        Ok("shared".into())
    } else {
        if v.branches.get(&branch) == Some(&head) {
            return Ok(format!("your idea '{branch}' is already shared"));
        }
        let (s, _, _) = client::send(r, None)?;
        Ok(match s {
            Submitted::Included(_) => format!("shared your idea '{branch}' with the team (when it's ready:  ehiko switch main  then  ehiko combine {branch})"),
            Submitted::Queued => client::queued_note(&format!("your idea '{branch}' is queued to be shared")),
        })
    }
}

pub fn share(_a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let c = crate::ops::changes(&r)?;
    if !c.added.is_empty() || !c.changed.is_empty() || !c.removed.is_empty() {
        println!("(you have unsaved changes — they aren't included; save them with  ehiko save \"...\")");
    }
    client::require_remote(&r)?;
    println!("{}", share_current(&mut r)?);
    Ok(())
}

pub fn idea(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let Some(name) = a.pos.first() else {
        return ideas(a);
    };
    if r.state.branches.contains_key(name) {
        crate::ops::switch(&mut r, name)?;
        println!("now working on '{name}'");
    } else {
        if r.state.head.is_none() {
            bail!("save something first:  ehiko save \"first version\"");
        }
        crate::ops::branch_create(&mut r, name)?;
        crate::ops::switch(&mut r, name)?;
        println!("started the idea '{name}' — main stays as it was");
        println!("save as usual; when it's ready:  ehiko switch main  then  ehiko combine {name}");
    }
    Ok(())
}

pub fn ideas(_a: &Args) -> Result<()> {
    let r = open_repo()?;
    if r.state.branches.is_empty() {
        println!("* {} (nothing saved yet)", r.state.current);
    }
    for (b, id) in &r.state.branches {
        println!("{} {b}  {}", if *b == r.state.current { "*" } else { " " }, vshort(id));
    }
    println!("\nstart one:  ehiko idea NAME    go to one:  ehiko switch NAME");
    Ok(())
}

pub struct Region {
    pub mine: Vec<String>,
    pub theirs: Vec<String>,
    pub mine_label: String,
    pub theirs_label: String,
}

pub fn parse_conflicts(text: &str) -> Vec<Region> {
    let mut out = Vec::new();
    let mut state = 0;
    let mut cur = Region { mine: vec![], theirs: vec![], mine_label: String::new(), theirs_label: String::new() };
    for l in text.lines() {
        if let Some(lbl) = l.strip_prefix("<<<<<<< ") {
            cur = Region { mine: vec![], theirs: vec![], mine_label: lbl.to_string(), theirs_label: String::new() };
            state = 1;
        } else if state == 1 && l.starts_with("|||||||") {
            state = 2;
        } else if state >= 1 && state <= 2 && l == "=======" {
            state = 3;
        } else if state == 3 && l.starts_with(">>>>>>> ") {
            cur.theirs_label = l[8..].to_string();
            out.push(std::mem::replace(&mut cur, Region { mine: vec![], theirs: vec![], mine_label: String::new(), theirs_label: String::new() }));
            state = 0;
        } else if state == 1 {
            cur.mine.push(l.to_string());
        } else if state == 3 {
            cur.theirs.push(l.to_string());
        }
    }
    out
}

pub fn resolve_text(text: &str, side: &str) -> (String, usize) {
    let mut out = String::new();
    let mut state = 0;
    let mut mine: Vec<&str> = Vec::new();
    let mut theirs: Vec<&str> = Vec::new();
    let mut n = 0;
    for l in text.split_inclusive('\n') {
        let t = l.trim_end_matches(['\n', '\r']);
        if state == 0 && t.starts_with("<<<<<<< ") {
            state = 1;
            mine.clear();
            theirs.clear();
        } else if state == 1 && t.starts_with("|||||||") {
            state = 2;
        } else if (state == 1 || state == 2) && t == "=======" {
            state = 3;
        } else if state == 3 && t.starts_with(">>>>>>> ") {
            n += 1;
            let pieces: Vec<&str> = match side {
                "mine" => mine.clone(),
                "theirs" => theirs.clone(),
                _ => mine.iter().chain(theirs.iter()).copied().collect(),
            };
            for p in pieces {
                out.push_str(p);
                if !p.ends_with('\n') {
                    out.push('\n');
                }
            }
            state = 0;
        } else if state == 1 {
            mine.push(l);
        } else if state == 3 {
            theirs.push(l);
        } else if state == 0 {
            out.push_str(l);
        }
    }
    (out, n)
}

fn conflicted_files(r: &Repo) -> Result<Vec<String>> {
    let c = crate::ops::changes(r)?;
    let mut out = Vec::new();
    for p in c.changed.iter().chain(c.added.iter()) {
        if let Ok(t) = fs::read_to_string(r.root.join(p)) {
            if crate::diff::has_conflict_markers(&t) {
                out.push(p.clone());
            }
        }
    }
    Ok(out)
}

fn cut(s: &str, w: usize) -> String {
    let s = s.replace('\t', "    ");
    let n = s.chars().count();
    if n <= w { format!("{s:<w$}") } else { format!("{}…", s.chars().take(w - 1).collect::<String>()) }
}

pub fn conflicts(_a: &Args) -> Result<()> {
    let r = open_repo()?;
    let files = conflicted_files(&r)?;
    if files.is_empty() {
        println!("no conflicts");
        return Ok(());
    }
    let w = 38;
    for f in &files {
        let text = fs::read_to_string(r.root.join(f))?;
        for (i, reg) in parse_conflicts(&text).iter().enumerate() {
            println!("\n{f} — overlap {}", i + 1);
            println!("  {} │ {}", cut(&format!("mine ({})", reg.mine_label), w), cut(&format!("theirs ({})", reg.theirs_label), w));
            println!("  {}─┼─{}", "─".repeat(w), "─".repeat(w));
            for k in 0..reg.mine.len().max(reg.theirs.len()) {
                println!("  {} │ {}", cut(reg.mine.get(k).map(|s| s.as_str()).unwrap_or(""), w), cut(reg.theirs.get(k).map(|s| s.as_str()).unwrap_or(""), w));
            }
        }
    }
    println!("\npick for each file:  ehiko keep mine FILE   ehiko keep theirs FILE   ehiko keep both FILE");
    println!("(or leave out FILE to do all of them; or edit the files by hand), then  ehiko save \"combine\"");
    Ok(())
}

pub fn keep(a: &Args) -> Result<()> {
    let side = a.arg(0, "which side: mine, theirs or both")?;
    let side = match side {
        "mine" | "ours" | "my" => "mine",
        "theirs" | "their" | "other" => "theirs",
        "both" => "both",
        other => bail!("keep mine, keep theirs or keep both — not '{other}'"),
    };
    let r = open_repo()?;
    let files: Vec<String> = if a.pos.len() > 1 { a.pos[1..].to_vec() } else { conflicted_files(&r)? };
    if files.is_empty() {
        println!("no conflicts to resolve");
        return Ok(());
    }
    for f in &files {
        let p = r.root.join(f);
        let text = fs::read_to_string(&p).map_err(|_| err!("can't read {f}"))?;
        let (out, n) = resolve_text(&text, side);
        if n == 0 {
            println!("  {f}: no conflicts");
            continue;
        }
        fs::write(&p, out)?;
        println!("  {f}: kept {side} in {n} place{}", if n == 1 { "" } else { "s" });
    }
    println!("check with  ehiko compare, then  ehiko save \"combine\"   (ehiko undo won't undo this; edit the file to change it)");
    Ok(())
}

const FAQ: &[(&[&str], &str, &str)] = &[
    (&["undo", "take back", "mistake", "oops", "revert last", "go back one"], "ehiko undo", "takes back the last thing you did (run it again to go further back)"),
    (&["save", "commit", "record", "snapshot"], "ehiko save \"what you did\"", "saves a version and shares it with your team"),
    (&["yesterday", "old version", "earlier", "previous version", "older", "restore"], "ehiko history", "lists saved versions; then  ehiko reverse VERSION  undoes a later change"),
    (&["branch", "idea", "experiment", "try something", "side"], "ehiko idea NAME", "starts a side idea without touching main"),
    (&["merge", "combine", "bring back", "finish idea"], "ehiko combine NAME", "brings an idea into the branch you're on"),
    (&["conflict", "overlap", "both changed"], "ehiko conflicts", "shows both sides; then  ehiko keep mine|theirs|both"),
    (&["share", "review", "propose", "pull request", "send"], "ehiko share", "sends your work to the team for review"),
    (&["approve", "accept", "lgtm"], "ehiko review", "lists proposals; then  ehiko approve NUMBER"),
    (&["invite", "add teammate", "add someone", "add person", "new member"], "ehiko invite", "makes a short code your teammate types into  ehiko join"),
    (&["join", "code", "got a code"], "ehiko join CODE", "joins a team with the code you were given"),
    (&["sync", "latest", "pull", "fetch", "get updates"], "ehiko sync", "gets the team's latest and shares your idea branch"),
    (&["who", "members", "access", "people"], "ehiko access", "shows who is on the team and what they can do"),
    (&["discard", "throw away", "delete changes", "reset"], "ehiko discard", "throws away unsaved edits (ehiko undo brings them back)"),
    (&["password"], "ehiko password", "sets your password on the team's host"),
    (&["recovery", "lost", "new computer", "key"], "ehiko recovery-code", "shows the code that restores your identity"),
    (&["vote", "voting"], "ehiko votes", "team changes waiting for your vote"),
    (&["rules", "settings", "configure", "config"], "ehiko settings", "team rules and this computer's settings"),
    (&["window", "gui", "visual", "browser", "app", "vs code", "vscode", "editor"], "the Ehiko extension for VS Code", "Ehiko works in the terminal; for buttons and panels, install the Ehiko extension in VS Code"),
    (&["upgrade", "new version of ehiko", "update ehiko"], "ehiko upgrade", "installs the newest ehiko (signed)"),
    (&["host", "server", "online", "offline"], "ehiko host", "lets teammates reach this computer (--background keeps it running)"),
];

pub fn offline_answer(q: &str) -> Option<(&'static str, &'static str)> {
    let q = q.to_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for (i, (keys, _, _)) in FAQ.iter().enumerate() {
        let score: usize = keys.iter().filter(|k| q.contains(*k)).map(|k| k.len()).sum();
        if score > 0 && best.is_none_or(|(_, s)| score > s) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| (FAQ[i].1, FAQ[i].2))
}

pub fn ask_cmd(a: &Args) -> Result<()> {
    let q = a.pos.join(" ");
    if q.trim().is_empty() {
        bail!("ask a question:  ehiko ask \"how do I get back yesterday's version?\"");
    }
    let prompt = format!("You help people use ehiko, a version control tool. Answer with ONE ehiko command on the first line, then one short plain sentence. Use only commands from this help text:\n{}\nQuestion: {q}", crate::cli::help_text());
    match crate::assist::generate(&prompt) {
        Ok(ans) if ans.contains("ehiko") => {
            println!("suggestion (not run):\n");
            for l in ans.lines().take(4) {
                println!("  {l}");
            }
        }
        _ => match offline_answer(&q) {
            Some((cmd, why)) => println!("suggestion (not run):\n\n  {cmd}\n  {why}"),
            None => println!("not sure — try  ehiko help  for every command, or just  ehiko  to see what to do next"),
        },
    }
    Ok(())
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

pub const COMMANDS: &[&str] = &[
    "start", "join", "host", "invite", "save", "share", "idea", "ideas", "changes", "compare", "record", "history", "undo", "discard", "branch", "switch", "combine", "move",
    "copy-change", "reverse", "sync", "propose", "review", "approve", "comment", "resolve", "check", "checks", "like", "admit", "votes", "vote", "settings", "config", "members", "access", "delegate",
    "validators", "validate", "vote-host", "password", "import-git", "export-git", "login", "logout", "recover", "recovery-code", "audit", "issues", "issue", "heads", "witness",
    "assist", "ai", "ask", "conflicts", "keep", "upgrade", "journal", "sbom", "version", "help", "relay", "update", "show", "search", "blame", "api", "status", "init", "diff", "commit",
    "log", "checkout", "merge", "rebase", "cherry-pick", "revert", "clone", "pull", "push", "fetch", "watch", "serve", "register", "connect", "copy", "send", "admin",
    "release", "add", "bench", "practice", "peers", "restore", "ignore", "backups", "bring-back", "setup", "protect", "unlock", "lock",
];

pub fn suggest(cmd: &str) -> Option<&'static str> {
    let cmd = cmd.to_lowercase();
    let mut best: Option<(&str, usize)> = None;
    for c in COMMANDS {
        let mut d = distance(&cmd, c);
        if c.starts_with(&cmd) && cmd.len() >= 3 {
            d = d.min(1);
        }
        let mut sorted_a: Vec<char> = cmd.chars().collect();
        let mut sorted_b: Vec<char> = c.chars().collect();
        sorted_a.sort();
        sorted_b.sort();
        if sorted_a == sorted_b {
            d = d.min(1);
        }
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((c, d));
        }
    }
    let limit = if cmd.len() <= 4 { 1 } else { 2 };
    best.filter(|(_, d)| *d <= limit).map(|(c, _)| c)
}

pub fn friendly(msg: &str) -> String {
    let m = msg.to_lowercase();
    let fix = if m.contains("not inside an ehiko project") {
        Some("go into your project folder (cd FOLDER), or start one here:  ehiko start   — or just run  ehiko  for a guided start")
    } else if m.contains("can't reach") || m.contains("connection refused") || m.contains("timed out") {
        Some("the team's host looks offline. Your work stays on this computer — try again later, or ask whoever hosts to run  ehiko host")
    } else if m.contains("not logged in") || m.contains("no ehiko identity") {
        Some("join your team with  ehiko join CODE, or start a project of your own with  ehiko start")
    } else if m.contains("unrecorded changes") {
        Some("save them first:  ehiko save \"what you did\"   (or throw them away with  ehiko discard — ehiko undo brings them back)")
    } else if m.contains("isn't part of a team yet") {
        Some("this project is only on your computer. To work with others:  ehiko invite")
    } else if m.contains("server key changed") {
        Some("someone may be pretending to be your team's host. Don't continue — ask the team whether the host changed")
    } else if m.contains("nothing to undo") {
        Some("there's nothing left to take back on this computer")
    } else {
        None
    };
    match fix {
        Some(f) => format!("{msg}\n  → {f}"),
        None => msg.to_string(),
    }
}

pub fn recovery_saved_path() -> PathBuf {
    identity::home().join("recovery-saved")
}

pub fn recovery_reminder_needed() -> bool {
    !recovery_saved() && identity::peek().is_some_and(|i| i.account != "local" || old_words_confirmed())
}

pub fn old_words_confirmed() -> bool {
    fs::read_to_string(recovery_saved_path()).is_ok_and(|s| s.trim() == "confirmed")
}

pub fn recovery_saved() -> bool {
    fs::read_to_string(recovery_saved_path()).is_ok_and(|s| s.lines().any(|l| l.trim() == "words 26" || l.trim() == "password"))
}

pub fn mark_recovery(kind: &identity::Recovery) -> Result<()> {
    let line = match kind {
        identity::Recovery::Words => "words 26",
        identity::Recovery::Password => "password",
        identity::Recovery::OldWords => return Ok(()),
    };
    fs::create_dir_all(identity::home())?;
    fs::write(recovery_saved_path(), format!("{line}\n"))?;
    Ok(())
}


pub fn recovery_code(a: &Args) -> Result<()> {
    if a.has("--password") {
        mark_recovery(&identity::Recovery::Password)?;
        println!("noted: you use a recovery password, so Ehiko won't remind you about recovery words");
        return Ok(());
    }
    if a.has("--saved") {
        mark_recovery(&identity::Recovery::Words)?;
        println!("thanks, no more reminders. Keep your recovery words somewhere safe and offline.");
        return Ok(());
    }
    let id = identity::load()?;
    let grid = crate::words::grid(&id.key.seed());
    if let Some(path) = a.get("--file") {
        let p = PathBuf::from(path);
        let text = format!(
            "Ehiko recovery words\n====================\n\naccount: {}\n\n{grid}\nThese 26 words are your identity key. Anyone who has them can act as you.\nKeep them offline: print this page, then delete the file. Don't send them to anyone.\n\nTo get your identity back on a new computer:\n    ehiko recover\n",
            id.account
        );
        fs::write(&p, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
        }
        println!("wrote a printable copy to {} — print it, store it somewhere safe, then delete the file", display_path(&p));
        println!("when it's stored:  ehiko recovery-code --saved");
        return Ok(());
    }
    eprintln!("these 26 words are your identity key. Anyone who has them can act as you. Write them down and keep them offline\n");
    print!("{grid}");
    eprintln!("\nwhen they're stored safely:  ehiko recovery-code --saved   (or save a printable copy: ehiko recovery-code --file recovery.txt)");
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_resolve_each_way() {
        let t = "a\n<<<<<<< main\nmine\n||||||| base\nold\n=======\ntheirs\n>>>>>>> idea\nz\n";
        assert_eq!(resolve_text(t, "mine"), ("a\nmine\nz\n".to_string(), 1));
        assert_eq!(resolve_text(t, "theirs"), ("a\ntheirs\nz\n".to_string(), 1));
        assert_eq!(resolve_text(t, "both"), ("a\nmine\ntheirs\nz\n".to_string(), 1));
        let r = parse_conflicts(t);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].mine_label.as_str(), r[0].theirs_label.as_str()), ("main", "idea"));
    }

    #[test]
    fn suggestions_and_answers() {
        assert_eq!(suggest("recrod"), Some("record"));
        assert_eq!(suggest("sav"), Some("save"));
        assert_eq!(suggest("xyzzy"), None);
        assert_eq!(offline_answer("how do I undo that").map(|x| x.0), Some("ehiko undo"));
    }
}
