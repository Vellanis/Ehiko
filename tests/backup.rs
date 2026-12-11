mod common;
use common::*;

fn backups(e: &Env) -> usize {
    std::fs::read_dir(e.path("al-home/backups")).map(|d| d.flatten().filter(|x| x.path().is_dir()).count()).unwrap_or(0)
}

#[test]
fn backups_and_git() {
    let e = Env::new("backup");
    let mut c = Checks::new();

    c.section("hidden from git");
    e.write("p/a.txt", "one");
    let git = std::process::Command::new("git").arg("init").arg("-q").current_dir(e.path("p")).status().map(|s| s.success()).unwrap_or(false);
    e.run("al", "p", &["start", "--preset", "small-team"]);
    e.run("al", "p", &["ignore", "build"]);
    if git {
        let o = std::process::Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]).current_dir(e.path("p")).output().unwrap();
        let o = String::from_utf8_lossy(&o.stdout).to_string();
        c.check("git sees only your files", o.contains("a.txt") && !o.contains("ehiko"), &o);
    }
    c.check(".ehiko hides itself", e.read("p/.ehiko/.gitignore").trim() == "*", "");

    c.section("a deleted folder comes back");
    let o = e.run("al", "p", &["save", "first"]);
    e.write("p/a.txt", "two");
    e.write("p/sub/b.txt", "three");
    let o2 = e.run("al", "p", &["save", "second"]);
    c.check("a backup exists", backups(&e) == 1, &format!("{o}{o2}"));
    std::fs::remove_dir_all(e.path("p")).unwrap();
    let o = e.run("al", ".", &["backups"]);
    c.check("backups lists it as gone", o.contains("folder is gone"), &o);
    std::fs::create_dir_all(e.path("p")).unwrap();
    let o = e.run("al", "p", &["bring-back", "--here"]);
    c.check("bring-back works", o.contains("brought back"), &o);
    c.check("files are back", e.read("p/a.txt") == "two" && e.read("p/sub/b.txt") == "three", &o);
    let o = e.run("al", "p", &["history"]);
    c.check("history is back", o.contains("first") && o.contains("second"), &o);
    let o = e.run("al", "p", &["changes"]);
    c.check("nothing left to save", o.contains("no changes"), &o);

    c.section("a second copy");
    let o = e.run("al", ".", &["bring-back", "1"]);
    c.check("refuses while the project is still there", o.contains("still in"), &o);
    let o = e.run("al", ".", &["bring-back", "1", "--into", "copy"]);
    c.check("copy works", e.read("copy/a.txt") == "two", &o);
    e.write("copy/c.txt", "x");
    e.run("al", "copy", &["save", "in the copy"]);
    c.check("the copy gets its own backup", backups(&e) == 2, "");

    c.section("turned off");
    e.write("q/a.txt", "q");
    e.run_env("al", "q", &["start", "--preset", "just-me"], &[("EHIKO_BACKUP", "off")]);
    e.run_env("al", "q", &["save", "q"], &[("EHIKO_BACKUP", "off")]);
    c.check("no backup when off", backups(&e) == 2, "");

    c.finish();
}
