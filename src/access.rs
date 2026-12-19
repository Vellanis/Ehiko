use crate::chain::{group_label, GovOp};
use crate::cli::{open_repo, Args};
use crate::client;
use crate::util::Result;
use std::collections::BTreeMap;

pub struct Row {
    pub account: String,
    pub groups: Vec<String>,
    pub decides: bool,
    pub auditor: bool,
    pub votes: u64,
    pub validator: bool,
    pub added: Option<u64>,
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

pub fn run(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let org = &v.org;
    let gov = org.gov_group();
    let weights = org.weights();
    let auditors: Vec<String> = org.audit_round().map(|x| x.accounts.clone()).unwrap_or_default();
    let mut added: BTreeMap<String, u64> = BTreeMap::new();
    for (h, op) in &org.applied_ops {
        if let GovOp::AddMember { account, .. } = op {
            added.entry(account.clone()).or_insert(*h);
        }
    }
    let rows: Vec<Row> = org
        .members
        .iter()
        .map(|(acc, m)| {
            let mut g: Vec<String> = vec!["everyone".into()];
            g.extend(m.groups.iter().cloned());
            Row {
                account: acc.clone(),
                groups: g,
                decides: org.in_group(acc, &gov),
                auditor: auditors.contains(acc),
                votes: weights.get(acc).copied().unwrap_or(0),
                validator: org.validators.contains_key(acc),
                added: added.get(acc).copied(),
            }
        })
        .collect();
    let total_votes: u64 = weights.values().sum();
    let deciders = rows.iter().filter(|x| x.decides).count();
    let mut findings: Vec<(bool, String)> = Vec::new();
    if org.admin_threshold <= 1 && deciders > 1 {
        findings.push((false, format!("one person can change the team on their own (votes-needed is 1 with {deciders} deciders) — consider ehiko settings votes-needed 2")));
    }
    if deciders == 1 && rows.len() > 1 {
        findings.push((false, "only one person decides team changes — if they leave or lose their key, nobody can change the team".into()));
    }
    if org.admin_threshold as usize > deciders && deciders > 0 {
        findings.push((false, format!("votes-needed ({}) is more than the number of deciders ({deciders}) — team changes can't pass", org.admin_threshold)));
    }
    match org.audit_round() {
        Some(rd) if rd.threshold <= 1 && rd.accounts.len() > 1 => findings.push((false, "a single auditor can reveal who wrote an entry — consider ehiko settings unmask-needs 2".into())),
        Some(rd) => findings.push((true, format!("revealing an author needs {} of {} auditors, and every request is logged for all members", rd.threshold, rd.accounts.len()))),
        None => findings.push((false, "auditors aren't set up yet".into())),
    }
    for x in &rows {
        if total_votes > 0 && x.votes * 3 >= total_votes && rows.len() > 2 {
            findings.push((false, format!("{} holds {} of {total_votes} votes (a third or more)", x.account, x.votes)));
        }
    }
    if !org.pending.is_empty() {
        findings.push((false, format!("{} waiting to join — admit or ignore: {}", org.pending.len(), org.pending.keys().cloned().collect::<Vec<_>>().join(", "))));
    }
    if findings.iter().all(|(ok, _)| *ok) {
        findings.push((true, "no problems found".into()));
    }
    if let Some(path) = a.get("--export") {
        let mut s = String::from("account,groups,decides_team_changes,auditor,votes,runs_validator,added_at_block\n");
        for x in &rows {
            s.push_str(&format!("{},{},{},{},{},{},{}\n", csv(&x.account), csv(&x.groups.join(" ")), x.decides, x.auditor, x.votes, x.validator, x.added.map(|h| h.to_string()).unwrap_or_default()));
        }
        for p in org.pending.keys() {
            s.push_str(&format!("{},(waiting to join),false,false,0,false,\n", csv(p)));
        }
        std::fs::write(path, s)?;
        println!("wrote the access review to {path}");
    }
    let today = crate::invite::now_secs();
    println!("access review — team at block #{}, {}", org.height, date(today));
    println!("team changes are decided by {} and need {} vote{}", group_label(&gov), org.admin_threshold, if org.admin_threshold == 1 { "" } else { "s" });
    println!("ordering: {}", if org.consensus { "validators agree on blocks, the host is the fallback" } else { "the host orders blocks" });
    println!("\n  {:<16} {:<26} {:<8} {:<8} {:>5}  {:<9} added", "member", "groups", "decides", "auditor", "votes", "validator");
    for x in &rows {
        println!(
            "  {:<16} {:<26} {:<8} {:<8} {:>5}  {:<9} {}",
            x.account,
            x.groups.join(", "),
            if x.decides { "yes" } else { "no" },
            if x.auditor { "yes" } else { "no" },
            x.votes,
            if x.validator { "running" } else { "off" },
            x.added.map(|h| format!("block #{h}")).unwrap_or_else(|| "founder".into())
        );
    }
    for p in org.pending.keys() {
        println!("  {p:<16} (waiting to join)");
    }
    println!("\nfindings:");
    for (ok, f) in &findings {
        println!("  {} {f}", if *ok { "ok" } else { "!!" });
    }
    println!("\nremove someone with ehiko admin remove NAME, and keep a record with ehiko access --export review.csv");
    Ok(())
}

fn date(secs: u64) -> String {
    let days = (secs / 86400) as i64 + 719468;
    let era = days.div_euclid(146097);
    let doe = days.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + (m <= 2) as i64)
}
