use crate::chain::EVERYONE;
use crate::repo::glob;
use crate::util::Result;
use crate::bail;
use std::collections::{BTreeMap, BTreeSet};

pub const FILE: &str = "ehiko.policy";

#[derive(Clone, Debug)]
pub struct Rule {
    pub pattern: String,
    pub write: String,
    pub approve: String,
    pub approvals: u32,
}

#[derive(Clone, Debug)]
pub struct Policy {
    pub rules: Vec<Rule>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Requirements {
    pub write_groups: BTreeSet<String>,
    pub approvals: BTreeMap<String, u32>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { rules: vec![Rule { pattern: "*".into(), write: EVERYONE.into(), approve: EVERYONE.into(), approvals: 1 }] }
    }
}

fn matches(pattern: &str, path: &str) -> bool {
    if pattern == "*" || pattern == "**" {
        return true;
    }
    if pattern.contains('/') {
        glob(pattern.as_bytes(), path.as_bytes())
    } else {
        glob(pattern.as_bytes(), path.rsplit('/').next().unwrap_or(path).as_bytes())
    }
}

impl Policy {
    pub fn parse(text: &str) -> Result<Policy> {
        let mut rules = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let l = line.split('#').next().unwrap().trim();
            if l.is_empty() {
                continue;
            }
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() != 4 {
                bail!("{FILE} line {}: expected `pattern write-group approve-group approvals`", n + 1);
            }
            let approvals = f[3].parse().map_err(|_| crate::err!("{FILE} line {}: approvals must be a whole number", n + 1))?;
            rules.push(Rule { pattern: f[0].into(), write: f[1].into(), approve: f[2].into(), approvals });
        }
        if rules.is_empty() {
            return Ok(Policy::default());
        }
        Ok(Policy { rules })
    }

    pub fn rule_for(&self, path: &str) -> Rule {
        self.rules.iter().rev().find(|r| matches(&r.pattern, path)).cloned().unwrap_or_else(|| Policy::default().rules[0].clone())
    }

    pub fn requirements<'a>(&self, paths: impl IntoIterator<Item = &'a String>) -> Requirements {
        let mut req = Requirements::default();
        for p in paths {
            let r = self.rule_for(p);
            req.write_groups.insert(r.write.clone());
            let e = req.approvals.entry(r.approve.clone()).or_insert(0);
            *e = (*e).max(r.approvals);
        }
        req.approvals.retain(|_, n| *n > 0);
        req
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_match_wins_and_counts_combine() {
        let p = Policy::parse("* everyone everyone 1\nsrc/payments/** payments payments 2\nehiko.policy admins admins 2\n*.md everyone everyone 0\n").unwrap();
        let paths: Vec<String> = vec!["README.md".into(), "src/payments/card.rs".into(), "src/ui.rs".into()];
        let r = p.requirements(&paths);
        assert_eq!(r.write_groups, ["everyone", "payments"].iter().map(|s| s.to_string()).collect());
        assert_eq!(r.approvals.get("payments"), Some(&2));
        assert_eq!(r.approvals.get("everyone"), Some(&1));
        let only_docs: Vec<String> = vec!["docs/a.md".into()];
        assert!(p.requirements(&only_docs).approvals.is_empty());
        assert_eq!(p.rule_for("ehiko.policy").approve, "admins");
    }
}
