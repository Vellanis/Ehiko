use crate::cli::Args;
use crate::util::Result;
use crate::{bail, err};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Team {
    base: PathBuf,
    port: u16,
    hosting: bool,
}

impl Team {
    fn home(&self, who: &str) -> PathBuf {
        self.base.join(format!("{who}-home"))
    }

    fn dir(&self, who: &str) -> PathBuf {
        self.base.join(who)
    }

    fn run_in(&self, who: &str, dir: &Path, args: &[&str]) -> Result<String> {
        let mut c = Command::new(std::env::current_exe()?);
        c.args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .env("EHIKO_HOME", self.home(who))
            .env("EHIKO_ACCOUNT", who)
            .env("EHIKO_PASSWORD", format!("practice-{who}-password"))
            .env("EHIKO_UPNP", "off")
            .env("EHIKO_LAN", "off")
            .env("EHIKO_BACKUP", "off")
            .env("EHIKO_HOST_BIND", "127.0.0.1")
            .env("EHIKO_HOST_PORT", self.port.to_string())
            .env("EHIKO_JOIN_WAIT", "30")
            .env_remove("EHIKO_INTERACTIVE")
            .env_remove("EHIKO_RELAY")
            .env_remove("EHIKO_RECOVERY")
            .env_remove("EHIKO_UNLOCK");
        if std::env::var("EHIKO_ARGON2_KIB").is_err() {
            c.env("EHIKO_ARGON2_KIB", "8192");
        }
        let o = c.output()?;
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if !o.status.success() {
            bail!("the practice team stopped at  ehiko {}:\n{}", args.join(" "), text.trim_end());
        }
        Ok(text)
    }

    fn run(&self, who: &str, args: &[&str]) -> Result<String> {
        self.run_in(who, &self.dir(who), args)
    }
}

impl Drop for Team {
    fn drop(&mut self) {
        if self.hosting {
            let _ = self.run("you", &["host", "--stop"]);
        }
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn say(text: &str) {
    println!("{text}");
    let _ = std::io::stdout().flush();
}

fn show(cmd: &str, out: &str, keep: impl Fn(&str) -> bool) {
    say(&format!("   $ {cmd}"));
    for l in out.lines().filter(|l| keep(l)) {
        say(&format!("     {}", l.trim()));
    }
}

fn expect(out: &str, want: &str) -> Result<()> {
    if out.contains(want) {
        Ok(())
    } else {
        bail!("the practice team didn't get the expected result (\"{want}\"):\n{}", out.trim_end())
    }
}

fn invite_line(out: &str) -> Option<String> {
    out.split_whitespace().find(|w| w.contains('/') && w.contains(':') && !w.contains("://")).map(|w| w.trim_end_matches(')').to_string())
}

fn entry_of(review: &str, kind: &str) -> Option<String> {
    review
        .lines()
        .filter_map(|l| {
            let t = l.strip_prefix("  ")?;
            let (id, rest) = t.split_once("  ")?;
            (id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit()) && rest.starts_with(kind)).then(|| id.to_string())
        })
        .last()
}

fn hex8_after(out: &str, word: &str) -> Option<String> {
    let rest = &out[out.find(word)? + word.len()..];
    rest.split(|c: char| !c.is_ascii_hexdigit()).find(|w| w.len() == 8).map(|w| w.to_string())
}

pub fn team_tour() -> Result<()> {
    let base = std::env::temp_dir().join(format!("ehiko-practice-team-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    std::fs::create_dir_all(&base)?;
    let mut team = Team { base, port: free_port()?, hosting: false };
    say("A practice team: you and three teammates, Ana, Ben and Cleo. They are played by Ehiko on this");
    say("computer, with the same commands real teammates use. Nothing leaves this computer.\n");

    let you = team.dir("you");
    std::fs::create_dir_all(&you)?;
    std::fs::write(you.join("README.md"), "hello\n")?;
    team.run("you", &["start", ".", "--preset", "small-team"])?;
    team.run("you", &["save", "First version"])?;
    say("1. You start a project and host the team on this computer.");
    let inv = team.run("you", &["invite"])?;
    team.hosting = true;
    say("   $ ehiko invite");
    say("     hosting the team from this computer in the background");
    let line = invite_line(&inv).ok_or_else(|| err!("the practice team couldn't read the invite:\n{}", inv.trim_end()))?;

    say("\n2. Ana, Ben and Cleo join with the invite, and you let each of them in.");
    for m in ["ana", "ben", "cleo"] {
        team.run_in(m, &team.base, &["join", &line, "--no-wait"])?;
        let o = team.run("you", &["admit", m])?;
        if m == "ana" {
            show("ehiko admit ana", &o, |l| l.starts_with("done"));
        }
        team.run_in(m, &team.base, &["join", &line, m])?;
    }

    for _ in 0..3 {
        for m in ["you", "ana", "ben", "cleo"] {
            team.run(m, &["update"])?;
        }
    }
    expect(&team.run("you", &["members"])?, "any 3 together can unmask")?;
    say("\n3. Revealing who wrote something takes a majority vote of the team: 3 of the 4 of you.");

    say("\n4. You change README.md and save. The change goes to the team for review.");
    std::fs::write(you.join("README.md"), "hello\nhello world\n")?;
    let o = team.run("you", &["save", "Say hello world"])?;
    show("ehiko save \"Say hello world\"", &o, |l| l.starts_with("shared"));
    expect(&o, "shared for review as #1")?;
    for m in ["ana", "ben", "cleo"] {
        team.run(m, &["update"])?;
    }

    say("\n5. Ana comments on line 2, Cleo comments, and Ben approves. Their commands don't name them.");
    let o = team.run("ana", &["comment", "1", "Maybe end it with an exclamation mark", "--file", "README.md", "--line", "2"])?;
    show("ehiko comment 1 \"Maybe end it with an exclamation mark\" --file README.md --line 2   (Ana)", &o, |l| l.starts_with("commented"));
    let o = team.run("cleo", &["comment", "1", "Nice, ship it"])?;
    show("ehiko comment 1 \"Nice, ship it\"   (Cleo)", &o, |l| l.starts_with("commented"));
    let o = team.run("ben", &["approve", "1"])?;
    show("ehiko approve 1   (Ben)", &o, |l| l.starts_with("approved"));
    expect(&o, "approved anonymously")?;

    say("\n6. This is what you see. Your change is in main, and nothing says who approved or commented.");
    let o = team.run("you", &["review"])?;
    show("ehiko review", &o, |l| !l.trim().is_empty() && !l.contains("open proposals") && !l.trim().starts_with("none"));
    expect(&o, "Say hello world")?;

    say("\n7. Someone reports the comment \"Nice, ship it\" and asks the team who wrote it. Everyone sees the request.");
    let ids = team.run("you", &["review", "--ids"])?;
    let entry = entry_of(&ids, "comment").ok_or_else(|| err!("the practice team couldn't find the comment:\n{}", ids.trim_end()))?;
    let reason = "practice: who wrote Nice, ship it?";
    let o = team.run("you", &["audit", "request", &entry, "--reason", reason])?;
    show(&format!("ehiko audit request {entry} --reason \"{reason}\""), &o, |l| !l.trim().is_empty());
    let req = hex8_after(&o, "request").ok_or_else(|| err!("the practice team couldn't read the request:\n{}", o.trim_end()))?;
    let mut last = String::new();
    for (m, label) in [("ana", "Ana"), ("ben", "Ben"), ("you", "you")] {
        team.run(m, &["update"])?;
        last = team.run(m, &["audit", "approve", &req])?;
        show(&format!("ehiko audit approve {req}   ({label})"), &last, |l| !l.trim().is_empty());
    }
    expect(&last, "written by cleo")?;

    say("\nThat's the difference: the team judges the change, not who wrote it. Revealing an author takes");
    say("a majority vote, in front of the whole team. To do this with real teammates, run  ehiko invite");
    say("in your project.\n");
    Ok(())
}

pub fn practice(a: &Args) -> Result<()> {
    if !a.has("--alone") {
        team_tour()?;
    }
    crate::guide::practice()
}
