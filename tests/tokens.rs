use std::fs;
use std::path::PathBuf;
use ehiko::chain::{window_of, AnonSubmission, Block, Entry, RATE_CAP};
use ehiko::crypto::ed25519::SigningKey;
use ehiko::crypto::threshold::Dleq;
use ehiko::crypto::tokens::{self, Token};
use ehiko::crypto::{Point, Scalar};
use ehiko::net::{token_request_message, Req, Resp};
use ehiko::server::Server;

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("ehiko-tok-{}", ehiko::crypto::rng::below(u64::MAX)));
    fs::create_dir_all(&d).unwrap();
    d
}

fn register(s: &Server, account: &str, key: &SigningKey) {
    let blinded = Point::mul_base(&Scalar::random()).compress();
    assert!(matches!(s.handle(Req::RegisterStart { account: account.into(), blinded }, None), Resp::Evaluated { .. }));
    let r = s.handle(Req::RegisterFinish { account: account.into(), pubkey: key.public, envelope: vec![1, 2, 3], m_kib: 8, t_cost: 1 }, None);
    assert!(matches!(r, Resp::Ok), "{r:?}");
}

fn head(s: &Server) -> Block {
    head_as(s, None)
}

fn head_as(s: &Server, reader: Option<[u8; 32]>) -> Block {
    let Resp::Head { block: Some(b), .. } = s.handle(Req::Head, reader) else { panic!("no head") };
    Block::decode(&b).unwrap()
}

fn request(s: &Server, key: &SigningKey, epoch: u64, window: u64, count: usize) -> Result<Vec<Token>, String> {
    let b = head(s);
    let pk = Point::decode_checked(&b.token_key).unwrap();
    let (pending, blinded) = tokens::prepare(epoch, window, count);
    let enc: Vec<[u8; 32]> = blinded.iter().map(|p| p.compress()).collect();
    let sig = key.sign(&token_request_message(&key.public, epoch, window, &enc));
    match s.handle(Req::IssueTokens { pubkey: key.public, epoch, window, blinded: enc, sig }, None) {
        Resp::Tokens { evaluated, c, z } => {
            let ev: Vec<Point> = evaluated.iter().map(|p| Point::decode_checked(p).unwrap()).collect();
            let proof = Dleq { c: Scalar::from_canonical(&c).unwrap(), z: Scalar::from_canonical(&z).unwrap() };
            tokens::finish(epoch, window, &pk, pending, &blinded, &ev, &proof).map_err(|e| e.0)
        }
        Resp::Err(e) => Err(e),
        r => Err(format!("{r:?}")),
    }
}

fn spend(s: &Server, t: &Token) -> Result<u64, String> {
    let e = Entry::Anon(AnonSubmission { epoch: t.epoch, window: t.window, token: t.t, token_n: t.n, payload: vec![0u8; 64] }).encode();
    match s.handle(Req::Submit { entry: e }, None) {
        Resp::Accepted { height } => Ok(height),
        Resp::Err(e) => Err(e),
        r => Err(format!("{r:?}")),
    }
}

#[test]
fn tokens_rate_limit_without_identifying_submissions() {
    let dir = tmp();
    let alice = SigningKey::generate();
    let bob = SigningKey::generate();
    let s = Server::open(&dir, "acme").unwrap();
    register(&s, "alice", &alice);
    s.seal_block(true).unwrap();
    register(&s, "bob", &bob);
    s.seal_block(true).unwrap();

    let b = head(&s);
    assert_eq!(b.token_key, s.token_key(0), "block header publishes the epoch's token key");
    let w = window_of(b.height + 1);

    let err = request(&s, &bob, 0, w, 4).unwrap_err();
    assert!(err.contains("only issued to members"), "{err}");

    let forged = {
        let (_, blinded) = tokens::prepare(0, w, 2);
        let enc: Vec<[u8; 32]> = blinded.iter().map(|p| p.compress()).collect();
        let sig = bob.sign(&token_request_message(&alice.public, 0, w, &enc));
        s.handle(Req::IssueTokens { pubkey: alice.public, epoch: 0, window: w, blinded: enc, sig }, None)
    };
    assert!(matches!(&forged, Resp::Err(e) if e.contains("signature")), "{forged:?}");

    assert!(request(&s, &alice, 1, w, 1).unwrap_err().contains("stale epoch"));
    assert!(request(&s, &alice, 0, w + 2, 1).unwrap_err().contains("current or next window"));
    assert_eq!(request(&s, &alice, 0, w + 1, 1).unwrap().len(), 1, "next window can be fetched early");

    let mut wallet = request(&s, &alice, 0, w, RATE_CAP as usize).unwrap();
    assert_eq!(wallet.len(), RATE_CAP as usize);
    assert!(request(&s, &alice, 0, w, 1).unwrap_err().contains("quota"));

    let t1 = wallet.pop().unwrap();
    spend(&s, &t1).unwrap();
    assert!(spend(&s, &t1).unwrap_err().contains("already spent"));

    let mut fake = wallet.pop().unwrap();
    fake.n = Point::mul_base(&Scalar::random()).compress();
    assert!(spend(&s, &fake).unwrap_err().contains("invalid token"));

    let mut moved = wallet.pop().unwrap();
    moved.epoch += 1;
    let e = spend(&s, &moved).unwrap_err();
    assert!(e.contains("stale epoch") || e.contains("invalid token"), "{e}");

    s.seal_block(true).unwrap();
    let full = head_as(&s, Some(alice.public));
    assert!(full.entries.iter().any(|e| ehiko::chain::is_team_content(e)), "members get the team's content");
    assert!(full.entries.iter().all(|e| !e.windows(32).any(|x| x == alice.public)), "submissions carry no identity");
    for outsider in [None, Some(bob.public), Some(SigningKey::generate().public)] {
        let seen = head_as(&s, outsider);
        assert!(seen.entries.iter().all(|e| !ehiko::chain::is_team_content(e)), "people outside the team get no content");
        assert!(seen.entries.iter().any(|e| ehiko::chain::is_withheld(e)));
        assert_eq!(seen.hash(), full.hash(), "withheld blocks still verify");
        assert!(seen.verify_sig(&s.public()));
    }
    drop(s);

    let s = Server::open(&dir, "acme").unwrap();
    assert!(spend(&s, &t1).unwrap_err().contains("already spent"), "spent set survives restart");
    assert!(request(&s, &alice, 0, w, 1).unwrap_err().contains("quota"), "quota survives restart");
    let t2 = wallet.pop().unwrap();
    spend(&s, &t2).unwrap();

    let start = head(&s).height;
    while window_of(head(&s).height + 1) == w {
        s.seal_block(false).unwrap();
        assert!(head(&s).height < start + 100);
    }
    let late = request(&s, &alice, 0, w, 0).err();
    assert!(late.is_some_and(|e| e.contains("no tokens requested")), "a client one window behind can still fetch for its window");
    let t3 = wallet.pop().unwrap();
    spend(&s, &t3).unwrap();
    let mut far = wallet.pop().unwrap();
    while window_of(head(&s).height + 1) <= w + 1 {
        s.seal_block(false).unwrap();
    }
    far.window = w;
    assert!(spend(&s, &far).unwrap_err().contains("stale rate window"), "tokens expire two windows later");
    assert!(request(&s, &alice, 0, w, 1).unwrap_err().contains("previous, current or next window"));
    let _ = fs::remove_dir_all(dir);
}
