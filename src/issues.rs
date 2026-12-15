use crate::actions::issue_op::*;
use crate::cli::{open_repo, Args};
use crate::client::{self, Issue, Submitted, View};
use crate::util::{hex, Result};
use crate::{bail, err};

fn number(s: &str) -> Result<u32> {
    s.trim_start_matches('#').parse().map_err(|_| err!("'{s}' isn't an issue number (like 3 or #3)"))
}

fn who(a: &Option<String>) -> &str {
    a.as_deref().unwrap_or("anonymous")
}

fn report(s: &Submitted, n: Option<u32>, what: &str) {
    let label = n.map(|n| format!("issue #{n}")).unwrap_or_else(|| "the issue".into());
    match s {
        Submitted::Included(h) => println!("{label}: {what} (block #{h})"),
        Submitted::Queued => println!("{label}: {what} — {}", client::queued_note("handed to a teammate to send")),
    }
}

pub fn line(i: &Issue) -> String {
    let mut out = format!("#{:<4} {:<7} {}", i.n, if i.open { "open" } else { "closed" }, i.title);
    if !i.labels.is_empty() {
        out.push_str(&format!("  [{}]", i.labels.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    if !i.assignees.is_empty() {
        out.push_str(&format!("  → {}", i.assignees.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    if !i.comments.is_empty() {
        out.push_str(&format!("  ({} comment{})", i.comments.len(), if i.comments.len() == 1 { "" } else { "s" }));
    }
    out
}

pub fn list(v: &View, all: bool, closed: bool, label: Option<&str>, mine: Option<&str>) -> Vec<String> {
    v.issues
        .iter()
        .rev()
        .filter(|i| all || i.open != closed)
        .filter(|i| label.is_none_or(|l| i.labels.contains(l)))
        .filter(|i| mine.is_none_or(|m| i.assignees.contains(m)))
        .map(line)
        .collect()
}

pub fn show(i: &Issue) -> String {
    let mut out = vec![format!("#{} {}  ({})", i.n, i.title, if i.open { "open" } else { "closed" })];
    out.push(format!("opened by {} in block #{}", who(&i.author), i.height));
    if !i.labels.is_empty() {
        out.push(format!("labels: {}", i.labels.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    if !i.assignees.is_empty() {
        out.push(format!("assigned to: {}", i.assignees.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    if !i.links.is_empty() {
        out.push(format!("linked proposals: {}", i.links.iter().map(|l| hex(&l[..6])).collect::<Vec<_>>().join(", ")));
    }
    if !i.body.trim().is_empty() {
        out.push(String::new());
        out.extend(i.body.lines().map(|l| format!("  {l}")));
    }
    if !i.comments.is_empty() {
        out.push(String::new());
        out.push("comments".into());
        for c in &i.comments {
            out.push(format!("  {} (block #{}): {}", who(&c.author), c.height, c.text));
        }
    }
    out.push(String::new());
    out.push("history".into());
    for (h, t) in &i.log {
        out.push(format!("  block #{h}: {t}"));
    }
    out.join("\n")
}

pub fn issues_cmd(a: &Args) -> Result<()> {
    let mut r = open_repo()?;
    let (v, _) = client::update(&mut r)?;
    let rows = list(&v, a.has("--all"), a.has("--closed"), a.get("--label"), a.get("--assigned"));
    if rows.is_empty() {
        let kind = if a.has("--all") { "" } else if a.has("--closed") { "closed " } else { "open " };
        println!("no {kind}issues. Open one with  ehiko issue new \"what's wrong\"");
        return Ok(());
    }
    for row in rows {
        println!("{row}");
    }
    Ok(())
}

pub fn issue_cmd(a: &Args) -> Result<()> {
    let first = a.arg(0, "what to do (new, comment, close, or an issue number)")?.to_string();
    let named = a.has("--name");
    let rest = |from: usize| a.pos.get(from..).map(|p| p.join(" ")).unwrap_or_default();
    let mut r = open_repo()?;
    if let Ok(n) = number(&first) {
        let (v, _) = client::update(&mut r)?;
        let i = v.issues.iter().find(|i| i.n == n).ok_or_else(|| err!("there's no issue #{n}"))?;
        println!("{}", show(i));
        return Ok(());
    }
    let n = || -> Result<u32> { number(a.arg(1, "issue number")?) };
    match first.as_str() {
        "new" | "open" => {
            let title = rest(1);
            if title.trim().is_empty() {
                bail!("write a short title, like  ehiko issue new \"Saving fails on Windows\"");
            }
            let body = a.get("--body").unwrap_or("");
            let (s, num) = client::issue_change(&mut r, None, OPEN, &title, body, named)?;
            report(&s, num, "opened");
            if let Some(num) = num {
                if let Some(labels) = a.get("--label") {
                    let (s, _) = client::issue_change(&mut r, Some(num), LABEL, "", labels, named)?;
                    report(&s, Some(num), &format!("labeled {labels}"));
                }
                if let Some(names) = a.get("--assign") {
                    let (s, _) = client::issue_change(&mut r, Some(num), ASSIGN, "", names, named)?;
                    report(&s, Some(num), &format!("assigned to {names}"));
                }
            }
        }
        "comment" => {
            let n = n()?;
            let text = rest(2);
            if text.trim().is_empty() {
                bail!("write the comment after the number, like  ehiko issue comment {n} \"Same here\"");
            }
            let (s, _) = client::issue_change(&mut r, Some(n), COMMENT, &text, "", named)?;
            report(&s, Some(n), "commented");
        }
        "close" | "reopen" => {
            let n = n()?;
            let note = rest(2);
            if !note.trim().is_empty() {
                client::issue_change(&mut r, Some(n), COMMENT, &note, "", named)?;
            }
            let op = if first == "close" { CLOSE } else { REOPEN };
            let (s, _) = client::issue_change(&mut r, Some(n), op, "", "", named)?;
            report(&s, Some(n), if op == CLOSE { "closed" } else { "reopened" });
        }
        "label" | "unlabel" | "assign" | "unassign" => {
            let n = n()?;
            let what = rest(2);
            if what.trim().is_empty() {
                bail!("name the {} after the number", if first.contains("label") { "labels" } else { "people" });
            }
            let op = match first.as_str() {
                "label" => LABEL,
                "unlabel" => UNLABEL,
                "assign" => ASSIGN,
                _ => UNASSIGN,
            };
            let (s, _) = client::issue_change(&mut r, Some(n), op, "", &what, named)?;
            report(&s, Some(n), &format!("{first}ed {what}"));
        }
        "link" => {
            let n = n()?;
            let target = crate::easy::resolve_number(&mut r, a.arg(2, "proposal number or version")?)?;
            let version = r.resolve(&target)?;
            let (s, _) = client::issue_change(&mut r, Some(n), LINK, "", &hex(&version), named)?;
            report(&s, Some(n), &format!("linked to {}", hex(&version[..6])));
        }
        "edit" => {
            let n = n()?;
            let (v, _) = client::update(&mut r)?;
            let old = v.issues.iter().find(|i| i.n == n).ok_or_else(|| err!("there's no issue #{n}"))?.clone();
            let title = rest(2);
            let title = if title.trim().is_empty() { old.title.clone() } else { title };
            let body = a.get("--body").map(|b| b.to_string()).unwrap_or(old.body);
            let (s, _) = client::issue_change(&mut r, Some(n), EDIT, &title, &body, named)?;
            report(&s, Some(n), "edited");
        }
        other => bail!("'{other}' isn't an issue action. Try: new, comment, close, reopen, label, unlabel, assign, unassign, link, edit, or a number"),
    }
    Ok(())
}
