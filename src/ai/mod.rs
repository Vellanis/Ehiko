pub mod agent;
pub mod context;
pub mod http;
pub mod models;
pub mod share;
pub mod swarm;

use crate::cli::{open_repo, Args};
use crate::json::{obj, s, Value};
use crate::repo::Repo;
use crate::util::Result;
use crate::{bail, err};
use agent::{change_perm, load_perms, save_idea, Agent, Perms, Work};
use models::{chat, msg, Kind, Model, Opts};
use std::io::Write;
use std::time::Duration;

pub fn team_model(r: &mut Repo) -> String {
    if crate::client::require_remote(r).is_err() {
        return String::new();
    }
    crate::client::replay(r).map(|v| v.org.team_model).unwrap_or_default()
}

pub fn default_model() -> Model {
    let team = open_repo().ok().map(|mut r| team_model(&mut r));
    models::pick(None, team.as_deref())
}

fn chosen(a: &Args, r: Option<&mut Repo>) -> Model {
    let team = r.map(team_model);
    models::pick(a.get("--model"), team.as_deref())
}

fn model_list(a: &Args, key: &str, r: &mut Repo) -> Result<Vec<Model>> {
    let team = team_model(r);
    match a.get(key) {
        Some(list) => list.split(',').map(|n| n.trim()).filter(|n| !n.is_empty()).map(|n| models::find(n).ok_or_else(|| err!("there is no model called '{n}' (see  ehiko ai models)")).or_else(|_| Ok(models::local(n)))).collect(),
        None => {
            let mut v = vec![models::pick(None, Some(&team))];
            for m in models::load().models {
                if !v.iter().any(|x| x.name == m.name) {
                    v.push(m);
                }
            }
            Ok(v)
        }
    }
}

fn out(line: &str) {
    println!("  {line}");
    let _ = std::io::stdout().flush();
}

fn steps(a: &Args, dflt: usize) -> usize {
    a.get("--steps").and_then(|v| v.parse().ok()).unwrap_or(dflt).clamp(1, 200)
}

fn run_limit(a: &Args) -> Duration {
    Duration::from_secs(a.get("--run-timeout").and_then(|v| crate::client::parse_every(v).ok()).unwrap_or(600))
}

pub fn status_json(r: Option<&mut Repo>) -> String {
    let (team, perms) = match r {
        Some(r) => (team_model(r), Some(load_perms(r))),
        None => (String::new(), None),
    };
    let current = models::pick(None, Some(&team));
    let c = models::load();
    let list: Vec<Value> = c.models.iter().map(|m| obj(vec![("name", s(&m.name)), ("kind", s(m.kind.name())), ("model", s(&m.model)), ("url", s(&m.url)), ("label", s(&m.label()))])).collect();
    obj(vec![
        ("current", s(&current.name)),
        ("current_label", s(&current.label())),
        ("current_model", s(&current.model)),
        ("team_model", s(&team)),
        ("models", Value::Arr(list)),
        ("permissions", perms.map(|p| crate::json::parse(&p.to_json()).unwrap_or(Value::Null)).unwrap_or(Value::Null)),
    ])
    .to_json()
}

fn status(a: &Args) -> Result<()> {
    let mut r = open_repo().ok();
    if a.has("--json") {
        println!("{}", status_json(r.as_mut()));
        return Ok(());
    }
    let team = r.as_mut().map(team_model).unwrap_or_default();
    let m = models::pick(None, Some(&team));
    println!("you use: {}", m.label());
    if !team.is_empty() {
        println!("the team agreed on: {team}");
    }
    let c = models::load();
    if !c.models.is_empty() {
        println!("\nyour models:");
        for x in &c.models {
            println!("  {:<14} {}", x.name, x.label());
        }
    }
    if let Some(r) = &r {
        let p = load_perms(r);
        let d = p.describe();
        println!("\nin this project the assistant may: {}", if d.is_empty() { "only answer questions (nothing allowed yet)".into() } else { d.join(", ") });
    }
    println!("\nask:           ehiko ai ask \"QUESTION\"\ngive a task:   ehiko ai do \"TASK\"\nallow more:    ehiko ai allow read | edit | run \"COMMAND\" | propose");
    Ok(())
}

fn list_models(a: &Args) -> Result<()> {
    let c = models::load();
    let mut all: Vec<Model> = vec![models::local(&models::local_tag())];
    all.extend(c.models.iter().cloned());
    if a.has("--json") {
        let v: Vec<Value> = all
            .iter()
            .map(|m| {
                let found = models::available(m).map(|v| Value::Arr(v.iter().map(|x| s(x)).collect())).unwrap_or(Value::Null);
                obj(vec![("name", s(&m.name)), ("kind", s(m.kind.name())), ("model", s(&m.model)), ("label", s(&m.label())), ("available", found)])
            })
            .collect();
        println!("{}", Value::Arr(v).to_json());
        return Ok(());
    }
    for m in &all {
        match models::available(m) {
            Ok(found) if m.kind == Kind::Shared => println!("{:<14} {}  (shared)", m.name, found.join(", ")),
            Ok(found) => println!("{:<14} {}\n{:<14} offers: {}", m.name, m.label(), "", if found.is_empty() { "nothing installed yet".into() } else { found.join(", ") }),
            Err(e) => println!("{:<14} {}  ({})", m.name, m.label(), e.0),
        }
    }
    println!("\nuse one with:  ehiko ai use NAME   (for a model offered by Ollama: ehiko ai use llama3.2)");
    Ok(())
}

fn add(a: &Args) -> Result<()> {
    let name = a.arg(1, "a name for the model, like lmstudio")?.to_string();
    let url = a.arg(2, "where it runs, like http://127.0.0.1:1234 or a share code")?.to_string();
    if name == "local" || name.contains(char::is_whitespace) || name.is_empty() {
        bail!("pick another name (one word, not 'local')");
    }
    let shared = a.has("--shared") || share::parse_code(&url).is_ok();
    let kind = if shared {
        Kind::Shared
    } else {
        match a.get("--kind") {
            Some("ollama") => Kind::Ollama,
            Some("openai") => Kind::OpenAi,
            Some(k) => bail!("kind is ollama or openai, not '{k}'"),
            None => models::detect(&url, a.get("--key-env").unwrap_or(""))?,
        }
    };
    let remote = a.has("--remote");
    let t = if kind == Kind::Shared { None } else { Some(http::parse_url(&url)?) };
    if let Some(t) = &t {
        if !remote && !http::is_local(&t.addr) {
            bail!("{} is another computer. It would receive your code unencrypted. If you trust it, add --remote", t.addr);
        }
    }
    let mut m = Model { name: name.clone(), kind, url, model: a.get("--model").unwrap_or("").to_string(), remote, key_env: a.get("--key-env").unwrap_or("").to_string() };
    if m.model.is_empty() {
        m.model = if kind == Kind::Shared { name.clone() } else { models::available(&m).ok().and_then(|v| v.into_iter().next()).ok_or_else(|| err!("{} has no models yet; add --model NAME", m.url))? };
    }
    let mut c = models::load();
    c.models.retain(|x| x.name != name);
    c.models.push(m.clone());
    models::store(&c)?;
    println!("added {}", m.label());
    println!("use it with:  ehiko ai use {name}   or once with  --model {name}");
    Ok(())
}

fn ask_cmd(a: &Args) -> Result<()> {
    let q = a.pos[1..].join(" ");
    if q.trim().is_empty() {
        bail!("write your question: ehiko ai ask \"how does login work?\"");
    }
    let mut r = open_repo().ok();
    let m = chosen(a, r.as_mut());
    let mut ctx = String::new();
    if let Some(r) = &r {
        let p = load_perms(r);
        if p.read {
            let texts = context::project_texts(r)?;
            ctx = context::render(&context::pick(&texts, &q, a.get("--budget").and_then(|b| b.parse().ok()).unwrap_or(14_000)));
        }
        if a.has("--changes") {
            let d = crate::ops::compare(r, None, None)?;
            if !d.is_empty() {
                ctx.push_str(&format!("\n--- unsaved changes ---\n{}", clip(&d, 10_000)));
            }
        }
    }
    if let Some(f) = a.get("--file") {
        let b = std::fs::read(f).map_err(|e| err!("can't read {f}: {e}"))?;
        let t = context::text_of(&b).ok_or_else(|| err!("{f} isn't a text file"))?;
        ctx.push_str(&format!("\n--- {f} ---\n{}", context::numbered(&clip(&t, 14_000), 1, usize::MAX)));
    }
    let system = "You help a developer with their project. Answer plainly and briefly. Name files by their path and line numbers when you refer to code. If the provided files don't answer the question, say so.";
    let user = if ctx.is_empty() { q.clone() } else { format!("{q}\n\nFiles from the project:\n{ctx}") };
    let mut stdout = std::io::stdout();
    chat(&m, &[msg("system", system), msg("user", user)], &Opts { temperature: 0.2, json: false, max_tokens: 2048 }, &mut |piece| {
        let _ = stdout.write_all(piece.as_bytes());
        let _ = stdout.flush();
    })?;
    println!();
    Ok(())
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}\n[cut]", &s[..cut])
}

fn finish(r: &mut Repo, flat: Option<crate::store::Flat>, title: &str, summary: &str, model: &Model, perms: &Perms, changed: usize) -> Result<()> {
    let Some(flat) = flat else {
        println!("\n{}", summary.trim());
        return Ok(());
    };
    let desc = format!("{}\n\nMade by the assistant ({}).", summary.trim(), model.label());
    let (name, id) = save_idea(r, &flat, title, &desc)?;
    println!("\n{}", summary.trim());
    println!("\nthe assistant changed {changed} file{} in a new idea: {name}", if changed == 1 { "" } else { "s" });
    println!("  see the change:  ehiko compare @ {name}");
    println!("  try it:          ehiko switch {name}");
    println!("  take it:         ehiko combine {name}");
    if perms.propose {
        match crate::client::send_version(r, id, Some("main")) {
            Ok(_) => println!("  proposed it to the team for review (anonymously)"),
            Err(e) => println!("  couldn't propose it yet: {}", e.0),
        }
    }
    Ok(())
}

fn do_cmd(a: &Args) -> Result<()> {
    let task = a.pos[1..].join(" ");
    if task.trim().is_empty() {
        bail!("say what to do: ehiko ai do \"add a test for the login form\"");
    }
    let mut r = open_repo()?;
    let perms = load_perms(&r);
    let m = chosen(a, Some(&mut r));
    println!("working on it with {}", m.label());
    let mut say = |line: &str| out(line);
    let (flat, outcome, n) = {
        let mut w = Work::new(&r)?;
        let o = {
            let mut ag = Agent { work: &mut w, perms: perms.clone(), model: m.clone(), max_steps: steps(a, 30), run_limit: run_limit(a), progress: &mut say };
            ag.go(&task, "")?
        };
        let n = w.changed().len();
        (if n > 0 { Some(w.flat()?) } else { None }, o, n)
    };
    finish(&mut r, flat, &outcome.title, &outcome.summary, &m, &perms, n)
}

fn swarm_cmd(a: &Args) -> Result<()> {
    let task = a.pos[1..].join(" ");
    if task.trim().is_empty() {
        bail!("say what to do: ehiko ai swarm \"TASK\"");
    }
    let mut r = open_repo()?;
    let perms = load_perms(&r);
    let list = model_list(a, "--models", &mut r)?;
    let helpers = a.get("--helpers").and_then(|v| v.parse().ok()).unwrap_or(3usize).clamp(1, 8);
    println!("a swarm of {helpers} helper{} using {}", if helpers == 1 { "" } else { "s" }, list.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", "));
    let say = |line: &str| out(line);
    let (flat, done, n) = {
        let (w, done) = swarm::run_swarm(&r, &task, &list, helpers, &perms, run_limit(a), &say)?;
        let n = w.changed().len();
        (w.flat()?, done, n)
    };
    finish(&mut r, Some(flat), &done.title, &done.summary, &list[0], &perms, n)
}

fn review_cmd(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let list = model_list(a, "--models", &mut r)?;
    let target = match a.pos.get(1) {
        Some(n) => Some(crate::easy::resolve_number(&mut r, n)?),
        None => None,
    };
    let diff = match &target {
        Some(t) => {
            let id = r.resolve(t)?;
            let from = r.version(&id)?.parents.first().map(|p| crate::util::hex(p));
            crate::ops::compare(&r, from.as_deref(), Some(t))?
        }
        None => crate::ops::compare(&r, None, None)?,
    };
    if diff.trim().is_empty() {
        bail!("{}", if target.is_some() { "that proposal doesn't change any files" } else { "nothing changed since your last save" });
    }
    let say = |line: &str| out(line);
    let verdicts = swarm::review(&diff, &list, &say);
    let ok = verdicts.iter().filter(|v| v.error.is_none()).count();
    let yes = verdicts.iter().filter(|v| v.error.is_none() && v.approve).count();
    let mut text = String::new();
    println!();
    for v in &verdicts {
        match &v.error {
            Some(e) => println!("{}: couldn't review ({e})", v.model),
            None => {
                println!("{}: {}", v.model, if v.approve { "looks good" } else { "suggests changes" });
                for p in &v.points {
                    println!("  - {p}");
                    text.push_str(&format!("- {p}\n"));
                }
            }
        }
    }
    println!("\n{yes} of {ok} model{} would approve", if ok == 1 { "" } else { "s" });
    if a.has("--comment") {
        let t = target.ok_or_else(|| err!("--comment needs a proposal number"))?;
        let body = format!("AI review: {yes} of {ok} models would approve.\n{text}");
        crate::client::comment(&mut r, &t, body.trim())?;
        println!("posted the summary as your anonymous comment");
    }
    Ok(())
}

fn perms_cmd(a: &Args, on: bool) -> Result<()> {
    let r = open_repo()?;
    let what = a.arg(1, "what to allow: read, edit, run \"COMMAND\" or propose")?;
    let cmd = if a.pos.len() > 2 { Some(a.pos[2..].join(" ")) } else { None };
    let p = change_perm(&r, what, cmd.as_deref(), on)?;
    let d = p.describe();
    println!("in this project the assistant may now: {}", if d.is_empty() { "only answer questions".into() } else { d.join(", ") });
    Ok(())
}

pub fn run(a: &Args) -> Result<()> {
    match a.pos.first().map(|s| s.as_str()).unwrap_or("") {
        "" | "status" => status(a),
        "models" => list_models(a),
        "add" => add(a),
        "remove" => {
            let name = a.arg(1, "the model to remove")?;
            let mut c = models::load();
            let before = c.models.len();
            c.models.retain(|m| m.name != name);
            if c.models.len() == before {
                bail!("there is no model called '{name}'");
            }
            if c.default == name {
                c.default.clear();
            }
            models::store(&c)?;
            println!("removed {name}");
            Ok(())
        }
        "use" => {
            let name = a.arg(1, "the model to use, like llama3.2 or a name from  ehiko ai models")?;
            models::set_default(name)?;
            println!("you now use {}", models::pick(Some(name), None).label());
            Ok(())
        }
        "test" => {
            let mut r = open_repo().ok();
            let m = match a.pos.get(1) {
                Some(n) => models::pick(Some(n), None),
                None => chosen(a, r.as_mut()),
            };
            let t = std::time::Instant::now();
            let reply = models::ask(&m, "", "Reply with the single word: ready", &Opts { temperature: 0.0, json: false, max_tokens: 20 })?;
            println!("{} answered \"{}\" in {:.1} s", m.label(), reply.trim(), t.elapsed().as_secs_f64());
            Ok(())
        }
        "ask" => ask_cmd(a),
        "do" => do_cmd(a),
        "swarm" => swarm_cmd(a),
        "review" => review_cmd(a),
        "share" => {
            let mut r = open_repo()?;
            crate::client::require_remote(&r).map_err(|_| err!("sharing works inside a team project. Join or host a team first"))?;
            let m = chosen(a, Some(&mut r));
            let port = a.get("--port").unwrap_or("7290");
            share::serve(&r, m, &format!("0.0.0.0:{port}"), a.get("--public"))
        }
        "allow" => perms_cmd(a, true),
        "deny" => perms_cmd(a, false),
        "permissions" => {
            let r = open_repo()?;
            let p = load_perms(&r);
            if a.has("--json") {
                println!("{}", p.to_json());
            } else {
                let d = p.describe();
                println!("in this project the assistant may: {}", if d.is_empty() { "only answer questions".into() } else { d.join(", ") });
                println!("change with:  ehiko ai allow read | edit | run \"COMMAND\" | propose   (or  ehiko ai deny ...)");
            }
            Ok(())
        }
        other => bail!("unknown ai command '{other}' — try: ask, do, swarm, review, models, add, use, share, allow, deny, permissions"),
    }
}
