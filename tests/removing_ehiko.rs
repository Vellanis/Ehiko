mod common;
use common::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn exe_name() -> &'static str {
    if cfg!(windows) { "ehiko.exe" } else { "ehiko" }
}

fn copy_binary(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let to = dir.join(exe_name());
    std::fs::copy(BIN, &to).unwrap();
    to
}

fn run_copy(e: &Env, exe: &Path, home: &str, args: &[&str], install_dir: &Path) -> String {
    let out = Command::new(exe)
        .args(args)
        .current_dir(e.path("."))
        .env("EHIKO_HOME", e.path(home))
        .env("EHIKO_INSTALL_DIR", install_dir)
        .env("EHIKO_PASSWORD", "pw-al-123")
        .env("EHIKO_ARGON2_KIB", "1024")
        .env_remove("EHIKO_INTERACTIVE")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    s
}

fn gone_soon(p: &Path) -> bool {
    let start = Instant::now();
    while p.exists() {
        if start.elapsed() > Duration::from_secs(20) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

#[test]
fn uninstall_removes_ehiko_but_keeps_projects() {
    let mut e = Env::new("uninstall");
    e.extra.push(("EHIKO_HOST_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_HOST_PORT".into(), free_port().to_string()));
    let mut c = Checks::new();

    c.section("it asks first");
    e.write("proj/a.txt", "hello\n");
    e.run("al", "proj", &["start", "--preset", "small-team"]);
    e.run("al", "proj", &["save", "first"]);
    let usb = e.path("usb");
    std::fs::create_dir_all(&usb).unwrap();
    e.run("al", "proj", &["config", "backup-folder", usb.to_str().unwrap()]);
    e.run("al", "proj", &["save", "second"]);
    c.check("the backup folder has a copy", usb.join("ehiko-backups").is_dir(), &e.run("al", "proj", &["backups"]));
    let o = e.run("al", "proj", &["uninstall"]);
    c.check("without --yes and with no one to ask, nothing is removed", o.contains("nothing was removed") && e.exists("al-home"), &o);
    c.check("it lists what it removes", o.contains("This removes Ehiko") && o.contains("al-home") && o.contains("ehiko-backups"), &o);
    c.check("it says what stays", o.contains("keeps your projects") && o.contains("VS Code extension"), &o);
    c.check("it mentions the recovery password or words", o.contains("recovery password or recovery words"), &o);
    let o = e.run_input("al", "proj", &["uninstall"], &[("EHIKO_INTERACTIVE", "1")], "yes\n");
    c.check("only typing uninstall goes ahead", o.contains("nothing was removed") && e.exists("al-home"), &o);

    c.section("it removes Ehiko's data and stops hosting");
    let o = e.run("al", "proj", &["host", "--background"]);
    c.check("the project hosts in the background", o.contains("hosting in the background"), &o);
    let o = e.run_input("al", "proj", &["uninstall"], &[("EHIKO_INTERACTIVE", "1")], "uninstall\n");
    c.check("typing uninstall removes the Ehiko folder", !e.exists("al-home") && o.contains("Ehiko is uninstalled"), &o);
    c.check("the backup copies are removed", !usb.join("ehiko-backups").exists() && usb.exists(), &o);
    c.check("background hosting was stopped", o.contains("stopped hosting in 1 project"), &o);
    c.check("the project's files stay", e.read("proj/a.txt") == "hello\n", &o);
    c.check("the project's history stays", e.exists("proj/.ehiko"), &o);
    c.check("a program it didn't install stays", o.contains("was installed another way") && Path::new(BIN).exists(), &o);

    c.section("it removes the program it installed");
    e.write("p2/b.txt", "b\n");
    e.run("bo", "p2", &["start", "--preset", "just-me"]);
    let bin = e.path("bin");
    let exe = copy_binary(&bin);
    let o = run_copy(&e, &exe, "bo-home", &["uninstall", "--yes"], &bin);
    c.check("--yes removes the Ehiko folder", !e.exists("bo-home") && o.contains("removed"), &o);
    c.check("the installed program is removed", gone_soon(&exe), &o);

    c.section("--keep-data");
    e.run("cy", ".", &["config", "backup-here", "on"]);
    let exe = copy_binary(&bin);
    let o = run_copy(&e, &exe, "cy-home", &["uninstall", "--yes", "--keep-data"], &bin);
    c.check("--keep-data keeps the Ehiko folder", e.exists("cy-home"), &o);
    c.check("--keep-data still removes the program", gone_soon(&exe), &o);

    c.section("it leaves the VS Code extension's copy alone");
    let store = e.path("Code/User/globalStorage/vellanis.ehiko/bin");
    let exe = copy_binary(&store);
    e.run("di", ".", &["config", "backup-here", "on"]);
    let o = run_copy(&e, &exe, "di-home", &["uninstall", "--yes"], &store);
    c.check("the extension's program stays", exe.exists() && o.contains("belongs to the VS Code extension"), &o);
    c.check("the Ehiko folder is still removed", !e.exists("di-home"), &o);

    c.section("it refuses folders that aren't Ehiko's");
    e.write("odd-home/notes.txt", "mine\n");
    let o = e.run_env("odd", ".", &["uninstall", "--yes"], &[("EHIKO_HOME", e.path("odd-home").to_str().unwrap())]);
    c.check("a folder without Ehiko's files is kept", e.read("odd-home/notes.txt") == "mine\n" && o.contains("doesn't look like an Ehiko folder"), &o);

    c.finish();
}
