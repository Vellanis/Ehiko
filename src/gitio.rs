use crate::cli::{open_repo, Args};
use crate::repo::Repo;
use crate::store::objects::{build_tree, flatten, Flat, Version, MODE_EXEC, MODE_FILE};
use crate::store::Id;
use crate::util::{display_path, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn git_available() -> bool {
    Command::new("git").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn autocrlf(dir: &Path) -> String {
    Command::new("git").arg("-C").arg(dir).args(["config", "--get", "core.autocrlf"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default()
}

fn is_text(data: &[u8]) -> bool {
    !data[..data.len().min(8000)].contains(&0)
}

#[cfg(test)]
fn to_crlf(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 32);
    let mut prev = 0u8;
    for &b in data {
        if b == b'\n' && prev != b'\r' {
            out.push(b'\r');
        }
        out.push(b);
        prev = b;
    }
    out
}

fn to_lf(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'\r' && data.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn unquote(p: &str) -> String {
    if !(p.starts_with('"') && p.ends_with('"') && p.len() >= 2) {
        return p.to_string();
    }
    let inner = &p.as_bytes()[1..p.len() - 1];
    let mut out = Vec::new();
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == b'\\' && i + 1 < inner.len() {
            let c = inner[i + 1];
            if c.is_ascii_digit() && i + 3 < inner.len() {
                let o = std::str::from_utf8(&inner[i + 1..i + 4]).ok().and_then(|s| u8::from_str_radix(s, 8).ok());
                if let Some(b) = o {
                    out.push(b);
                    i += 4;
                    continue;
                }
            }
            out.push(match c {
                b'n' => b'\n',
                b't' => b'\t',
                b'"' => b'"',
                b'\\' => b'\\',
                b'a' => 7,
                b'b' => 8,
                b'f' => 12,
                b'r' => b'\r',
                b'v' => 11,
                other => other,
            });
            i += 2;
        } else {
            out.push(inner[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_line(rd: &mut impl BufRead) -> Result<Option<String>> {
    let mut buf = Vec::new();
    if rd.read_until(b'\n', &mut buf)? == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn read_data(rd: &mut impl BufRead, header: &str) -> Result<Vec<u8>> {
    let n: usize = header.strip_prefix("data ").and_then(|s| s.trim().parse().ok()).ok_or_else(|| err!("git stream: expected data, got '{header}'"))?;
    let mut buf = vec![0u8; n];
    rd.read_exact(&mut buf)?;
    Ok(buf)
}

pub struct Imported {
    pub commits: usize,
    pub branches: Vec<String>,
    pub current: Option<String>,
    pub normalized: usize,
    pub from_remotes: usize,
}

pub fn import(r: &mut Repo, git_dir: &Path) -> Result<Imported> {
    r.store.begin_batch();
    let out = import_inner(r, git_dir);
    r.store.finish_batch()?;
    out
}

fn import_inner(r: &mut Repo, git_dir: &Path) -> Result<Imported> {
    if !git_available() {
        bail!("git isn't installed (or not on PATH) — it's needed to read the repository");
    }
    let head = Command::new("git").arg("-C").arg(git_dir).args(["symbolic-ref", "--short", "-q", "HEAD"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let mut child = Command::new("git")
        .arg("-C")
        .arg(git_dir)
        .args(["-c", "core.quotepath=false", "fast-export", "--all", "--show-original-ids", "--signed-tags=strip", "--tag-of-filtered-object=drop"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| err!("couldn't run git: {e}"))?;
    let mut rd = BufReader::new(child.stdout.take().unwrap());
    let before = r.begin_op()?;
    let mut blobs: HashMap<String, Id> = HashMap::new();
    let mut exec_cache: HashMap<Id, Id> = HashMap::new();
    let mut commits: HashMap<String, (Id, Flat)> = HashMap::new();
    let mut refs: BTreeMap<String, Id> = BTreeMap::new();
    let mut remotes: BTreeMap<String, Id> = BTreeMap::new();
    let mut count = 0usize;
    let mut pending: Option<String> = None;
    loop {
        let line = match pending.take() {
            Some(l) => l,
            None => match read_line(&mut rd)? {
                Some(l) => l,
                None => break,
            },
        };
        if line == "blob" {
            let mut mark = String::new();
            loop {
                let l = read_line(&mut rd)?.ok_or_else(|| err!("git stream ended inside a blob"))?;
                if let Some(m) = l.strip_prefix("mark ") {
                    mark = m.to_string();
                } else if l.starts_with("original-oid ") {
                } else if l.starts_with("data ") {
                    let data = read_data(&mut rd, &l)?;
                    let id = r.store.put_file(&data, MODE_FILE)?;
                    blobs.insert(mark.clone(), id);
                    break;
                }
            }
        } else if let Some(refname) = line.strip_prefix("commit ") {
            let refname = refname.to_string();
            let mut mark = String::new();
            let mut oid = String::new();
            let mut message = Vec::new();
            let mut parents: Vec<String> = Vec::new();
            let mut ops: Vec<String> = Vec::new();
            loop {
                let Some(l) = read_line(&mut rd)? else { break };
                if let Some(m) = l.strip_prefix("mark ") {
                    mark = m.to_string();
                } else if let Some(o) = l.strip_prefix("original-oid ") {
                    oid = o.to_string();
                } else if l.starts_with("author ") || l.starts_with("committer ") || l.starts_with("encoding ") || l.starts_with("gpgsig ") {
                } else if l.starts_with("data ") {
                    message = read_data(&mut rd, &l)?;
                } else if let Some(p) = l.strip_prefix("from ") {
                    parents.insert(0, p.to_string());
                } else if let Some(p) = l.strip_prefix("merge ") {
                    parents.push(p.to_string());
                } else if l.starts_with("M ") || l.starts_with("D ") || l == "deleteall" {
                    ops.push(l);
                } else if l.is_empty() {
                    break;
                } else {
                    pending = Some(l);
                    break;
                }
            }
            let mut f = match parents.first().and_then(|p| commits.get(p)) {
                Some((_, pf)) => pf.clone(),
                None => Flat::new(),
            };
            for op in ops {
                if op == "deleteall" {
                    f.clear();
                } else if let Some(rest) = op.strip_prefix("D ") {
                    let p = unquote(rest);
                    f.remove(&p);
                    let prefix = format!("{p}/");
                    f.retain(|k, _| !k.starts_with(&prefix));
                } else if let Some(rest) = op.strip_prefix("M ") {
                    let mut it = rest.splitn(3, ' ');
                    let (Some(mode), Some(dref), Some(path)) = (it.next(), it.next(), it.next()) else { continue };
                    let path = unquote(path);
                    if mode == "160000" || mode == "040000" {
                        continue;
                    }
                    let Some(&base) = blobs.get(dref) else { continue };
                    let id = if mode == "100755" {
                        match exec_cache.get(&base) {
                            Some(x) => *x,
                            None => {
                                let (_, data) = r.store.read_file(&base)?;
                                let x = r.store.put_file(&data, MODE_EXEC)?;
                                exec_cache.insert(base, x);
                                x
                            }
                        }
                    } else {
                        base
                    };
                    f.insert(path, (if mode == "100755" { MODE_EXEC } else { MODE_FILE }, id));
                }
            }
            let tree = build_tree(&r.store, &f)?;
            let msg = String::from_utf8_lossy(&message).trim().to_string();
            let (title, desc) = match msg.split_once('\n') {
                Some((t, d)) => (t.trim().to_string(), d.trim().to_string()),
                None => (msg.clone(), String::new()),
            };
            let v = Version {
                change: Repo::new_change_id(),
                tree,
                parents: parents.iter().filter_map(|p| commits.get(p).map(|x| x.0)).collect(),
                predecessor: None,
                title: if title.is_empty() { "(no message)".into() } else { title },
                description: desc,
                note: if oid.is_empty() { "imported from git".into() } else { format!("imported from git {}", &oid[..oid.len().min(10)]) },
            };
            let id = r.write_version(&v)?;
            if let Some(b) = refname.strip_prefix("refs/heads/") {
                refs.insert(b.to_string(), id);
            } else if let Some(b) = refname.strip_prefix("refs/remotes/") {
                remotes.insert(b.to_string(), id);
            }
            commits.insert(mark, (id, f));
            count += 1;
        } else if let Some(refname) = line.strip_prefix("reset ") {
            let refname = refname.to_string();
            if let Some(l) = read_line(&mut rd)? {
                if let Some(p) = l.strip_prefix("from ") {
                    if let (Some(b), Some((id, _))) = (refname.strip_prefix("refs/heads/"), commits.get(p)) {
                        refs.insert(b.to_string(), *id);
                    } else if let (Some(b), Some((id, _))) = (refname.strip_prefix("refs/remotes/"), commits.get(p)) {
                        remotes.insert(b.to_string(), *id);
                    }
                } else {
                    pending = Some(l);
                }
            }
        } else if line.starts_with("tag ") {
            loop {
                let Some(l) = read_line(&mut rd)? else { break };
                if l.starts_with("data ") {
                    read_data(&mut rd, &l)?;
                    break;
                }
            }
        }
    }
    let status = child.wait()?;
    if !status.success() {
        let mut e = String::new();
        if let Some(mut s) = child.stderr.take() {
            let _ = s.read_to_string(&mut e);
        }
        bail!("git couldn't export the repository: {}", e.trim());
    }
    let local: BTreeMap<String, Id> = refs.iter().map(|(k, v)| (safe_branch(k), *v)).collect();
    refs = local;
    let mut from_remotes = 0;
    for (full, id) in &remotes {
        let Some((remote, name)) = full.split_once('/') else { continue };
        if name == "HEAD" {
            continue;
        }
        let name = safe_branch(name);
        if refs.get(&name) == Some(id) {
            continue;
        }
        let pick = if refs.contains_key(&name) { format!("{}-{name}", safe_branch(remote)) } else { name };
        if let std::collections::btree_map::Entry::Vacant(e) = refs.entry(pick) {
            e.insert(*id);
            from_remotes += 1;
        }
    }
    for (b, id) in &refs {
        r.state.branches.insert(b.clone(), *id);
    }
    let current = head.filter(|h| refs.contains_key(h)).or_else(|| refs.keys().next().cloned());
    if let Some(c) = &current {
        r.state.current = c.clone();
        r.state.head = refs.get(c).copied();
    }
    r.commit_op(&format!("import {count} git commits"), before)?;
    let mut normalized = 0;
    if let Some(h) = r.state.head {
        let flat = flatten(&r.store, &r.version(&h)?.tree)?;
        for (path, (_, fid)) in &flat {
            let p = r.root.join(path);
            let Ok(disk) = std::fs::read(&p) else { continue };
            let (_, blob) = r.store.read_file(fid)?;
            if disk != blob && is_text(&blob) && to_lf(&disk) == to_lf(&blob) {
                std::fs::write(&p, &blob)?;
                normalized += 1;
            }
        }
    }
    Ok(Imported { commits: count, branches: refs.keys().cloned().collect(), current, normalized, from_remotes })
}

fn safe_branch(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_whitespace() { '-' } else { c }).collect();
    if n.starts_with("server/") || n == "@" || n.is_empty() { format!("git-{n}") } else { n }
}

pub fn import_cmd(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let src = a.pos.first().map(std::path::PathBuf::from).unwrap_or_else(|| r.root.clone());
    if r.state.head.is_some() && !a.has("--force") {
        bail!("this project already has records — import into a fresh project (or add --force to add the git branches alongside)");
    }
    let wait = crate::util::spin("bringing in the Git history");
    let out = import(&mut r, &src)?;
    wait.done();
    print_import(&out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_convert_both_ways() {
        assert_eq!(to_crlf(b"a\nb\r\nc\n"), b"a\r\nb\r\nc\r\n");
        assert_eq!(to_lf(b"a\r\nb\nc\r\n"), b"a\nb\nc\n");
        assert_eq!(to_lf(&to_crlf(b"x\ny\n")), b"x\ny\n");
        assert!(is_text(b"hello\n") && !is_text(b"\x00\x01"));
    }
}

pub fn print_import(out: &Imported) {
    println!("imported {} git commit{} on {} branch{} ({})", out.commits, if out.commits == 1 { "" } else { "s" }, out.branches.len(), if out.branches.len() == 1 { "" } else { "es" }, out.branches.join(", "));
    if out.from_remotes > 0 {
        println!("{} of these branches came from remote branches, such as origin/NAME", out.from_remotes);
    }
    if let Some(c) = &out.current {
        println!("you're on {c}; git authors and dates were left out so nobody's history identifies them");
    }
    if out.normalized > 0 {
        println!("{} had Windows line endings from git's checkout; they now match the history (git still sees no change)", if out.normalized == 1 { "1 file".to_string() } else { format!("{} files", out.normalized) });
    }
}

fn quote_path(p: &str) -> String {
    if p.starts_with('"') || p.contains('\n') {
        format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
    } else {
        p.to_string()
    }
}

pub fn export(r: &Repo, dir: &Path) -> Result<usize> {
    if !git_available() {
        bail!("git isn't installed (or not on PATH)");
    }
    if dir.join(".git").exists() || dir.join("HEAD").exists() {
        bail!("{} already holds a git repository — pick an empty folder", display_path(dir));
    }
    let ok = Command::new("git").args(["init", "-q"]).arg(dir).status().map_err(|e| err!("couldn't run git: {e}"))?;
    if !ok.success() {
        bail!("git init failed");
    }
    let mut order: Vec<Id> = Vec::new();
    let mut seen: HashSet<Id> = HashSet::new();
    fn visit(r: &Repo, id: Id, seen: &mut HashSet<Id>, order: &mut Vec<Id>) -> Result<()> {
        let mut stack = vec![(id, false)];
        while let Some((x, done)) = stack.pop() {
            if done {
                order.push(x);
                continue;
            }
            if !seen.insert(x) {
                continue;
            }
            stack.push((x, true));
            for p in r.version(&x)?.parents.iter().rev() {
                if !seen.contains(p) {
                    stack.push((*p, false));
                }
            }
        }
        Ok(())
    }
    for id in r.state.branches.values() {
        visit(r, *id, &mut seen, &mut order)?;
    }
    let clean = matches!(autocrlf(dir).as_str(), "true" | "input");
    let mut child = Command::new("git").arg("-C").arg(dir).args(["fast-import", "--quiet", "--done"]).stdin(Stdio::piped()).spawn().map_err(|e| err!("couldn't run git: {e}"))?;
    let mut w = std::io::BufWriter::new(child.stdin.take().unwrap());
    let mut marks: HashMap<Id, usize> = HashMap::new();
    let mut blob_marks: HashMap<Id, usize> = HashMap::new();
    let mut next = 1usize;
    for (i, id) in order.iter().enumerate() {
        let v = r.version(id)?;
        let flat = flatten(&r.store, &v.tree)?;
        for (_, fid) in flat.values() {
            if blob_marks.contains_key(fid) {
                continue;
            }
            let (_, data) = r.store.read_file(fid)?;
            let data = if clean && is_text(&data) { to_lf(&data) } else { data };
            write!(w, "blob\nmark :{next}\ndata {}\n", data.len())?;
            w.write_all(&data)?;
            w.write_all(b"\n")?;
            blob_marks.insert(*fid, next);
            next += 1;
        }
        let mut msg = v.title.clone();
        if !v.description.is_empty() {
            msg.push_str("\n\n");
            msg.push_str(&v.description);
        }
        msg.push('\n');
        let when = 1_000_000_000u64 + i as u64;
        write!(w, "commit refs/ehiko/export\nmark :{next}\nauthor anonymous <anonymous@ehiko> {when} +0000\ncommitter anonymous <anonymous@ehiko> {when} +0000\ndata {}\n{msg}", msg.len())?;
        match v.parents.first().and_then(|p| marks.get(p)) {
            Some(m) => writeln!(w, "from :{m}")?,
            None => {
                if i > 0 {
                    writeln!(w, "from 0000000000000000000000000000000000000000")?;
                }
            }
        }
        for p in v.parents.iter().skip(1) {
            if let Some(m) = marks.get(p) {
                writeln!(w, "merge :{m}")?;
            }
        }
        writeln!(w, "deleteall")?;
        for (path, (mode, fid)) in &flat {
            writeln!(w, "M {} :{} {}", if *mode == MODE_EXEC { "100755" } else { "100644" }, blob_marks[fid], quote_path(path))?;
        }
        writeln!(w)?;
        marks.insert(*id, next);
        next += 1;
    }
    for (b, id) in &r.state.branches {
        if let Some(m) = marks.get(id) {
            write!(w, "reset refs/heads/{b}\nfrom :{m}\n\n")?;
        }
    }
    write!(w, "reset refs/ehiko/export\nfrom 0000000000000000000000000000000000000000\n\ndone\n")?;
    w.flush()?;
    drop(w);
    if !child.wait()?.success() {
        bail!("git fast-import failed");
    }
    let cur = format!("refs/heads/{}", r.state.current);
    let _ = Command::new("git").arg("-C").arg(dir).args(["symbolic-ref", "HEAD", &cur]).status();
    let _ = Command::new("git").arg("-C").arg(dir).args(["reset", "-q", "--hard"]).status();
    Ok(order.len())
}

pub fn export_cmd(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let dir = std::path::PathBuf::from(a.arg(0, "folder for the git copy")?);
    let wait = crate::util::spin("writing the Git copy");
    let n = export(&r, &dir)?;
    wait.done();
    println!("wrote {n} record{} to a git repository in {}", if n == 1 { "" } else { "s" }, display_path(&dir));
    println!("authors show as 'anonymous' and dates are placeholders, so the copy doesn't reveal who did what or when");
    println!("note: anyone who can read that copy can read all the code");
    Ok(())
}
