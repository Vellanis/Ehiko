mod common;
use common::*;
use ehiko::chain::{fallback_message, Block, Cert, OrgState};
use std::time::{Duration, Instant};

fn invite_from(e: &Env, log: &str) -> String {
    let start = Instant::now();
    loop {
        let t = e.read(log);
        if let Some(line) = t.lines().map(|l| l.trim()).find(|l| l.starts_with("ehiko join ")) {
            if let Some(tok) = t.lines().map(|l| l.trim()).filter(|l| l.starts_with("ehiko join ") || l.starts_with("ehiko vote-host ")).filter_map(|l| l.split_whitespace().nth(2)).find(|x| x.contains('/')) {
                return tok.trim_end_matches(')').to_string();
            }
            return line.split_whitespace().nth(2).unwrap_or("").to_string();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no invite in {log}: {t}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn blocks(e: &Env, proj: &str) -> Vec<Block> {
    let dir = e.path(&format!("{proj}/.ehiko/chain"));
    let mut hs: Vec<u64> = std::fs::read_dir(&dir).unwrap().filter_map(|x| x.ok()?.file_name().to_str()?.parse().ok()).collect();
    hs.sort();
    hs.iter().map(|h| Block::decode(&std::fs::read(dir.join(format!("{h:012}"))).unwrap()).unwrap()).collect()
}

fn block_with(e: &Env, proj: &str, title_proposed: &str) -> Option<Block> {
    let o = e.run("alice", proj, &["update"]);
    let _ = o;
    let all = blocks(e, proj);
    let marker = e.run("alice", proj, &["review"]);
    if !marker.contains(title_proposed) {
        return None;
    }
    all.into_iter().rev().find(|b| !b.entries.is_empty())
}

fn wait_proposal(e: &Env, title: &str) -> Option<Block> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(40) {
        if let Some(b) = block_with(e, "alice", title) {
            return Some(b);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    None
}

fn eventually(e: &Env, user: &str, args: &[&str], done: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let o = e.run(user, user, args);
        if done(&o) || start.elapsed() > Duration::from_secs(20) {
            return o;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn propose(e: &Env, user: &str, file: &str, title: &str) -> String {
    e.write(&format!("{user}/{file}"), &format!("{title}\n"));
    e.run(user, user, &["record", title]);
    e.run(user, user, &["propose"])
}

#[test]
fn validators_agree_fall_back_and_recover() {
    let mut e = Env::new("consensus");
    let mut c = Checks::new();
    e.extra.push(("EHIKO_JOIN_WAIT".into(), "60".into()));
    let h = format!("127.0.0.1:{}", free_port());
    let host = e.spawn_listener("srv", &["host", "--data", "hostdata", "--listen", &h, "--block-ms", "150"], &h, "host.log");
    let inv = invite_from(&e, "host.log");

    c.section("a team of four, each running a validator");
    e.run("alice", ".", &["start", "alice", "--account", "alice"]);
    e.write("alice/README.md", "hello\n");
    e.run("alice", "alice", &["join", &inv]);
    for u in ["bob", "carol", "dave"] {
        e.run(u, ".", &["join", &inv, "--account", u, "--no-wait"]);
        e.run("alice", "alice", &["admit", u]);
        e.run(u, ".", &["join", &inv, u]);
    }
    let mut nodes = std::collections::HashMap::new();
    for u in ["alice", "bob", "carol", "dave"] {
        let addr = format!("127.0.0.1:{}", free_port());
        let i = e.spawn(u, u, &["validate", "--listen", &addr, "--block-ms", "400"], &format!("{u}-val.log"));
        wait_listening(&addr);
        nodes.insert(u, (i, addr));
    }
    std::thread::sleep(Duration::from_millis(500));
    for u in ["alice", "bob", "carol", "dave"] {
        e.run(u, u, &["update"]);
    }
    let o = e.run("alice", "alice", &["validators"]);
    c.check("everyone keeps their own vote by default", ["alice", "bob", "carol", "dave"].iter().all(|u| o.lines().any(|l| l.trim_start().starts_with(u) && l.contains(" 1 "))), &o);
    let o = e.run("alice", "alice", &["settings", "ordering", "validators"]);
    c.check("the team switches to validator agreement", o.contains("done: validators agree"), &o);
    for u in ["bob", "carol", "dave"] {
        e.run(u, u, &["update"]);
    }

    c.section("blocks agreed by validators");
    let o = propose(&e, "bob", "b1.txt", "Bob one");
    c.check("a proposal goes through the validators", o.contains("proposed"), &o);
    let b = wait_proposal(&e, "Bob one");
    c.check("its block carries signatures from more than two thirds of the votes", matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Commit { sigs, .. }) if sigs.len() >= 3), &format!("{:?}", b.map(|b| b.cert)));

    c.section("private delegation");
    let o = e.run("carol", "carol", &["delegate", "bob"]);
    c.check("carol hands her vote to bob", o.contains("bob holds one more"), &o);
    let bob_has = |o: &str, n: &str| o.lines().any(|l| l.trim_start().starts_with("bob") && l.contains(&format!(" {n} ")));
    let o = eventually(&e, "alice", &["validators"], |o| bob_has(o, "2"));
    c.check("others see only that bob holds two votes", bob_has(&o, "2") && !o.contains("carol"), &o);
    let o = eventually(&e, "carol", &["delegate"], |o| o.contains("delegated to bob"));
    c.check("carol can check where her own vote is", o.contains("delegated to bob"), &o);
    let o = e.run("carol", "carol", &["delegate", "me"]);
    c.check("and take it back", o.contains("you keep your vote"), &o);
    let o = eventually(&e, "alice", &["validators"], |o| bob_has(o, "1") && o.contains("carol"));
    c.check("bob is back to one vote", bob_has(&o, "1") && o.contains("carol"), &o);
    std::thread::sleep(Duration::from_millis(1500));
    let o = e.run("alice", "alice", &["validators"]);
    c.check("and stays there: a late copy of the old delegation doesn't undo it", bob_has(&o, "1") && o.contains("carol"), &o);

    c.section("one validator down: still agreeing");
    e.kill(nodes["dave"].0);
    let o = propose(&e, "bob", "b2.txt", "Bob two");
    c.check("three of four votes still agree", o.contains("proposed"), &o);
    let b = wait_proposal(&e, "Bob two");
    c.check("the block is agreed, not a fallback", matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Commit { .. })), &format!("{:?}", b.map(|b| b.cert)));

    c.section("two validators down: the host steps in");
    e.kill(nodes["carol"].0);
    let o = propose(&e, "bob", "b3.txt", "Bob three");
    c.check("a proposal is still accepted by the host", o.contains("proposed"), &o);
    let b = wait_proposal(&e, "Bob three");
    c.check("with half the votes online the remaining validators sign a fallback and the host seals the block", matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Fallback { sigs }) if sigs.len() >= 2), &format!("{:?}\n{}", b.map(|b| b.cert), e.read("alice-val.log")));

    c.section("validators come back");
    for u in ["carol", "dave"] {
        let addr = nodes[u].1.clone();
        let i = e.spawn(u, u, &["validate", "--listen", &addr, "--block-ms", "400"], &format!("{u}-val2.log"));
        wait_listening(&addr);
        nodes.insert(u, (i, addr));
    }
    std::thread::sleep(Duration::from_millis(1500));
    let o = propose(&e, "alice", "a1.txt", "Alice one");
    c.check("work continues", o.contains("proposed"), &o);
    let mut b = wait_proposal(&e, "Alice one");
    let mut tries = vec![format!("{:?}", b.as_ref().map(|b| &b.cert))];
    for k in 2..6 {
        if matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Commit { .. })) {
            break;
        }
        let title = format!("Alice one, try {k}");
        propose(&e, "alice", &format!("a1-{k}.txt"), &title);
        b = wait_proposal(&e, &title);
        tries.push(format!("{:?}", b.as_ref().map(|b| &b.cert)));
    }
    c.check("once the restarted validators catch up, blocks are agreed by validators again", matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Commit { .. })), &tries.join("\n"));

    c.section("host off: validators carry on");
    e.kill(host);
    let o = propose(&e, "bob", "b4.txt", "Bob four");
    c.check("a proposal goes straight to the validators while the host is off", o.contains("proposed"), &o);
    let b = wait_proposal(&e, "Bob four");
    c.check("the validators agree on its block without the host", matches!(b.as_ref().map(|b| &b.cert), Some(Cert::Commit { .. })), &format!("{:?}\n{}", b.map(|b| b.cert), e.read("bob-val.log")));

    c.section("forged certificates");
    let chain = blocks(&e, "alice");
    let idx = chain.iter().rposition(|b| matches!(b.cert, Cert::Commit { .. })).unwrap();
    let mut state = OrgState::default();
    for b in &chain[..idx] {
        state.apply_verified(b);
    }
    let real = chain[idx].clone();
    c.check("the real agreed block is accepted", state.block_ok(&real), "");
    let mut few = real.clone();
    if let Cert::Commit { round, sigs } = &real.cert {
        few.cert = Cert::Commit { round: *round, sigs: sigs[..1].to_vec() };
    }
    c.check("one signature is not enough", !state.block_ok(&few), "");
    let mut dup = real.clone();
    if let Cert::Commit { round, sigs } = &real.cert {
        dup.cert = Cert::Commit { round: *round, sigs: vec![sigs[0]; 4] };
    }
    c.check("repeating one validator's signature doesn't add weight", !state.block_ok(&dup), "");
    let mut tampered = real.clone();
    tampered.entries.push(vec![9, 9, 9]);
    c.check("changing the block breaks the signatures", !state.block_ok(&tampered), "");
    let mut fb = real.clone();
    let any = state.members.values().next().unwrap().pubkey;
    fb.cert = Cert::Fallback { sigs: vec![(any, [0u8; 64])] };
    c.check("a fallback without the host's signature and enough votes is refused", !state.block_ok(&fb), "");
    let _ = fallback_message(0, &[0u8; 32]);

    c.finish();
}
