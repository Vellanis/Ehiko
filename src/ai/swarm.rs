use super::agent::{Agent, Outcome, Perms, Work};
use super::context;
use super::models::{ask, Model, Opts};
use crate::diff::{has_conflict_markers, merge3};
use crate::json::{find_object, Value};
use crate::repo::Repo;
use crate::store::Flat;
use crate::util::Result;
use crate::bail;
use std::sync::Mutex;
use std::time::Duration;

pub struct Part {
    pub task: String,
    pub files: Vec<String>,
}

pub fn plan(model: &Model, task: &str, listing: &[String], ctx: &str, most: usize) -> Result<Vec<Part>> {
    let system = "You split programming tasks for a small team of assistants who work at the same time. \
                  Reply with one JSON object only: {\"parts\":[{\"task\":\"what to do\",\"files\":[\"files it will mostly touch\"]}]}. \
                  Make parts independent so they touch different files when possible. Use fewer parts for small tasks.";
    let user = format!("Task: {task}\nAt most {most} parts.\n\nFiles:\n{}\n\nRelevant parts of files:\n{ctx}", listing.join("\n"));
    let reply = ask(model, system, &user, &Opts { temperature: 0.2, json: true, max_tokens: 1500 })?;
    let v = find_object(&reply).unwrap_or(Value::Null);
    let mut parts: Vec<Part> = v
        .get("parts")
        .arr()
        .iter()
        .filter_map(|p| {
            let t = p.get("task").str()?.trim().to_string();
            if t.is_empty() {
                return None;
            }
            Some(Part { task: t, files: p.get("files").arr().iter().filter_map(|f| f.str().map(|s| s.to_string())).collect() })
        })
        .take(most.max(1))
        .collect();
    if parts.is_empty() {
        parts.push(Part { task: task.to_string(), files: Vec::new() });
    }
    Ok(parts)
}

pub struct Finished {
    pub title: String,
    pub summary: String,
}

pub fn combine(work: &mut Work, others: Vec<(Flat, std::collections::BTreeMap<String, Option<Vec<u8>>>)>) -> Result<usize> {
    let mut conflicts = 0;
    for (_, over) in others {
        for (path, val) in over {
            if !work.over.contains_key(&path) {
                match val {
                    Some(b) => work.write(&path, b)?,
                    None => work.delete(&path)?,
                }
                continue;
            }
            let base = work.base_text(&path).unwrap_or_default();
            let ours = work.read(&path).and_then(|b| context::text_of(&b)).unwrap_or_default();
            let theirs = val.as_ref().and_then(|b| context::text_of(b)).unwrap_or_default();
            let m = merge3(&base, &ours, &theirs, "one helper", "another helper");
            conflicts += m.conflicts;
            work.write(&path, m.text.into_bytes())?;
        }
    }
    Ok(conflicts)
}

pub fn run_swarm<'r>(r: &'r Repo, task: &str, models: &[Model], workers: usize, perms: &Perms, run_limit: Duration, say: &(dyn Fn(&str) + Sync)) -> Result<(Work<'r>, Finished)> {
    if models.is_empty() {
        bail!("no models to work with");
    }
    if !perms.edit {
        bail!("a swarm changes files, so allow editing first:  ehiko ai allow edit");
    }
    let main = Work::new(r)?;
    let texts = main.texts();
    let listing: Vec<String> = main.paths().into_iter().take(250).collect();
    let ctx = context::render(&context::pick(&texts, task, 8000));
    say(&format!("planning with {}", models[0].label()));
    let parts = plan(&models[0], task, &listing, &ctx, workers.max(1))?;
    for (i, p) in parts.iter().enumerate() {
        say(&format!("part {}: {}", i + 1, p.task));
    }
    let base = main.base.clone();
    let others: Vec<String> = parts.iter().map(|p| p.task.clone()).collect();
    let results: Mutex<Vec<(usize, Result<(Outcome, std::collections::BTreeMap<String, Option<Vec<u8>>>)>)>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for (i, part) in parts.iter().enumerate() {
            let model = models[i % models.len()].clone();
            let base = base.clone();
            let perms = perms.clone();
            let others = &others;
            let results = &results;
            sc.spawn(move || {
                let mut w = Work::from_flat(r, base);
                let mut progress = |line: &str| say(&format!("[{}] {line}", i + 1));
                let notes = format!(
                    "You are helper {} of {}, working at the same time as the others. The whole task is: {task}\nYour part: {}\nThe other parts (don't do them): {}{}",
                    i + 1,
                    others.len(),
                    part.task,
                    others.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, t)| t.as_str()).collect::<Vec<_>>().join("; "),
                    if part.files.is_empty() { String::new() } else { format!("\nFiles you will probably need: {}", part.files.join(", ")) }
                );
                let out = {
                    let mut a = Agent { work: &mut w, perms, model, max_steps: 20, run_limit, progress: &mut progress };
                    a.go(&part.task, &notes)
                };
                let over = w.over.clone();
                results.lock().unwrap().push((i, out.map(|o| (o, over))));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|x| x.0);
    let mut main = main;
    let mut summaries = Vec::new();
    let mut collected = Vec::new();
    for (i, res) in results {
        match res {
            Ok((o, over)) => {
                say(&format!("[{}] finished: {}", i + 1, o.title));
                summaries.push(format!("- {}: {}", o.title, o.summary.trim()));
                collected.push((base.clone(), over));
            }
            Err(e) => {
                say(&format!("[{}] gave up: {}", i + 1, e.0));
                summaries.push(format!("- part {} didn't finish: {}", i + 1, e.0));
            }
        }
    }
    let conflicts = combine(&mut main, collected)?;
    if main.changed().is_empty() {
        bail!("the helpers didn't change any files");
    }
    let checker = models[models.len() - 1].clone();
    say(&format!("checking the combined change with {}{}", checker.label(), if conflicts > 0 { format!(" ({conflicts} overlapping edits to fix)") } else { String::new() }));
    let notes = format!(
        "Several helpers already made changes for this task. Their notes:\n{}\n\nThe combined change so far:\n{}\n\nCheck it. Fix mistakes, make the parts fit together, and remove every conflict block (lines starting with <<<<<<<, ||||||| , ======= and >>>>>>>). Don't redo work that is fine.",
        summaries.join("\n"),
        clip(&main.diff(), 16000)
    );
    let mut progress = |line: &str| say(&format!("[check] {line}"));
    let check = {
        let mut a = Agent { work: &mut main, perms: perms.clone(), model: checker, max_steps: 15, run_limit, progress: &mut progress };
        a.go(&format!("Check and finish this change: {task}"), &notes)
    };
    let (title, extra) = match check {
        Ok(o) => (o.title, o.summary),
        Err(e) => (task.chars().take(60).collect(), format!("the final check didn't finish: {}", e.0)),
    };
    let marked: Vec<String> = main.changed().into_iter().filter(|p| main.read(p).and_then(|b| context::text_of(&b)).map(|t| has_conflict_markers(&t)).unwrap_or(false)).collect();
    let mut summary = format!("{}\n\nCheck: {}", summaries.join("\n"), extra.trim());
    if !marked.is_empty() {
        summary.push_str(&format!("\n\nStill has conflict markers: {}", marked.join(", ")));
    }
    Ok((main, Finished { title, summary }))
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

pub struct Verdict {
    pub model: String,
    pub approve: bool,
    pub points: Vec<String>,
    pub error: Option<String>,
}

pub fn review(diff: &str, models: &[Model], say: &(dyn Fn(&str) + Sync)) -> Vec<Verdict> {
    let system = "You review a code change for a team. Be fair and concrete. Reply with one JSON object only: \
                  {\"verdict\":\"approve\" or \"changes\",\"points\":[\"short point naming the file\"]}. \
                  Ask for changes only for real problems: bugs, security issues, missing pieces or clear mistakes. \
                  Give at most 5 points.";
    let user = format!("The change:\n{}", clip(diff, 24000));
    let out: Mutex<Vec<(usize, Verdict)>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for (i, m) in models.iter().enumerate() {
            let out = &out;
            let user = &user;
            sc.spawn(move || {
                say(&format!("{} is reviewing", m.label()));
                let v = match ask(m, system, user, &Opts { temperature: 0.1, json: true, max_tokens: 1200 }) {
                    Ok(reply) => {
                        let j = find_object(&reply).unwrap_or(Value::Null);
                        let verdict = j.get("verdict").str().unwrap_or("").to_lowercase();
                        Verdict { model: m.label(), approve: verdict.starts_with("approve"), points: j.get("points").arr().iter().map(|p| p.text()).filter(|p| !p.trim().is_empty()).take(5).collect(), error: if verdict.is_empty() { Some("didn't give a verdict".into()) } else { None } }
                    }
                    Err(e) => Verdict { model: m.label(), approve: false, points: Vec::new(), error: Some(e.0) },
                };
                out.lock().unwrap().push((i, v));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}
