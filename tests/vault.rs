mod common;
use common::*;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PW: &str = "correct horse";
const RPW: &str = "my cat sleeps on the blue piano";

fn words_of(out: &str) -> String {
    let mut w: Vec<(usize, String)> = Vec::new();
    for t in out.split_whitespace().collect::<Vec<_>>().windows(2) {
        if let Some(n) = t[0].strip_suffix('.').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=26).contains(n) && t[1].chars().all(|c| c.is_ascii_lowercase())) {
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
    c.check("recovery-code shows 26 numbered words", words.split(' ').count() == 26, &out);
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
    let i = (0..25).find(|&i| wrong[i] != wrong[i + 1]).unwrap();
    wrong.swap(i, i + 1);
    let o = e.run("cid", ".", &["recover", "--key", &wrong.join(" ")]);
    c.check("swapped words are caught", o.contains("don't add up") && !e.exists("cid-home/identity"), &o);
    let o = e.run("cid", ".", &["recover", "--key", &words.split(' ').take(23).collect::<Vec<_>>().join(" ")]);
    c.check("too few words are caught", o.contains("26 words"), &o);
    let o = e.run("cid", ".", &["recover", "--key", "short"]);
    c.check("a short answer is neither words nor a recovery password", o.contains("neither recovery words"), &o);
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
    readers: Vec<std::thread::JoinHandle<()>>,
    stdout: Arc<Mutex<String>>,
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
        let stdout = Arc::new(Mutex::new(String::new()));
        let mut readers = Vec::new();
        for (mut r, only) in [(Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>, Some(stdout.clone())), (Box::new(child.stderr.take().unwrap()), None)] {
            let s = seen.clone();
            readers.push(std::thread::spawn(move || {
                let mut b = [0u8; 512];
                while let Ok(n) = r.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&b[..n]);
                    s.lock().unwrap().push_str(&text);
                    if let Some(o) = &only {
                        o.lock().unwrap().push_str(&text);
                    }
                }
            }));
        }
        Talk { child, seen, used: 0, readers, stdout }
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
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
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
    t.say("or Enter for random recovery words): ", "short");
    t.say("or Enter for random recovery words): ", RPW);
    t.say("type it again: ", RPW);
    t.say("choice [2]: ", "1");
    t.say("how many hours? [8]: ", "4");
    t.say("at least 8 characters): ", PW);
    t.say("type it again: ", PW);
    t.say("keep backups on this computer? [Y/n]: ", "");
    t.say("(Enter to skip): ", &e.path("drive").to_string_lossy());
    t.say("share your work when you save? [Y/n]: ", "n");
    t.say("through a teammate's computer? [Y/n]: ", "");
    t.say("pass changes on for teammates? [Y/n]: ", "");
    t.say("can reach this computer? [Y/n]: ", "n");
    t.say("by invite code? [Y/n]: ", "");
    t.say("(Enter to skip): ", "203.0.113.9:7071");
    t.say("use llama3.2:latest for the assistant? [Y/n]: ", "");
    let out = t.finish();

    c.section("what setup asked and did");
    c.check("the steps are numbered in order", ["1. Your recovery password", "2. Your password", "3. Your backups", "4. Working with a team", "5. Your network", "6. The assistant"].iter().all(|x| out.contains(x)), &out);
    c.check("it finds a model server on this computer", out.contains("found a model server on this computer with: llama3.2:latest, coder") && out.contains("the assistant uses llama3.2:latest"), &out);
    c.check("the assistant model is saved", e.read("ann-home/model").trim() == "llama3.2:latest" && e.read("ann-home/ai/models.json").contains("\"default\":\"local\""), &e.read("ann-home/ai/models.json"));
    c.check("a short recovery password is refused", out.contains("use at least 12 characters"), &out);
    c.check("a chosen recovery password needs no words to write down", out.contains("your recovery password is set") && !out.contains("have you written them down") && e.exists("ann-home/recovery-saved"), &out);
    c.check("the sharing question explains what the host and the teammate see", out.contains("the teammate's address instead of yours") && out.contains("can see that it came from your computer") && out.contains("send your changes through a teammate's computer?"), &out);
    c.check("it lists the commands for more choices", out.contains("ehiko config") && out.contains("ehiko settings") && out.contains("ehiko ai allow"), &out);
    c.check("it finishes with the founder's links, without a question", out.contains("Finished. Ehiko is set up.") && out.contains("Akim Kern built Ehiko. Subscribe for updates on X and LinkedIn") && out.contains("https://x.com/akim_kern") && out.contains("https://www.linkedin.com/in/akim-kern-9a1850343/") && !out.contains("Enter to skip): \n"), &out);
    c.check("it asks to star the GitHub repo", out.contains("please star it on GitHub") && out.contains("https://github.com/Vellanis/Ehiko"), &out);
    let cfg = e.run("ann", ".", &["config"]);
    c.check("the choices are saved", cfg.contains("session") && cfg.contains("unlock-hours  4") && cfg.contains("drive"), &cfg);
    c.check("the team and network choices are saved", cfg.contains("autoshare     off") && cfg.contains("upnp          off") && cfg.contains("hide-sender   on") && cfg.contains("203.0.113.9:7071"), &cfg);
    c.check("the password is set", e.exists("ann-home/identity.vault") && !e.exists("ann-home/identity"), "");
    c.check("the backup folder has the password file", e.exists("drive/ehiko-backups/identity.vault"), "");
    let o = e.run("ann", ".", &["setup", "--status"]);
    c.check("afterwards, the status says done", o.trim() == "done", &o);
    let o = e.run("ann", ".", &["recover", "--key", RPW]);
    c.check("the recovery password is this computer's identity", o.contains("match the identity already"), &o);
    let words = words_of(&e.run_env("ann", ".", &["recovery-code"], &[("EHIKO_UNLOCK", PW)]));
    c.check("recovery words are still there for the same identity", words.split(' ').count() == 26, &words);
    let o = e.run("ann", ".", &["recover", "--key", &words]);
    c.check("the words give the same identity as the recovery password", o.contains("match the identity already"), &o);

    let mut t = Talk::start(&e, "ben");
    t.say("choice [1]: ", "1");
    t.say("or Enter for random recovery words): ", "");
    t.say("choice [2]: ", "3");
    t.say("have you written them down? [Y/n]: ", "n");
    t.say("keep backups on this computer? [Y/n]: ", "n");
    t.say("(Enter to skip): ", "");
    let out = t.finish();
    c.section("skipping the choices");
    c.check("no password is fine", !e.exists("ben-home/identity.vault") && out.contains("no password"), &out);
    c.check("skipping the recovery password gives random words", out.contains("Ehiko made random recovery words") && out.contains("have you written them down"), &out);
    c.check("the other questions keep their defaults when skipped", out.contains("no model server found"), &out);
    c.check("not checking the words leaves the reminder", !e.exists("ben-home/recovery-saved"), &out);
    let cfg = e.run("ben", ".", &["config"]);
    c.check("the backup choice is saved", cfg.contains("backup-here   off"), &cfg);

    c.section("a new computer, starting from the recovery password");
    let mut t = Talk::start(&e, "cid");
    t.say("choice [1]: ", "2");
    t.say("or recovery words: ", "too short");
    t.say("or recovery words: ", RPW);
    t.say("type it again: ", "a typo in it here");
    t.say("or recovery words: ", RPW);
    t.say("type it again: ", RPW);
    t.say("choice [2]: ", "2");
    t.say("at least 8 characters): ", "another pass 1");
    t.say("type it again: ", "another pass 1");
    t.say("keep backups on this computer? [Y/n]: ", "");
    t.say("(Enter to skip): ", "");
    let out = t.finish();
    c.check("a short answer and a typo are explained and asked again", out.contains("neither recovery words") && out.contains("those don't match") && out.contains("your identity is back"), &out);
    c.check("it doesn't show the words again", !out.contains("have you written them down"), &out);
    let o = e.run("cid", ".", &["recover", "--key", &words]);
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

fn words_on(e: &Env, user: &str) -> String {
    words_of(&e.run(user, ".", &["recovery-code"]))
}

#[test]
fn recovery_password_edge_cases() {
    let mut e = Env::new("vault-recovery-edges");
    let mut c = Checks::new();
    let list = ehiko::words::encode(&[5u8; 32]).join(" ");
    let messy = "  My Dog Rex   ate the 2nd draft \r";
    let tidy = "My Dog Rex ate the 2nd draft";

    c.section("setup refuses weak or confusing recovery passwords");
    let mut t = Talk::start(&e, "ann");
    t.say("choice [1]: ", "1");
    t.say("or Enter for random recovery words): ", "            ");
    t.say("or Enter for random recovery words): ", &list);
    t.say("or Enter for random recovery words): ", messy);
    t.say("type it again: ", tidy);
    t.say("choice [2]: ", "3");
    t.say("keep backups on this computer? [Y/n]: ", "");
    t.say("(Enter to skip): ", "");
    t.say("share your work when you save? [Y/n]: ", "");
    t.say("through a teammate's computer? [Y/n]: ", "n");
    let printed = t.stdout.clone();
    let out = t.finish();
    let printed = printed.lock().unwrap().clone();
    c.check("only spaces count as too short", out.contains("use at least 12 characters"), &out);
    c.check("a list of recovery words can't be a recovery password", out.contains("looks like a list of recovery words"), &out);
    c.check("extra spaces and a Windows line ending still match the second time", out.contains("your recovery password is set"), &out);
    c.check("no words to write down", !out.contains("have you written them down"), &out);
    c.check("setup ends with the GitHub link", printed.trim_end().ends_with("https://github.com/Vellanis/Ehiko"), &printed);
    let cfg = e.run("ann", ".", &["config"]);
    c.check("turning off sending through a teammate is saved", cfg.contains("hide-sender   off"), &cfg);
    let ann = words_on(&e, "ann");
    c.check("the identity has recovery words too", ann.split(' ').count() == 26, &ann);

    c.section("recover on other computers");
    let o = e.run("bob", ".", &["recover", "--key", tidy]);
    c.check("the tidy password brings the same identity back", o.contains("your identity is back") && words_on(&e, "bob") == ann, &o);
    let o = e.run("bea", ".", &["recover", "--key", "\tMy Dog Rex\nate the 2nd draft   "]);
    c.check("tabs, new lines and extra spaces don't matter", o.contains("your identity is back") && words_on(&e, "bea") == ann, &o);
    e.run("bia", ".", &["recover", "--key", "my dog rex ate the 2nd draft"]);
    c.check("capital letters do matter", words_on(&e, "bia") != ann, &words_on(&e, "bia"));
    let o = e.run_env("bo", ".", &["recover"], &[("EHIKO_RECOVERY", tidy)]);
    c.check("EHIKO_RECOVERY works for scripts", o.contains("your identity is back") && words_on(&e, "bo") == ann, &o);
    let grid = e.run("ann", ".", &["recovery-code"]);
    let o = e.run("bu", ".", &["recover", "--key", &grid]);
    c.check("the printed list with its numbers can be pasted as it is", o.contains("your identity is back") && words_on(&e, "bu") == ann, &o);
    let o = e.run("by", ".", &["recover", "--key", &ann.to_uppercase()]);
    c.check("recovery words in capitals work", o.contains("your identity is back") && words_on(&e, "by") == ann, &o);
    let mut wrong: Vec<&str> = ann.split(' ').collect();
    wrong[9] = "zzzzzz";
    let o = e.run("bx", ".", &["recover", "--key", &wrong.join(" ")]);
    c.check("a wrong recovery word is named and nothing is saved", o.contains("word 10") && !e.exists("bx-home/identity"), &o);
    let o = e.run("bz", ".", &["recover", "--key", &list]);
    c.check("a list of words is read as recovery words, not as a password", o.contains("your identity is back") && words_on(&e, "bz") == list, &o);
    let o = e.run("bob", ".", &["recover", "--key", "a totally different sentence"]);
    c.check("another password won't replace the identity without --force", o.contains("--force") && words_on(&e, "bob") == ann, &o);

    c.section("old 24-word lists from earlier versions");
    let old = "written oracular disk friendly edit wheel regress oblique always nonce whoever hazard capital beaver bypass mere mixed amended moose coming manifest speak cabin minimum";
    let o = e.run("old", ".", &["recover", "--key", old]);
    c.check("an old list still brings its identity back and asks for the new words", o.contains("your identity is back") && o.contains("24 recovery words from an older Ehiko") && o.contains("ehiko recovery-code"), &o);
    e.run("olp", ".", &["recover", "--key", "My Dog Rex ate the 2nd draft"]);
    c.check("it is the same identity as before", words_on(&e, "old") == words_on(&e, "olp") && words_on(&e, "old").split(' ').count() == 26, &words_on(&e, "old"));
    let mut swapped: Vec<&str> = old.split(' ').collect();
    swapped.swap(0, 1);
    let o = e.run("olx", ".", &["recover", "--key", &swapped.join(" ")]);
    c.check("a swap in this old list is caught too", o.contains("don't add up") && !e.exists("olx-home/identity"), &o);
    c.check("until the new words are confirmed, recovery counts as not saved", !e.exists("old-home/recovery-saved"), "");
    let mut t = Talk::start(&e, "oly");
    t.say("choice [1]: ", "2");
    t.say("or recovery words: ", old);
    t.say("choice [2]: ", "3");
    t.say("have you written them down? [Y/n]: ", "n");
    let out = t.finish();
    c.check("setup with an old list goes straight on to the new 26 words", out.contains("your identity is back") && out.contains("24 recovery words from an older Ehiko") && out.contains("These 26 words"), &out);

    e.run("olq", ".", &["start", "oq", "--preset", "just-me"]);
    e.write("olq-home/recovery-saved", "confirmed\n");
    let o = e.run("olq", "oq", &[]);
    c.check("someone who confirmed the old 24 words is asked once to write down the new list", o.contains("26 words with a stronger check"), &o);
    c.check("and told that a recovery password needs no words", o.contains("If you use a recovery password, you don't need the words") && o.contains("recovery-code --password"), &o);
    e.run("olq", "oq", &["recovery-code", "--saved"]);
    let o = e.run("olq", "oq", &[]);
    c.check("confirming the new list stops the reminder", !o.contains("recovery words") && e.read("olq-home/recovery-saved").trim() == "words 26", &o);
    e.write("olq-home/recovery-saved", "confirmed\n");
    let o = e.run("olq", "oq", &["recovery-code", "--password"]);
    let after = e.run("olq", "oq", &[]);
    c.check("saying you use a recovery password stops it too, without showing any words", o.contains("won't remind you") && !o.contains(" 1. ") && !after.contains("recovery words") && e.read("olq-home/recovery-saved").trim() == "password", &format!("{o}{after}"));

    c.section("typing a recovery password at ehiko recover");
    let ask = [("EHIKO_INTERACTIVE", "1")];
    let o = e.run_input("ty", ".", &["recover"], &ask, "My Dog Rex ate the 2nd draft\nMy Dog Rex ate the 2nd drafts\n");
    c.check("a typo in the second entry changes nothing", o.contains("don't match") && !e.exists("ty-home/identity"), &o);
    let o = e.run_input("ty", ".", &["recover"], &ask, "My Dog Rex ate the 2nd draft\n My Dog Rex  ate the 2nd draft\n");
    c.check("two matching entries bring the identity back", o.contains("your identity is back") && words_on(&e, "ty") == ann, &o);
    let o = e.run_input("tw", ".", &["recover"], &ask, &format!("{ann}\n"));
    c.check("recovery words are asked only once, since their check catches typos", o.contains("your identity is back") && !o.contains("type it again"), &o);

    c.section("setup again");
    let mut t = Talk::start(&e, "ann");
    t.say("choice [2]: ", "3");
    let out = t.finish();
    c.check("a second setup doesn't show the words when recovery is saved", out.contains("already has your identity") && !out.contains("These 26 words") && !out.contains("have you written them down"), &out);
    c.check("and it keeps the same identity", words_on(&e, "ann") == ann, "");

    c.section("giving up");
    let mut t = Talk::start(&e, "cat");
    t.say("choice [1]: ", "2");
    t.say("or recovery words: ", "short");
    t.say("or recovery words: ", "");
    t.say("or recovery words: ", "still short");
    let out = t.finish();
    c.check("three wrong answers stop with a way forward", out.contains("ehiko recover") && !e.exists("cat-home/identity"), &out);
    let mut t = Talk::start(&e, "dan");
    t.say("choice [1]: ", "1");
    for _ in 0..3 {
        t.say("or Enter for random recovery words): ", "too short");
    }
    t.say("choice [2]: ", "3");
    t.say("have you written them down? [Y/n]: ", "n");
    let out = t.finish();
    c.check("three short recovery passwords fall back to random words", out.contains("random recovery words for you instead") && out.contains("These 26 words"), &out);
    let mut t = Talk::start(&e, "dot");
    t.say("choice [1]: ", "1");
    t.say("or Enter for random recovery words): ", "first long sentence here");
    t.say("type it again: ", "first long sentence herE");
    t.say("or Enter for random recovery words): ", "first long sentence here");
    t.say("type it again: ", "first long sentence here");
    t.say("choice [2]: ", "3");
    let out = t.finish();
    c.check("a typo in the second try is caught and asked again", out.contains("the two don't match") && out.contains("your recovery password is set"), &out);
    let o = e.run("dix", ".", &["recover", "--key", "first long sentence here"]);
    c.check("and the right one is kept", o.contains("your identity is back") && words_on(&e, "dix") == words_on(&e, "dot"), &o);

    c.section("bringing a backup back with a recovery password");
    e.extra.push(("EHIKO_BACKUP".into(), "on".into()));
    e.run("fay", ".", &["recover", "--key", "fay keeps her notes in a tin"]);
    e.run("fay", ".", &["start", "p", "--preset", "just-me"]);
    std::fs::create_dir_all(e.path("usb")).unwrap();
    e.run("fay", "p", &["config", "backup-folder", "../usb"]);
    e.write("p/notes.txt", "FAY-MARKER-2290\n");
    e.run("fay", "p", &["save", "Notes"]);
    let o = e.run("gus", ".", &["bring-back", "1", "--from", "usb", "--into", "q", "--words", "fay keeps her notes in a tim"]);
    c.check("a typo in the recovery password is caught before anything is saved", o.contains("that recovery password belong") && !e.exists("gus-home/identity") && !e.exists("q/.ehiko"), &o);
    let o = e.run("gus", ".", &["bring-back", "1", "--from", "usb", "--into", "q", "--words", &list]);
    c.check("recovery words of someone else are caught too", o.contains("those recovery words belong") && !e.exists("gus-home/identity"), &o);
    let o = e.run("gus", ".", &["bring-back", "1", "--from", "usb", "--into", "q", "--words", " fay keeps  her notes in a tin "]);
    c.check("the right recovery password brings the project back", o.contains("brought back p") && e.read("q/notes.txt").contains("FAY-MARKER-2290"), &o);
    c.check("and gives this computer fay's identity", words_on(&e, "gus") == words_on(&e, "fay"), "");

    c.section("recovery passwords stay out of the journal");
    let journal = ["bob", "bea", "gus", "fay"].iter().map(|u| e.read(&format!("{u}-home/journal"))).collect::<String>();
    c.check("the journal hides recovery passwords", !journal.contains("Rex") && !journal.contains("tin") && journal.contains("[hidden]"), &journal);
    c.finish();
}
