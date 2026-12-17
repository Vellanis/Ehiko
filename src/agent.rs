use crate::cli::Args;
use crate::util::{hex, Result};
use crate::{bail, err};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const JOBS: &[(&str, &str)] = &[
    ("review", "reads each new proposal with its model and posts the review as an anonymous comment"),
    ("approve", "approves a proposal anonymously when every model it uses would approve"),
    ("check", "runs the team's checks (ehiko.checks) on each new proposal and posts the result"),
    ("fix", "works on open issues labelled agent or assigned to it, and proposes a fix for review"),
    ("run", "lets it run one command to check its fixes, like  ehiko agent allow NAME run \"cargo test\""),
];

struct Agent {
    name: String,
    dir: PathBuf,
}

impl Agent {
    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn project(&self) -> PathBuf {
        self.dir.join("project")
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.dir.join(file)).unwrap_or_default()
    }

    fn allowed(&self) -> Vec<String> {
        self.read("allow").lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    fn may(&self, job: &str) -> bool {
        self.allowed().iter().any(|a| a == job)
    }

    fn model(&self) -> Option<String> {
        Some(self.read("model").trim().to_string()).filter(|m| !m.is_empty())
    }

    fn joined(&self) -> bool {
        self.project().join(".ehiko").exists()
    }

    fn sync_models(&self) {
        let mine = crate::identity::home();
        let _ = fs::create_dir_all(self.home().join("ai"));
        for f in ["ai/models.json", "model"] {
            if let Ok(b) = fs::read(mine.join(f)) {
                let _ = fs::write(self.home().join(f), b);
            }
        }
    }

    fn run_in(&self, dir: &Path, args: &[&str], wait: u64) -> (bool, String) {
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => return (false, e.to_string()),
        };
        let mut c = Command::new(exe);
        c.args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .env("EHIKO_HOME", self.home())
            .env("EHIKO_ACCOUNT", &self.name)
            .env("EHIKO_PASSWORD", self.read("password").trim())
            .env("EHIKO_BACKUP", "off")
            .env("EHIKO_JOIN_WAIT", wait.to_string())
            .env_remove("EHIKO_INTERACTIVE")
            .env_remove("EHIKO_RECOVERY")
            .env_remove("EHIKO_UNLOCK");
        match c.output() {
            Ok(o) => (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
            Err(e) => (false, e.to_string()),
        }
    }

    fn run(&self, args: &[&str]) -> (bool, String) {
        self.run_in(&self.project(), args, 5)
    }

    fn done(&self) -> BTreeSet<String> {
        self.read("done").lines().map(|l| l.to_string()).collect()
    }

    fn mark(&self, key: &str) {
        let mut d = self.done();
        d.insert(key.to_string());
        let _ = fs::write(self.dir.join("done"), d.into_iter().map(|l| format!("{l}\n")).collect::<String>());
    }
}

fn agents_dir() -> PathBuf {
    crate::identity::home().join("agents")
}

fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len()) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
}

fn team_key(r: &crate::repo::Repo) -> Result<String> {
    Ok(hex(&crate::client::require_remote(r)?.server_pub))
}

fn find(name: &str) -> Result<Agent> {
    let dir = agents_dir().join(name);
    if !dir.join("password").exists() {
        bail!("there is no agent called {name} on this computer — see them with  ehiko agent list");
    }
    Ok(Agent { name: name.to_string(), dir })
}

fn of_this_team(r: &crate::repo::Repo) -> Result<Vec<Agent>> {
    let key = team_key(r)?;
    let mut out = Vec::new();
    for e in fs::read_dir(agents_dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let a = Agent { name, dir: e.path() };
        if a.read("team").trim() == key {
            out.push(a);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn join_line(r: &crate::repo::Repo) -> Result<String> {
    let rem = crate::client::require_remote(r)?;
    Ok(crate::server::invite_line(&rem.server, &rem.server_pub))
}

fn finish_join(a: &Agent, line: &str, wait: u64) -> bool {
    if a.joined() {
        return true;
    }
    let (_, _) = a.run_in(&a.dir, &["join", line, "project"], wait);
    a.joined()
}

fn add(args: &Args) -> Result<()> {
    let name = args.arg(1, "a name for the agent, like reviewer")?.to_string();
    if !valid_name(&name) {
        bail!("an agent's name is 2 to 32 lower-case letters, digits, - or _, starting with a letter");
    }
    let mut r = crate::cli::open_repo()?;
    let (v, _) = crate::client::update(&mut r)?;
    if v.org.members.contains_key(&name) || v.org.pending.contains_key(&name) {
        bail!("{name} is already a name in this team — pick another");
    }
    let dir = agents_dir().join(&name);
    if dir.exists() {
        bail!("this computer already has an agent called {name}");
    }
    fs::create_dir_all(dir.join("home"))?;
    let a = Agent { name: name.clone(), dir };
    fs::write(a.dir.join("password"), hex(&crate::crypto::rng::bytes32()))?;
    fs::write(a.dir.join("team"), team_key(&r)?)?;
    fs::write(a.dir.join("allow"), "review\n")?;
    if let Some(m) = args.get("--model") {
        fs::write(a.dir.join("model"), m)?;
    }
    a.sync_models();
    let line = join_line(&r)?;
    let (ok, out) = a.run_in(&a.dir, &["join", &line, "--no-wait"], 5);
    if !ok && !out.contains("asked to join") && !out.contains("then run this again") {
        let _ = fs::remove_dir_all(&a.dir);
        bail!("{name} couldn't ask to join the team:\n{}", out.trim_end());
    }
    println!("{name} asked to join the team as a member, like a person would");
    let groups = args.get("--groups").unwrap_or("agents").to_string();
    let admit = Args::parse(&[name.clone(), "--groups".into(), groups])?;
    match crate::easy::admit(&admit) {
        Ok(()) => {}
        Err(e) => println!("you can't let {name} in yourself: {}", e.0),
    }
    if finish_join(&a, &line, 20) {
        a.run(&["update"]);
        println!("{name} is in the team and has its own copy of the project");
    } else {
        println!("when the team lets {name} in, it finishes joining the next time it runs");
    }
    println!("\n{name} may: {}", a.allowed().join(", "));
    println!("give it more jobs with  ehiko agent allow {name} approve check fix");
    println!("start it with  ehiko agent run {name}");
    Ok(())
}

fn allow(args: &Args, on: bool) -> Result<()> {
    let name = args.arg(1, "which agent")?.to_string();
    let a = find(&name)?;
    let jobs: Vec<String> = args.pos[2..].to_vec();
    if jobs.is_empty() {
        bail!("say what {name} may do: {}", JOBS.iter().map(|(j, _)| *j).collect::<Vec<_>>().join(", "));
    }
    let mut list = a.allowed();
    let mut ai = Vec::new();
    let mut i = 0;
    while i < jobs.len() {
        let job = jobs[i].as_str();
        if !JOBS.iter().any(|(j, _)| *j == job) {
            bail!("an agent's jobs are {}, not '{job}'", JOBS.iter().map(|(j, _)| *j).collect::<Vec<_>>().join(", "));
        }
        if job == "run" {
            let cmd = jobs.get(i + 1).ok_or_else(|| err!("say which command, like  ehiko agent allow {name} run \"cargo test\""))?;
            ai.push(vec![if on { "allow" } else { "deny" }.to_string(), "run".into(), cmd.clone()]);
            println!("{name} {} run: {cmd}", if on { "may" } else { "may no longer" });
            i += 2;
            continue;
        }
        list.retain(|j| j != job);
        if on {
            list.push(job.to_string());
        }
        i += 1;
    }
    fs::write(a.dir.join("allow"), list.iter().map(|l| format!("{l}\n")).collect::<String>())?;
    if a.joined() {
        for cmd in ai {
            let mut full = vec!["ai".to_string()];
            full.extend(cmd);
            let refs: Vec<&str> = full.iter().map(|s| s.as_str()).collect();
            let (ok, out) = a.run(&refs);
            if !ok {
                bail!("{}", out.trim_end());
            }
        }
    } else if !ai.is_empty() {
        bail!("{name} hasn't joined yet, so commands can be allowed once the team has let it in");
    }
    println!("{name} may: {}", if list.is_empty() { "nothing yet".into() } else { list.join(", ") });
    Ok(())
}

fn list() -> Result<()> {
    let r = crate::cli::open_repo()?;
    let agents = of_this_team(&r)?;
    if agents.is_empty() {
        println!("this team has no agents on this computer yet — add one with  ehiko agent add NAME");
        return Ok(());
    }
    for a in agents {
        let model = a.model().unwrap_or_else(|| "your model".into());
        let state = if a.joined() { "in the team" } else { "waiting to be let in" };
        let jobs = a.allowed();
        println!("  {:<14} {:<22} {:<20} may: {}", a.name, state, model, if jobs.is_empty() { "nothing".into() } else { jobs.join(", ") });
    }
    Ok(())
}

fn remove(args: &Args) -> Result<()> {
    let name = args.arg(1, "which agent")?.to_string();
    let a = find(&name)?;
    fs::remove_dir_all(&a.dir)?;
    println!("removed {name} from this computer");
    println!("it is still a member until the team removes it:  ehiko admin remove {name}");
    Ok(())
}

fn review_counts(out: &str) -> Option<(usize, usize)> {
    let line = out.lines().rev().find(|l| l.contains("would approve"))?;
    let mut nums = line.split_whitespace().filter_map(|w| w.parse::<usize>().ok());
    Some((nums.next()?, nums.next()?))
}

fn say(name: &str, text: &str) {
    println!("{name}: {text}");
}

fn pass(a: &Agent, line: &str) -> Result<usize> {
    a.sync_models();
    if !finish_join(a, line, 5) {
        say(&a.name, "waiting for the team to let it in");
        return Ok(0);
    }
    a.run(&["update"]);
    let (ok, state) = a.run(&["api", "state"]);
    if !ok {
        bail!("{} couldn't read the team's state:\n{}", a.name, state.trim_end());
    }
    let state = crate::json::parse(state.trim()).map_err(|_| err!("{} got an unreadable team state", a.name))?;
    let team = state.get("team");
    let done = a.done();
    let model: Vec<String> = a.model().map(|m| vec!["--models".to_string(), m]).unwrap_or_default();
    let mut acted = 0;
    for p in team.get("proposals").arr() {
        let n = p.get("n").num().unwrap_or(0.0) as usize;
        let full = p.get("full").str().unwrap_or("").to_string();
        let title = p.get("title").str().unwrap_or("").to_string();
        let key = format!("proposal {full}");
        if n == 0 || full.is_empty() || done.contains(&key) {
            continue;
        }
        let num = n.to_string();
        if a.may("check") && a.project().join("ehiko.checks").exists() {
            let (_, out) = a.run(&["check", &num, "--yes"]);
            let prefix = format!("#{n} ");
            let results: Vec<String> = out.lines().filter_map(|l| l.strip_prefix(&prefix)).map(|l| l.trim().to_string()).collect();
            let summary = if results.is_empty() { out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string() } else { results.join(", ") };
            say(&a.name, &format!("ran the team's checks on #{n} \"{title}\": {summary}"));
            acted += 1;
        }
        if a.may("review") || a.may("approve") {
            let mut args = vec!["ai", "review", num.as_str()];
            args.extend(model.iter().map(|s| s.as_str()));
            if a.may("review") {
                args.push("--comment");
            }
            let (ok, out) = a.run(&args);
            if !ok {
                say(&a.name, &format!("couldn't review #{n}: {}", out.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim()));
                continue;
            }
            let counts = review_counts(&out);
            let verdict = counts.map(|(y, t)| format!("{y} of {t} models would approve")).unwrap_or_else(|| "no verdict".into());
            say(&a.name, &format!("reviewed #{n} \"{title}\": {verdict}{}", if a.may("review") { ", posted as an anonymous comment" } else { "" }));
            acted += 1;
            if a.may("approve") && counts.is_some_and(|(y, t)| t > 0 && y == t) {
                let (ok, out) = a.run(&["approve", &num]);
                let first = out.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
                say(&a.name, &if ok { format!("approved #{n} anonymously") } else { format!("didn't approve #{n}: {first}") });
            }
        }
        a.mark(&key);
    }
    if a.may("fix") {
        for p in ["read", "edit", "propose"] {
            a.run(&["ai", "allow", p]);
        }
        for i in team.get("issues").arr() {
            let n = i.get("n").num().unwrap_or(0.0) as usize;
            let open = i.get("open").bool().unwrap_or(false);
            let labelled = i.get("labels").arr().iter().any(|l| l.str() == Some("agent"));
            let assigned = i.get("assignees").arr().iter().any(|l| l.str() == Some(a.name.as_str()));
            let key = format!("issue {n}");
            if n == 0 || !open || !(labelled || assigned) || done.contains(&key) {
                continue;
            }
            let title = i.get("title").str().unwrap_or("").to_string();
            let body = i.get("body").str().unwrap_or("").to_string();
            let task = format!("Fix issue #{n}: {title}\n\n{body}");
            let mut args = vec!["ai", "do", task.as_str()];
            let m = a.model();
            if let Some(m) = &m {
                args.push("--model");
                args.push(m.as_str());
            }
            let (_, out) = a.run(&args);
            let proposed = out.contains("proposed it to the team");
            let note = if proposed { format!("I proposed a fix for review: {title}") } else { format!("I looked at this but didn't propose a fix: {}", out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim()) };
            let num = n.to_string();
            a.run(&["issue", "comment", &num, &note]);
            say(&a.name, &format!("worked on issue #{n} \"{title}\": {}", if proposed { "proposed a fix for review" } else { "no fix proposed" }));
            a.mark(&key);
            acted += 1;
        }
    }
    Ok(acted)
}

fn run(args: &Args) -> Result<()> {
    let r = crate::cli::open_repo()?;
    let line = join_line(&r)?;
    let agents = match args.pos.get(1) {
        Some(n) => vec![find(n)?],
        None => of_this_team(&r)?,
    };
    if agents.is_empty() {
        bail!("this team has no agents on this computer yet — add one with  ehiko agent add NAME");
    }
    let every: u64 = args.get("--every").and_then(|s| crate::client::parse_every(s).ok()).unwrap_or(60).max(5);
    loop {
        let mut acted = 0;
        for a in &agents {
            match pass(a, &line) {
                Ok(n) => acted += n,
                Err(e) => say(&a.name, &e.0),
            }
        }
        if args.has("--once") {
            if acted == 0 {
                println!("nothing new for the agents to do");
            }
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(every));
    }
}

fn help() {
    println!("agents are team members that an AI model runs on this computer.");
    println!("their comments, approvals and proposals are anonymous, like everyone else's.\n");
    println!("  ehiko agent add NAME [--model MODEL]     add an agent to the team (you or the team let it in)");
    println!("  ehiko agent allow NAME JOB...            give it jobs:");
    for (j, d) in JOBS {
        println!("      {j:<9} {d}");
    }
    println!("  ehiko agent deny NAME JOB...             take jobs back");
    println!("  ehiko agent list                         the agents of this team on this computer");
    println!("  ehiko agent run [NAME] [--once] [--every 60s]   let them work");
    println!("  ehiko agent remove NAME                  remove an agent from this computer");
}

pub fn cmd(args: &Args) -> Result<()> {
    match args.pos.first().map(|s| s.as_str()) {
        None | Some("help") => {
            help();
            Ok(())
        }
        Some("add") => add(args),
        Some("allow") => allow(args, true),
        Some("deny") => allow(args, false),
        Some("list") => list(),
        Some("run") => run(args),
        Some("remove") => remove(args),
        Some(other) => bail!("agent commands are add, allow, deny, list, run and remove, not '{other}'"),
    }
}
