use crate::cli::{open_repo, Args};
use crate::diff::has_conflict_markers;
use crate::repo::Repo;
use crate::util::Result;
use crate::{bail, err};
use std::time::Duration;

pub fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn json_string_field(body: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\"");
    let mut i = body.find(&key)? + key.len();
    let b = body.as_bytes();
    while i < b.len() && (b[i] == b' ' || b[i] == b':') {
        i += 1;
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let mut out = String::new();
    let mut chars = body[i..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'u' => {
                    let h: String = (0..4).filter_map(|_| chars.next()).collect();
                    let cp = u32::from_str_radix(&h, 16).ok()?;
                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                }
                x => out.push(x),
            },
            c => out.push(c),
        }
    }
    None
}

pub fn generate(prompt: &str) -> Result<String> {
    let m = crate::ai::default_model();
    crate::ai::models::ask(&m, "", prompt, &crate::ai::models::Opts { temperature: 0.3, json: false, max_tokens: 2048 })
}

pub fn draft_title(r: &Repo) -> Result<(String, String)> {
    let mut diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("no changes to describe");
    }
    if diff.len() > 8000 {
        diff.truncate(8000);
        diff.push_str("\n[diff truncated]\n");
    }
    let prompt = format!(
        "Write a commit title and short description for this diff.\n\
         Title: imperative mood, under 60 characters, no trailing period.\n\
         Description: one or two plain sentences on what changed and why it matters.\n\
         Reply exactly in this form:\nTITLE: <title>\nDESCRIPTION: <description>\n\nDiff:\n{diff}"
    );
    let out = generate(&prompt)?;
    let title = out.lines().find_map(|l| l.strip_prefix("TITLE:")).map(|s| s.trim().to_string()).unwrap_or_else(|| out.lines().next().unwrap_or("").trim().to_string());
    let desc = out.lines().find_map(|l| l.strip_prefix("DESCRIPTION:")).map(|s| s.trim().to_string()).unwrap_or_default();
    if title.is_empty() {
        bail!("the model didn't produce a title");
    }
    Ok((title.chars().take(100).collect(), desc))
}

fn clip(mut diff: String, max: usize) -> String {
    if diff.len() > max {
        let mut cut = max;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
        diff.push_str("\n[diff truncated]\n");
    }
    diff
}

pub fn explain(r: &Repo) -> Result<String> {
    let diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("nothing changed since your last save");
    }
    generate(&format!(
        "Explain these unsaved changes to a teammate in plain language.\n\
         Write 2 to 5 short bullet points starting with \"- \". Say what changed and why it might matter. \
         No preamble, no code blocks.\n\nDiff:\n{}",
        clip(diff, 12000)
    ))
}

pub fn explain_file(path: &str) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| err!("can't read {path}: {e}"))?;
    if bytes.iter().take(4096).any(|b| *b == 0) {
        bail!("{path} isn't a text file, so the assistant can't read it");
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    if text.trim().is_empty() {
        bail!("{path} is empty");
    }
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    generate(&format!(
        "Explain the file {name} to someone opening it for the first time.\n\
         Start with one sentence on what it is for, then 2 to 5 short bullet points starting with \"- \" on its main parts. \
         Plain words, no code blocks, no preamble.\n\nFile:\n{}",
        clip(text, 14000)
    ))
}

pub fn check(r: &Repo) -> Result<String> {
    let diff = crate::ops::compare(r, None, None)?;
    if diff.is_empty() {
        bail!("nothing changed since your last save");
    }
    generate(&format!(
        "Review these unsaved changes before they are saved. Look for: mistakes or likely bugs, typos, \
         leftover debugging or temporary code, unfinished parts (TODO), and passwords, keys or tokens that must not be shared.\n\
         List only real problems as short bullet points starting with \"- \", naming the file. \
         If there is nothing worth fixing, reply exactly: Looks good.\n\nDiff:\n{}",
        clip(diff, 12000)
    ))
}

pub fn summarize(r: &Repo, from: Option<&str>, to: &str) -> Result<String> {
    let diff = crate::ops::compare(r, from, Some(to))?;
    if diff.is_empty() {
        bail!("that proposal doesn't change any files");
    }
    generate(&format!(
        "A teammate proposed this change. Summarize it for a reviewer who has to decide whether to approve it.\n\
         Reply with: one sentence on what it does, then up to 4 bullet points starting with \"- \" on the important details, \
         then a final line starting with \"Worth checking:\" naming anything risky or unclear (or \"Worth checking: nothing stands out\").\n\nDiff:\n{}",
        clip(diff, 14000)
    ))
}

pub fn catchup(r: &Repo, n: usize) -> Result<String> {
    let hist = crate::api::history(r, n.max(1))?;
    let titles: Vec<String> = hist.split("\"title\":").skip(1).filter_map(|x| json_string_field(&format!("{{\"t\":{x}"), "t")).filter(|t| !t.is_empty()).collect();
    if titles.is_empty() {
        bail!("nothing has been saved yet");
    }
    generate(&format!(
        "These are the most recent saved versions of a project, newest first:\n{}\n\n\
         Tell someone coming back what has been happening, in 2 to 4 short bullet points starting with \"- \". \
         Group related work together. No preamble.",
        titles.iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n")
    ))
}

pub fn prompt(text: &str, file: Option<&str>, changes: Option<&Repo>) -> Result<String> {
    if text.trim().is_empty() {
        bail!("write what you want the model to do");
    }
    let mut ctx = String::new();
    if let Some(path) = file {
        let bytes = std::fs::read(path).map_err(|e| err!("can't read {path}: {e}"))?;
        if bytes.iter().take(4096).any(|b| *b == 0) {
            bail!("{path} isn't a text file");
        }
        ctx.push_str(&format!("\n\nFile {path}:\n{}", clip(String::from_utf8_lossy(&bytes).to_string(), 14000)));
    }
    if let Some(r) = changes {
        let diff = crate::ops::compare(r, None, None)?;
        if !diff.is_empty() {
            ctx.push_str(&format!("\n\nUnsaved changes (diff):\n{}", clip(diff, 12000)));
        }
    }
    generate(&format!("{}{ctx}\n\nAnswer briefly and plainly.", text.trim()))
}

pub fn pull(model: &str) -> Result<()> {
    let m = crate::ai::models::local(model);
    let t = crate::ai::http::parse_url(&m.url)?;
    let body = format!("{{\"name\":{},\"stream\":false}}", json_escape(model));
    let r = crate::ai::http::request(&t, "POST", "/api/pull", &[], body.as_bytes(), Duration::from_secs(3600)).map_err(|_| err!("Ollama isn't running"))?;
    let ok = r.ok();
    let text = r.text()?;
    if let Some(e) = json_string_field(&text, "error") {
        bail!("couldn't download {model}: {e}");
    }
    if !ok {
        bail!("couldn't download {model}");
    }
    Ok(())
}

pub fn status_json() -> String {
    let m = crate::ai::default_model();
    match crate::ai::models::available(&m) {
        Ok(models) => {
            let installed = models.iter().any(|x| x == &m.model || x.split(':').next() == Some(m.model.as_str()));
            format!("{{\"running\":true,\"model\":{},\"installed\":{installed},\"models\":[{}],\"label\":{}}}", json_escape(&m.model), models.iter().map(|x| json_escape(x)).collect::<Vec<_>>().join(","), json_escape(&m.label()))
        }
        Err(e) => format!("{{\"running\":false,\"model\":{},\"installed\":false,\"models\":[],\"label\":{},\"error\":{}}}", json_escape(&m.model), json_escape(&m.label()), json_escape(&e.to_string())),
    }
}

pub fn suggest_resolution(content: &str) -> Result<String> {
    let prompt = format!(
        "This file has merge conflict markers. Each conflict shows the current branch's version, \
         then the original (base) after |||||||, then the other branch's version after =======.\n\
         Produce the fully resolved file that keeps the intent of both changes. \
         Output ONLY the file contents — no explanations, no code fences, no markers.\n\n{content}"
    );
    let mut out = generate(&prompt)?;
    if out.starts_with("```") {
        out = out.lines().skip(1).take_while(|l| !l.starts_with("```")).collect::<Vec<_>>().join("\n");
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

pub fn paraphrase(text: &str) -> Result<String> {
    let prompt = format!(
        "Rewrite the following comment in plain, neutral wording, keeping its meaning exactly. \
         Use simple sentences, no slang, no emoji, standard spelling and punctuation. \
         Output only the rewritten comment.\n\nComment: {text}"
    );
    generate(&prompt)
}

pub fn run(a: &Args) -> Result<()> {
    match a.arg(0, "assist subcommand (title, explain, check, file, prompt, summarize, pull, catchup, resolve, paraphrase, status, model)")? {
        "title" if a.has("--json") => {
            let r = open_repo()?;
            let (t, d) = draft_title(&r)?;
            println!("{{\"title\":{},\"description\":{}}}", json_escape(&t), json_escape(&d));
        }
        "explain" => println!("{}", explain(&open_repo()?)?),
        "check" => println!("{}", check(&open_repo()?)?),
        "file" => println!("{}", explain_file(a.arg(1, "the file to explain")?)?),
        "summarize" => {
            let r = open_repo()?;
            let to = a.arg(1, "the version to summarize")?;
            let given = a.pos.get(2).map(|s| s.to_string()).filter(|s| s != "-");
            let from = match given {
                Some(f) => Some(f),
                None => r.version(&r.resolve(to)?)?.parents.first().map(|p| crate::util::hex(p)),
            };
            println!("{}", summarize(&r, from.as_deref(), to)?);
        }
        "catchup" => {
            let n = a.pos.get(1).and_then(|v| v.parse().ok()).unwrap_or(15);
            println!("{}", catchup(&open_repo()?, n)?);
        }
        "status" => println!("{}", status_json()),
        "prompt" => {
            let text = a.pos[1..].join(" ");
            let repo = if a.has("--changes") { Some(open_repo()?) } else { None };
            println!("{}", prompt(&text, a.get("--file"), repo.as_ref())?);
        }
        "pull" => {
            let name = a.arg(1, "model name, like llama3.2 or qwen2.5:7b")?;
            pull(name)?;
            set_model(name)?;
            println!("downloaded {name} and switched to it");
        }
        "model" => {
            let name = a.arg(1, "model name")?;
            set_model(name)?;
            println!("ehiko now uses the model '{name}'");
        }
        "title" => {
            let r = open_repo()?;
            let (t, d) = draft_title(&r)?;
            println!("title:       {t}\ndescription: {d}\n\nto use it: ehiko record -m \"{}\" --desc \"{}\"", t.replace('"', "'"), d.replace('"', "'"));
        }
        "resolve" => {
            let path = a.arg(1, "file with conflict markers")?;
            let content = std::fs::read_to_string(path)?;
            if !has_conflict_markers(&content) {
                bail!("{path} has no conflict markers");
            }
            let fixed = suggest_resolution(&content)?;
            if has_conflict_markers(&fixed) {
                bail!("the model left conflict markers in place; resolve this one by hand");
            }
            if a.has("--write") {
                std::fs::write(path, &fixed)?;
                println!("wrote the suggested resolution to {path} — review it with `ehiko compare`, then record");
            } else {
                print!("{fixed}");
                eprintln!("(suggestion only — add --write to replace the file)");
            }
        }
        "paraphrase" => {
            let text = a.pos[1..].join(" ");
            println!("{}", paraphrase(&text)?);
        }
        other => bail!("unknown assist subcommand '{other}'"),
    }
    Ok(())
}

pub fn current_model() -> String {
    crate::ai::default_model().model
}

pub fn set_model(name: &str) -> Result<()> {
    crate::ai::models::set_default(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let s = "line \"one\"\n\ttab \\ back";
        let j = format!("{{\"model\":\"x\",\"response\":{},\"done\":true}}", json_escape(s));
        assert_eq!(json_string_field(&j, "response").unwrap(), s);
        assert_eq!(json_string_field("{\"response\":\"caf\\u00e9\"}", "response").unwrap(), "café");
    }
}
