use crate::diff::{has_conflict_markers, is_binary, merge3, unified};
use crate::repo::{cshort, vshort, MoveState, Repo};
use crate::store::{Flat, Id, Version};
use crate::util::Result;
use crate::{bail, err};
use std::collections::BTreeSet;

pub struct TreeMerge {
    pub flat: Flat,
    pub conflicts: Vec<String>,
}

pub fn merge_flats(r: &Repo, base: &Flat, ours: &Flat, theirs: &Flat, ol: &str, tl: &str) -> Result<TreeMerge> {
    let mut paths: BTreeSet<&String> = BTreeSet::new();
    paths.extend(base.keys());
    paths.extend(ours.keys());
    paths.extend(theirs.keys());
    let mut flat = Flat::new();
    let mut conflicts = Vec::new();
    for p in paths {
        let (b, o, t) = (base.get(p), ours.get(p), theirs.get(p));
        let pick = if o == t {
            o.copied()
        } else if o == b {
            t.copied()
        } else if t == b {
            o.copied()
        } else {
            match (o, t) {
                (Some(oe), Some(te)) => {
                    let bd = match b {
                        Some(be) => r.store.read_file(&be.1)?.1,
                        None => Vec::new(),
                    };
                    let od = r.store.read_file(&oe.1)?.1;
                    let td = r.store.read_file(&te.1)?.1;
                    if is_binary(&bd) || is_binary(&od) || is_binary(&td) {
                        conflicts.push(format!("{p} (binary — kept {ol}'s version)"));
                        Some(*oe)
                    } else {
                        let m = merge3(
                            std::str::from_utf8(&bd).unwrap(),
                            std::str::from_utf8(&od).unwrap(),
                            std::str::from_utf8(&td).unwrap(),
                            ol,
                            tl,
                        );
                        if m.conflicts > 0 {
                            conflicts.push(format!("{p} ({} conflicting region{})", m.conflicts, if m.conflicts == 1 { "" } else { "s" }));
                        }
                        let mode = if oe.0 == te.0 || b.map(|be| be.0) != Some(oe.0) { oe.0 } else { te.0 };
                        Some((mode, r.store.put_file(m.text.as_bytes(), mode)?))
                    }
                }
                (Some(oe), None) => {
                    conflicts.push(format!("{p} (removed by {tl}, changed by {ol} — kept the changed file)"));
                    Some(*oe)
                }
                (None, Some(te)) => {
                    conflicts.push(format!("{p} (removed by {ol}, changed by {tl} — kept the changed file)"));
                    Some(*te)
                }
                (None, None) => None,
            }
        };
        if let Some(e) = pick {
            flat.insert(p.clone(), e);
        }
    }
    Ok(TreeMerge { flat, conflicts })
}

fn files_with_markers(r: &Repo, flat: &Flat, against: &Flat) -> Result<Vec<String>> {
    let mut v = Vec::new();
    for (p, e) in flat {
        if against.get(p) == Some(e) {
            continue;
        }
        let (_, d) = r.store.read_file(&e.1)?;
        if !is_binary(&d) && has_conflict_markers(std::str::from_utf8(&d).unwrap()) {
            v.push(p.clone());
        }
    }
    Ok(v)
}

pub fn record(r: &mut Repo, title: &str, description: &str, amend: bool, force: bool) -> Result<Id> {
    if r.state.moving.is_some() {
        bail!("a move is in progress — resolve the files, then `ehiko move --continue`");
    }
    if title.trim().is_empty() {
        bail!("give the record a title: ehiko record -m \"what changed\"");
    }
    let before = r.begin_op()?;
    let (tree, flat) = r.snapshot()?;
    let head_flat = r.head_flat()?;
    if !force {
        let marked = files_with_markers(r, &flat, &head_flat)?;
        if !marked.is_empty() {
            bail!("conflict markers are still in: {} (fix them, or use --force)", marked.join(", "));
        }
    }
    let v = if amend {
        let h = r.state.head.ok_or_else(|| err!("nothing to amend"))?;
        let old = r.version(&h)?;
        Version { change: old.change, tree, parents: old.parents, predecessor: Some(h), title: title.into(), description: description.into(), note: old.note }
    } else {
        if r.state.merging.is_none() && flat == head_flat && r.state.head.is_some() {
            bail!("nothing to record — no changes since the last record");
        }
        let mut parents: Vec<Id> = r.state.head.into_iter().collect();
        if let Some((other, _)) = &r.state.merging {
            parents.push(*other);
        }
        Version { change: Repo::new_change_id(), tree, parents, predecessor: None, title: title.into(), description: description.into(), note: String::new() }
    };
    let id = r.write_version(&v)?;
    r.set_head(id);
    r.state.merging = None;
    r.commit_op(&format!("record: {title}"), before)?;
    Ok(id)
}

pub fn branch_create(r: &mut Repo, name: &str) -> Result<()> {
    if name.is_empty() || name.contains(char::is_whitespace) || name.starts_with("server/") || name == "@" {
        bail!("invalid branch name");
    }
    if r.state.branches.contains_key(name) {
        bail!("branch '{name}' already exists");
    }
    let h = r.state.head.ok_or_else(|| err!("record something before branching"))?;
    let before = r.begin_op()?;
    r.state.branches.insert(name.into(), h);
    r.commit_op(&format!("branch {name}"), before)
}

pub fn branch_delete(r: &mut Repo, name: &str) -> Result<()> {
    if name == r.state.current {
        bail!("can't delete the branch you're on");
    }
    let before = r.begin_op()?;
    r.state.branches.remove(name).ok_or_else(|| err!("no branch '{name}'"))?;
    r.commit_op(&format!("delete branch {name}"), before)
}

pub fn switch(r: &mut Repo, name: &str) -> Result<()> {
    let target = *r.state.branches.get(name).ok_or_else(|| err!("no branch '{name}' — create it with `ehiko branch {name}`"))?;
    if r.state.merging.is_some() || r.state.moving.is_some() {
        bail!("finish or abort the combine/move first");
    }
    r.require_clean()?;
    let before = r.begin_op()?;
    let from = r.head_flat()?;
    let to = r.tree_flat(Some(&target))?;
    r.materialize(&from, &to)?;
    r.state.current = name.into();
    r.state.head = Some(target);
    r.commit_op(&format!("switch to {name}"), before)
}

pub enum CombineOutcome {
    AlreadyContains,
    FastForward(Id),
    Combined(Id),
    Conflicts(Vec<String>),
}

pub fn combine(r: &mut Repo, reference: &str) -> Result<CombineOutcome> {
    if r.state.merging.is_some() || r.state.moving.is_some() {
        bail!("a combine or move is already in progress");
    }
    r.require_clean()?;
    let other = r.resolve(reference)?;
    let head = r.state.head.ok_or_else(|| err!("record something first"))?;
    if r.is_ancestor(&other, &head)? {
        return Ok(CombineOutcome::AlreadyContains);
    }
    let before = r.begin_op()?;
    let from = r.head_flat()?;
    if r.is_ancestor(&head, &other)? {
        let to = r.tree_flat(Some(&other))?;
        r.materialize(&from, &to)?;
        r.set_head(other);
        r.commit_op(&format!("combine {reference} (fast-forward)"), before)?;
        return Ok(CombineOutcome::FastForward(other));
    }
    let base = r.merge_base(&head, &other)?;
    let bf = r.tree_flat(base.as_ref())?;
    let tf = r.tree_flat(Some(&other))?;
    let cur = r.state.current.clone();
    let m = merge_flats(r, &bf, &from, &tf, &cur, reference)?;
    r.materialize(&from, &m.flat)?;
    if m.conflicts.is_empty() {
        let (tree, _) = r.snapshot()?;
        let v = Version {
            change: Repo::new_change_id(),
            tree,
            parents: vec![head, other],
            predecessor: None,
            title: format!("Combine {reference} into {cur}"),
            description: String::new(),
            note: String::new(),
        };
        let id = r.write_version(&v)?;
        r.set_head(id);
        r.commit_op(&format!("combine {reference}"), before)?;
        Ok(CombineOutcome::Combined(id))
    } else {
        r.state.merging = Some((other, reference.into()));
        r.commit_op(&format!("combine {reference} (conflicts)"), before)?;
        Ok(CombineOutcome::Conflicts(m.conflicts))
    }
}

pub fn combine_abort(r: &mut Repo) -> Result<()> {
    if r.state.merging.is_none() {
        bail!("no combine in progress");
    }
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let h = r.head_flat()?;
    r.materialize(&wc, &h)?;
    r.state.merging = None;
    r.commit_op("combine --abort", before)
}

pub enum MoveOutcome {
    Nothing,
    Moved(Id, usize),
    Conflicts(String, Vec<String>),
}

fn chain_since(r: &Repo, head: &Id, base: &Id) -> Result<Vec<Id>> {
    let mut chain = Vec::new();
    let mut x = *head;
    while x != *base {
        let v = r.version(&x)?;
        if v.parents.len() != 1 {
            bail!("{} is a combine (or root); `move` replays straight lines only — use `combine` instead", vshort(&x));
        }
        chain.push(x);
        x = v.parents[0];
    }
    chain.reverse();
    Ok(chain)
}

fn replay(r: &mut Repo, mut new_base: Id, mut remaining: Vec<Id>, orig_head: Id, branch: &str) -> Result<MoveOutcome> {
    let mut count = 0;
    while !remaining.is_empty() {
        let old = remaining.remove(0);
        let v = r.version(&old)?;
        let pf = r.tree_flat(Some(&v.parents[0]))?;
        let nf = r.tree_flat(Some(&new_base))?;
        let vf = r.tree_flat(Some(&old))?;
        let m = merge_flats(r, &pf, &nf, &vf, "new base", &format!("{} {}", cshort(&v.change), v.title))?;
        if !m.conflicts.is_empty() {
            let (_, wc) = r.snapshot()?;
            r.materialize(&wc, &m.flat)?;
            r.state.head = Some(new_base);
            r.state.moving = Some(MoveState { branch: branch.into(), orig_head, remaining, base: new_base, current_old: Some(old) });
            return Ok(MoveOutcome::Conflicts(v.title, m.conflicts));
        }
        let tree = crate::store::objects::build_tree(&r.store, &m.flat)?;
        let nv = Version { change: v.change, tree, parents: vec![new_base], predecessor: Some(old), title: v.title, description: v.description, note: v.note };
        new_base = r.write_version(&nv)?;
        count += 1;
    }
    let (_, wc) = r.snapshot()?;
    let to = r.tree_flat(Some(&new_base))?;
    r.materialize(&wc, &to)?;
    r.state.current = branch.into();
    r.set_head(new_base);
    r.state.moving = None;
    Ok(MoveOutcome::Moved(new_base, count))
}

pub fn move_onto(r: &mut Repo, onto: &str) -> Result<MoveOutcome> {
    if r.state.merging.is_some() || r.state.moving.is_some() {
        bail!("a combine or move is already in progress");
    }
    r.require_clean()?;
    let target = r.resolve(onto)?;
    let head = r.state.head.ok_or_else(|| err!("record something first"))?;
    if r.is_ancestor(&target, &head)? {
        return Ok(MoveOutcome::Nothing);
    }
    let base = r.merge_base(&head, &target)?.ok_or_else(|| err!("no shared history with '{onto}'"))?;
    let chain = chain_since(r, &head, &base)?;
    let before = r.begin_op()?;
    let branch = r.state.current.clone();
    let out = replay(r, target, chain, head, &branch)?;
    r.commit_op(&format!("move onto {onto}"), before)?;
    Ok(out)
}

pub fn move_continue(r: &mut Repo) -> Result<MoveOutcome> {
    let m = r.state.moving.clone().ok_or_else(|| err!("no move in progress"))?;
    let before = r.begin_op()?;
    let (tree, flat) = r.snapshot()?;
    let base_flat = r.tree_flat(Some(&m.base))?;
    let marked = files_with_markers(r, &flat, &base_flat)?;
    if !marked.is_empty() {
        bail!("conflict markers are still in: {}", marked.join(", "));
    }
    let old = m.current_old.unwrap();
    let v = r.version(&old)?;
    let nv = Version { change: v.change, tree, parents: vec![m.base], predecessor: Some(old), title: v.title, description: v.description, note: v.note };
    let nb = r.write_version(&nv)?;
    r.state.moving = None;
    let out = replay(r, nb, m.remaining, m.orig_head, &m.branch)?;
    r.commit_op("move --continue", before)?;
    Ok(out)
}

pub fn move_abort(r: &mut Repo) -> Result<()> {
    let m = r.state.moving.clone().ok_or_else(|| err!("no move in progress"))?;
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let to = r.tree_flat(Some(&m.orig_head))?;
    r.materialize(&wc, &to)?;
    r.state.current = m.branch.clone();
    r.set_head(m.orig_head);
    r.state.moving = None;
    r.commit_op("move --abort", before)
}

fn apply_delta(r: &mut Repo, base: &Flat, theirs: &Flat, label: &str, title: String, note: String, opname: &str) -> Result<std::result::Result<Id, Vec<String>>> {
    r.require_clean()?;
    let before = r.begin_op()?;
    let ours = r.head_flat()?;
    let cur = r.state.current.clone();
    let m = merge_flats(r, base, &ours, theirs, &cur, label)?;
    r.materialize(&ours, &m.flat)?;
    if !m.conflicts.is_empty() {
        r.commit_op(&format!("{opname} (conflicts)"), before)?;
        return Ok(Err(m.conflicts));
    }
    if m.flat == ours {
        r.commit_op(opname, before)?;
        bail!("that wouldn't change any of your files, so there's nothing to do");
    }
    let tree = crate::store::objects::build_tree(&r.store, &m.flat)?;
    let v = Version { change: Repo::new_change_id(), tree, parents: r.state.head.into_iter().collect(), predecessor: None, title, description: String::new(), note };
    let id = r.write_version(&v)?;
    r.set_head(id);
    r.commit_op(opname, before)?;
    Ok(Ok(id))
}

pub fn copy_change(r: &mut Repo, reference: &str) -> Result<std::result::Result<Id, Vec<String>>> {
    let src = r.resolve(reference)?;
    let v = r.version(&src)?;
    let base = r.tree_flat(v.parents.first())?;
    let theirs = r.tree_flat(Some(&src))?;
    apply_delta(r, &base, &theirs, reference, v.title.clone(), format!("copied from change {}", cshort(&v.change)), &format!("copy-change {reference}"))
}

pub fn reverse(r: &mut Repo, reference: &str) -> Result<std::result::Result<Id, Vec<String>>> {
    let src = r.resolve(reference)?;
    let v = r.version(&src)?;
    let base = r.tree_flat(Some(&src))?;
    let theirs = r.tree_flat(v.parents.first())?;
    apply_delta(r, &base, &theirs, reference, format!("Reverse: {}", v.title), format!("reverses {}", vshort(&src)), &format!("reverse {reference}"))
}

pub fn restore(r: &mut Repo, version: &str, paths: &[String]) -> Result<usize> {
    let id = r.resolve(version)?;
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let old = r.tree_flat(Some(&id))?;
    let hit = |p: &str| paths.is_empty() || paths.iter().any(|q| p == q || p.starts_with(&format!("{}/", q.trim_end_matches('/'))));
    let mut target: Flat = wc.iter().filter(|(p, _)| !hit(p)).map(|(p, e)| (p.clone(), *e)).collect();
    for (p, e) in &old {
        if hit(p) {
            target.insert(p.clone(), *e);
        }
    }
    if !paths.is_empty() && !old.keys().any(|p| hit(p)) && !wc.keys().any(|p| hit(p)) {
        bail!("{} isn't in that version or in your files", paths.join(", "));
    }
    let n = wc.iter().filter(|(p, e)| target.get(*p) != Some(e)).count() + target.keys().filter(|p| !wc.contains_key(*p)).count();
    r.materialize(&wc, &target)?;
    r.commit_op(&format!("restore files from {}", &crate::util::hex(&id)[..12]), before)?;
    Ok(n)
}

pub fn discard(r: &mut Repo, paths: &[String]) -> Result<usize> {
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let head = r.head_flat()?;
    let target = if paths.is_empty() {
        head.clone()
    } else {
        let hit = |p: &str| paths.iter().any(|q| p == q || p.starts_with(&format!("{}/", q.trim_end_matches('/'))));
        let mut t: Flat = wc.iter().filter(|(p, _)| !hit(p)).map(|(p, e)| (p.clone(), *e)).collect();
        for (p, e) in &head {
            if hit(p) {
                t.insert(p.clone(), *e);
            }
        }
        t
    };
    let n = wc.iter().filter(|(p, e)| target.get(*p) != Some(e)).count() + target.keys().filter(|p| !wc.contains_key(*p)).count();
    r.materialize(&wc, &target)?;
    if paths.is_empty() {
        r.state.merging = None;
    }
    r.commit_op("discard", before)?;
    Ok(n)
}

pub struct Changes {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

pub fn flat_changes(a: &Flat, b: &Flat) -> Changes {
    let mut c = Changes { added: vec![], changed: vec![], removed: vec![] };
    for (p, e) in b {
        match a.get(p) {
            None => c.added.push(p.clone()),
            Some(x) if x != e => c.changed.push(p.clone()),
            _ => {}
        }
    }
    for p in a.keys() {
        if !b.contains_key(p) {
            c.removed.push(p.clone());
        }
    }
    c
}

pub fn changes(r: &Repo) -> Result<Changes> {
    let (_, wc) = r.snapshot()?;
    Ok(flat_changes(&r.head_flat()?, &wc))
}

pub fn compare(r: &Repo, a: Option<&str>, b: Option<&str>) -> Result<String> {
    let (af, an) = match a {
        Some(x) => (r.tree_flat(Some(&r.resolve(x)?))?, x.to_string()),
        None => (r.head_flat()?, "@".to_string()),
    };
    let (bf, bn) = match b {
        Some(x) => (r.tree_flat(Some(&r.resolve(x)?))?, x.to_string()),
        None => (r.snapshot()?.1, "working copy".to_string()),
    };
    let mut out = String::new();
    let mut paths: BTreeSet<&String> = af.keys().collect();
    paths.extend(bf.keys());
    for p in paths {
        let (x, y) = (af.get(p), bf.get(p));
        if x == y {
            continue;
        }
        let xd = match x {
            Some(e) => r.store.read_file(&e.1)?.1,
            None => vec![],
        };
        let yd = match y {
            Some(e) => r.store.read_file(&e.1)?.1,
            None => vec![],
        };
        if is_binary(&xd) || is_binary(&yd) {
            out.push_str(&format!("binary file {p} differs\n"));
            continue;
        }
        let on = if x.is_some() { format!("{an}:{p}") } else { "(new file)".into() };
        let nn = if y.is_some() { format!("{bn}:{p}") } else { "(removed)".into() };
        out.push_str(&unified(&on, &nn, std::str::from_utf8(&xd).unwrap(), std::str::from_utf8(&yd).unwrap()));
    }
    Ok(out)
}

pub fn history(r: &Repo, start: Option<Id>, limit: usize) -> Result<Vec<(Id, Version)>> {
    let mut out = Vec::new();
    let mut x = start.or(r.state.head);
    while let Some(id) = x {
        if out.len() >= limit {
            break;
        }
        let v = r.version(&id)?;
        x = v.parents.first().copied();
        out.push((id, v));
    }
    Ok(out)
}
