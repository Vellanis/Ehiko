mod common;
use common::*;

#[test]
fn every_local_command() {
    let e = Env::new("local");
    let mut c = Checks::new();
    let v = |args: &[&str]| e.run("me", "p", args);
    e.run("me", ".", &["start", "p"]);

    c.section("recording");
    e.write("p/a.txt", "one\ntwo\nthree\n");
    e.write("p/src/m.rs", "fn main(){}\n");
    let o = v(&["changes"]);
    c.check("changes lists new files", o.contains("added    a.txt"), &o);
    let o = v(&["record"]);
    c.check("record needs a title", o.contains("say what changed"), &o);
    v(&["record", "-m", "First"]);
    let o = v(&["record", "-m", "x"]);
    c.check("nothing to record when clean", o.contains("nothing to record"), &o);
    e.write("p/a.txt", "one\n2\nthree\n");
    let o = v(&["compare"]);
    c.check("compare shows a unified diff", o.lines().any(|l| l == "+2"), &o);
    v(&["record", "-m", "Second"]);
    let o = v(&["history"]);
    c.check("history lists records", o.lines().count() == 2, &o);
    let first = o.lines().next().unwrap_or("");
    let parts: Vec<&str> = first.split("  ").collect();
    let ok = parts.len() >= 3
        && parts[0].len() == 12
        && parts[0].bytes().all(|b| b.is_ascii_hexdigit())
        && parts[1].len() == 12
        && parts[1].bytes().all(|b| (b'k'..=b'z').contains(&b))
        && parts[2].starts_with("Second");
    c.check("history uses letters for change ids", ok, &o);
    c.check("the project is marked with its format", e.read("p/.ehiko/format").starts_with("ehiko plain"), "");
    e.write("p/ignored.log", "tmp\n");
    e.write("p/.ehikoignore", "*.log\n");
    let o = v(&["changes"]);
    c.check(".ehikoignore is honoured", !o.contains("ignored.log"), &o);
    v(&["record", "-m", "Ignore logs"]);

    c.section("branches and combining");
    v(&["branch", "side"]);
    v(&["switch", "side"]);
    e.write("p/a.txt", "one\n2\nthree\nfour\n");
    v(&["record", "-m", "Side adds four"]);
    v(&["switch", "main"]);
    c.check("switch rewrites files", !e.read("p/a.txt").contains("four"), &e.read("p/a.txt"));
    e.write("p/a.txt", "ONE\n2\nthree\n");
    v(&["record", "-m", "Main shouts"]);
    let o = v(&["combine", "side"]);
    c.check("clean combine", o.contains("combined side"), &o);
    let a = e.read("p/a.txt");
    c.check("combined content", a.contains("ONE") && a.contains("four"), &a);
    v(&["branch", "c2"]);
    v(&["switch", "c2"]);
    e.write("p/a.txt", "ONE\nTWO-c2\nthree\nfour\n");
    v(&["record", "-m", "c2"]);
    v(&["switch", "main"]);
    e.write("p/a.txt", "ONE\nTWO-main\nthree\nfour\n");
    v(&["record", "-m", "m2"]);
    let o = v(&["combine", "c2"]);
    let a = e.read("p/a.txt");
    c.check(
        "conflicting combine stops with markers",
        o.contains("overlapping changes") && a.lines().any(|l| l == "<<<<<<< main") && a.lines().any(|l| l == "||||||| base"),
        &format!("{o}\n{a}"),
    );
    let o = v(&["record", "-m", "x"]);
    c.check("record refuses leftover markers", o.contains("conflict markers are still in"), &o);
    v(&["combine", "--abort"]);
    let a = e.read("p/a.txt");
    c.check("combine --abort restores", a.contains("TWO-main") && !a.contains("<<<<<<<"), &a);

    c.section("discard and undo");
    e.write("p/keep.txt", "precious\n");
    v(&["discard"]);
    c.check("discard throws edits away", !e.exists("p/keep.txt"), "");
    v(&["undo"]);
    c.check("undo brings discarded files back", e.read("p/keep.txt").contains("precious"), "");
    v(&["discard"]);
    e.write("p/z.txt", "z\n");
    v(&["record", "-m", "Oops"]);
    v(&["undo"]);
    let o = v(&["history", "-n", "1"]);
    c.check("undo reverses a record", !o.contains("Oops"), &o);
    v(&["discard"]);
    e.write("p/am.txt", "a1\n");
    v(&["record", "-m", "Amend me"]);
    let change = v(&["history", "-n", "1"]).split_whitespace().nth(1).unwrap_or("").to_string();
    e.write("p/am.txt", "a2\n");
    v(&["record", "--amend", "-m", "Amended"]);
    let o = v(&["history", "-n", "1"]);
    c.check("amend keeps the change id", o.contains(&format!("{change}  Amended")), &o);

    c.section("move, copy-change, reverse");
    v(&["branch", "topic"]);
    v(&["switch", "topic"]);
    e.write("p/t1.txt", "t1\n");
    v(&["record", "-m", "Topic 1"]);
    e.write("p/t2.txt", "t2\n");
    v(&["record", "-m", "Topic 2"]);
    let tc = v(&["history", "-n", "1"]).split_whitespace().nth(1).unwrap_or("").to_string();
    v(&["switch", "main"]);
    e.write("p/mm.txt", "mm\n");
    v(&["record", "-m", "Main moves"]);
    v(&["switch", "topic"]);
    let o = v(&["move", "main"]);
    c.check("move replays changes on top", o.contains("moved 2 changes"), &o);
    let o = v(&["history", "-n", "1"]);
    c.check("move keeps change ids", o.contains(&format!("{tc}  Topic 2")), &o);
    c.check("moved branch has main's work", e.exists("p/mm.txt"), "");
    v(&["switch", "main"]);
    e.write("p/t1.txt", "clash\n");
    v(&["record", "-m", "Main clashes"]);
    v(&["switch", "topic"]);
    let o = v(&["move", "main"]);
    c.check("move stops on conflict", o.contains("stopped at"), &o);
    e.write("p/t1.txt", "resolved\n");
    let o = v(&["move", "--continue"]);
    c.check("move --continue finishes", o.contains("moved"), &o);
    v(&["switch", "main"]);
    let o = v(&["copy-change", "topic"]);
    c.check("copy-change makes a new change", o.contains("copied as new change"), &o);
    let o = v(&["history", "-n", "2"]);
    c.check("copy-change notes its origin", o.contains("copied from change"), &o);
    let o = v(&["reverse", "@"]);
    c.check("reverse undoes a change", o.contains("reversed") && !e.exists("p/t2.txt"), &o);
    let o = v(&["undo", "--list"]);
    c.check("undo --list shows operations", o.contains("reverse @"), &o);

    c.section("help and bench");
    let o = v(&["help"]);
    c.check("help lists commands", o.contains("copy-change") && o.contains("combine"), &o);
    let o = e.run("me", ".", &["bench"]);
    c.check("bench runs", o.contains("BLAKE3") && o.contains("members"), &o);

    c.finish();
}
