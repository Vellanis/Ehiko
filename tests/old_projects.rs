mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const CONVERTED: &str = "converted this project from the old ehiko format";

fn unpack(name: &str) -> Vec<(String, Vec<u8>)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(format!("{name}.bin"));
    let b = fs::read(path).unwrap();
    let head = b"ehiko test fixture 1\n";
    assert!(b.starts_with(head), "{name} is not a test fixture");
    let mut i = head.len();
    let take = |i: &mut usize| {
        let n = u32::from_le_bytes(b[*i..*i + 4].try_into().unwrap()) as usize;
        let v = b[*i + 4..*i + 4 + n].to_vec();
        *i += 4 + n;
        v
    };
    let mut out = Vec::new();
    while i < b.len() {
        let rel = String::from_utf8(take(&mut i)).unwrap();
        let data = take(&mut i);
        out.push((rel, data));
    }
    out
}

fn big() -> Vec<u8> {
    (0..80000u64).map(|i| ((i * 2654435761) >> 13) as u8).collect()
}

fn place(e: &Env, name: &str, user: &str, project: &str) {
    for (rel, data) in unpack(name) {
        let (part, rest) = rel.split_once('/').unwrap();
        let to = match part {
            "home" if user.is_empty() => continue,
            "home" => format!("{user}-home/{rest}"),
            "dot" => format!("{project}/.ehiko/{rest}"),
            _ => format!("{project}/{rest}"),
        };
        let to = e.path(&to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, data).unwrap();
    }
    fs::write(e.path(&format!("{project}/big.bin")), big()).unwrap();
}

fn piece_files(e: &Env, project: &str) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for x in fs::read_dir(d).unwrap().flatten() {
            if x.path().is_dir() {
                walk(&x.path(), out);
            } else {
                out.push(x.path());
            }
        }
    }
    let mut out = Vec::new();
    walk(&e.path(&format!("{project}/.ehiko/objects")), &mut out);
    out.sort();
    out
}

fn untouched(e: &Env, project: &str) -> bool {
    e.exists(&format!("{project}/.ehiko/keyring"))
        && !e.exists(&format!("{project}/.ehiko/format"))
        && !e.exists(&format!("{project}/.ehiko-converting"))
        && !e.exists(&format!("{project}/.ehiko-unused-old"))
}

fn first_line(s: &str) -> String {
    s.lines().find(|l| !l.trim().is_empty() && !l.starts_with(CONVERTED)).unwrap_or("").to_string()
}

fn opens(name: &str) {
    let e = Env::new(&format!("old-{name}"));
    let mut c = Checks::new();
    c.section(&format!("a project made by {name}, left in the middle of a combine"));
    place(&e, name, "me", "p");
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("ehiko convert succeeds", ok, &err);
    c.check("it says the project was converted and how many saves it kept", err.contains(CONVERTED) && err.contains("kept its 4 saved versions"), &err);
    let (_, out, _) = e.run_split("me", "p", &["log"]);
    let lines: Vec<&str> = out.lines().collect();
    c.check("main's saves are listed, newest first", lines.len() == 3 && lines[0].contains("on main") && lines[1].contains("second") && lines[2].contains("first"), &out);
    c.check("the project uses the new format", e.exists("p/.ehiko/format") && !e.exists("p/.ehiko/keyring"), "");
    c.check("the old copy is kept aside", e.exists("p/.ehiko-unused-old/keyring") && e.exists("p/.ehiko-unused-old/objects"), "");
    c.check("Git ignores the old copy", e.read("p/.ehiko-unused-old/.gitignore") == "*\n", "");
    c.check("no lock is left behind", !e.exists("p/.ehiko-converting"), "");
    if let Some((_, id)) = unpack(name).into_iter().find(|(r, _)| r == "dot/id") {
        c.check("the backup id is kept, so old backups still match", fs::read(e.path("p/.ehiko/id")).ok() == Some(id), "");
    }
    let o = e.run("me", "p", &["status"]);
    c.check("the combine is still in progress", o.contains("combining feature"), &o);
    c.check("unchanged files, large ones too, don't show as changed", !o.contains("big.bin") && !o.contains("k.txt") && !o.contains("b.txt"), &o);
    let first = lines.last().unwrap_or(&"").split_whitespace().next().unwrap_or("").to_string();
    let o = e.run("me", "p", &["show", &first, "a.txt"]);
    c.check("an older save reads with its own content", o.trim_end() == "hello", &o);
    let o = e.run("me", "p", &["show", &first, "sub/b.txt"]);
    c.check("files in folders read too", o.trim_end() == "inside", &o);
    let o = e.run("me", "p", &["show", "feature", "f.txt"]);
    c.check("the other branch's files read", o.trim_end() == "new", &o);
    let o = e.run("me", "p", &["ideas"]);
    c.check("both branches are kept", o.contains("feature") && o.contains("* main"), &o);
    let o = e.run("me", "p", &["conflicts"]);
    c.check("the conflict shows both sides", o.contains("a.txt") && o.contains("main") && o.contains("feature"), &o);
    let o = e.run("me", "p", &["keep", "theirs"]);
    c.check("a side can be picked", o.contains("kept theirs"), &o);
    let o = e.run("me", "p", &["save", "combine"]);
    c.check("the combine can be finished", o.contains("saved \"combine\""), &o);
    let (_, out, err) = e.run_split("me", "p", &["log"]);
    c.check("later commands don't convert again", !err.contains(CONVERTED), &err);
    c.check("the result joins both branches", first_line(&out).contains("(combine)"), &out);
    c.check("with the chosen side and the other branch's file", e.read("p/a.txt") == "feature\n" && e.read("p/f.txt") == "new\n", "");
    fs::remove_file(e.path("p/big.bin")).unwrap();
    e.write("p/k.txt", "scratch\n");
    let o = e.run("me", "p", &["discard"]);
    c.check("a large file comes back byte for byte", fs::read(e.path("p/big.bin")).ok() == Some(big()), &o);
    c.check("an edited file comes back as saved", e.read("p/k.txt") == "keep\n", &o);
    e.write("p/a.txt", "after\n");
    let o = e.run("me", "p", &["save", "after"]);
    c.check("new saves work", o.contains("saved \"after\""), &o);
    let o = e.run("me", "p", &["undo"]);
    c.check("undo takes back the new save", o.contains("undid"), &o);
    let o = e.run("me", "p", &["log"]);
    c.check("and the converted saves are still there", first_line(&o).contains("(combine)") && o.contains("first"), &o);

    c.section(&format!("{name}: stopping the combine instead"));
    let e = Env::new(&format!("old-{name}-abort"));
    place(&e, name, "me", "p");
    e.run("me", "p", &["convert"]);
    let o = e.run("me", "p", &["combine", "--abort"]);
    c.check("the combine can be stopped", o.contains("combine aborted"), &o);
    c.check("the files go back to main", e.read("p/a.txt") == "main\n" && !e.exists("p/f.txt"), "");
    let o = e.run("me", "p", &["changes"]);
    c.check("and match main's last save", o.contains("no changes"), &o);
    let o = e.run("me", "p", &["switch", "feature"]);
    c.check("switching branches works", o.contains("on feature"), &o);
    c.check("and brings the branch's files", e.read("p/a.txt") == "feature\n" && e.read("p/f.txt") == "new\n" && fs::read(e.path("p/big.bin")).ok() == Some(big()), "");

    c.section(&format!("{name}: undo history from the old version"));
    let e = Env::new(&format!("old-{name}-undo"));
    place(&e, name, "me", "p");
    e.run("me", "p", &["convert"]);
    let o = e.run("me", "p", &["undo"]);
    c.check("undo knows the old version's last step", o.contains("undid: combine feature"), &o);
    let o = e.run("me", "p", &["status"]);
    c.check("and leaves main clean", o.contains("no changes") && !o.contains("combining"), &o);
    let o = e.run("me", "p", &["undo"]);
    c.check("a second undo goes further back", o.contains("undid: discard"), &o);
    c.check("and brings back the discarded edit", e.read("p/k.txt") == "oops\n", &o);
    c.finish();
}

#[test]
fn opens_projects_from_0_1() {
    opens("old-0.1");
}

#[test]
fn opens_projects_from_0_12() {
    opens("old-0.12");
}

#[test]
fn you_choose_whether_to_convert() {
    let mut c = Checks::new();
    c.section("commands that aren't in a terminal explain the choice and change nothing");
    let cases: &[(&str, &[&str])] = &[
        ("p", &["changes"]),
        ("p", &["status"]),
        ("p", &["ideas"]),
        ("p", &["history"]),
        ("p", &["save", "x"]),
        ("p/sub", &["changes"]),
        ("p", &["api", "state", "--offline"]),
    ];
    let e = Env::new("old-choice");
    place(&e, "old-0.12", "me", "p");
    for (cwd, args) in cases {
        let (ok, out, err) = e.run_split("me", cwd, args);
        let what = format!("ehiko {} in {cwd}", args.join(" "));
        c.check(&format!("{what} stops"), !ok && out.trim().is_empty(), &format!("{out}{err}"));
        c.check(&format!("{what} gives the message the VS Code extension looks for"), err.contains("0.14 or older") && err.contains("ehiko convert") && err.contains("ehiko start"), &err);
        c.check(&format!("{what} changes nothing"), untouched(&e, "p"), "");
    }
    let o = e.run("me", "p", &["start"]);
    c.check("ehiko start in an old project points to ehiko convert", o.contains("0.14 or older") && o.contains("ehiko convert"), &o);
    c.check("and changes nothing", untouched(&e, "p"), "");

    c.section("in a terminal, Ehiko asks");
    let o = e.run_input("me", "p", &["status"], &[("EHIKO_INTERACTIVE", "1")], "no\n");
    c.check("it explains and asks before converting", o.contains("Convert it now?") && o.contains("doesn't encrypt files"), &o);
    c.check("no keeps the project as it is", o.contains("nothing was changed") && untouched(&e, "p"), &o);
    let o = e.run_input("me", "p", &["status"], &[("EHIKO_INTERACTIVE", "1")], "\n");
    c.check("an empty answer counts as no", o.contains("nothing was changed") && untouched(&e, "p"), &o);
    let o = e.run_input("me", "p", &["status"], &[("EHIKO_INTERACTIVE", "1")], "yes\n");
    c.check("yes converts it", o.contains(CONVERTED) && e.exists("p/.ehiko/format"), &o);
    c.check("and then runs the command", o.contains("combining feature"), &o);
    let o = e.run_input("me", "p", &["status"], &[("EHIKO_INTERACTIVE", "1")], "");
    c.check("it doesn't ask again", !o.contains("Convert it now?") && o.contains("combining feature"), &o);

    c.section("ehiko convert");
    let e = Env::new("old-convert-cmd");
    place(&e, "old-0.12", "me", "p");
    let (ok, _, err) = e.run_split("me", "p/sub", &["convert"]);
    c.check("works from a folder inside the project", ok && err.contains(CONVERTED), &err);
    let (ok, out, _) = e.run_split("me", "p", &["convert"]);
    c.check("a second time says there's nothing to convert", ok && out.contains("already uses the new format"), &out);
    let (_, out, _) = e.run_split("me", "p", &["api", "state", "--offline"]);
    let t = out.trim();
    c.check("afterwards the VS Code extension gets clean data", t.starts_with('{') && t.ends_with('}'), &out);
    c.check("and sees the combine in progress", t.contains("\"merging\"") && !t.contains("\"merging\":null"), &out);
    let o = e.run("me", ".", &["convert"]);
    c.check("outside a project it says so", o.contains("not inside an Ehiko project"), &o);
    c.finish();
}

const KEY_0_12: &str = "0c30-4fbd-356f-3dfc-ba57-4ca7-ed59-3264-e59c-2838-f742-607d-74e3-1d14-e347-12ec";

#[test]
fn another_identity_leaves_it_alone() {
    let e = Env::new("old-other");
    let mut c = Checks::new();
    e.write("mine/a.txt", "x\n");
    e.run("bob", "mine", &["start", "--account", "bob"]);
    let bob = fs::read(e.path("bob-home/identity")).unwrap();
    place(&e, "old-0.12", "", "p");
    let (ok, _, err) = e.run_split("bob", "p", &["convert"]);
    c.check("it fails", !ok, &err);
    c.check("and explains the project was made with another identity", err.contains("another Ehiko identity") && err.contains("--words"), &err);
    c.check("and changes nothing", untouched(&e, "p"), "");
    let (ok, _, err) = e.run_split("nobody", "p", &["convert"]);
    c.check("with no identity at all it asks for one first", !ok && err.contains("no Ehiko identity"), &err);
    c.check("and changes nothing", untouched(&e, "p"), "");

    c.section("the old identity's key opens the old history");
    let wrong = "1111-2222-3333-4444-5555-6666-7777-8888-9999-aaaa-bbbb-cccc-dddd-eeee-ffff-0000";
    let (ok, _, err) = e.run_split("bob", "p", &["convert", "--words", wrong]);
    c.check("a key of another identity is refused", !ok && err.contains("different identity"), &err);
    c.check("and changes nothing", untouched(&e, "p"), "");
    let o = e.run_input("bob", "p", &["convert"], &[("EHIKO_INTERACTIVE", "1")], &format!("{wrong}\n\n"));
    c.check("in a terminal it asks for the old identity's key", o.contains("identity key of that identity"), &o);
    c.check("a wrong key can be retried, and Enter stops", o.contains("different identity") && o.contains("nothing was changed") && untouched(&e, "p"), &o);
    let o = e.run_input("bob", "p", &["convert"], &[("EHIKO_INTERACTIVE", "1")], &format!("{wrong}\n{KEY_0_12}\n"));
    c.check("the right key converts the project", o.contains(CONVERTED) && o.contains("kept its 4 saved versions"), &o);
    c.check("bob's identity on this computer stays the same", fs::read(e.path("bob-home/identity")).ok() == Some(bob), "");
    let o = e.run("bob", "p", &["log"]);
    c.check("and bob can use the converted project", o.contains("on main") && o.contains("first"), &o);
    let e = Env::new("old-other-flag");
    e.write("mine/a.txt", "x\n");
    e.run("bob", "mine", &["start", "--account", "bob"]);
    place(&e, "old-0.12", "", "p");
    let (ok, _, err) = e.run_split("bob", "p", &["convert", "--words", &KEY_0_12.replace('-', "").to_uppercase()]);
    c.check("--words takes the key with or without dashes", ok && err.contains(CONVERTED), &err);
    c.finish();
}

#[test]
fn damaged_old_projects_change_nothing() {
    let mut c = Checks::new();
    let e = Env::new("old-damaged");
    place(&e, "old-0.1", "me", "p");
    let pieces = piece_files(&e, "p");
    c.check("the fixture has saved pieces to test", pieces.len() > 20, "");
    let mut caught = 0;
    for (i, piece) in pieces.iter().enumerate() {
        let good = fs::read(piece).unwrap();
        let mut bad = good.clone();
        let mid = bad.len() / 2;
        bad[mid] ^= 1;
        fs::write(piece, &bad).unwrap();
        let (ok, _, err) = e.run_split("me", "p", &["convert"]);
        if ok {
            c.check(&format!("piece {i} is only in the undo history, and the saves still convert"), err.contains("kept its 4 saved versions"), &err);
            fs::remove_dir_all(e.path("p/.ehiko")).unwrap();
            fs::rename(e.path("p/.ehiko-unused-old"), e.path("p/.ehiko")).unwrap();
            fs::remove_file(e.path("p/.ehiko/.gitignore")).unwrap();
        } else {
            caught += 1;
            c.check(&format!("damaged piece {i} is caught"), err.contains("can't convert") && err.contains("damaged"), &err);
        }
        c.check(&format!("damaged piece {i} changes nothing"), untouched(&e, "p"), "");
        fs::write(piece, &good).unwrap();
    }
    c.check("most damaged pieces stop the conversion", caught * 4 >= pieces.len() * 3, &format!("{caught} of {}", pieces.len()));
    let piece = &pieces[pieces.len() / 2];
    let good = fs::read(piece).unwrap();
    fs::remove_file(piece).unwrap();
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("a missing piece is caught", !ok && err.contains("missing a saved piece"), &err);
    c.check("and says how to start over", err.contains("ehiko start") && err.contains("Nothing was changed"), &err);
    c.check("and changes nothing", untouched(&e, "p"), "");
    fs::write(piece, good).unwrap();
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("once the piece is back, the conversion works", ok && err.contains(CONVERTED), &err);
    let e = Env::new("old-damaged-state");
    place(&e, "old-0.12", "me", "p");
    let mut st = fs::read(e.path("p/.ehiko/state")).unwrap();
    let last = st.len() - 1;
    st[last] ^= 1;
    fs::write(e.path("p/.ehiko/state"), st).unwrap();
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("a damaged state file is caught", !ok && err.contains("state"), &err);
    c.check("and changes nothing", untouched(&e, "p"), "");
    c.finish();
}

#[test]
fn programs_opening_it_at_once_convert_it_once() {
    let mut c = Checks::new();
    let e = Env::new("old-together");
    place(&e, "old-0.12", "me", "p");
    let kids: Vec<_> = (0..4).map(|_| e.spawn_piped("me", "p", &["convert"])).collect();
    let outs: Vec<_> = kids.into_iter().map(|k| k.wait_with_output().unwrap()).collect();
    for (i, o) in outs.iter().enumerate() {
        c.check(&format!("program {i} succeeds"), o.status.success(), &String::from_utf8_lossy(&o.stderr));
        let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        c.check(&format!("program {i} either converts or finds it already done"), said.contains(CONVERTED) || said.contains("already uses the new format"), &said);
    }
    let converted = outs.iter().filter(|o| String::from_utf8_lossy(&o.stderr).contains(CONVERTED)).count();
    c.check("only one of them converts", converted == 1, &converted.to_string());
    c.check("one old copy is kept", e.exists("p/.ehiko-unused-old") && !e.exists("p/.ehiko-unused-old-2"), "");
    c.check("no lock is left behind", !e.exists("p/.ehiko-converting"), "");
    c.section("waiting for a conversion that's still running");
    let e = Env::new("old-waits");
    place(&e, "old-0.12", "me", "p");
    fs::create_dir(e.path("p/.ehiko-converting")).unwrap();
    let start = Instant::now();
    let mut kid = e.spawn_piped("me", "p", &["convert"]);
    std::thread::sleep(Duration::from_millis(1500));
    c.check("it waits while another program holds the lock", kid.try_wait().unwrap().is_none(), "");
    fs::remove_dir(e.path("p/.ehiko-converting")).unwrap();
    let o = kid.wait_with_output().unwrap();
    c.check("and goes on once the lock is gone", o.status.success() && String::from_utf8_lossy(&o.stderr).contains(CONVERTED), &String::from_utf8_lossy(&o.stderr));
    c.check("without waiting much longer", start.elapsed() < Duration::from_secs(10), "");
    c.finish();
}

#[test]
fn a_program_starting_between_the_two_folder_moves_waits() {
    let mut c = Checks::new();
    let e = Env::new("old-mid-swap");
    place(&e, "old-0.12", "me", "p");
    e.run("me", "p", &["convert"]);
    fs::rename(e.path("p/.ehiko"), e.path("p/.ehiko-converting")).unwrap();
    let mut kid = e.spawn_piped("me", "p", &["log"]);
    std::thread::sleep(Duration::from_millis(1500));
    c.check("it waits instead of saying there's no project", kid.try_wait().unwrap().is_none(), "");
    fs::rename(e.path("p/.ehiko-converting"), e.path("p/.ehiko")).unwrap();
    let o = kid.wait_with_output().unwrap();
    c.check("and opens the converted project once it's in place", o.status.success() && String::from_utf8_lossy(&o.stdout).lines().count() == 3, &format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    c.finish();
}

#[cfg(unix)]
fn age(p: &Path) {
    let past = std::time::SystemTime::now() - Duration::from_secs(60);
    for e in fs::read_dir(p).unwrap().flatten() {
        if e.path().is_file() {
            fs::File::open(e.path()).unwrap().set_modified(past).unwrap();
        }
    }
    fs::File::open(p).unwrap().set_modified(past).unwrap();
}

#[cfg(unix)]
#[test]
fn a_conversion_stopped_between_the_two_folder_moves_is_finished() {
    let mut c = Checks::new();
    let e = Env::new("old-stopped-swap");
    place(&e, "old-0.12", "me", "p");
    e.run("me", "p", &["convert"]);
    fs::rename(e.path("p/.ehiko"), e.path("p/.ehiko-converting")).unwrap();
    age(&e.path("p/.ehiko-converting"));
    let start = Instant::now();
    let (ok, out, err) = e.run_split("me", "p", &["log"]);
    c.check("the next command finishes moving the converted copy in", ok && out.lines().count() == 3, &format!("{out}{err}"));
    c.check("without a long wait", start.elapsed() < Duration::from_secs(5), "");
    c.check("and leaves no lock", !e.exists("p/.ehiko-converting") && e.exists("p/.ehiko/format"), "");
    c.check("the old copy is still kept", e.exists("p/.ehiko-unused-old/keyring"), "");
    c.finish();
}

#[cfg(unix)]
#[test]
fn an_abandoned_lock_is_cleared() {
    let mut c = Checks::new();
    let e = Env::new("old-abandoned");
    place(&e, "old-0.12", "me", "p");
    let lock = e.path("p/.ehiko-converting");
    fs::create_dir_all(lock.join("objects")).unwrap();
    fs::write(lock.join("alive"), b"").unwrap();
    let past = std::time::SystemTime::now() - Duration::from_secs(60);
    fs::File::open(lock.join("alive")).unwrap().set_modified(past).unwrap();
    fs::File::open(&lock).unwrap().set_modified(past).unwrap();
    let start = Instant::now();
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("a lock left by a crashed program doesn't block", ok && err.contains(CONVERTED), &err);
    c.check("and doesn't make it wait", start.elapsed() < Duration::from_secs(5), "");
    c.check("and is cleaned up", !e.exists("p/.ehiko-converting"), "");
    c.finish();
}

#[test]
fn an_earlier_old_copy_is_kept() {
    let mut c = Checks::new();
    let e = Env::new("old-twice");
    place(&e, "old-0.12", "me", "p");
    e.write("p/.ehiko-unused-old/note.txt", "earlier\n");
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("it converts", ok, &err);
    c.check("it picks a new name for the old copy", err.contains(".ehiko-unused-old-2") && e.exists("p/.ehiko-unused-old-2/keyring"), &err);
    c.check("and leaves the earlier folder alone", e.read("p/.ehiko-unused-old/note.txt") == "earlier\n", "");
    let o = e.run("me", "p", &["changes"]);
    c.check("neither folder counts as a change", o.contains("combining feature") && !o.contains("ehiko-unused") && !o.contains("note.txt"), &o);
    c.finish();
}

#[test]
fn old_team_projects_say_how_to_reconnect() {
    let mut c = Checks::new();
    let e = Env::new("old-team");
    place(&e, "old-0.12", "me", "p");
    fs::write(e.path("p/.ehiko/remote"), b"old").unwrap();
    let (ok, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("it converts the local history", ok && err.contains(CONVERTED), &err);
    c.check("and says to invite the team again", err.contains("team link can't be carried over") && err.contains("ehiko invite"), &err);
    c.check("the old team files stay in the old copy", e.exists("p/.ehiko-unused-old/remote") && !e.exists("p/.ehiko/remote"), "");
    let e = Env::new("old-solo");
    place(&e, "old-0.12", "me", "p");
    let (_, _, err) = e.run_split("me", "p", &["convert"]);
    c.check("a project without a team says nothing about one", !err.contains("team link"), &err);
    c.finish();
}

#[test]
fn new_projects_are_left_as_they_are() {
    let mut c = Checks::new();
    let e = Env::new("old-new");
    e.write("p/a.txt", "x\n");
    e.run("me", "p", &["start", "--account", "me"]);
    e.run("me", "p", &["save", "one"]);
    let (ok, _, err) = e.run_split("me", "p", &["log"]);
    c.check("a project from this version opens without converting", ok && !err.contains(CONVERTED), &err);
    let o = e.run("me", "p", &["convert"]);
    c.check("ehiko convert says there's nothing to do", o.contains("already uses the new format"), &o);
    c.check("and gets no old copy", !e.exists("p/.ehiko-unused-old") && !e.exists("p/.ehiko/keyring"), "");
    c.finish();
}
