use crate::crypto::{argon2, blake3, chacha, ring, tokens, Point, Scalar};
use crate::util::Result;
use std::time::Instant;

fn best<T>(runs: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut out = None;
    let mut fastest = f64::MAX;
    for _ in 0..runs {
        let t = Instant::now();
        let r = f();
        let e = t.elapsed().as_secs_f64();
        if e < fastest {
            fastest = e;
        }
        out = Some(r);
    }
    (out.unwrap(), fastest)
}

pub fn run() -> Result<()> {
    let cores = crate::util::cores();
    println!("ehiko bench ({cores} core{}, best of several runs)\n", if cores == 1 { "" } else { "s" });
    let data = vec![0x5au8; 256 << 20];
    let (_, t) = best(3, || blake3::hash(&data));
    println!("BLAKE3, parallel tree      {:>8.0} MB/s", 256.0 / t);
    let (_, t) = best(3, || { let mut h = blake3::Hasher::new(); h.update(&data); h.finalize() });
    println!("BLAKE3, single thread      {:>8.0} MB/s", 256.0 / t);
    let chunk = &data[..64 << 20];
    let (_, t) = best(3, || chunk.chunks(1 << 20).map(|c| chacha::seal(&[7; 32], &[1; 24], b"", c).len()).sum::<usize>());
    println!("XChaCha20-Poly1305 seal    {:>8.0} MB/s", 64.0 / t);
    let (_, t) = best(3, || argon2::argon2id(b"password", b"saltsaltsaltsalt", b"", b"", &argon2::Params::login(), 32));
    println!("Argon2id login (64 MiB)    {:>8.0} ms", t * 1000.0);
    let k = tokens::server_key(&[9; 32], 1);
    let key = Point::mul_base(&k);
    let (pending, blinded) = tokens::prepare(1, 0, 64);
    let ((ev, proof), ti) = best(5, || tokens::issue(&k, &blinded));
    let (wallet, tf) = best(5, || tokens::finish(1, 0, &key, pending.clone(), &blinded, &ev, &proof).unwrap());
    let (ok, tr) = best(50, || tokens::redeem_ok(&k, 1, 0, &wallet[0].t, &wallet[0].n));
    assert!(ok);
    println!("64 tokens: issue {:.1} ms, check+unblind {:.1} ms; server check per message {:.3} ms (any team size)", ti * 1000.0, tf * 1000.0, tr * 1000.0);
    println!("\nanonymous proof (comment-shaped: 1 tag + audit ciphertext)");
    println!("  members   sign      verify    size");
    for n in [10usize, 50, 200] {
        let sk: Vec<Scalar> = (0..n).map(|_| Scalar::random()).collect();
        let pk: Vec<Point> = sk.iter().map(Point::mul_base).collect();
        let a = Point::mul_base(&Scalar::random());
        let base = [ring::tag_base(b"thread/x")];
        let (p, ts) = best(3, || ring::sign(b"m", &pk, n / 2, &sk[n / 2], &base, Some(&a)).unwrap());
        let (ok, tv) = best(3, || ring::verify(b"m", &pk, &base, Some(&a), &p));
        assert!(ok);
        println!("  {n:>7}   {:>6.1} ms {:>6.1} ms  {:>5.1} KB", ts * 1000.0, tv * 1000.0, p.to_bytes().len() as f64 / 1024.0);
    }
    Ok(())
}
