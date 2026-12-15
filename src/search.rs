use crate::cli::{open_repo, Args};
use crate::diff;
use crate::repo::{vshort, Repo};
use crate::store::{Flat, Id};
use crate::util::Result;
use crate::{bail, err};

const MAX_HITS: usize = 300;
const MAX_VERSIONS: usize = 2000;

fn text_of(r: &Repo, id: &Id) -> Option<String> {
    let (_, b) = r.store.read_file(id).ok()?;
    if diff::is_binary(&b) {
        return None;
    }
    String::from_utf8(b).ok()
}

fn matcher(needle: &str, exact: bool) -> impl Fn(&str) -> bool + '_ {
    let low = needle.to_lowercase();
    move |line: &str| if exact { line.contains(needle) } else { line.to_lowercase().contains(&low) }
}

fn in_scope(path: &str, under: Option<&str>) -> bool {
    match under {
        Some(u) => {
            let u = u.trim_end_matches('/');
            path == u || path.starts_with(&format!("{u}/"))
        }
        None => true,
    }
}

pub fn search_files(r: &Repo, flat: &Flat, needle: &str, exact: bool, under: Option<&str>) -> Vec<(String, usize, String)> {
    let hit = matcher(needle, exact);
    let mut out = Vec::new();
    for (path, (_, id)) in flat {
        if !in_scope(path, under) {
            continue;
        }
        let Some(text) = text_of(r, id) else { continue };
        for (i, line) in text.lines().enumerate() {
            if hit(line) {
                out.push((path.clone(), i + 1, line.trim().chars().take(200).collect()));
                if out.len() >= MAX_HITS {
                    return out;
                }
            }
        }
    }
    out
}

fn first_parents(r: &Repo, tip: Id) -> Vec<(Id, crate::store::Version)> {
    let mut out = Vec::new();
    let mut at = Some(tip);
    while let Some(id) = at {
        let Ok(v) = r.version(&id) else { break };
        at = v.parents.first().copied();
        out.push((id, v));
        if out.len() >= MAX_VERSIONS {
            break;
        }
    }
    out
}

pub fn search_history(r: &Repo, tip: Id, needle: &str, exact: bool, under: Option<&str>) -> Result<Vec<(Id, String, String, usize, usize)>> {
    let hit = matcher(needle, exact);
    let count = |id: Option<&(u8, Id)>| id.and_then(|(_, f)| text_of(r, f)).map(|t| t.lines().filter(|l| hit(l)).count()).unwrap_or(0);
    let mut out = Vec::new();
    for (id, v) in first_parents(r, tip) {
        let now = r.tree_flat(Some(&id))?;
        let before = match v.parents.first() {
            Some(p) => r.tree_flat(Some(p))?,
            None => Flat::new(),
        };
        let mut paths: Vec<&String> = now.keys().chain(before.keys()).filter(|p| in_scope(p, under)).collect();
        paths.sort();
        paths.dedup();
        for p in paths {
            if now.get(p) == before.get(p) {
                continue;
            }
            let (a, b) = (count(before.get(p)), count(now.get(p)));
            if a != b {
                out.push((id, v.title.clone(), p.clone(), b.saturating_sub(a), a.saturating_sub(b)));
                if out.len() >= MAX_HITS {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

pub fn blame(r: &Repo, tip: Id, path: &str) -> Result<Vec<(Id, String)>> {
    let file_at = |id: &Id| -> Result<Option<String>> {
        let flat = r.tree_flat(Some(id))?;
        Ok(match flat.get(path) {
            Some((_, f)) => Some(text_of(r, f).ok_or_else(|| err!("{path} isn't a text file"))?),
            None => None,
        })
    };
    let top = file_at(&tip)?.ok_or_else(|| err!("{path} isn't in that version"))?;
    let lines: Vec<String> = diff::lines(&top).into_iter().map(|l| l.to_string()).collect();
    let mut owner: Vec<Option<Id>> = vec![None; lines.len()];
    let mut map: Vec<usize> = (0..lines.len()).collect();
    let mut cur = top;
    let chain = first_parents(r, tip);
    for (id, v) in chain.iter() {
        let parent = v.parents.first();
        let older = match parent {
            Some(p) => file_at(p)?,
            None => None,
        };
        let Some(older) = older else {
            for t in map.iter().filter(|t| **t != usize::MAX) {
                owner[*t].get_or_insert(*id);
            }
            break;
        };
        if older == cur {
            continue;
        }
        let a = diff::lines(&older);
        let b = diff::lines(&cur);
        let hunks = diff::diff(&a, &b);
        let mut next = vec![usize::MAX; a.len()];
        let (mut ai, mut bi) = (0usize, 0usize);
        for h in hunks.iter().chain(std::iter::once(&diff::Hunk { a0: a.len(), a1: a.len(), b0: b.len(), b1: b.len() })) {
            while ai < h.a0 && bi < h.b0 {
                next[ai] = map[bi];
                ai += 1;
                bi += 1;
            }
            for bj in h.b0..h.b1 {
                if map[bj] != usize::MAX {
                    owner[map[bj]].get_or_insert(*id);
                }
            }
            ai = h.a1;
            bi = h.b1;
        }
        map = next;
        cur = older;
        if owner.iter().all(|o| o.is_some()) {
            break;
        }
    }
    let last = chain.last().map(|(id, _)| *id).unwrap_or(tip);
    Ok(owner.into_iter().zip(lines).map(|(o, l)| (o.unwrap_or(last), l.trim_end_matches(['\n', '\r']).to_string())).collect())
}

fn tip(r: &Repo, a: &Args) -> Result<Id> {
    match a.get("--in-version") {
        Some(v) => r.resolve(v),
        None => r.state.head.ok_or_else(|| err!("nothing saved yet — run  ehiko save \"message\" first")),
    }
}

pub fn search_cmd(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let needle = a.pos.join(" ");
    if needle.trim().is_empty() {
        bail!("write what to look for, like  ehiko search \"fn main\"");
    }
    let exact = a.has("--case");
    let under = a.get("--path");
    if a.has("--history") {
        let found = search_history(&r, tip(&r, a)?, &needle, exact, under)?;
        if found.is_empty() {
            println!("no saved version added or removed \"{needle}\"");
        }
        for (id, title, path, added, removed) in found {
            let what = match (added, removed) {
                (n, 0) => format!("+{n}"),
                (0, n) => format!("-{n}"),
                (x, y) => format!("+{x} -{y}"),
            };
            println!("{}  {:<6} {path}  {}", vshort(&id), what, title.chars().take(60).collect::<String>());
        }
        return Ok(());
    }
    let flat = if a.has("--in-version") { r.tree_flat(Some(&tip(&r, a)?))? } else { r.snapshot()?.1 };
    let hits = search_files(&r, &flat, &needle, exact, under);
    if hits.is_empty() {
        println!("\"{needle}\" isn't in any file{}", if a.has("--in-version") { " of that version" } else { "" });
    }
    let n = hits.len();
    for (path, line, text) in hits {
        println!("{path}:{line}: {text}");
    }
    if n >= MAX_HITS {
        println!("(showing the first {MAX_HITS}; narrow it with --path FOLDER)");
    }
    Ok(())
}

pub fn blame_cmd(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let path = a.arg(0, "file")?.replace('\\', "/");
    let path = path.trim_start_matches("./");
    let rows = blame(&r, tip(&r, a)?, path)?;
    let mut titles = std::collections::HashMap::new();
    for (i, (id, line)) in rows.iter().enumerate() {
        let title = titles.entry(*id).or_insert_with(|| r.version(id).map(|v| v.title.chars().take(24).collect::<String>()).unwrap_or_default());
        println!("{}  {:<24} {:>5}  {line}", vshort(id), title, i + 1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(name: &str) -> Repo {
        let d = std::env::temp_dir().join(format!("ehiko-search-{name}-{}", crate::crypto::rng::below(u64::MAX)));
        std::fs::create_dir_all(&d).unwrap();
        Repo::create(&d, crate::identity::Identity::generate("t")).unwrap()
    }

    fn save(r: &mut Repo, file: &str, text: &str, title: &str) -> Id {
        std::fs::write(r.root.join(file), text).unwrap();
        crate::ops::record(r, title, "", false, false).unwrap();
        r.state.head.unwrap()
    }

    #[test]
    fn blame_and_history_search_follow_each_line() {
        let mut r = repo("blame");
        let v1 = save(&mut r, "a.txt", "one\ntwo\nthree\n", "first");
        let v2 = save(&mut r, "a.txt", "one\nTWO\nthree\nfour\n", "second");
        let v3 = save(&mut r, "a.txt", "zero\none\nTWO\nthree\nfour\n", "third");
        let b = blame(&r, v3, "a.txt").unwrap();
        let who: Vec<Id> = b.iter().map(|(id, _)| *id).collect();
        assert_eq!(who, vec![v3, v1, v2, v1, v2]);
        assert_eq!(b[2].1, "TWO");
        let found = search_history(&r, v3, "two", false, None).unwrap();
        assert!(found.iter().any(|(id, _, p, add, _)| *id == v1 && p == "a.txt" && *add == 1));
        assert!(search_history(&r, v3, "two", true, None).unwrap().iter().any(|(id, _, _, _, removed)| *id == v2 && *removed == 1));
        let flat = r.tree_flat(Some(&v3)).unwrap();
        let hits = search_files(&r, &flat, "three", false, None);
        assert_eq!(hits, vec![("a.txt".to_string(), 4, "three".to_string())]);
        assert!(search_files(&r, &flat, "three", false, Some("src")).is_empty());
        assert!(blame(&r, v3, "missing.txt").is_err());
    }
}
