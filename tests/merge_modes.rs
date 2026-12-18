#![cfg(unix)]
mod common;
use common::*;

#[test]
fn combining_keeps_a_new_executable_bit() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new("merge-modes");
    let mut c = Checks::new();
    e.write("p/run.sh", "echo one\necho two\necho three\n");
    e.run("al", "p", &["start", "--preset", "just-me"]);
    e.run("al", "p", &["save", "base"]);
    e.run("al", "p", &["idea", "side"]);
    e.write("p/run.sh", "echo one\necho two\necho THREE\n");
    std::fs::set_permissions(e.path("p/run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    e.run("al", "p", &["save", "make it runnable"]);
    e.run("al", "p", &["switch", "main"]);
    e.write("p/run.sh", "echo ONE\necho two\necho three\n");
    e.run("al", "p", &["save", "main edit"]);
    let o = e.run("al", "p", &["combine", "side"]);
    let mode = std::fs::metadata(e.path("p/run.sh")).unwrap().permissions().mode();
    c.check("both text edits are combined", e.read("p/run.sh") == "echo ONE\necho two\necho THREE\n", &o);
    c.check("the executable bit from the idea is kept", mode & 0o111 != 0, &format!("mode {mode:o}\n{o}"));
    c.finish();
}
