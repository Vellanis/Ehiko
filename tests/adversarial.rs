use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use ehiko::actions::{Action, Body};
use ehiko::chain::{Block, GovOp};
use ehiko::crypto::ed25519::SigningKey;
use ehiko::client::{self, Remote};
use ehiko::identity;
use ehiko::net::{Req, Resp};
use ehiko::ops;
use ehiko::repo::Repo;
use ehiko::store::Id;

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("ehiko-adv-{}", ehiko::crypto::rng::below(u64::MAX)));
    fs::create_dir_all(&d).unwrap();
    d
}

fn as_user(base: &Path, name: &str) {
    unsafe { std::env::set_var("EHIKO_HOME", base.join(format!("{name}-home"))) };
}

fn reopen(dir: &Path) -> Repo {
    Repo::open(dir, identity::load().unwrap()).unwrap()
}

fn add(ra: &mut Repo, account: &str, groups: &[&str]) {
    let (v, _) = client::update(ra).unwrap();
    let rem = client::require_remote(ra).unwrap();
    let pk = *v.org.pending.get(account).expect("registered");
    client::submit_gov(ra, &rem, &v, GovOp::AddMember { account: account.into(), pubkey: pk, groups: groups.iter().map(|s| s.to_string()).collect() }).unwrap();
}

#[test]
fn malicious_clients_and_server_are_caught() {
    let base = tmp();
    unsafe { std::env::set_var("EHIKO_ARGON2_KIB", "256") };
    let port = 30000 + ehiko::crypto::rng::below(20000) as u16;
    let addr = format!("127.0.0.1:{port}");
    let srv_dir = base.join("srv");
    {
        let (d, a) = (srv_dir.clone(), addr.clone());
        std::thread::spawn(move || ehiko::server::run(&d, "t", &a, 120, false).unwrap());
    }
    for _ in 0..100 {
        if std::net::TcpStream::connect(&addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    as_user(&base, "alice");
    client::register(&addr, "alice", b"password-alice").unwrap();
    let dir_a = base.join("a");
    fs::create_dir_all(dir_a.join("src/pay")).unwrap();
    let mut ra = Repo::create(&dir_a, identity::load().unwrap()).unwrap();
    fs::write(dir_a.join("ehiko.policy"), "* everyone everyone 2\nsrc/pay/** pay everyone 2\n").unwrap();
    fs::write(dir_a.join("README"), "v1\n").unwrap();
    fs::write(dir_a.join("src/pay/x.rs"), "fn x() {}\n").unwrap();
    ops::record(&mut ra, "init", "", false, false).unwrap();
    let pk = client::server_key(&addr).unwrap().0;
    client::save_remote(&ra, &Remote { server: addr.clone(), relay: None, server_pub: pk, candidate: None }).unwrap();
    client::update(&mut ra).unwrap();
    client::send(&mut ra, Some("main")).unwrap();

    for u in ["bob", "carol", "dave"] {
        as_user(&base, u);
        client::register(&addr, u, format!("password-{u}").as_bytes()).unwrap();
    }
    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    add(&mut ra, "bob", &["pay"]);
    add(&mut ra, "carol", &[]);
    add(&mut ra, "dave", &[]);
    client::update(&mut ra).unwrap();

    as_user(&base, "bob");
    let dir_b = base.join("b");
    let mut rb = client::copy(&addr, None, &dir_b).unwrap();
    fs::write(dir_b.join("README"), "v2 by bob\n").unwrap();
    ops::record(&mut rb, "bob's change", "", false, false).unwrap();
    client::send(&mut rb, Some("main")).unwrap();
    let proposal: Id = rb.state.head.unwrap();
    let change = rb.version(&proposal).unwrap().change;

    let (vb, _) = client::update(&mut rb).unwrap();
    let rem_b = client::require_remote(&rb).unwrap();
    let act = Action::create(Body::Approve { version: proposal, group: "everyone".into(), changes: vec![change] }, &vb.org, &rb.id.secret()).unwrap();
    client::submit_action(&mut rb, &rem_b, &vb, act).unwrap();

    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (va, _) = client::update(&mut ra).unwrap();
    assert!(va.invalid.iter().any(|(_, e)| e.contains("approve their own")), "self-approval must be rejected: {:?}", va.invalid);
    assert_ne!(va.main, Some(proposal));

    as_user(&base, "bob");
    let mut rb = reopen(&dir_b);
    let (vb, _) = client::update(&mut rb).unwrap();
    let act = Action::create(Body::Approve { version: proposal, group: "everyone".into(), changes: vec![] }, &vb.org, &rb.id.secret()).unwrap();
    client::submit_action(&mut rb, &rem_b, &vb, act).unwrap();

    as_user(&base, "carol");
    let dir_c = base.join("c");
    let mut rc = client::copy(&addr, None, &dir_c).unwrap();
    let (vc, _) = client::update(&mut rc).unwrap();
    let rem_c = client::require_remote(&rc).unwrap();
    for _ in 0..2 {
        let act = Action::create(Body::Approve { version: proposal, group: "everyone".into(), changes: vec![change] }, &vc.org, &rc.id.secret()).unwrap();
        client::submit_action(&mut rc, &rem_c, &vc, act).unwrap();
    }

    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (va, _) = client::update(&mut ra).unwrap();
    assert!(va.invalid.iter().any(|(_, e)| e.contains("duplicate approval")), "double vote must be rejected: {:?}", va.invalid);
    let p = va.proposal(&proposal).expect("still open").clone();
    let ev = va.evaluate(&ra, &p).unwrap();
    assert_eq!(ev.counts.get("everyone"), Some(&1), "only carol's first approval counts (bob's evasion doesn't cover the change)");
    assert_ne!(va.main, Some(proposal));

    as_user(&base, "dave");
    let dir_d = base.join("d");
    let mut rd = client::copy(&addr, None, &dir_d).unwrap();
    client::approve(&mut rd, &ehiko::util::hex(&proposal), None).unwrap();
    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (va, _) = client::update(&mut ra).unwrap();
    assert_eq!(va.main, Some(proposal), "two distinct non-author approvals advance main");

    as_user(&base, "dave");
    let mut rd = reopen(&dir_d);
    client::update(&mut rd).unwrap();
    fs::write(dir_d.join("src/pay/x.rs"), "fn x() { steal() }\n").unwrap();
    let v_id = ops::record(&mut rd, "innocent", "", false, false).unwrap();
    let (vd, _) = client::update(&mut rd).unwrap();
    let mut all = BTreeSet::new();
    rd.store.reachable(&v_id, &mut all).unwrap();
    let objects = all.iter().filter(|i| !vd.known_objects.contains(*i)).map(|i| (*i, rd.store.blob(i).unwrap())).collect();
    let body = Body::Send { branch: "main".into(), version: v_id, objects, changes: vec![rd.version(&v_id).unwrap().change], groups: vec!["everyone".into()] };
    let act = Action::create(body, &vd.org, &rd.id.secret()).unwrap();
    let rem_d = client::require_remote(&rd).unwrap();
    client::submit_action(&mut rd, &rem_d, &vd, act).unwrap();
    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (va, _) = client::update(&mut ra).unwrap();
    assert!(va.rejected.iter().any(|(id, why)| *id == v_id && why.contains("write group")), "out-of-group send must be rejected: {:?}", va.rejected);
    assert_ne!(va.main, Some(v_id));

    let incremental = ehiko::checkpoint::fingerprint(&client::replay(&mut ra).unwrap());
    let scratch = ehiko::checkpoint::fingerprint(&client::replay_from_scratch(&mut ra).unwrap());
    assert_eq!(incremental, scratch, "checkpointed history must equal a full replay");
    let resumed = ehiko::checkpoint::fingerprint(&client::replay(&mut ra).unwrap());
    assert_eq!(resumed, scratch, "resuming from the saved checkpoint must equal a full replay");

    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (v, _) = client::update(&mut ra).unwrap();
    let rem = client::require_remote(&ra).unwrap();
    client::submit_gov(&ra, &rem, &v, GovOp::SetGovernance { group: "everyone".into() }).unwrap();
    let (v, _) = client::update(&mut ra).unwrap();
    assert_eq!(v.org.gov_group(), "everyone", "the team can hand decisions to everyone");
    client::submit_gov(&ra, &rem, &v, GovOp::SetAdminThreshold { n: 2 }).unwrap();
    let (v, _) = client::update(&mut ra).unwrap();
    assert_eq!(v.org.admin_threshold, 2);
    as_user(&base, "carol");
    let mut rc = reopen(&dir_c);
    let ep = client::require_remote(&rc).unwrap().endpoint();
    let submit = |e: &Vec<u8>| ep.call(&Req::Submit { entry: e.clone() }, true);
    let vote_is = |rc: &mut Repo, want: &str| {
        for _ in 0..100 {
            let (v, _) = client::update(rc).unwrap();
            if client::where_is_my_vote(rc, &v).as_deref() == Some(want) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    };
    let (vc, _) = client::update(&mut rc).unwrap();
    let to_bob = client::delegate_entry(&rc, &vc, "bob").unwrap();
    assert!(matches!(submit(&to_bob), Ok(Resp::Accepted { .. })), "a fresh delegation is accepted");
    assert!(vote_is(&mut rc, "bob"), "carol's vote goes to bob");
    let again = submit(&to_bob);
    assert!(again.as_ref().err().is_some_and(|e| e.0.contains("already")), "the same delegation can't be sent twice: {again:?}");
    let (vc, _) = client::update(&mut rc).unwrap();
    let back = client::delegate_entry(&rc, &vc, "carol").unwrap();
    assert!(matches!(submit(&back), Ok(Resp::Accepted { .. })));
    assert!(vote_is(&mut rc, "carol"), "carol takes her vote back");
    let replay = submit(&to_bob);
    assert!(replay.as_ref().err().is_some_and(|e| e.0.contains("already included")), "an old delegation can't be replayed to undo a newer one: {replay:?}");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (vc, _) = client::update(&mut rc).unwrap();
    assert_eq!(client::where_is_my_vote(&rc, &vc).as_deref(), Some("carol"), "after the replay attempt carol still holds her vote");
    assert!(!vc.org.delegations.values().any(|t| t == "bob"), "no vote is delegated to bob any more");
    let fresh = client::delegate_entry(&rc, &vc, "bob").unwrap();
    assert_ne!(fresh, to_bob, "each delegation is signed anew");
    assert!(matches!(submit(&fresh), Ok(Resp::Accepted { .. })), "a new delegation to the same member is still accepted");
    assert!(vote_is(&mut rc, "bob"));
    let (vc, _) = client::update(&mut rc).unwrap();
    assert!(matches!(submit(&client::delegate_entry(&rc, &vc, "carol").unwrap()), Ok(Resp::Accepted { .. })));
    assert!(vote_is(&mut rc, "carol"));
    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (v, _) = client::update(&mut ra).unwrap();
    let evil = SigningKey::generate();
    let op = GovOp::MoveHost { pubkey: evil.public, address: "evil:1".into() };
    let vote_a = client::gov_entry(&ra, &v, op.clone()).unwrap();
    as_user(&base, "bob");
    let mut rb = reopen(&dir_b);
    let (vb, _) = client::update(&mut rb).unwrap();
    let vote_b = client::gov_entry(&rb, &vb, op.clone()).unwrap();
    as_user(&base, "alice");
    let mut ra = reopen(&dir_a);
    let (v, _) = client::update(&mut ra).unwrap();
    let h = client::stored_height(&ra);
    let last = client::load_block(&ra, h).unwrap();
    let chain = dir_a.join(".ehiko").join("chain").join(format!("{:012}", h + 1));
    let forge = |entries: Vec<Vec<u8>>| Block::seal(&evil, h + 1, last.hash(), v.org.epoch, [0u8; 32], entries).encode();
    fs::write(&chain, forge(vec![])).unwrap();
    let err = client::replay(&mut ra).err().expect("a block from an unknown signer must be refused");
    assert!(err.0.contains("isn't signed by the team's host"), "got: {err}");
    assert!(!chain.exists(), "the forged block is discarded");
    fs::write(&chain, forge(vec![vote_a.clone()])).unwrap();
    let err = client::replay(&mut ra).err().expect("a takeover with too few votes must be refused");
    assert!(err.0.contains("isn't signed by the team's host"), "got: {err}");
    fs::write(&chain, forge(vec![vote_a, vote_b])).unwrap();
    let moved = client::replay(&mut ra).expect("a takeover with enough votes is accepted");
    assert_eq!(moved.org.host, evil.public, "enough votes move hosting even without the old host");
    assert_eq!(moved.org.host_address, "evil:1");
    fs::remove_file(&chain).unwrap();
    let _ = fs::remove_file(dir_a.join(".ehiko").join("checkpoint"));

    let victim = srv_dir.join("blocks").join(format!("{:012}", 3));
    let mut b = fs::read(&victim).unwrap();
    let n = b.len();
    b[n / 2] ^= 0x01;
    fs::write(&victim, b).unwrap();
    let err = client::copy(&addr, None, &base.join("a2")).err().expect("tampered history must be refused");
    assert!(err.0.contains("signature") || err.0.contains("signed by") || err.0.contains("FORK") || err.0.contains("decode") || err.0.contains("truncated"), "got: {err}");

    println!("all attacks caught");
}
