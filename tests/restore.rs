mod common;
use common::*;

#[test]
fn going_back_and_leaving_files_out() {
    let e = Env::new("restore");
    let mut c = Checks::new();
    e.write("p/a.txt", "hello\n");
    e.run("me", "p", &["start"]);
    e.run("me", "p", &["save", "first"]);
    e.write("p/a.txt", "hello world\n");
    e.run("me", "p", &["save", "small edit"]);
    let o = e.run("me", "p", &["undo"]);
    c.check("undoing a save keeps its edits as changes", o.contains("undid") && e.read("p/a.txt") == "hello world\n" && e.run("me", "p", &["changes"]).contains("a.txt"), &o);
    let h = e.run("me", "p", &["api", "history", "5"]);
    let first = h.split("\"id\":\"").nth(1).and_then(|x| x.split('"').next()).unwrap_or("").to_string();
    let o = e.run("me", "p", &["restore", &first]);
    c.check("restore puts the file back", o.contains("brought back 1 file") && e.read("p/a.txt") == "hello\n", &o);
    let o = e.run("me", "p", &["undo"]);
    c.check("and undo brings the newer one back", e.read("p/a.txt") == "hello world\n", &o);
    e.write("p/b.txt", "two\n");
    e.run("me", "p", &["save", "two files"]);
    e.write("p/a.txt", "changed a\n");
    e.write("p/b.txt", "changed b\n");
    let o = e.run("me", "p", &["restore", &first, "a.txt"]);
    c.check("restoring one file leaves the others alone", e.read("p/a.txt") == "hello\n" && e.read("p/b.txt") == "changed b\n", &o);
    e.write("p/node_modules/x.js", "x\n");
    e.write("p/debug.log", "log\n");
    let o = e.run("me", "p", &["ignore", "node_modules/", "*.log"]);
    let ch = e.run("me", "p", &["changes"]);
    c.check("ignored files stop showing up", o.contains("leave node_modules/, *.log alone") && !ch.contains("node_modules") && !ch.contains("debug.log"), &ch);
    let o = e.run("me", "p", &["ignore", "--list"]);
    c.check("the list shows them", o.contains("node_modules/") && o.contains("*.log"), &o);
    let o = e.run("me", "p", &["ignore", "--remove", "*.log"]);
    c.check("and they can be tracked again", o.contains("tracks *.log again") && e.run("me", "p", &["changes"]).contains("debug.log"), &o);
    c.check("git leaves the .ehiko folder alone", e.read("p/.ehiko/.gitignore") == "*\n", "");

    c.section("ehiko's own settings folder is never mistaken for a project");
    let home = e.path("u/.ehiko").to_string_lossy().to_string();
    e.write("u/docs/a.txt", "hi\n");
    e.write("u/other/b.txt", "hi\n");
    let o = e.run_env("me", "u/docs", &["start"], &[("EHIKO_HOME", &home)]);
    c.check("a project inside the home folder starts", e.exists("u/docs/.ehiko/keyring"), &o);
    let o = e.run_env("me", "u/other", &["changes"], &[("EHIKO_HOME", &home)]);
    c.check("a plain folder next to it isn't treated as a project", o.contains("not inside a ehiko project"), &o);
    c.finish();
}
