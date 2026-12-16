use crate::cli::Args;
use crate::guide::{ask, interactive};
use crate::identity::{self, Identity};
use crate::netcli::hidden_line;
use crate::util::Result;
use crate::bail;
use std::fs;
use std::path::PathBuf;

pub const FOLLOW: &[(&str, &str)] = &[("X", "https://x.com/akim_kern"), ("LinkedIn", "https://www.linkedin.com/in/akim-kern-9a1850343/")];

pub const GITHUB: &str = "https://github.com/Vellanis/Ehiko";

const NO_ASK: &[&str] = &["setup", "help", "--help", "-h", "version", "--version", "-V", "recover", "bring-back", "backups", "login", "logout", "api", "unlock", "lock"];

fn done_path() -> PathBuf {
    identity::home().join("setup-done")
}

pub fn done() -> bool {
    done_path().exists()
}

fn mark_done() -> Result<()> {
    fs::create_dir_all(identity::home())?;
    fs::write(done_path(), "done\n")?;
    Ok(())
}

pub fn identity_or_new() -> Result<Identity> {
    if identity::exists() {
        return identity::load();
    }
    let id = Identity::generate("local");
    identity::save(&id)?;
    Ok(id)
}

fn new_password() -> Result<Vec<u8>> {
    let a = hidden_line("new password (at least 8 characters): ")?;
    if a.chars().count() < 8 {
        bail!("use at least 8 characters");
    }
    let b = hidden_line("type it again: ")?;
    if a != b {
        bail!("the two passwords don't match");
    }
    Ok(a.into_bytes())
}

fn typed_password(prompt: &str) -> Result<Vec<u8>> {
    if let Ok(p) = std::env::var("EHIKO_UNLOCK") {
        return Ok(p.into_bytes());
    }
    Ok(hidden_line(prompt)?.into_bytes())
}

fn mode_note() -> &'static str {
    if identity::mode() == "session" {
        "Ehiko asks for it when you start working, then stays unlocked for the hours in  ehiko config unlock-hours"
    } else {
        "Ehiko asks for it when you bring back a backup"
    }
}

pub fn protect(_a: &Args) -> Result<()> {
    let (old, id) = if identity::has_password() {
        let o = typed_password("current password: ")?;
        let id = identity::check_password(&o)?;
        (Some(o), Some(id))
    } else {
        (None, None)
    };
    let new = new_password()?;
    let id = match id {
        Some(i) => i,
        None => identity_or_new()?,
    };
    identity::set_password(&id, old.as_deref(), &new)?;
    crate::backup::refresh_vaults();
    println!("{}. {}.", if old.is_some() { "your password is changed" } else { "your password is set" }, mode_note());
    if old.is_none() {
        println!("to be asked when you start working instead:  ehiko config ask-password session");
    }
    Ok(())
}

pub fn unlock(_a: &Args) -> Result<()> {
    if !identity::has_password() {
        bail!("you haven't set a password. Set one with  ehiko protect");
    }
    let pw = typed_password("password to unlock Ehiko: ")?;
    if identity::mode() != "session" {
        identity::check_password(&pw)?;
        println!("the password is right. Ehiko doesn't lock on this computer, because ask-password is restore");
        return Ok(());
    }
    identity::unlock(&pw)?;
    let hours = crate::config::get_or_default("unlock-hours");
    println!("unlocked for {hours} hour{}. Lock it sooner with  ehiko lock", if hours == "1" { "" } else { "s" });
    Ok(())
}

pub fn lock(_a: &Args) -> Result<()> {
    if identity::mode() != "session" || !identity::has_password() {
        identity::lock();
        println!("nothing to lock: Ehiko only locks when  ehiko config ask-password  is session");
    } else if identity::lock() {
        println!("locked. Ehiko asks for your password next time");
    } else {
        println!("already locked");
    }
    Ok(())
}

pub fn recover_local(a: &Args) -> Result<()> {
    let mut typed = false;
    let text = match a.get("--key") {
        Some(k) => k.to_string(),
        None => {
            if !interactive() && std::env::var("EHIKO_RECOVERY").is_err() {
                bail!("give your recovery password or recovery words with  --key \"...\"");
            }
            match std::env::var("EHIKO_RECOVERY") {
                Ok(v) => v,
                Err(_) => {
                    typed = true;
                    hidden_line("your recovery password or recovery words: ")?
                }
            }
        }
    };
    let (seed, kind) = identity::recovery_from(&text)?;
    if typed && matches!(kind, identity::Recovery::Password) && identity::normalize_recovery(&hidden_line("type it again: ")?) != identity::normalize_recovery(&text) {
        bail!("the two don't match, so nothing was changed. Try again with  ehiko recover");
    }
    let account = a.pos.first().cloned().unwrap_or_else(|| "local".into());
    if identity::exists() {
        let same = identity::peek().map(|i| i.key.seed() == seed);
        if same == Some(true) {
            println!("these match the identity already on this computer");
            return Ok(());
        }
        if !a.has("--force") {
            bail!("this computer already has a different identity. Projects made with it would no longer open. Add  --force  to replace it");
        }
        identity::remove()?;
    }
    let id = Identity::from_seed(&account, &seed);
    identity::save(&id)?;
    crate::guide::mark_recovery(&kind)?;
    println!("your identity is back on this computer");
    if matches!(kind, identity::Recovery::OldWords) {
        println!("{}", identity::OLD_WORDS_NOTE);
    }
    println!("next: set a password with  ehiko protect, then bring back a project with  ehiko bring-back --from FOLDER");
    Ok(())
}

pub fn yes(prompt: &str, default: bool) -> Result<bool> {
    let a = ask(prompt)?.to_lowercase();
    Ok(match a.as_str() {
        "" => default,
        "y" | "yes" => true,
        "n" | "no" => false,
        _ => default,
    })
}

static STEP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn head(title: &str) {
    let n = STEP.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    println!("\n{n}. {title}");
}

fn on_off(prompt: &str, key: &str) -> Result<bool> {
    let now = crate::config::get_or_default(key) == "on";
    let v = yes(&format!("{prompt} [{}]: ", if now { "Y/n" } else { "y/N" }), now)?;
    crate::config::set(key, if v { "on" } else { "off" })?;
    Ok(v)
}

fn choice(prompt: &str, max: usize, default: usize) -> Result<usize> {
    let a = ask(prompt)?;
    match a.parse::<usize>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        _ => Ok(default),
    }
}

fn start_step() -> Result<bool> {
    if identity::exists() {
        if crate::guide::recovery_saved() {
            println!("\n   This computer already has your identity, and your recovery is saved. See your recovery");
            println!("   words with  ehiko recovery-code");
            return Ok(false);
        }
        return Ok(true);
    }
    println!("\n   Are you new to Ehiko, or do you have a recovery password or recovery words from another computer?");
    println!("     1  I'm new");
    println!("     2  I have my recovery password or my recovery words");
    if choice("   choice [1]: ", 2, 1)? != 2 {
        return recovery_step();
    }
    for _ in 0..3 {
        let w = hidden_line("   your recovery password or recovery words: ")?;
        match identity::recovery_from(&w) {
            Ok((seed, kind)) => {
                if matches!(kind, identity::Recovery::Password) && identity::normalize_recovery(&hidden_line("   type it again: ")?) != identity::normalize_recovery(&w) {
                    println!("   those don't match. Try again");
                    continue;
                }
                identity::save(&Identity::from_seed("local", &seed))?;
                crate::guide::mark_recovery(&kind)?;
                println!("   your identity is back. Bring a project back later with  ehiko bring-back 1 --from FOLDER");
                if matches!(kind, identity::Recovery::OldWords) {
                    println!("   {}", identity::OLD_WORDS_NOTE.replace("  ehiko recovery-code", " they come up next"));
                    return Ok(true);
                }
                return Ok(false);
            }
            Err(e) => println!("   {}", e.0),
        }
    }
    bail!("that didn't work. Try again with  ehiko recover")
}

fn recovery_step() -> Result<bool> {
    head("Your recovery password");
    println!("   Your recovery password brings your identity back on any computer. Ehiko doesn't store it,");
    println!("   so keep it in a password manager or on paper. Anyone who knows it can act as you, so use a");
    println!("   long sentence that only you would think of.");
    for _ in 0..3 {
        let a = hidden_line(&format!("   recovery password (at least {} characters, or Enter for random recovery words): ", identity::RECOVERY_MIN))?;
        if a.is_empty() {
            identity_or_new()?;
            println!("   Ehiko made random recovery words for you. They come up after the password");
            return Ok(true);
        }
        if !identity::recovery_password_ok(&a) {
            println!("   use at least {} characters", identity::RECOVERY_MIN);
            continue;
        }
        if identity::looks_like_words(&a) {
            println!("   that looks like a list of recovery words. Use a sentence of your own instead");
            continue;
        }
        if identity::normalize_recovery(&hidden_line("   type it again: ")?) != identity::normalize_recovery(&a) {
            println!("   the two don't match");
            continue;
        }
        identity::save(&Identity::from_seed("local", &identity::seed_from_recovery_password(&a)))?;
        crate::guide::mark_recovery(&identity::Recovery::Password)?;
        println!("   your recovery password is set. Ehiko doesn't show it again");
        return Ok(false);
    }
    identity_or_new()?;
    println!("   Ehiko made random recovery words for you instead. They come up after the password");
    Ok(true)
}

fn password_step() -> Result<()> {
    head("Your password");
    println!("   A password protects your identity key on this computer and the copy that goes with");
    println!("   your backups. If you forget it, your recovery password or recovery words still work.");
    let has = identity::has_password();
    println!("     1  ask once when I start working, then stay unlocked for some hours");
    println!("     2  ask only when I bring back a backup");
    if !has {
        println!("     3  no password for now");
    }
    let n = choice("   choice [2]: ", if has { 2 } else { 3 }, 2)?;
    if n == 3 {
        println!("   no password. Set one later with  ehiko protect");
        return Ok(());
    }
    if n == 1 {
        let h = ask("   stay unlocked for how many hours? [8]: ")?;
        let h = h.trim().parse::<u64>().ok().filter(|h| (1..=720).contains(h)).unwrap_or(8);
        crate::config::set("unlock-hours", &h.to_string())?;
    }
    let mode = if n == 1 { "session" } else { "restore" };
    if has {
        if yes("   change your password? [y/N]: ", false)? {
            let old = typed_password("   current password: ")?;
            let id = identity::check_password(&old)?;
            let new = new_password()?;
            identity::set_password(&id, Some(&old), &new)?;
        }
        if identity::mode() != mode {
            crate::config::set("ask-password", mode)?;
            identity::apply_mode()?;
        }
    } else {
        let new = new_password()?;
        crate::config::set("ask-password", mode)?;
        let id = identity_or_new()?;
        identity::set_password(&id, None, &new)?;
    }
    crate::backup::refresh_vaults();
    println!("   done. {}.", mode_note());
    Ok(())
}

fn words_step() -> Result<()> {
    let id = identity_or_new()?;
    let seed = id.key.seed();
    head("Your recovery words");
    println!("   These 26 words are your identity key. With them you can get your identity back on any");
    println!("   computer. Write them on paper and keep them offline. Anyone who has them can act as you.\n");
    for l in crate::words::grid(&seed).lines() {
        println!("   {l}");
    }
    let words = crate::words::encode(&seed);
    let half = (crate::words::COUNT / 2) as u64;
    let picks = [crate::crypto::rng::below(half) as usize, half as usize + crate::crypto::rng::below(half) as usize];
    for _ in 0..2 {
        if !yes("\n   have you written them down? [Y/n]: ", true)? {
            println!("   see them again later with  ehiko recovery-code");
            return Ok(());
        }
        let mut right = true;
        for &i in &picks {
            let a = ask(&format!("   to check, type word {}: ", i + 1))?;
            if !a.trim().eq_ignore_ascii_case(words[i]) {
                right = false;
            }
        }
        if right {
            crate::guide::mark_recovery(&identity::Recovery::Words)?;
            println!("   thanks, those are right");
            return Ok(());
        }
        println!("   that doesn't match. Check what you wrote against the words above");
    }
    println!("   see them again later with  ehiko recovery-code");
    Ok(())
}

fn backups_step() -> Result<()> {
    head("Your backups");
    println!("   Ehiko keeps compressed backups of your projects, including unsaved edits,");
    println!("   so a deleted folder can come back.");
    let here = yes("   keep backups on this computer? [Y/n]: ", true)?;
    crate::config::set("backup-here", if here { "on" } else { "off" })?;
    let f = ask("   also keep them in a folder, such as a USB stick or a synced folder (Enter to skip): ")?;
    if f.trim().is_empty() {
        crate::config::set("backup-folder", "off")?;
    } else {
        match crate::backup::check_folder(f.trim()) {
            Ok(p) => {
                crate::config::set("backup-folder", &p)?;
                crate::backup::refresh_vaults();
                println!("   backups also go to {p}");
            }
            Err(e) => println!("   can't use that folder: {}. Set one later with  ehiko config backup-folder FOLDER", e.0),
        }
    }
    Ok(())
}

fn sharing_step() -> Result<()> {
    head("Working with a team");
    println!("   On a team, ehiko save can also send your work for review right away.");
    on_off("   share your work when you save?", "autoshare")?;
    println!("   Your reviews and approvals don't show your name. But the host still sees the internet");
    println!("   address of the computer that sends them, and that can give you away. With this on, Ehiko");
    println!("   sends each change to a random teammate's computer first, and that computer sends it to");
    println!("   the host. The host then sees the teammate's address instead of yours. The teammate who");
    println!("   passes it on can see that it came from your computer. If no teammate is online, the");
    println!("   change goes straight to the host.");
    on_off("   send your changes through a teammate's computer?", "hide-sender")?;
    Ok(())
}

fn network_step() -> Result<()> {
    head("Your network");
    println!("   These help teammates on other networks reach the team.");
    on_off("   keep a copy of the team's history and pass changes on for teammates?", "mesh")?;
    on_off("   ask your router to open a port, so teammates elsewhere can reach this computer?", "upnp")?;
    on_off("   find teammates on this network by invite code?", "lan")?;
    let now = crate::config::get_or_default("relay");
    let r = ask(&format!("   a relay address, if your team uses one (Enter to {}): ", if now == "off" { "skip".to_string() } else { format!("keep {now}") }))?;
    if !r.is_empty() {
        crate::config::set("relay", &r)?;
        println!("   relay set to {r}");
    }
    Ok(())
}

fn assistant_step() -> Result<()> {
    head("The assistant");
    println!("   The assistant can explain changes, write save messages and review proposals with an AI");
    println!("   model on your own computer. It does nothing in a project until you allow it there.");
    let local = crate::ai::models::local(&crate::ai::models::local_tag());
    match crate::ai::models::available(&local) {
        Ok(found) if !found.is_empty() => {
            println!("   found a model server on this computer with: {}", found.join(", "));
            if yes(&format!("   use {} for the assistant? [Y/n]: ", found[0]), true)? {
                crate::ai::models::set_default(&found[0])?;
                println!("   the assistant uses {}", found[0]);
            }
        }
        Ok(_) => println!("   a model server runs here but has no models yet. Get one with  ehiko assist pull llama3.2"),
        Err(_) => println!("   no model server found on this computer. Connect one later with  ehiko ai add NAME ADDRESS"),
    }
    Ok(())
}

fn more_step() {
    println!("\nYou can customize more with these commands:");
    println!("   ehiko config              this computer: sharing when you save, network, password hours, backups");
    println!("   ehiko settings            your team's rules: who decides, votes needed, auditors, host");
    println!("   ehiko ai allow            what the assistant may do in a project");
    println!("   ehiko ignore              files Ehiko leaves alone");
    println!("   ehiko protect             change your password");
    println!("   ehiko setup               go through these choices again");
}

fn finish_step() -> Result<()> {
    println!("\nFinished. Ehiko is set up.");
    println!("\nAkim Kern built Ehiko. Subscribe for updates on X and LinkedIn:");
    for (name, url) in FOLLOW {
        println!("   {name:<9} {url}");
    }
    println!("\nIf Ehiko is useful to you, please star it on GitHub:");
    println!("   {GITHUB}");
    Ok(())
}

pub fn run(a: &Args) -> Result<()> {
    if a.has("--status") {
        println!("{}", if done() { "done" } else { "not done" });
        return Ok(());
    }
    if !interactive() {
        bail!("setup asks questions, so run it in a terminal:  ehiko setup");
    }
    println!("Welcome to Ehiko. Choose a few basics now. Press Enter to keep the choice in brackets.");
    let show_words = start_step()?;
    password_step()?;
    if show_words {
        words_step()?;
    }
    backups_step()?;
    sharing_step()?;
    network_step()?;
    assistant_step()?;
    mark_done()?;
    more_step();
    finish_step()

}

pub fn offer(cmd: &str) {
    if done() || NO_ASK.contains(&cmd) {
        return;
    }
    let forced = std::env::var("EHIKO_ASK_SETUP").is_ok_and(|v| v == "1");
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdin()) && std::io::IsTerminal::is_terminal(&std::io::stdout()) && std::env::var("EHIKO_INTERACTIVE").is_err();
    if !forced && !terminal {
        return;
    }
    println!("Ehiko isn't set up yet. You can also do it later with  ehiko setup");
    let go = yes("do you want to set up your choices now? [Y/n]: ", true).unwrap_or(false);
    if !go {
        println!("ok. Ehiko asks again next time, until it's set up\n");
        return;
    }
    println!();
    if let Err(e) = run(&Args::parse(&[]).unwrap_or_else(|_| unreachable!())) {
        println!("setup stopped: {}. Run it again with  ehiko setup", e.0);
    }
    if !cmd.is_empty() {
        println!("\nnow running  ehiko {cmd}\n");
    } else {
        println!();
    }
}
