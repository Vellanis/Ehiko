mod common;
use common::*;

struct StopHost {
    home: std::path::PathBuf,
    dir: std::path::PathBuf,
}

impl Drop for StopHost {
    fn drop(&mut self) {
        let _ = std::process::Command::new(BIN).args(["host", "--stop"]).current_dir(&self.dir).env("EHIKO_HOME", &self.home).output();
    }
}

fn line_in(out: &str) -> String {
    out.split_whitespace().find(|w| w.contains('/') && w.contains(':') && !w.contains("://")).unwrap_or("").to_string()
}

#[test]
fn agents_take_part_like_members() {
    let mut e = Env::new("agents");
    e.extra.push(("EHIKO_OLLAMA".into(), mock_ollama()));
    e.extra.push(("EHIKO_HOST_BIND".into(), "127.0.0.1".into()));
    e.extra.push(("EHIKO_HOST_PORT".into(), free_port().to_string()));
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "20".into()));
    let mut c = Checks::new();

    c.section("a team with an agent");
    e.write("alice/notes.txt", "hello\n");
    e.write("alice/ehiko.checks", "has-notes: cat notes.txt || type notes.txt\n");
    e.run("alice", "alice", &["start", "--preset", "small-team"]);
    let _stop = StopHost { home: e.path("alice-home"), dir: e.path("alice") };
    let o = e.run_env("alice", "alice", &["invite"], &[("EHIKO_ACCOUNT", "alice")]);
    let line = line_in(&o);
    c.check("new teams reveal authors by majority vote", o.contains("majority vote of all members"), &o);
    let o = e.run("alice", "alice", &["agent", "add", "Bad Name"]);
    c.check("agent names are checked", o.contains("2 to 32 lower-case"), &o);
    let o = e.run("alice", "alice", &["agent", "add", "reviewer"]);
    c.check("an agent joins the team like a person", o.contains("asked to join") && o.contains("done: add reviewer") && o.contains("is in the team"), &o);
    c.check("its keys stay out of the project folder", e.exists("alice-home/agents/reviewer/home") && !e.exists("alice/.ehiko/agents"), "");
    let o = e.run("alice", "alice", &["agent", "add", "reviewer"]);
    c.check("the same name can't be added twice", o.contains("already a name in this team"), &o);
    e.run("alice", "alice", &["update"]);
    let o = e.run("alice", "alice", &["members"]);
    c.check("the agent is a member in the agents group", o.lines().any(|l| l.contains("reviewer") && l.contains("agents")), &o);
    c.check("and takes part in majority votes like anyone", o.contains("any 2 together can unmask"), &o);
    let o = e.run("alice", "alice", &["agent", "allow", "reviewer", "dance"]);
    c.check("unknown jobs are refused with the list", o.contains("review, approve, check, fix, run"), &o);
    let o = e.run("alice", "alice", &["agent", "allow", "reviewer", "approve", "check", "fix"]);
    c.check("jobs can be given", o.contains("may: review, approve, check, fix"), &o);
    let o = e.run("alice", "alice", &["agent", "allow", "reviewer", "run"]);
    c.check("run needs a command", o.contains("say which command"), &o);
    let o = e.run("alice", "alice", &["agent", "list"]);
    c.check("agent list shows it", o.contains("reviewer") && o.contains("in the team") && o.contains("review, approve, check, fix"), &o);

    c.section("a teammate's change, reviewed and approved by the agent");
    let o = e.run_env("ben", ".", &["join", &line, "--no-wait"], &[("EHIKO_ACCOUNT", "ben")]);
    c.check("ben asks to join", !o.contains("ehiko:"), &o);
    e.run("alice", "alice", &["admit", "ben"]);
    e.run("ben", ".", &["join", &line, "ben"]);
    e.write("ben/notes.txt", "hello\nfrom ben\n");
    let o = e.run("ben", "ben", &["save", "Ben adds a line"]);
    c.check("ben shares a change", o.contains("shared for review as #1"), &o);
    let o = e.run("alice", "alice", &["agent", "run", "reviewer", "--once"]);
    c.check("the agent runs the team's checks", o.contains("ran the team's checks on #1"), &o);
    c.check("it reviews with its model and comments", o.contains("reviewed #1") && o.contains("1 of 1 models would approve") && o.contains("anonymous comment"), &o);
    c.check("and approves", o.contains("approved #1 anonymously"), &o);
    let o = e.run("ben", "ben", &["review"]);
    c.check("ben sees the review as an anonymous comment", o.contains("AI review: 1 of 1 models would approve"), &o);
    c.check("the change reached main", o.contains("Ben adds a line"), &o);
    c.check("nothing names the agent", !o.contains("reviewer"), &o);
    let o = e.run("alice", "alice", &["agent", "run", "reviewer", "--once"]);
    c.check("it doesn't review the same change twice", o.contains("nothing new"), &o);

    c.section("an issue, fixed by the agent");
    e.run("ben", "ben", &["sync"]);
    let o = e.run("ben", "ben", &["issue", "new", "Greet", "the", "world", "--label", "agent"]);
    c.check("ben opens an issue for agents", o.contains("#1"), &o);
    let o = e.run("alice", "alice", &["agent", "run", "reviewer", "--once"]);
    c.check("the agent proposes a fix", o.contains("worked on issue #1") && o.contains("proposed a fix for review"), &o);
    let o = e.run("ben", "ben", &["issue", "1"]);
    c.check("and says so on the issue, anonymously", o.contains("I proposed a fix for review"), &o);
    let o = e.run("ben", "ben", &["review"]);
    c.check("the fix waits for review", o.contains("Greet the world") || o.contains("#2"), &o);
    let o = e.run("alice", "alice", &["agent", "run", "reviewer", "--once"]);
    c.check("it reviews its own fix but can't approve it", o.contains("reviewed #") && o.contains("didn't approve"), &o);

    c.section("taking jobs back and removing it");
    let o = e.run("alice", "alice", &["agent", "deny", "reviewer", "approve", "fix"]);
    c.check("jobs can be taken back", o.contains("may: review, check") && !o.contains("approve,"), &o);
    let o = e.run("alice", "alice", &["agent", "run", "nobody", "--once"]);
    c.check("an unknown agent is explained", o.contains("no agent called nobody"), &o);
    let o = e.run("alice", "alice", &["agent", "remove", "reviewer"]);
    c.check("remove takes it off this computer and says how to take it out of the team", o.contains("removed reviewer") && o.contains("admin remove reviewer") && !e.exists("alice-home/agents/reviewer"), &o);
    let o = e.run("alice", "alice", &["agent"]);
    c.check("plain  ehiko agent  explains the jobs", o.contains("team members that an AI model runs") && o.contains("fix"), &o);
    c.finish();
}
