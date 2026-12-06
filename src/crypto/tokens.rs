use super::threshold::{dleq_prove, dleq_verify, Dleq};
use super::{Point, Scalar};
use crate::bail;
use crate::util::Result;

pub fn token_point(epoch: u64, window: u64, t: &[u8; 32]) -> Point {
    Point::hash("ehiko 2026 token", &[&epoch.to_le_bytes(), &window.to_le_bytes(), t])
}

pub fn server_key(seed: &[u8; 32], epoch: u64) -> Scalar {
    Scalar::hash("ehiko 2026 token key", &[seed, &epoch.to_le_bytes()])
}

fn weights(key: &Point, blinded: &[Point], evaluated: &[Point]) -> Vec<Scalar> {
    let mut transcript = key.compress().to_vec();
    for p in blinded.iter().chain(evaluated) {
        transcript.extend_from_slice(&p.compress());
    }
    (0..blinded.len()).map(|i| Scalar::hash("ehiko 2026 token batch", &[&transcript, &(i as u64).to_le_bytes()])).collect()
}

fn combine(ws: &[Scalar], pts: &[Point]) -> Point {
    ws.iter().zip(pts).fold(Point::identity(), |acc, (w, p)| acc.add(&p.vartime_mul(w)))
}

pub fn issue(k: &Scalar, blinded: &[Point]) -> (Vec<Point>, Dleq) {
    let key = Point::mul_base(k);
    let evaluated: Vec<Point> = blinded.iter().map(|b| b.mul(k)).collect();
    let ws = weights(&key, blinded, &evaluated);
    let m = combine(&ws, blinded);
    (evaluated, dleq_prove(b"ehiko 2026 token issuance", k, &Point::basepoint(), &m))
}

pub fn verify_issue(key: &Point, blinded: &[Point], evaluated: &[Point], proof: &Dleq) -> bool {
    if blinded.len() != evaluated.len() || blinded.is_empty() {
        return false;
    }
    let ws = weights(key, blinded, evaluated);
    let m = combine(&ws, blinded);
    let z = combine(&ws, evaluated);
    dleq_verify(b"ehiko 2026 token issuance", &Point::basepoint(), key, &m, &z, proof)
}

#[derive(Clone)]
pub struct Pending {
    pub t: [u8; 32],
    r: Scalar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub epoch: u64,
    pub window: u64,
    pub t: [u8; 32],
    pub n: [u8; 32],
}

pub fn prepare(epoch: u64, window: u64, count: usize) -> (Vec<Pending>, Vec<Point>) {
    let mut pending = Vec::with_capacity(count);
    let mut blinded = Vec::with_capacity(count);
    for _ in 0..count {
        let t = super::rng::bytes32();
        let r = Scalar::random();
        blinded.push(token_point(epoch, window, &t).mul(&r));
        pending.push(Pending { t, r });
    }
    (pending, blinded)
}

pub fn finish(epoch: u64, window: u64, key: &Point, pending: Vec<Pending>, blinded: &[Point], evaluated: &[Point], proof: &Dleq) -> Result<Vec<Token>> {
    if pending.len() != evaluated.len() {
        bail!("server returned the wrong number of tokens");
    }
    if !verify_issue(key, blinded, evaluated, proof) {
        bail!("token issuance proof failed — the server did not use its published key");
    }
    let mut acc = Vec::with_capacity(pending.len());
    let mut run = Scalar::from_u64(1);
    for p in &pending {
        acc.push(run);
        run = run.mul(&p.r);
    }
    let mut inv = run.invert();
    let mut inverses = vec![Scalar::from_u64(0); pending.len()];
    for i in (0..pending.len()).rev() {
        inverses[i] = inv.mul(&acc[i]);
        inv = inv.mul(&pending[i].r);
    }
    let unblinded: Vec<Point> = evaluated.iter().zip(&inverses).map(|(z, ri)| z.mul(ri)).collect();
    let ns = Point::compress_batch(&unblinded);
    Ok(pending.into_iter().zip(ns).map(|(p, n)| Token { epoch, window, t: p.t, n }).collect())
}

pub fn redeem_ok(k: &Scalar, epoch: u64, window: u64, t: &[u8; 32], n: &[u8; 32]) -> bool {
    crate::util::ct_eq(&token_point(epoch, window, t).mul(k).compress(), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_unblind_and_redeem() {
        let seed = [7u8; 32];
        let k = server_key(&seed, 3);
        let key = Point::mul_base(&k);
        let (pending, blinded) = prepare(3, 10, 8);
        let (evaluated, proof) = issue(&k, &blinded);
        let tokens = finish(3, 10, &key, pending, &blinded, &evaluated, &proof).unwrap();
        assert_eq!(tokens.len(), 8);
        for t in &tokens {
            assert!(redeem_ok(&k, 3, 10, &t.t, &t.n));
            assert!(!redeem_ok(&k, 4, 10, &t.t, &t.n), "bound to the epoch");
            assert!(!redeem_ok(&k, 3, 11, &t.t, &t.n), "bound to the window");
            assert!(!redeem_ok(&server_key(&seed, 4), 3, 10, &t.t, &t.n), "other key");
        }
        let forged = [9u8; 32];
        assert!(!redeem_ok(&k, 3, 10, &forged, &tokens[0].n));
    }

    #[test]
    fn issuance_with_an_unpublished_key_is_caught() {
        let published = Point::mul_base(&server_key(&[1; 32], 0));
        let tagging_key = server_key(&[2; 32], 0);
        let (pending, blinded) = prepare(0, 0, 4);
        let (evaluated, proof) = issue(&tagging_key, &blinded);
        assert!(finish(0, 0, &published, pending, &blinded, &evaluated, &proof).is_err());
    }

    #[test]
    fn one_wrong_evaluation_in_a_batch_is_caught() {
        let k = server_key(&[3; 32], 1);
        let key = Point::mul_base(&k);
        let (_, blinded) = prepare(1, 1, 5);
        let (mut evaluated, proof) = issue(&k, &blinded);
        evaluated[2] = blinded[2].mul(&Scalar::random());
        assert!(!verify_issue(&key, &blinded, &evaluated, &proof));
    }

    #[test]
    fn blinded_requests_reveal_nothing_about_tokens() {
        let k = server_key(&[4; 32], 0);
        let (pending, blinded) = prepare(0, 0, 2);
        let (evaluated, proof) = issue(&k, &blinded);
        let tokens = finish(0, 0, &Point::mul_base(&k), pending, &blinded, &evaluated, &proof).unwrap();
        for b in &blinded {
            for t in &tokens {
                assert_ne!(b.compress(), token_point(0, 0, &t.t).compress());
                assert_ne!(b.compress(), t.n);
            }
        }
    }
}
