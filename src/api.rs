use crate::assist::json_escape as q;
use crate::cli::{open_repo, Args};
use crate::client;
use crate::repo::{cshort, vshort, Repo};
use crate::store::Id;
use crate::util::{hex, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use crate::{bail, err};

fn arr(items: Vec<String>) -> String {
    format!("[{}]", items.join(","))
}

pub fn state(r: &mut Repo, contact_host: bool) -> Result<String> {
    let c = crate::ops::changes(r)?;
    let mut changes = Vec::new();
    for (kind, list) in [("added", &c.added), ("changed", &c.changed), ("removed", &c.removed)] {
        for p in list {
            changes.push(format!("{{\"path\":{},\"kind\":\"{kind}\"}}", q(p)));
        }
    }
    let mut conflicts = Vec::new();
    for p in c.changed.iter().chain(c.added.iter()) {
        if let Ok(t) = std::fs::read_to_string(r.root.join(p)) {
            if crate::diff::has_conflict_markers(&t) {
                conflicts.push(q(p));
            }
        }
    }
    let ideas: Vec<String> = r.state.branches.keys().map(|b| format!("{{\"name\":{},\"current\":{}}}", q(b), *b == r.state.current)).collect();
    let mut history = Vec::new();
    for (id, v) in crate::ops::history(r, None, 30)? {
        history.push(format!("{{\"id\":{},\"change\":{},\"title\":{},\"combine\":{}}}", q(&vshort(&id)), q(&cshort(&v.change)), q(&v.title), v.parents.len() > 1));
    }
    let team = match client::load_remote(r)? {
        None => "null".to_string(),
        Some(rem) => {
            let online = !contact_host || client::fetch(r, &rem).is_ok();
            if contact_host && !online {
                let _ = client::maybe_failover(r, &rem);
            }
            let v = client::replay(r)?;
            let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).unwrap_or_default();
            let decider = !me.is_empty() && v.org.in_group(&me, &v.org.gov_group());
            let mut proposals = Vec::new();
            for (i, p) in v.pending.iter().enumerate() {
                let ver = r.version(&p.version)?;
                let ev = v.evaluate(r, p)?;
                let needs: Vec<String> = ev.requirements.approvals.iter().map(|(g, n)| format!("{{\"group\":{},\"need\":{n},\"has\":{}}}", q(g), ev.counts.get(g).unwrap_or(&0))).collect();
                let likes = v.likes.get(&p.version).map(|s| s.len()).unwrap_or(0);
                let checks = checks_json(&v, &p.version);
                proposals.push(format!("{{\"n\":{},\"version\":{},\"full\":{},\"change\":{},\"title\":{},\"needs\":{},\"likes\":{likes},\"stale\":{},\"blocked\":{},\"checks\":{checks}}}", i + 1, q(&vshort(&p.version)), q(&hex(&p.version)), q(&cshort(&ver.change)), q(&ver.title), arr(needs), ev.stale, !ev.missing_write.is_empty()));
            }
            let comments: Vec<String> = v.comments.iter().map(|cm| format!("{{\"thread\":{},\"who\":{},\"text\":{}}}", q(&cshort(&cm.thread)), q(&v.pseudonym(&cm.thread, &cm.pseudonym)), q(&cm.text))).collect();
            let votes: Vec<String> = crate::easy::pending_votes(&v.org).iter().enumerate().map(|(i, (_, op, n))| format!("{{\"n\":{},\"what\":{},\"have\":{n},\"need\":{}}}", i + 1, q(&op.describe()), v.org.admin_threshold)).collect();
            let waiting: Vec<String> = v.org.pending.keys().map(|s| q(s)).collect();
            let members: Vec<String> = v
                .org
                .members
                .iter()
                .map(|(a, m)| {
                    let mut g: Vec<String> = vec!["everyone".into()];
                    g.extend(m.groups.iter().cloned());
                    format!("{{\"name\":{},\"groups\":{}}}", q(a), q(&g.join(", ")))
                })
                .collect();
            let shared = match (r.state.head, v.main) {
                (Some(h), Some(m)) if r.state.current == "main" => h == m || r.is_ancestor(&h, &m).unwrap_or(false),
                (Some(h), _) if r.state.current != "main" => v.branches.get(&r.state.current) == Some(&h),
                (None, _) => true,
                _ => false,
            };
            format!(
                "{{\"host\":{},\"online\":{online},\"main\":{},\"main_full\":{},\"me\":{},\"decider\":{decider},\"shared\":{shared},\"proposals\":{},\"comments\":{},\"votes\":{},\"waiting\":{},\"members\":{},\"issues\":{}}}",
                q(&crate::net::describe(&rem.server)),
                v.main.map(|m| q(&vshort(&m))).unwrap_or_else(|| "null".into()),
                v.main.map(|m| q(&hex(&m))).unwrap_or_else(|| "null".into()),
                q(&me),
                arr(proposals),
                arr(comments),
                arr(votes),
                arr(waiting),
                arr(members),
                issues_json(&v)
            )
        }
    };
    let mut reminders = Vec::new();
    if crate::guide::recovery_reminder_needed() {
        reminders.push(q("recovery"));
    }
    Ok(format!(
        "{{\"project\":{},\"root\":{},\"branch\":{},\"head\":{},\"merging\":{},\"changes\":{},\"conflicts\":{},\"ideas\":{},\"history\":{},\"team\":{team},\"reminders\":{},\"version\":{}}}",
        q(&r.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        q(&crate::util::display_path(&r.root)),
        q(&r.state.current),
        r.state.head.map(|h| q(&vshort(&h))).unwrap_or_else(|| "null".into()),
        r.state.merging.is_some(),
        arr(changes),
        arr(conflicts),
        arr(ideas),
        arr(history),
        arr(reminders),
        q(crate::upgrade::VERSION)
    ))
}

pub fn file_diff(r: &Repo, path: &str) -> Result<String> {
    let all = crate::ops::compare(r, None, None)?;
    let lines: Vec<&str> = all.split_inclusive('\n').collect();
    let mut chunks: Vec<String> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let starts = (l.starts_with("--- ") && lines.get(i + 1).is_some_and(|n| n.starts_with("+++ "))) || l.starts_with("binary file ");
        if starts {
            chunks.push(String::new());
        }
        if let Some(c) = chunks.last_mut() {
            c.push_str(l);
        }
    }
    let tail = format!(":{path}");
    Ok(chunks
        .into_iter()
        .filter(|c| {
            let mut ls = c.lines();
            let a = ls.next().unwrap_or("");
            let b = ls.next().unwrap_or("");
            a.ends_with(&tail) || b.ends_with(&tail) || a == format!("binary file {path} differs")
        })
        .collect())
}

pub fn show_file(r: &Repo, reference: &str, path: &str) -> Result<Vec<u8>> {
    let id = r.resolve(reference)?;
    let flat = r.tree_flat(Some(&id))?;
    let (_, fid) = flat.get(path).ok_or_else(|| err!("{path} isn't in {reference}"))?;
    Ok(r.store.read_file(fid)?.1)
}

fn labels(r: &Repo) -> HashMap<Id, Vec<String>> {
    let mut m: HashMap<Id, Vec<String>> = HashMap::new();
    for (b, id) in &r.state.branches {
        m.entry(*id).or_default().push(b.clone());
    }
    if let Ok(extra) = crate::netcli::history_labels(r) {
        for (id, l) in extra {
            m.entry(id).or_default().push(l);
        }
    }
    m
}

pub fn history(r: &Repo, limit: usize) -> Result<String> {
    let mut heads: Vec<Id> = Vec::new();
    if let Some(h) = r.state.head {
        heads.push(h);
    }
    for id in r.state.branches.values() {
        if !heads.contains(id) {
            heads.push(*id);
        }
    }
    let lab = labels(r);
    for id in lab.keys() {
        if !heads.contains(id) && r.state.versions.contains(id) {
            heads.push(*id);
        }
    }
    let mut order: Vec<Id> = Vec::new();
    let mut seen: HashSet<Id> = HashSet::new();
    let mut stack: Vec<(Id, bool)> = heads.iter().rev().map(|h| (*h, false)).collect();
    let mut cache: BTreeMap<Id, crate::store::Version> = BTreeMap::new();
    while let Some((id, done)) = stack.pop() {
        if done {
            order.push(id);
            continue;
        }
        if !seen.insert(id) {
            continue;
        }
        let Ok(v) = r.version(&id) else { continue };
        stack.push((id, true));
        for p in v.parents.iter().rev() {
            if !seen.contains(p) {
                stack.push((*p, false));
            }
        }
        cache.insert(id, v);
        if seen.len() > limit * 4 {
            break;
        }
    }
    order.reverse();
    let mut out = Vec::new();
    for id in order.into_iter().take(limit) {
        let Some(v) = cache.get(&id) else { continue };
        let parents: Vec<String> = v.parents.iter().map(|p| q(&hex(p))).collect();
        let l: Vec<String> = lab.get(&id).map(|x| x.iter().map(|s| q(s)).collect()).unwrap_or_default();
        out.push(format!(
            "{{\"id\":{},\"short\":{},\"change\":{},\"title\":{},\"description\":{},\"parents\":{},\"labels\":{},\"head\":{}}}",
            q(&hex(&id)),
            q(&vshort(&id)),
            q(&cshort(&v.change)),
            q(&v.title),
            q(&v.description),
            arr(parents),
            arr(l),
            r.state.head == Some(id)
        ));
    }
    Ok(arr(out))
}

pub fn changes_between(r: &Repo, a: Option<&str>, b: &str) -> Result<String> {
    let af = match a {
        Some(x) => r.tree_flat(Some(&r.resolve(x)?))?,
        None => Default::default(),
    };
    let bf = if b == "working" { r.snapshot()?.1 } else { r.tree_flat(Some(&r.resolve(b)?))? };
    let c = crate::ops::flat_changes(&af, &bf);
    let mut out = Vec::new();
    for (kind, list) in [("added", &c.added), ("changed", &c.changed), ("removed", &c.removed)] {
        for p in list {
            out.push(format!("{{\"path\":{},\"kind\":\"{kind}\"}}", q(p)));
        }
    }
    Ok(arr(out))
}

pub fn file_history(r: &Repo, path: &str, limit: usize) -> Result<String> {
    let mut out = Vec::new();
    let mut x = r.state.head;
    let mut steps = 0;
    while let Some(id) = x {
        steps += 1;
        if out.len() >= limit || steps > 5000 {
            break;
        }
        let v = r.version(&id)?;
        let mine = r.tree_flat(Some(&id))?.get(path).map(|e| e.1);
        let parent = match v.parents.first() {
            Some(p) => r.tree_flat(Some(p))?.get(path).map(|e| e.1),
            None => None,
        };
        if mine != parent {
            let kind = match (parent.is_some(), mine.is_some()) {
                (false, true) => "added",
                (true, false) => "removed",
                _ => "changed",
            };
            out.push(format!(
                "{{\"id\":{},\"short\":{},\"title\":{},\"parent\":{},\"kind\":\"{kind}\"}}",
                q(&hex(&id)),
                q(&vshort(&id)),
                q(&v.title),
                v.parents.first().map(|p| q(&hex(p))).unwrap_or_else(|| "null".into())
            ));
        }
        x = v.parents.first().copied();
    }
    Ok(arr(out))
}

fn strs(v: &[String]) -> String {
    arr(v.iter().map(|x| q(x)).collect())
}

pub fn team(r: &mut Repo) -> Result<String> {
    let rem = client::require_remote(r)?;
    let online = client::fetch(r, &rem).is_ok();
    let v = client::replay(r)?;
    let org = &v.org;
    let gov = org.gov_group();
    let me = org.account_of(&r.id.public()).map(|s| s.to_string()).unwrap_or_default();
    let weights = org.weights();
    let auditors: Vec<String> = org.audit_round().map(|x| x.accounts.clone()).unwrap_or_default();
    let mut added: BTreeMap<String, u64> = BTreeMap::new();
    for (h, op) in &org.applied_ops {
        if let crate::chain::GovOp::AddMember { account, .. } = op {
            added.entry(account.clone()).or_insert(*h);
        }
    }
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    groups.insert("everyone".into(), org.members.keys().cloned().collect());
    for (acc, m) in &org.members {
        for g in &m.groups {
            groups.entry(g.clone()).or_default().push(acc.clone());
        }
    }
    let pol = client::policy_at(r, v.main.as_ref())?.unwrap_or_default();
    let rules: Vec<String> = pol.rules.iter().map(|x| format!("{{\"pattern\":{},\"write\":{},\"approve\":{},\"approvals\":{}}}", q(&x.pattern), q(&x.write), q(&x.approve), x.approvals)).collect();
    for x in &pol.rules {
        groups.entry(x.write.clone()).or_default();
        groups.entry(x.approve.clone()).or_default();
    }
    groups.entry(gov.clone()).or_default();
    let group_json: Vec<String> = groups
        .iter()
        .map(|(g, ms)| {
            let approves: Vec<String> = pol.rules.iter().filter(|x| x.approve == *g && x.approvals > 0).map(|x| format!("{} ({})", x.pattern, x.approvals)).collect();
            let writes: Vec<String> = pol.rules.iter().filter(|x| x.write == *g).map(|x| x.pattern.clone()).collect();
            format!("{{\"name\":{},\"members\":{},\"approves\":{},\"writes\":{},\"decides\":{}}}", q(g), strs(ms), strs(&approves), strs(&writes), *g == gov)
        })
        .collect();
    let members: Vec<String> = org
        .members
        .iter()
        .map(|(acc, m)| {
            let mut g: Vec<String> = vec!["everyone".into()];
            g.extend(m.groups.iter().cloned());
            format!(
                "{{\"name\":{},\"groups\":{},\"decides\":{},\"auditor\":{},\"votes\":{},\"validator\":{},\"added\":{},\"you\":{}}}",
                q(acc),
                strs(&g),
                org.in_group(acc, &gov),
                auditors.contains(acc),
                weights.get(acc).copied().unwrap_or(0),
                org.validators.contains_key(acc),
                added.get(acc).map(|h| h.to_string()).unwrap_or_else(|| "null".into()),
                *acc == me
            )
        })
        .collect();
    let votes: Vec<String> = crate::easy::pending_votes(org).iter().enumerate().map(|(i, (_, op, n))| format!("{{\"n\":{},\"what\":{},\"have\":{n},\"need\":{}}}", i + 1, q(&op.describe()), org.admin_threshold)).collect();
    let recent: Vec<String> = org.applied_ops.iter().rev().take(20).map(|(h, op)| format!("{{\"height\":{h},\"what\":{}}}", q(&op.describe()))).collect();
    let my_vote = match client::where_is_my_vote(r, &v) {
        Some(t) if t == me => q("keep"),
        Some(t) => q(&t),
        None => "null".into(),
    };
    let audit = match org.audit_round() {
        Some(x) => format!("{{\"accounts\":{},\"threshold\":{},\"majority\":{}}}", strs(&x.accounts), x.threshold, org.reveal_majority),
        None => "null".into(),
    };
    Ok(format!(
        "{{\"online\":{online},\"height\":{},\"host\":{},\"governance\":{{\"group\":{},\"label\":{},\"needed\":{}}},\"ordering\":{},\"in_consensus\":{},\"me\":{},\"decider\":{},\"groups\":{},\"members\":{},\"waiting\":{},\"votes\":{},\"rules\":{},\"recent\":{},\"my_vote\":{my_vote},\"auditors\":{audit},\"total_votes\":{}}}",
        org.height,
        q(&crate::net::describe(&rem.server)),
        q(&gov),
        q(&crate::chain::group_label(&gov)),
        org.admin_threshold,
        q(if org.consensus { "validators" } else { "host" }),
        org.in_consensus(),
        q(&me),
        !me.is_empty() && org.in_group(&me, &gov),
        arr(group_json),
        arr(members),
        strs(&org.pending.keys().cloned().collect::<Vec<_>>()),
        arr(votes),
        arr(rules),
        arr(recent),
        weights.values().sum::<u64>()
    ))
}

pub fn proposal(r: &mut Repo, n: usize) -> Result<String> {
    let rem = client::require_remote(r)?;
    let _ = client::fetch(r, &rem);
    let v = client::replay(r)?;
    let p = v.pending.get(n.wrapping_sub(1)).ok_or_else(|| err!("there's no proposal #{n} — see `ehiko review`"))?;
    let ver = r.version(&p.version)?;
    let ev = v.evaluate(r, p)?;
    let me = v.org.account_of(&r.id.public()).map(|s| s.to_string()).unwrap_or_default();
    let mut needs = Vec::new();
    let mut ready = !ev.stale && ev.missing_write.is_empty();
    let mut can = Vec::new();
    for (g, need) in &ev.requirements.approvals {
        let has = ev.counts.get(g).copied().unwrap_or(0);
        if has < *need as usize {
            ready = false;
        }
        let eligible: Vec<String> = v.org.members.keys().filter(|a| v.org.in_group(a, g)).cloned().collect();
        if !me.is_empty() && v.org.in_group(&me, g) {
            can.push(g.clone());
        }
        needs.push(format!("{{\"group\":{},\"label\":{},\"need\":{need},\"has\":{has},\"eligible\":{}}}", q(g), q(&crate::chain::group_label(g)), eligible.len()));
    }
    let files = changes_between(r, v.main.map(|m| hex(&m)).as_deref(), &hex(&p.version))?;
    let comments: Vec<String> = v
        .comments
        .iter()
        .filter(|c| c.thread == ver.change)
        .map(|c| {
            let (file, line, at) = c.at.as_ref().map(|(ver, p, l)| (q(p), l.to_string(), q(&hex(ver)))).unwrap_or_else(|| ("null".into(), "null".into(), "null".into()));
            format!("{{\"version\":{at},\"id\":{},\"who\":{},\"text\":{},\"likes\":{},\"height\":{},\"file\":{file},\"line\":{line},\"resolved\":{}}}", q(&format!("c:{}", &hex(&c.entry)[..8])), q(&v.pseudonym(&c.thread, &c.pseudonym)), q(&c.text), v.likes.get(&c.entry).map(|s| s.len()).unwrap_or(0), c.height, c.resolved)
        })
        .collect();
    let base = v.main.map(|m| r.version(&m).map(|x| x.title).unwrap_or_default()).unwrap_or_default();
    Ok(format!(
        "{{\"n\":{n},\"title\":{},\"description\":{},\"version\":{},\"full\":{},\"change\":{},\"height\":{},\"groups\":{},\"needs\":{},\"missing_write\":{},\"stale\":{},\"ready\":{ready},\"likes\":{},\"files\":{files},\"comments\":{},\"main_full\":{},\"main_title\":{},\"can_approve_as\":{},\"chain_height\":{},\"checks\":{}}}",
        q(&ver.title),
        q(&ver.description),
        q(&vshort(&p.version)),
        q(&hex(&p.version)),
        q(&cshort(&ver.change)),
        p.height,
        strs(&p.groups),
        arr(needs),
        strs(&ev.missing_write),
        ev.stale,
        v.likes.get(&p.version).map(|s| s.len()).unwrap_or(0),
        arr(comments),
        v.main.map(|m| q(&hex(&m))).unwrap_or_else(|| "null".into()),
        q(&base),
        strs(&can),
        v.height,
        checks_json(&v, &p.version)
    ))
}

pub fn activity(r: &mut Repo, n: usize) -> Result<String> {
    let v = client::replay(r)?;
    let mut merged = Vec::new();
    for (h, id) in v.merged.iter().rev().take(n) {
        let t = r.version(id).map(|x| x.title).unwrap_or_default();
        merged.push(format!("{{\"height\":{h},\"version\":{},\"full\":{},\"title\":{}}}", q(&vshort(id)), q(&hex(id)), q(&t)));
    }
    let events: Vec<String> = v.events.iter().rev().take(n).map(|(h, e)| format!("{{\"height\":{h},\"what\":{}}}", q(e))).collect();
    Ok(format!("{{\"merged\":{},\"events\":{},\"height\":{}}}", arr(merged), arr(events), v.height))
}

pub fn issues(r: &mut Repo) -> Result<String> {
    let (v, _) = crate::client::update(r)?;
    Ok(issues_json(&v))
}

fn checks_json(v: &crate::client::View, version: &crate::store::Id) -> String {
    arr(crate::client::check_counts(v, version).into_iter().map(|(n, pass, fail, last)| format!("{{\"name\":{},\"passed\":{pass},\"failed\":{fail},\"last\":{}}}", q(&n), q(&last))).collect())
}

fn issues_json(v: &crate::client::View) -> String {
    let who = |a: &Option<String>| a.as_deref().map(q).unwrap_or_else(|| "null".into());
    let rows: Vec<String> = v
        .issues
        .iter()
        .rev()
        .map(|i| {
            let comments: Vec<String> = i.comments.iter().map(|c| format!("{{\"height\":{},\"author\":{},\"text\":{}}}", c.height, who(&c.author), q(&c.text))).collect();
            let log: Vec<String> = i.log.iter().map(|(h, t)| format!("{{\"height\":{h},\"what\":{}}}", q(t))).collect();
            format!(
                "{{\"n\":{},\"title\":{},\"body\":{},\"open\":{},\"author\":{},\"height\":{},\"labels\":{},\"assignees\":{},\"links\":{},\"comments\":{},\"log\":{}}}",
                i.n,
                q(&i.title),
                q(&i.body),
                i.open,
                who(&i.author),
                i.height,
                strs(&i.labels.iter().cloned().collect::<Vec<_>>()),
                strs(&i.assignees.iter().cloned().collect::<Vec<_>>()),
                strs(&i.links.iter().map(|l| hex(l)).collect::<Vec<_>>()),
                arr(comments),
                arr(log)
            )
        })
        .collect();
    arr(rows)
}

pub fn run(a: &Args) -> Result<()> {
    match a.arg(0, "api call (state, team, issues, proposal N, activity [N], diff PATH, filediff FROM TO PATH, history [N], changes FROM TO, file-history PATH)")? {
        "issues" => {
            let mut r = open_repo()?;
            println!("{}", issues(&mut r)?);
        }
        "team" => {
            let mut r = open_repo()?;
            println!("{}", team(&mut r)?);
        }
        "proposal" => {
            let mut r = open_repo()?;
            let n: usize = a.arg(1, "proposal number")?.trim_start_matches('#').parse().map_err(|_| err!("a proposal number, like 1"))?;
            println!("{}", proposal(&mut r, n)?);
        }
        "activity" => {
            let mut r = open_repo()?;
            println!("{}", activity(&mut r, a.pos.get(1).and_then(|n| n.parse().ok()).unwrap_or(40))?);
        }
        "filediff" => {
            let r = open_repo()?;
            let from = a.arg(1, "from (a version, or - for nothing)")?;
            let to = a.arg(2, "to (a version, or working)")?;
            let path = a.arg(3, "file")?;
            let read = |rf: &str| -> Result<Vec<u8>> {
                if rf == "-" {
                    return Ok(Vec::new());
                }
                if rf == "working" {
                    return Ok(std::fs::read(r.root.join(path)).unwrap_or_default());
                }
                Ok(show_file(&r, rf, path).unwrap_or_default())
            };
            let (x, y) = (read(from)?, read(to)?);
            if crate::diff::is_binary(&x) || crate::diff::is_binary(&y) {
                println!("binary file {path} differs");
            } else {
                print!("{}", crate::diff::unified(&format!("{}:{path}", &from[..from.len().min(12)]), &format!("{}:{path}", &to[..to.len().min(12)]), &String::from_utf8_lossy(&x), &String::from_utf8_lossy(&y)));
            }
        }
        "history" => {
            let r = open_repo()?;
            println!("{}", history(&r, a.pos.get(1).and_then(|n| n.parse().ok()).unwrap_or(300))?);
        }
        "changes" => {
            let r = open_repo()?;
            let from = a.arg(1, "from (a version, or - for nothing)")?;
            let to = a.pos.get(2).map(|s| s.as_str()).unwrap_or("working");
            println!("{}", changes_between(&r, if from == "-" { None } else { Some(from) }, to)?);
        }
        "file-history" => {
            let r = open_repo()?;
            println!("{}", file_history(&r, a.arg(1, "file")?, a.pos.get(2).and_then(|n| n.parse().ok()).unwrap_or(100))?);
        }
        "state" => {
            let mut r = open_repo()?;
            println!("{}", state(&mut r, !a.has("--offline"))?);
        }
        "diff" => {
            let r = open_repo()?;
            print!("{}", file_diff(&r, a.arg(1, "file")?)?);
        }
        other => bail!("unknown api call '{other}'"),
    }
    Ok(())
}

pub fn show(a: &Args) -> Result<()> {
    let r = open_repo()?;
    let (reference, path) = match (a.pos.first(), a.pos.get(1)) {
        (Some(x), Some(p)) => (x.clone(), p.clone()),
        (Some(x), None) => match x.split_once(':') {
            Some((rf, p)) if !rf.is_empty() => (rf.to_string(), p.to_string()),
            _ => ("@".to_string(), x.clone()),
        },
        _ => bail!("show a file:  ehiko show [VERSION] PATH   (or VERSION:PATH)"),
    };
    let data = show_file(&r, &reference, &path)?;
    use std::io::Write;
    std::io::stdout().write_all(&data)?;
    Ok(())
}
