use super::context;
use super::models::{chat, msg, Model, Msg, Opts};
use crate::json::{find_object, Value};
use crate::repo::Repo;
use crate::store::objects::{build_tree, MODE_FILE};
use crate::store::{Flat, Id, Version};
use crate::util::Result;
use crate::{bail, err};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perms {
    pub read: bool,
    pub edit: bool,
    pub propose: bool,
    pub run: Vec<String>,
}

impl Perms {
    pub fn describe(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.read {
            v.push("read project files".to_string());
        }
        if self.edit {
            v.push("edit files in a new idea".to_string());
        }
        for c in &self.run {
            v.push(format!("run: {c}"));
        }
        if self.propose {
            v.push("propose its idea to the team".to_string());
        }
        v
    }

    pub fn allows_run(&self, cmd: &str) -> bool {
        let cmd = cmd.trim();
        self.run.iter().any(|c| cmd == c || (cmd.starts_with(c.as_str()) && cmd[c.len()..].starts_with(' ')))
    }

    pub fn to_json(&self) -> String {
        format!("{{\"read\":{},\"edit\":{},\"propose\":{},\"run\":[{}]}}", self.read, self.edit, self.propose, self.run.iter().map(|c| crate::json::quote(c)).collect::<Vec<_>>().join(","))
    }
}

fn perms_path(r: &Repo) -> PathBuf {
    r.dot.join("ai-permissions")
}

pub fn load_perms(r: &Repo) -> Perms {
    let mut p = Perms::default();
    for line in std::fs::read_to_string(perms_path(r)).unwrap_or_default().lines() {
        let line = line.trim();
        match line {
            "read" => p.read = true,
            "edit" => p.edit = true,
            "propose" => p.propose = true,
            _ => {
                if let Some(c) = line.strip_prefix("run ") {
                    let c = c.trim().to_string();
                    if !c.is_empty() && !p.run.contains(&c) {
                        p.run.push(c);
                    }
                }
            }
        }
    }
    p
}

pub fn save_perms(r: &Repo, p: &Perms) -> Result<()> {
    let mut t = String::new();
    for (on, name) in [(p.read, "read"), (p.edit, "edit"), (p.propose, "propose")] {
        if on {
            t.push_str(name);
            t.push('\n');
        }
    }
    for c in &p.run {
        t.push_str(&format!("run {c}\n"));
    }
    std::fs::write(perms_path(r), t)?;
    Ok(())
}

pub fn change_perm(r: &Repo, what: &str, cmd: Option<&str>, on: bool) -> Result<Perms> {
    let mut p = load_perms(r);
    match what {
        "read" => p.read = on,
        "edit" => p.edit = on,
        "propose" => p.propose = on,
        "run" => {
            let c = cmd.map(|c| c.trim()).filter(|c| !c.is_empty());
            match (c, on) {
                (Some(c), true) => {
                    if c.contains(['|', '&', ';', '>', '<', '`', '$']) {
                        bail!("allow a plain command like \"cargo test\" or \"npm test\" without | & ; > < ` or $");
                    }
                    if !p.run.iter().any(|x| x == c) {
                        p.run.push(c.to_string());
                    }
                }
                (Some(c), false) => p.run.retain(|x| x != c),
                (None, false) => p.run.clear(),
                (None, true) => bail!("say which command, like: ehiko ai allow run \"cargo test\""),
            }
        }
        "all" if !on => p = Perms::default(),
        other => bail!("'{other}' isn't a permission. Choose read, edit, run \"COMMAND\" or propose"),
    }
    if p.propose && !p.edit {
        p.edit = true;
    }
    if (p.edit || !p.run.is_empty()) && !p.read {
        p.read = true;
    }
    save_perms(r, &p)?;
    Ok(p)
}

pub fn clean_path(p: &str) -> Result<String> {
    let p = p.trim().replace('\\', "/");
    let p = p.trim_start_matches("./");
    if p.is_empty() || p.starts_with('/') || p.contains(':') {
        bail!("use a path inside the project, like src/main.rs");
    }
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.iter().any(|s| *s == ".." || *s == ".ehiko" || *s == ".git" || s.starts_with(".ehiko-unused")) {
        bail!("that path is outside what the assistant may touch");
    }
    Ok(parts.join("/"))
}

pub struct Work<'a> {
    pub r: &'a Repo,
    pub base: Flat,
    pub over: BTreeMap<String, Option<Vec<u8>>>,
    dir: Option<PathBuf>,
}

impl<'a> Work<'a> {
    pub fn new(r: &'a Repo) -> Result<Work<'a>> {
        let (_, base) = r.snapshot()?;
        Ok(Work { r, base, over: BTreeMap::new(), dir: None })
    }

    pub fn from_flat(r: &'a Repo, base: Flat) -> Work<'a> {
        Work { r, base, over: BTreeMap::new(), dir: None }
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self.over.get(path) {
            Some(v) => v.clone(),
            None => self.base.get(path).and_then(|(_, id)| self.r.store.read_file(id).ok().map(|x| x.1)),
        }
    }

    pub fn base_text(&self, path: &str) -> Option<String> {
        self.base.get(path).and_then(|(_, id)| self.r.store.read_file(id).ok()).and_then(|(_, b)| context::text_of(&b))
    }

    pub fn paths(&self) -> Vec<String> {
        let mut s: BTreeSet<String> = self.base.keys().cloned().collect();
        for (p, v) in &self.over {
            if v.is_some() {
                s.insert(p.clone());
            } else {
                s.remove(p);
            }
        }
        s.into_iter().collect()
    }

    pub fn texts(&self) -> BTreeMap<String, String> {
        self.paths().into_iter().filter_map(|p| self.read(&p).and_then(|b| context::text_of(&b)).map(|t| (p, t))).collect()
    }

    pub fn write(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        if let Some(d) = &self.dir {
            let f = d.join(path);
            if let Some(parent) = f.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(f, &data)?;
        }
        let same = self.base.get(path).and_then(|(_, id)| self.r.store.read_file(id).ok()).map(|x| x.1 == data).unwrap_or(false);
        if same {
            self.over.remove(path);
        } else {
            self.over.insert(path.to_string(), Some(data));
        }
        Ok(())
    }

    pub fn delete(&mut self, path: &str) -> Result<()> {
        if let Some(d) = &self.dir {
            let _ = std::fs::remove_file(d.join(path));
        }
        if self.base.contains_key(path) {
            self.over.insert(path.to_string(), None);
        } else {
            self.over.remove(path);
        }
        Ok(())
    }

    pub fn changed(&self) -> Vec<String> {
        self.over.keys().cloned().collect()
    }

    pub fn diff(&self) -> String {
        let mut out = String::new();
        for (p, v) in &self.over {
            let old = self.base_text(p).unwrap_or_default();
            let new = v.as_ref().and_then(|b| context::text_of(b)).unwrap_or_default();
            out.push_str(&crate::diff::unified(p, p, &old, &new));
        }
        out
    }

    fn dir(&mut self) -> Result<PathBuf> {
        if let Some(d) = &self.dir {
            return Ok(d.clone());
        }
        let d = std::env::temp_dir().join(format!("ehiko-ai-{}", crate::util::hex(&crate::crypto::rng::bytes32()[..6])));
        std::fs::create_dir_all(&d)?;
        for p in self.paths() {
            if let Some(b) = self.read(&p) {
                let f = d.join(&p);
                if let Some(parent) = f.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(f, b)?;
            }
        }
        self.dir = Some(d.clone());
        Ok(d)
    }

    pub fn flat(&self) -> Result<Flat> {
        let mut flat = self.base.clone();
        for (p, v) in &self.over {
            match v {
                Some(b) => {
                    let mode = flat.get(p).map(|x| x.0).unwrap_or(MODE_FILE);
                    let id = self.r.store.put_file(b, mode)?;
                    flat.insert(p.clone(), (mode, id));
                }
                None => {
                    flat.remove(p);
                }
            }
        }
        Ok(flat)
    }
}

impl Drop for Work<'_> {
    fn drop(&mut self) {
        if let Some(d) = self.dir.take() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

pub fn slug(text: &str) -> String {
    let mut s = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
        if s.len() >= 32 {
            break;
        }
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "change".into() } else { s }
}

pub fn save_idea(r: &mut Repo, flat: &Flat, title: &str, description: &str) -> Result<(String, Id)> {
    let head = r.state.head.ok_or_else(|| err!("save something first, so the assistant has a version to start from"))?;
    let tree = build_tree(&r.store, flat)?;
    let base = format!("ai/{}", slug(title));
    let mut name = base.clone();
    let mut k = 2;
    while r.state.branches.contains_key(&name) {
        name = format!("{base}-{k}");
        k += 1;
    }
    let before = r.begin_op()?;
    let v = Version { change: Repo::new_change_id(), tree, parents: vec![head], predecessor: None, title: title.chars().take(100).collect(), description: description.to_string(), note: String::new() };
    let id = r.write_version(&v)?;
    r.state.branches.insert(name.clone(), id);
    r.commit_op(&format!("assistant idea {name}"), before)?;
    Ok((name, id))
}

fn split_command(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in cmd.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"') | (None, '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() || any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() || any {
        out.push(cur);
    }
    out
}

fn tail(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut cut = s.len() - max;
    while !s.is_char_boundary(cut) {
        cut += 1;
    }
    format!("[earlier output cut]\n{}", &s[cut..])
}

pub fn run_command(dir: &Path, cmd: &str, limit: Duration) -> Result<(i32, String)> {
    let parts = split_command(cmd);
    let (prog, args) = parts.split_first().ok_or_else(|| err!("empty command"))?;
    let spawn = |c: &mut Command| c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("EHIKO_ASSISTANT", "1").spawn();
    let mut child = match spawn(Command::new(prog).args(args)) {
        Ok(c) => c,
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound => spawn(Command::new("cmd").arg("/C").arg(prog).args(args))?,
        Err(e) => bail!("couldn't start {prog}: {e}"),
    };
    let mut out_pipe = child.stdout.take().unwrap();
    let mut err_pipe = child.stderr.take().unwrap();
    let a = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out_pipe, &mut v);
        v
    });
    let b = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut err_pipe, &mut v);
        v
    });
    let start = Instant::now();
    let code = loop {
        if let Some(st) = child.try_wait()? {
            break st.code().unwrap_or(-1);
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            break -2;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut text = String::from_utf8_lossy(&a.join().unwrap_or_default()).into_owned();
    text.push_str(&String::from_utf8_lossy(&b.join().unwrap_or_default()));
    if code == -2 {
        text.push_str(&format!("\n[stopped after {} seconds]", limit.as_secs()));
    }
    Ok((code, text))
}

pub struct Outcome {
    pub title: String,
    pub summary: String,
    pub steps: usize,
}

pub struct Agent<'w, 'r> {
    pub work: &'w mut Work<'r>,
    pub perms: Perms,
    pub model: Model,
    pub max_steps: usize,
    pub run_limit: Duration,
    pub progress: &'w mut dyn FnMut(&str),
}

const MAX_RESULT: usize = 7000;
const MAX_TALK: usize = 70_000;

fn tools_text(p: &Perms) -> String {
    let mut t = String::from(
        "{\"tool\":\"list\",\"path\":\"src\"}  lists files under a folder (use \"\" for all)\n\
         {\"tool\":\"read\",\"path\":\"src/main.rs\",\"from\":1,\"to\":200}  shows lines with numbers\n\
         {\"tool\":\"search\",\"text\":\"fn login\"}  finds lines containing the text in all files\n",
    );
    if p.edit {
        t.push_str(
            "{\"tool\":\"replace\",\"path\":\"src/a.rs\",\"old\":\"exact old text\",\"new\":\"new text\"}  replaces text that appears exactly once\n\
             {\"tool\":\"write\",\"path\":\"src/new.rs\",\"content\":\"whole file\"}  creates or overwrites a file\n\
             {\"tool\":\"delete\",\"path\":\"old.txt\"}  removes a file\n",
        );
    }
    if !p.run.is_empty() {
        t.push_str(&format!("{{\"tool\":\"run\",\"command\":\"{}\"}}  runs an allowed command. Allowed: {}\n", p.run[0].replace('"', "'"), p.run.join(", ")));
    }
    t.push_str("{\"tool\":\"done\",\"title\":\"Short title of the change\",\"summary\":\"What you did and how you checked it\"}  ends the task\n");
    t
}

fn system_prompt(p: &Perms) -> String {
    format!(
        "You are a careful software engineer working on a project for a user. You work in steps. \
         Each reply must be exactly one JSON object choosing one tool, with no other text.\n\nTools:\n{}\n\
         Rules: look before you change anything. Keep changes small and focused on the task. Keep the project's style. \
         Prefer replace over write for existing files. {}When the task is finished, or if it can't be done, reply with done and explain.",
        tools_text(p),
        if p.run.is_empty() { "" } else { "Run the allowed command to check your work before you finish. " }
    )
}

impl Agent<'_, '_> {
    fn tool(&mut self, v: &Value) -> Result<String> {
        let name = v.get("tool").str().unwrap_or("");
        let need = |ok: bool, what: &str| if ok { Ok(()) } else { Err(err!("not allowed: the user hasn't given you permission to {what}")) };
        match name {
            "list" => {
                need(self.perms.read, "read files")?;
                let dir = v.get("path").str().unwrap_or("").trim().trim_matches('/').to_string();
                let all = self.work.paths();
                let hits: Vec<&String> = all.iter().filter(|p| dir.is_empty() || p.starts_with(&format!("{dir}/")) || **p == dir).collect();
                (self.progress)(&format!("looking at {}", if dir.is_empty() { "the file list".into() } else { dir.clone() }));
                if hits.is_empty() {
                    return Ok(format!("no files under '{dir}'"));
                }
                let mut o = hits.iter().take(400).map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
                if hits.len() > 400 {
                    o.push_str(&format!("\n... and {} more", hits.len() - 400));
                }
                Ok(o)
            }
            "read" => {
                need(self.perms.read, "read files")?;
                let path = clean_path(v.get("path").str().unwrap_or(""))?;
                let bytes = self.work.read(&path).ok_or_else(|| err!("there is no file {path}"))?;
                let text = context::text_of(&bytes).ok_or_else(|| err!("{path} isn't a text file"))?;
                let total = text.lines().count();
                let from = v.get("from").num().map(|n| n.max(1.0) as usize).unwrap_or(1);
                let to = v.get("to").num().map(|n| n as usize).unwrap_or(from + 299).min(from + 399).min(total.max(1));
                (self.progress)(&format!("reading {path}"));
                let mut o = format!("{path} ({total} lines)\n");
                o.push_str(&context::numbered(&text, from, to));
                if to < total {
                    o.push_str(&format!("... {} more lines (read with from {})\n", total - to, to + 1));
                }
                Ok(o)
            }
            "search" => {
                need(self.perms.read, "read files")?;
                let q = v.get("text").str().unwrap_or("").to_lowercase();
                if q.trim().is_empty() {
                    bail!("give text to search for");
                }
                (self.progress)(&format!("searching for \"{}\"", v.get("text").str().unwrap_or("")));
                let mut hits = Vec::new();
                for (p, t) in self.work.texts() {
                    for (i, l) in t.lines().enumerate() {
                        if l.to_lowercase().contains(&q) {
                            hits.push(format!("{p}:{}: {}", i + 1, l.trim().chars().take(200).collect::<String>()));
                        }
                    }
                }
                if hits.is_empty() {
                    return Ok("no matches".into());
                }
                let n = hits.len();
                let mut o = hits.into_iter().take(60).collect::<Vec<_>>().join("\n");
                if n > 60 {
                    o.push_str(&format!("\n... {} more matches", n - 60));
                }
                Ok(o)
            }
            "write" => {
                need(self.perms.edit, "edit files")?;
                let path = clean_path(v.get("path").str().unwrap_or(""))?;
                let content = v.get("content").str().ok_or_else(|| err!("write needs content"))?;
                (self.progress)(&format!("writing {path}"));
                self.work.write(&path, content.as_bytes().to_vec())?;
                Ok(format!("wrote {path} ({})", match content.lines().count() { 1 => "1 line".to_string(), n => format!("{n} lines") }))
            }
            "replace" => {
                need(self.perms.edit, "edit files")?;
                let path = clean_path(v.get("path").str().unwrap_or(""))?;
                let old = v.get("old").str().ok_or_else(|| err!("replace needs old"))?;
                let new = v.get("new").str().unwrap_or("");
                let text = self.work.read(&path).and_then(|b| context::text_of(&b)).ok_or_else(|| err!("there is no text file {path}"))?;
                let count = if old.is_empty() { 0 } else { text.matches(old).count() };
                let (text, old) = if count == 0 && text.contains("\r\n") && old.contains('\n') && !old.contains("\r\n") { (text.clone(), old.replace('\n', "\r\n")) } else { (text, old.to_string()) };
                let count = if old.is_empty() { 0 } else { text.matches(old.as_str()).count() };
                if count != 1 {
                    bail!("the old text appears {count} times in {path}; it must appear exactly once. Read the file and copy the exact lines, including spaces");
                }
                let new = if old.contains("\r\n") { new.replace("\r\n", "\n").replace('\n', "\r\n") } else { new.to_string() };
                (self.progress)(&format!("editing {path}"));
                self.work.write(&path, text.replacen(old.as_str(), &new, 1).into_bytes())?;
                Ok(format!("changed {path}"))
            }
            "delete" => {
                need(self.perms.edit, "edit files")?;
                let path = clean_path(v.get("path").str().unwrap_or(""))?;
                if self.work.read(&path).is_none() {
                    bail!("there is no file {path}");
                }
                (self.progress)(&format!("removing {path}"));
                self.work.delete(&path)?;
                Ok(format!("removed {path}"))
            }
            "run" => {
                let cmd = v.get("command").str().unwrap_or("").trim().to_string();
                if !self.perms.allows_run(&cmd) {
                    bail!("not allowed: '{cmd}' isn't on the list of commands the user allowed ({})", if self.perms.run.is_empty() { "none".into() } else { self.perms.run.join(", ") });
                }
                (self.progress)(&format!("running {cmd}"));
                let dir = self.work.dir()?;
                let (code, out) = run_command(&dir, &cmd, self.run_limit)?;
                (self.progress)(&format!("  {} ({})", if code == 0 { "passed" } else { "failed" }, if code == -2 { "too slow".into() } else { format!("exit code {code}") }));
                Ok(format!("exit code {code}\n{}", tail(&out, MAX_RESULT - 200)))
            }
            "" => bail!("the JSON object needs a \"tool\" field"),
            other => bail!("there is no tool called '{other}'"),
        }
    }

    pub fn go(&mut self, task: &str, notes: &str) -> Result<Outcome> {
        if !self.perms.read {
            bail!("the assistant has no permissions in this project yet. Allow what it may do, for example:  ehiko ai allow read  and  ehiko ai allow edit");
        }
        let texts = self.work.texts();
        let ctx = context::render(&context::pick(&texts, task, 10_000));
        let listing: Vec<String> = self.work.paths().into_iter().take(250).collect();
        let mut first = format!("Task: {task}\n");
        if !notes.is_empty() {
            first.push_str(&format!("\n{notes}\n"));
        }
        first.push_str(&format!("\nFiles in the project ({}):\n{}\n", self.work.paths().len(), listing.join("\n")));
        if !ctx.is_empty() {
            first.push_str(&format!("\nParts of files that look relevant:\n{ctx}\n"));
        }
        if !self.perms.edit {
            first.push_str("\nYou may not edit files in this task. Investigate and answer with done.\n");
        }
        let mut talk: Vec<Msg> = vec![msg("system", system_prompt(&self.perms)), msg("user", first)];
        let opts = Opts { temperature: 0.1, json: true, max_tokens: 4096 };
        let mut bad = 0;
        for step in 1..=self.max_steps {
            shrink(&mut talk);
            let reply = chat(&self.model, &talk, &opts, &mut |_| {})?;
            talk.push(msg("assistant", reply.clone()));
            let Some(v) = find_object(&reply) else {
                bad += 1;
                if bad >= 3 {
                    bail!("the model didn't follow the tool format; a stronger model may help (ehiko ai use NAME)");
                }
                talk.push(msg("user", "Reply with exactly one JSON object choosing a tool, as described."));
                continue;
            };
            bad = 0;
            if v.get("tool").str() == Some("done") {
                let title = v.get("title").str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| task.chars().take(60).collect());
                return Ok(Outcome { title, summary: v.get("summary").text(), steps: step });
            }
            let result = match self.tool(&v) {
                Ok(t) => t,
                Err(e) => format!("error: {}", e.0),
            };
            let left = self.max_steps - step;
            let mut note = tail(&result, MAX_RESULT);
            if left == 2 {
                note.push_str("\n\nOnly 2 steps left. Finish soon with done.");
            }
            talk.push(msg("user", format!("Result:\n{note}")));
        }
        Ok(Outcome { title: task.chars().take(60).collect(), summary: format!("stopped after {} steps without finishing", self.max_steps), steps: self.max_steps })
    }
}

fn shrink(talk: &mut [Msg]) {
    let total: usize = talk.iter().map(|m| m.content.len()).sum();
    if total <= MAX_TALK {
        return;
    }
    let mut over = total - MAX_TALK;
    let n = talk.len();
    for m in talk.iter_mut().take(n.saturating_sub(6)).skip(2) {
        if over == 0 {
            break;
        }
        if m.role == "user" && m.content.starts_with("Result:") && m.content.len() > 200 {
            over = over.saturating_sub(m.content.len() - 60);
            m.content = "Result: [older result removed to save space; read again if needed]".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_paths() {
        let p = Perms { read: true, edit: false, propose: false, run: vec!["cargo test".into()] };
        assert!(p.allows_run("cargo test"));
        assert!(p.allows_run("cargo test --release"));
        assert!(!p.allows_run("cargo testx"));
        assert!(!p.allows_run("rm -rf /"));
        assert_eq!(split_command("npm run \"my script\" ''"), vec!["npm", "run", "my script", ""]);
        assert_eq!(clean_path("./src\\a.rs").unwrap(), "src/a.rs");
        assert!(clean_path("../x").is_err());
        assert!(clean_path(".ehiko/keyring").is_err());
        assert!(clean_path("C:/x").is_err());
        assert_eq!(slug("Fix the Login bug!"), "fix-the-login-bug");
    }

    #[test]
    fn permissions_describe_and_serialize() {
        let p = Perms { read: true, edit: true, propose: false, run: vec!["npm test".into(), "say \"hi\"".into()] };
        assert_eq!(p.describe(), vec!["read project files", "edit files in a new idea", "run: npm test", "run: say \"hi\""]);
        let j = crate::json::parse(&p.to_json()).unwrap();
        assert_eq!(j.get("edit").bool(), Some(true));
        assert_eq!(j.path(&["run", "1"]).str(), Some("say \"hi\""));
        assert!(Perms::default().describe().is_empty());
        assert!(!Perms::default().allows_run(""));
    }

    #[test]
    fn long_talks_shrink_oldest_results_first() {
        let mut talk = vec![msg("system", "s"), msg("user", "task")];
        for i in 0..20 {
            talk.push(msg("assistant", "{\"tool\":\"read\"}"));
            talk.push(msg("user", format!("Result:\n{}", i.to_string().repeat(6000))));
        }
        shrink(&mut talk);
        let total: usize = talk.iter().map(|m| m.content.len()).sum();
        assert!(total <= MAX_TALK + 7000, "{total}");
        assert!(talk[3].content.contains("removed"));
        assert!(talk[talk.len() - 1].content.len() > 6000);
        assert_eq!(talk[1].content, "task");
    }

    #[test]
    fn names_cuts_and_odd_commands() {
        assert_eq!(slug("!!!"), "change");
        assert!(slug(&"word ".repeat(30)).len() <= 32);
        assert_eq!(slug("Über café"), "ber-caf");
        let t = tail(&"é".repeat(5000), 101);
        assert!(t.starts_with("[earlier output cut]") && t.len() < 200);
        assert_eq!(tail("short", 10), "short");
        assert_eq!(split_command("  a   b  "), vec!["a", "b"]);
        assert_eq!(split_command("x 'it''s'"), vec!["x", "its"]);
        assert!(clean_path("a/../b").is_err());
        assert!(clean_path("/etc/passwd").is_err());
        assert!(clean_path(".git/config").is_err());
        assert!(clean_path(".ehiko-unused/x").is_err());
        assert_eq!(clean_path("a//b/./c").unwrap(), "a/b/c");
        assert!(clean_path("   ").is_err());
    }

    #[test]
    fn commands_report_exit_codes_and_time_limits() {
        let dir = std::env::temp_dir();
        let exe = std::env::current_exe().unwrap();
        let (code, out) = run_command(&dir, &format!("\"{}\" --list", exe.display()), Duration::from_secs(60)).unwrap();
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("commands_report_exit_codes_and_time_limits"));
        let (code, _) = run_command(&dir, &format!("\"{}\" --definitely-not-a-flag", exe.display()), Duration::from_secs(60)).unwrap();
        assert_ne!(code, 0);
        assert!(run_command(&dir, "", Duration::from_secs(1)).is_err());
        assert!(run_command(&dir, "ehiko-no-such-program-here", Duration::from_secs(5)).is_err() || cfg!(windows));
    }
}
