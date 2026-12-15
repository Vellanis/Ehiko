mod common;
use common::*;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PW: &str = "correct horse";

fn words_of(out: &str) -> String {
    let mut w: Vec<(usize, String)> = Vec::new();
    for t in out.split_whitespace().collect::<Vec<_>>().windows(2) {
        if let Some(n) = t[0].strip_suffix('.').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=24).contains(n) && t[1].chars().all(|c| c.is_ascii_lowercase())) {
            w.push((n, t[1].to_string()));
        }
    }
    w.sort();
    w.dedup_by_key(|x| x.0);
    w.into_iter().map(|x| x.1).collect::<Vec<_>>().join(" ")
}

fn files_under(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn contains_anywhere(dir: &std::path::Path, needle: &[u8]) -> Option<std::path::PathBuf> {
    let mut all = Vec::new();
    files_under(dir, &mut all);
    all.into_iter().find(|p| std::fs::read(p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle)))
}

fn protect(e: &Env, user: &str, cwd: &str) -> String {
    e.run_input(user, cwd, &["protect"], &[], &format!("{PW}\n{PW}\n"))
}

#[test]
fn recovery_words() {
    let e = Env::new("vault-words");
    let mut c = Checks::new();
    e.run("ann", ".", &["start", "p", "--preset", "just-me"]);
    e.write("p/a.txt", "hello\n");
    e.run("ann", "p", &["save", "First"]);

    c.section("the words");
    let out = e.run("ann", "p", &["recovery-code"]);
    let words = words_of(&out);
    c.check("recovery-code shows 24 numbered words", words.split(' ').count() == 24, &out);
    let o = e.run("ann", "p", &["recovery-code", "--file", "../rc.txt"]);
    c.check("the printable copy has the same words", words_of(&e.read("rc.txt")) == words, &format!("{o}{}", e.read("rc.txt")));

    c.section("a new computer");
    let o = e.run("ben", ".", &["recover", "--key", &words]);
    c.check("recover brings the identity back from the words", o.contains("your identity is back"), &o);
    std::fs::create_dir_all(e.path("copy")).unwrap();
    std::fs::copy(e.path("p/a.txt"), e.path("copy/a.txt")).unwrap();
    copy_dir(&e.path("p/.ehiko"), &e.path("copy/.ehiko"));
    let h = e.run("ben", "copy", &["history"]);
    c.check("with the same identity, the project opens on the other computer", h.contains("First"), &h);
    let o = e.run("ben", ".", &["recover", "--key", &words]);
    c.check("recovering twice says it's the same identity", o.contains("match the identity already"), &o);

    c.section("mistakes");
    let mut wrong: Vec<&str> = words.split(' ').collect();
    wrong.swap(0, 1);
    let o = e.run("cid", ".", &["recover", "--key", &wrong.join(" ")]);
    c.check("swapped words are caught", o.contains("don't add up") || o.contains("match"), &o);
    let o = e.run("cid", ".", &["recover", "--key", "apple banana"]);
    c.check("too few words are caught", o.contains("24 words"), &o);
    let o = e.run("cid", ".", &["recover", "--key", &words.replacen(words.split(' ').next().unwrap(), "qqqqq", 1)]);
    c.check("an unknown word is named", o.contains("word 1"), &o);
    e.run("dee", ".", &["start", "own"]);
    let o = e.run("dee", ".", &["recover", "--key", &words]);
    c.check("recover won't replace a different identity by itself", o.contains("--force"), &o);
    let o = e.run("dee", ".", &["recover", "--key", &words, "--force"]);
    c.check("with --force it does", o.contains("your identity is back"), &o);

    c.section("the words stay out of the journal");
    let journal = format!("{}{}", e.read("ben-home/journal"), e.read("dee-home/journal"));
    let first = words.split(' ').take(3).collect::<Vec<_>>().join(" ");
    c.check("the journal hides recovery words", !journal.contains(&first) && journal.contains("[hidden]"), &journal);
    c.finish();
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn password_and_unlocking() {
    let e = Env::new("vault-pw");
    let mut c = Checks::new();
    e.run("ann", ".", &["start", "p", "--preset", "just-me"]);
    e.write("p/a.txt", "one\n");
    e.run("ann", "p", &["save", "One"]);
    let seed = ehiko::words::decode(&words_of(&e.run("ann", "p", &["recovery-code"]))).unwrap();
    let seed_line = ehiko::util::hex(&seed);

    c.section("setting a password");
    let o = e.run_input("ann", "p", &["protect"], &[], "short\nshort\n");
    c.check("a short password is refused", o.contains("at least 8"), &o);
    let o = e.run_input("ann", "p", &["protect"], &[], "long enough 1\nlong enough 2\n");
    c.check("two different passwords are refused", o.contains("don't match"), &o);
    let o = protect(&e, "ann", "p");
    c.check("protect sets the password", o.contains("your password is set"), &o);
    c.check("the password file exists", e.exists("ann-home/identity.vault"), "");
    let vault = std::fs::read(e.path("ann-home/identity.vault")).unwrap();
    c.check("the password file doesn't hold the key in the clear", !vault.windows(seed_line.len()).any(|w| w == seed_line.as_bytes()) && !vault.windows(32).any(|w| w == seed), "");
    let o = e.run("ann", "p", &["history"]);
    c.check("in restore mode, work goes on without the password", o.contains("One"), &o);
    let o = e.run("ann", "p", &["config", "ask-password", "sometimes"]);
    c.check("ask-password only takes session or restore", o.contains("session or restore"), &o);

    c.section("unlocking once, then working");
    let o = e.run("ann", "p", &["config", "ask-password", "session"]);
    c.check("switching to session needs the password", o.contains("password") && e.exists("ann-home/identity"), &o);
    let o = e.run_env("ann", "p", &["config", "ask-password", "session"], &[("EHIKO_UNLOCK", PW)]);
    c.check("with the password it switches", o.contains("ask-password is now session"), &o);
    c.check("the unprotected key file is gone", !e.exists("ann-home/identity"), "");
    let o = e.run("ann", "p", &["history"]);
    c.check("right after switching, Ehiko is unlocked", o.contains("One"), &o);
    let o = e.run("ann", "p", &["lock"]);
    c.check("lock locks", o.contains("locked"), &o);
    let o = e.run("ann", "p", &["history"]);
    c.check("locked, commands ask you to unlock", o.contains("Ehiko is locked") && !o.contains("One"), &o);
    let o = e.run("ann", "p", &["api", "state"]);
    c.check("the editor sees the same message", o.contains("Ehiko is locked"), &o);
    let o = e.run_input("ann", "p", &["unlock"], &[], "wrong password\n");
    c.check("a wrong password is refused", o.contains("wrong password"), &o);
    let o = e.run_input("ann", "p", &["unlock"], &[], &format!("{PW}\n"));
    c.check("the right one unlocks", o.contains("unlocked for 8 hours"), &o);
    let o = e.run("ann", "p", &["history"]);
    c.check("then commands work", o.contains("One"), &o);
    let o = e.run_env("ann", "p", &["history"], &[("EHIKO_UNLOCK", PW)]);
    c.check("EHIKO_UNLOCK works for scripts", o.contains("One"), &o);
    if !cfg!(windows) {
        let s = e.path("ann-home/session");
        let mut b = std::fs::read(&s).unwrap();
        b[..8].copy_from_slice(&1u64.to_le_bytes());
        std::fs::write(&s, b).unwrap();
        let o = e.run("ann", "p", &["history"]);
        c.check("an expired session locks again", o.contains("Ehiko is locked") && !e.exists("ann-home/session"), &o);
        e.run_input("ann", "p", &["unlock"], &[], &format!("{PW}\n"));
    }
    let o = e.run("ann", "p", &["config", "unlock-hours", "0"]);
    e.run("ann", "p", &["lock"]);
    let o2 = e.run_input("ann", "p", &["unlock"], &[], &format!("{PW}\n"));
    let o3 = e.run("ann", "p", &["history"]);
    c.check("unlock-hours 0 asks every time", o3.contains("Ehiko is locked"), &format!("{o}{o2}{o3}"));
    e.run("ann", "p", &["config", "unlock-hours", "8"]);
    let o = e.run("ann", "p", &["config", "unlock-hours", "lots"]);
    c.check("unlock-hours is a number", o.contains("number of hours"), &o);

    c.section("changing the password");
    let o = e.run_input("ann", "p", &["protect"], &[], "not it at all\nnew password 1\nnew password 1\n");
    c.check("changing needs the current password", o.contains("wrong password"), &o);
    let o = e.run_input("ann", "p", &["protect"], &[], &format!("{PW}\nnew password 1\nnew password 1\n"));
    c.check("with it, the password changes", o.contains("your password is changed"), &o);
    e.run("ann", "p", &["lock"]);
    let o = e.run_input("ann", "p", &["unlock"], &[], &format!("{PW}\n"));
    c.check("the old password no longer works", o.contains("wrong password"), &o);
    let o = e.run_input("ann", "p", &["unlock"], &[], "new password 1\n");
    c.check("the new one does", o.contains("unlocked"), &o);

    c.section("back to asking only for backups");
    let o = e.run("ann", "p", &["config", "ask-password", "restore"]);
    c.check("switching back works while unlocked", o.contains("ask-password is now restore") && e.exists("ann-home/identity"), &o);
    let o = e.run("ann", "p", &["lock"]);
    let h = e.run("ann", "p", &["history"]);
    c.check("in restore mode there is nothing to lock", o.contains("nothing to lock") && h.contains("One"), &format!("{o}{h}"));
    let o = e.run_input("ann", "p", &["unlock"], &[], "new password 1\n");
    c.check("unlock in restore mode only checks the password", o.contains("the password is right"), &o);
    c.finish();
}

#[test]
fn backups_bring_work_back() {
    let mut e = Env::new("vault-backups");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_BACKUP".into(), "on".into()));
    e.run("ann", ".", &["start", "p", "--preset", "just-me"]);
    std::fs::create_dir_all(e.path("usb")).unwrap();
    let o = e.run("ann", "p", &["config", "backup-folder", "../usb"]);
    c.check("a backup folder can be chosen", o.contains("backup-folder is now") && e.exists("usb/ehiko-backups"), &o);
    e.write("a-file", "not a folder\n");
    let o = e.run("ann", "p", &["config", "backup-folder", "../a-file/inside"]);
    c.check("a folder that can't be written is refused", o.contains("can't write"), &o);
    protect(&e, "ann", "p");
    e.write("p/notes.txt", "SAVED-MARKER-7781\n");
    e.run("ann", "p", &["save", "Notes"]);
    e.write("p/notes.txt", "UNSAVED-MARKER-4410\n");
    e.write("p/draft.txt", "draft\n");
    e.run("ann", "p", &["record", "-m", "tmp"]);
    e.run("ann", "p", &["undo"]);

    c.section("what the backups hold");
    c.check("the chosen folder has a copy of the project", e.exists("usb/ehiko-backups") && std::fs::read_dir(e.path("usb/ehiko-backups")).unwrap().count() >= 2, "");
    c.check("and the password file", e.exists("usb/ehiko-backups/identity.vault"), "");
    for (place, dir) in [("this computer", "ann-home/backups"), ("the chosen folder", "usb")] {
        let saved = contains_anywhere(&e.path(dir), b"SAVED-MARKER-7781");
        let unsaved = contains_anywhere(&e.path(dir), b"UNSAVED-MARKER-4410");
        c.check(&format!("backups on {place} hold saved and unsaved work"), saved.is_some() && unsaved.is_some(), &format!("{saved:?} {unsaved:?}"));
    }
    let o = e.run("ann", ".", &["backups"]);
    c.check("backups lists the project once", o.matches("  p  ").count() == 1, &o);

    c.section("the folder is deleted");
    std::fs::remove_dir_all(e.path("p")).unwrap();
    let o = e.run("ann", ".", &["bring-back", "1"]);
    c.check("bringing it back needs the password", o.contains("needs your Ehiko password"), &o);
    let o = e.run_env("ann", ".", &["bring-back", "1"], &[("EHIKO_UNLOCK", "wrong one!")]);
    c.check("a wrong password is refused", o.contains("wrong password") && !e.exists("p/.ehiko"), &o);
    let o = e.run_env("ann", ".", &["bring-back", "1"], &[("EHIKO_UNLOCK", PW)]);
    c.check("with the password it comes back", o.contains("brought back p"), &o);
    c.check("unsaved edits come back too", e.read("p/notes.txt").contains("UNSAVED-MARKER-4410") && e.exists("p/draft.txt"), &o);
    let ch = e.run("ann", "p", &["changes"]);
    c.check("as unsaved changes on top of the history", ch.contains("notes.txt") && ch.contains("draft.txt"), &ch);
    let h = e.run("ann", "p", &["history"]);
    c.check("the history is back", h.contains("Notes"), &h);

    c.section("a new computer with the password");
    let o = e.run("ben", ".", &["backups", "--from", "usb"]);
    c.check("backups --from lists a folder's backups", o.contains("  p  "), &o);
    let o = e.run("ben", ".", &["bring-back", "1", "--from", "usb", "--into", "q"]);
    c.check("it needs the password there too", o.contains("needs your Ehiko password"), &o);
    let o = e.run_env("ben", ".", &["bring-back", "1", "--from", "usb", "--into", "q"], &[("EHIKO_UNLOCK", PW)]);
    c.check("the password from the folder opens it", o.contains("brought back p") && e.read("q/notes.txt").contains("MARKER"), &o);
    let h = e.run("ben", "q", &["history"]);
    c.check("and this computer now has the identity", h.contains("Notes") && e.exists("ben-home/identity.vault"), &h);

    c.section("a new computer with the words");
    let words = words_of(&e.run("ann", "p", &["recovery-code"]));
    copy_dir(&e.path("usb/ehiko-backups"), &e.path("bare"));
    std::fs::remove_file(e.path("bare/identity.vault")).unwrap();
    let o = e.run("cid", ".", &["bring-back", "1", "--from", "bare", "--into", "r"]);
    c.check("without a password file it asks for the words", o.contains("--words"), &o);
    let o = e.run("cid", ".", &["bring-back", "1", "--from", "bare", "--into", "r", "--words", &words]);
    c.check("the words open it", o.contains("brought back p") && e.exists("r/notes.txt"), &o);
    e.run("dee", ".", &["start", "own"]);
    let o = e.run("dee", ".", &["bring-back", "1", "--from", "bare", "--into", "s"]);
    c.check("backups are plain copies, so the code comes back for anyone who holds them", o.contains("brought back p") && e.exists("s/notes.txt"), &o);

    c.section("choosing where backups go");
    e.run("eve", ".", &["start", "t"]);
    e.run("eve", "t", &["config", "backup-here", "off"]);
    e.run("eve", "t", &["config", "backup-folder", "../usb2"]);
    let info = |dir: &str| {
        let mut v = Vec::new();
        files_under(&e.path(dir), &mut v);
        v.into_iter().filter(|p| p.ends_with("info")).map(|p| std::fs::read_to_string(p).unwrap_or_default()).collect::<String>()
    };
    let before = info("eve-home/backups");
    e.write("t/x.txt", "x\n");
    e.run("eve", "t", &["save", "X"]);
    c.check("backup-here off stops new backups on this computer", info("eve-home/backups") == before, &info("eve-home/backups"));
    c.check("the folder still gets one", e.exists("usb2/ehiko-backups"), "");
    let o = e.run("eve", "t", &["config", "backup-folder", "off"]);
    c.check("backup-folder off stops it", o.contains("backup-folder is now off"), &o);
    c.finish();
}

struct Talk {
    child: std::process::Child,
    seen: Arc<Mutex<String>>,
    used: usize,
}

impl Talk {
    fn start(e: &Env, user: &str) -> Talk {
        Talk::start_with(e, user, "127.0.0.1:1")
    }

    fn start_with(e: &Env, user: &str, ollama: &str) -> Talk {
        let mut child = Command::new(BIN)
            .arg("setup")
            .current_dir(e.path("."))
            .env("EHIKO_OLLAMA", ollama)
            .env("EHIKO_HOME", e.path(&format!("{user}-home")))
            .env("EHIKO_ARGON2_KIB", "1024")
            .env("EHIKO_INTERACTIVE", "1")
            .env_remove("EHIKO_UNLOCK")
            .env_remove("XDG_RUNTIME_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let seen = Arc::new(Mutex::new(String::new()));
        for mut r in [Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>, Box::new(child.stderr.take().unwrap())] {
            let s = seen.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 512];
                while let Ok(n) = r.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    s.lock().unwrap().push_str(&String::from_utf8_lossy(&b[..n]));
                }
            });
        }
        Talk { child, seen, used: 0 }
    }

    fn wait_for(&mut self, prompt: &str) -> String {
        let start = Instant::now();
        loop {
            {
                let s = self.seen.lock().unwrap();
                if let Some(i) = s[self.used..].find(prompt) {
                    let got = s[self.used..self.used + i + prompt.len()].to_string();
                    self.used += i + prompt.len();
                    return got;
                }
            }
            if start.elapsed() > Duration::from_secs(30) {
                panic!("setup never asked '{prompt}'. It said:\n{}", self.seen.lock().unwrap());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn say(&mut self, prompt: &str, answer: &str) -> String {
        let got = self.wait_for(prompt);
        let input = self.child.stdin.as_mut().unwrap();
        input.write_all(format!("{answer}\n").as_bytes()).unwrap();
        input.flush().unwrap();
        got
    }

    fn finish(mut self) -> String {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        std::thread::sleep(Duration::from_millis(100));
        self.seen.lock().unwrap().clone()
    }
}

#[test]
fn first_setup() {
    let e = Env::new("vault-setup");
    let mut c = Checks::new();
    std::fs::create_dir_all(e.path("drive")).unwrap();
    let o = e.run("ann", ".", &["setup", "--status"]);
    c.check("before setup, the status says so", o.trim() == "not done", &o);
    let o = e.run("ann", ".", &["setup"]);
    c.check("setup needs a terminal", o.contains("run it in a terminal"), &o);

    let mut t = Talk::start_with(&e, "ann", &mock_ollama());
    t.say("choice [1]: ", "1");
    t.say("choice [2]: ", "1");
    t.say("how many hours? [8]: ", "4");
    t.say("at least 8 characters): ", PW);
    t.say("type it again: ", PW);
    t.wait_for("have you written them down? [Y/n]: ");
    let start = Instant::now();
    let shown = loop {
        let all = t.seen.lock().unwrap().clone();
        if words_of(&all).split(' ').count() == 24 || start.elapsed() > Duration::from_secs(10) {
            break all;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    t.child.stdin.as_mut().unwrap().write_all(b"y\n").unwrap();
    let words: Vec<String> = words_of(&shown).split(' ').map(|s| s.to_string()).collect();
    for _ in 0..2 {
        t.wait_for("type word ");
        let n: usize = {
            let start = Instant::now();
            loop {
                let s = t.seen.lock().unwrap();
                if let Some(end) = s[t.used..].find(':') {
                    let num = s[t.used..t.used + end].trim().parse().unwrap_or(0);
                    drop(s);
                    t.used += end + 1;
                    break num;
                }
                drop(s);
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let input = t.child.stdin.as_mut().unwrap();
        input.write_all(format!("{}\n", words.get(n.wrapping_sub(1)).cloned().unwrap_or_default()).as_bytes()).unwrap();
        input.flush().unwrap();
    }
    t.say("keep backups on this computer? [Y/n]: ", "");
    t.say("(Enter to skip): ", &e.path("drive").to_string_lossy());
    t.say("share your work when you save? [Y/n]: ", "n");
    t.say("send changes through a teammate? [Y/n]: ", "");
    t.say("pass changes on for teammates? [Y/n]: ", "");
    t.say("can reach this computer? [Y/n]: ", "n");
    t.say("by invite code? [Y/n]: ", "");
    t.say("(Enter to skip): ", "203.0.113.9:7071");
    t.say("use llama3.2:latest for the assistant? [Y/n]: ", "");
    t.say("choice (Enter to skip): ", "3");
    let out = t.finish();

    c.section("what setup asked and did");
    c.check("the steps are numbered in order", ["1. Your password", "2. Your recovery words", "3. Your backups", "4. Working with a team", "5. Your network", "6. The assistant"].iter().all(|x| out.contains(x)), &out);
    c.check("it finds a model server on this computer", out.contains("found a model server on this computer with: llama3.2:latest, coder") && out.contains("the assistant uses llama3.2:latest"), &out);
    c.check("the assistant model is saved", e.read("ann-home/model").trim() == "llama3.2:latest" && e.read("ann-home/ai/models.json").contains("\"default\":\"local\""), &e.read("ann-home/ai/models.json"));
    c.check("it shows 24 recovery words", words.len() == 24, &shown);
    c.check("checking two words marks them as written down", out.contains("those are right") && e.exists("ann-home/recovery-saved"), &out);
    c.check("it lists the commands for more choices", out.contains("ehiko config") && out.contains("ehiko settings") && out.contains("ehiko ai allow"), &out);
    c.check("it finishes, then asks to follow the founder on X and LinkedIn", out.contains("Finished. Ehiko is set up.") && out.contains("Do you want to follow him for updates?") && out.contains("https://x.com/akim_kern") && out.contains("https://www.linkedin.com/in/akim-kern-9a1850343/"), &out);
    c.check("choosing both prints both links", out.contains("follow on X: https://x.com/akim_kern") && out.contains("follow on LinkedIn: https://www.linkedin.com/in/akim-kern-9a1850343/"), &out);
    let cfg = e.run("ann", ".", &["config"]);
    c.check("the choices are saved", cfg.contains("session") && cfg.contains("unlock-hours  4") && cfg.contains("drive"), &cfg);
    c.check("the team and network choices are saved", cfg.contains("autoshare     off") && cfg.contains("upnp          off") && cfg.contains("hide-sender   on") && cfg.contains("203.0.113.9:7071"), &cfg);
    c.check("the password is set", e.exists("ann-home/identity.vault") && !e.exists("ann-home/identity"), "");
    c.check("the backup folder has the password file", e.exists("drive/ehiko-backups/identity.vault"), "");
    let o = e.run("ann", ".", &["setup", "--status"]);
    c.check("afterwards, the status says done", o.trim() == "done", &o);
    let o = e.run("ann", ".", &["recover", "--key", &words.join(" ")]);
    c.check("the shown words are this computer's identity", o.contains("match the identity already"), &o);

    let mut t = Talk::start(&e, "ben");
    t.say("choice [1]: ", "1");
    t.say("choice [2]: ", "3");
    t.say("have you written them down? [Y/n]: ", "n");
    t.say("keep backups on this computer? [Y/n]: ", "n");
    t.say("(Enter to skip): ", "");
    let out = t.finish();
    c.section("skipping the choices");
    c.check("no password is fine", !e.exists("ben-home/identity.vault") && out.contains("no password"), &out);
    c.check("the other questions keep their defaults when skipped", out.contains("no model server found") && out.contains("The links are also on https://ehiko.org"), &out);
    c.check("not checking the words leaves the reminder", !e.exists("ben-home/recovery-saved"), &out);
    let cfg = e.run("ben", ".", &["config"]);
    c.check("the backup choice is saved", cfg.contains("backup-here   off"), &cfg);

    c.section("a new computer, starting from the words");
    let mut t = Talk::start(&e, "cid");
    t.say("choice [1]: ", "2");
    t.say("your 24 recovery words: ", "not the right words");
    t.say("your 24 recovery words: ", &words.join(" "));
    t.say("choice [2]: ", "2");
    t.say("at least 8 characters): ", "another pass 1");
    t.say("type it again: ", "another pass 1");
    t.say("keep backups on this computer? [Y/n]: ", "");
    t.say("(Enter to skip): ", "");
    let out = t.finish();
    c.check("wrong words are explained and asked again", out.contains("24 words") && out.contains("your identity is back"), &out);
    c.check("it doesn't show the words again", !out.contains("have you written them down"), &out);
    let o = e.run("cid", ".", &["recover", "--key", &words.join(" ")]);
    c.check("this computer now has the same identity", o.contains("match the identity already"), &o);
    c.check("with its own password", e.exists("cid-home/identity.vault"), "");

    c.section("asking before a command");
    let ask = [("EHIKO_ASK_SETUP", "1"), ("EHIKO_INTERACTIVE", "1")];
    let o = e.run_input("dee", ".", &["start", "p"], &ask, "n\n");
    c.check("any command first offers setup and names the command", o.contains("isn't set up yet") && o.contains("ehiko setup") && o.contains("do you want to set up your choices now?"), &o);
    c.check("saying no still runs the command", e.exists("p/.ehiko"), &o);
    let o = e.run_input("dee", "p", &["changes"], &ask, "n\n");
    c.check("it asks again next time", o.contains("isn't set up yet"), &o);
    let o = e.run_input("dee", ".", &["help"], &ask, "");
    c.check("help and version don't ask", !o.contains("isn't set up yet"), &o);
    let o = e.run_input("dee", "p", &["history"], &ask, "y\n3\nn\n\n\n");
    c.check("saying yes runs setup, then the command", o.contains("Finished.") && o.contains("now running  ehiko history"), &o);
    let o = e.run_input("dee", "p", &["history"], &ask, "");
    c.check("once set up, it doesn't ask", !o.contains("isn't set up yet"), &o);
    c.finish();
}
