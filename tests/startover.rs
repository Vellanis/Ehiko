mod common;
use common::*;

#[test]
fn start_with_an_existing_ehiko_folder() {
    let e = Env::new("startover");
    let mut c = Checks::new();

    c.section("a project that already exists");
    e.write("p1/a.txt", "one");
    e.run("al", "p1", &["start", "--preset", "just-me"]);
    let o = e.run("al", "p1", &["start", "--preset", "just-me"]);
    c.check("start again says it is already a project", o.contains("already an ehiko project"), &o);

    c.section("an unfinished .ehiko folder");
    e.write("p2/b.txt", "two");
    e.write("p2/.ehiko/leftover", "x");
    let o = e.run("al", "p2", &["start", "--preset", "just-me"]);
    c.check("start works", e.exists("p2/.ehiko/keyring"), &o);
    c.check("the old folder is kept aside", e.exists("p2/.ehiko-unused/leftover"), &o);
    let o = e.run("al", "p2", &["changes"]);
    c.check("the folder put aside is not a change", o.contains("b.txt") && !o.contains(".ehiko-unused"), &o);

    c.section("the home folder");
    e.write("hm/c.txt", "three");
    let home = e.path("hm/.ehiko");
    let o = e.run_env("al", "hm", &["start", "--preset", "just-me"], &[("EHIKO_HOME", home.to_str().unwrap())]);
    c.check("start explains the home folder", o.contains("home folder"), &o);
    c.check("no project was made there", !e.exists("hm/.ehiko/keyring"), &o);

    c.finish();
}
