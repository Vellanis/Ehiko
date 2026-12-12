use crate::repo::Repo;
use crate::util::Result;
use std::collections::{BTreeMap, BTreeSet};

pub struct Picked {
    pub path: String,
    pub text: String,
}

const STOP: &[&str] = &["the", "and", "for", "with", "that", "this", "from", "what", "how", "does", "into", "are", "was", "can", "you", "your", "have", "not", "but", "all", "any", "use", "used", "make", "please", "file", "files", "code", "when", "where", "which", "why", "who", "should", "would", "could"];

pub fn terms(q: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for word in q.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let mut parts = vec![word.to_string()];
        let mut cur = String::new();
        let mut split = Vec::new();
        for (i, c) in word.chars().enumerate() {
            if c == '_' || (c.is_uppercase() && i > 0 && !cur.is_empty()) {
                if !cur.is_empty() {
                    split.push(std::mem::take(&mut cur));
                }
                if c == '_' {
                    continue;
                }
            }
            cur.push(c);
        }
        if !cur.is_empty() {
            split.push(cur);
        }
        if split.len() > 1 {
            parts.extend(split);
        }
        for p in parts {
            let p = p.to_lowercase();
            if p.chars().count() >= 3 && !STOP.contains(&p.as_str()) {
                out.insert(p);
            }
        }
    }
    out.into_iter().collect()
}

pub fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.len() > 512 * 1024 || bytes.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

pub fn numbered(text: &str, from: usize, to: usize) -> String {
    let mut o = String::new();
    for (i, l) in text.lines().enumerate().skip(from.saturating_sub(1)).take(to.saturating_sub(from.saturating_sub(1))) {
        o.push_str(&format!("{:>5}| {l}\n", i + 1));
    }
    o
}

fn excerpt(text: &str, ts: &[String], cap: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if text.len() <= cap {
        return numbered(text, 1, lines.len());
    }
    let mut keep = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        let low = l.to_lowercase();
        if ts.iter().any(|t| low.contains(t.as_str())) {
            for k in i.saturating_sub(12)..(i + 13).min(lines.len()) {
                keep.insert(k);
            }
        }
    }
    for k in 0..lines.len().min(15) {
        keep.insert(k);
    }
    let mut out = String::new();
    let mut last: Option<usize> = None;
    for k in keep {
        if let Some(p) = last {
            if k != p + 1 {
                out.push_str("  ...\n");
            }
        }
        let line = format!("{:>5}| {}\n", k + 1, lines[k]);
        if out.len() + line.len() > cap {
            out.push_str("  ... (more in the file)\n");
            break;
        }
        out.push_str(&line);
        last = Some(k);
    }
    out
}

pub fn rank(files: &BTreeMap<String, String>, question: &str) -> Vec<(String, f64)> {
    let ts = terms(question);
    if ts.is_empty() {
        return Vec::new();
    }
    let n = files.len().max(1) as f64;
    let lowered: BTreeMap<&String, (String, String)> = files.iter().map(|(p, t)| (p, (p.to_lowercase(), t.to_lowercase()))).collect();
    let df: Vec<f64> = ts.iter().map(|t| lowered.values().filter(|(p, c)| p.contains(t.as_str()) || c.contains(t.as_str())).count() as f64).collect();
    let mut scored: Vec<(String, f64)> = lowered
        .iter()
        .map(|(path, (p, c))| {
            let mut sc = 0.0;
            for (t, d) in ts.iter().zip(&df) {
                let idf = (1.0 + n / (1.0 + d)).ln();
                let hits = c.matches(t.as_str()).count() as f64;
                let in_path = if p.contains(t.as_str()) { 4.0 } else { 0.0 };
                sc += (in_path + (1.0 + hits).ln()) * idf;
            }
            let size = (c.len() as f64 / 4000.0).max(1.0).sqrt();
            ((*path).clone(), sc / size)
        })
        .filter(|(_, sc)| *sc > 0.0)
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    scored
}

pub fn project_texts(r: &Repo) -> Result<BTreeMap<String, String>> {
    let (_, flat) = r.snapshot()?;
    let mut out = BTreeMap::new();
    for p in flat.keys() {
        if let Ok(b) = std::fs::read(r.root.join(p)) {
            if let Some(t) = text_of(&b) {
                out.insert(p.clone(), t);
            }
        }
    }
    Ok(out)
}

pub fn pick(files: &BTreeMap<String, String>, question: &str, budget: usize) -> Vec<Picked> {
    let ts = terms(question);
    let mut out = Vec::new();
    let mut used = 0;
    for (path, _) in rank(files, question).into_iter().take(12) {
        if used + 400 > budget {
            break;
        }
        let cap = (budget - used).min(budget / 2).max(400);
        let text = excerpt(&files[&path], &ts, cap);
        used += text.len() + path.len() + 20;
        out.push(Picked { path, text });
    }
    out
}

pub fn render(p: &[Picked]) -> String {
    p.iter().map(|x| format!("--- {} ---\n{}", x.path, x.text)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_right_files() {
        let mut f = BTreeMap::new();
        f.insert("src/login.rs".to_string(), "fn check_password(p: &str) -> bool { verify_hash(p) }\n".to_string());
        f.insert("src/ui.rs".to_string(), "fn draw_button() {}\n".to_string());
        f.insert("README.md".to_string(), "This app has a login page.\n".to_string());
        let r = rank(&f, "Where is the password checked during login?");
        assert_eq!(r[0].0, "src/login.rs");
        assert!(!r.iter().any(|(p, _)| p == "src/ui.rs"));
        assert!(terms("checkPassword and verify_hash").contains(&"password".to_string()));
        let picked = pick(&f, "password check", 2000);
        assert!(picked[0].text.contains("    1| fn check_password"));
    }

    #[test]
    fn long_files_give_focused_excerpts() {
        let mut lines: Vec<String> = (1..=400).map(|i| format!("line {i} filler")).collect();
        lines[250] = "fn rotate_keys() {".into();
        let big = lines.join("\n");
        let ex = excerpt(&big, &terms("rotate keys"), 3000);
        assert!(ex.contains("  251| fn rotate_keys() {"), "{ex}");
        assert!(ex.contains("    1| line 1 filler"));
        assert!(ex.contains("  ...\n"));
        assert!(!ex.contains("  100| "));
        assert!(ex.len() <= 3100);
    }

    #[test]
    fn budgets_text_and_terms() {
        assert!(text_of(&[0, 1, 2]).is_none());
        assert!(text_of(&vec![b'a'; 600 * 1024]).is_none());
        assert_eq!(text_of(b"ok").as_deref(), Some("ok"));
        let t = terms("How should parseHttpHeader and read_config_file work in the API?");
        for w in ["parsehttpheader", "parse", "http", "header", "read", "config", "api"] {
            assert!(t.contains(&w.to_string()), "{w} in {t:?}");
        }
        assert!(!t.contains(&"how".to_string()) && !t.contains(&"the".to_string()) && !t.contains(&"in".to_string()));
        let mut f = BTreeMap::new();
        for i in 0..30 {
            f.insert(format!("src/config{i}.rs"), "config ".repeat(500));
        }
        let picked = pick(&f, "config", 5000);
        let used: usize = picked.iter().map(|p| p.text.len() + p.path.len() + 20).sum();
        assert!(!picked.is_empty() && used <= 5000 + 600, "{used}");
        assert!(rank(&f, "zzz nothing").is_empty());
        let names: Vec<String> = rank(&f, "config").into_iter().map(|x| x.0).take(2).collect();
        assert_eq!(names, vec!["src/config0.rs", "src/config1.rs"]);
    }
}
