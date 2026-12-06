use super::blake3::Hasher;
use super::{Point, Scalar};
use crate::bail;
use crate::util::Result;

pub struct Deal {
    pub commitments: Vec<Point>,
    pub shares: Vec<Scalar>,
}

fn eval(coeffs: &[Scalar], x: u32) -> Scalar {
    let xs = Scalar::from_u64(x as u64);
    let mut acc = Scalar::ZERO;
    for c in coeffs.iter().rev() {
        acc = acc.mul(&xs).add(c);
    }
    acc
}

pub fn deal(threshold: usize, n: usize) -> Deal {
    assert!(threshold >= 1 && threshold <= n);
    let coeffs: Vec<Scalar> = (0..threshold).map(|_| Scalar::random()).collect();
    Deal {
        commitments: coeffs.iter().map(Point::mul_base).collect(),
        shares: (1..=n as u32).map(|i| eval(&coeffs, i)).collect(),
    }
}

fn commit_eval(commitments: &[Point], index: u32) -> Point {
    let x = Scalar::from_u64(index as u64);
    let mut acc = Point::identity();
    for c in commitments.iter().rev() {
        acc = acc.mul(&x).add(c);
    }
    acc
}

pub fn verify_share(commitments: &[Point], index: u32, share: &Scalar) -> bool {
    Point::mul_base(share).eq(&commit_eval(commitments, index))
}

pub fn group_key(all: &[Vec<Point>]) -> Point {
    all.iter().fold(Point::identity(), |acc, c| acc.add(&c[0]))
}

pub fn verification_share(all: &[Vec<Point>], index: u32) -> Point {
    all.iter().fold(Point::identity(), |acc, c| acc.add(&commit_eval(c, index)))
}

#[derive(Clone, Debug)]
pub struct Dleq {
    pub c: Scalar,
    pub z: Scalar,
}

fn dleq_challenge(ctx: &[u8], pts: &[&Point]) -> Scalar {
    let mut h = Hasher::new_derive_key("ehiko 2026 dleq");
    h.update(&(ctx.len() as u64).to_le_bytes()).update(ctx);
    for p in pts {
        h.update(&p.compress());
    }
    let mut out = [0u8; 64];
    h.finalize_xof(&mut out);
    Scalar::from_bytes_wide(&out)
}

pub fn dleq_prove(ctx: &[u8], x: &Scalar, g1: &Point, g2: &Point) -> Dleq {
    let h1 = g1.mul(x);
    let h2 = g2.mul(x);
    let w = Scalar::random();
    let t1 = g1.mul(&w);
    let t2 = g2.mul(&w);
    let c = dleq_challenge(ctx, &[g1, &h1, g2, &h2, &t1, &t2]);
    Dleq { c, z: w.sub(&c.mul(x)) }
}

pub fn dleq_verify(ctx: &[u8], g1: &Point, h1: &Point, g2: &Point, h2: &Point, p: &Dleq) -> bool {
    let t1 = Point::vartime_double_mul(&p.z, g1, &p.c, h1);
    let t2 = Point::vartime_double_mul(&p.z, g2, &p.c, h2);
    dleq_challenge(ctx, &[g1, h1, g2, h2, &t1, &t2]) == p.c
}

pub fn partial_decrypt(ctx: &[u8], share: &Scalar, c1: &Point) -> (Point, Dleq) {
    (c1.mul(share), dleq_prove(ctx, share, &Point::basepoint(), c1))
}

pub fn verify_partial(ctx: &[u8], vshare: &Point, c1: &Point, d: &Point, p: &Dleq) -> bool {
    dleq_verify(ctx, &Point::basepoint(), vshare, c1, d, p)
}

pub fn combine(parts: &[(u32, Point)]) -> Result<Point> {
    let mut seen = std::collections::HashSet::new();
    for (i, _) in parts {
        if *i == 0 || !seen.insert(*i) {
            bail!("bad or duplicate share index");
        }
    }
    let mut acc = Point::identity();
    for (i, d) in parts {
        let xi = Scalar::from_u64(*i as u64);
        let mut num = Scalar::ONE;
        let mut den = Scalar::ONE;
        for (j, _) in parts {
            if j != i {
                let xj = Scalar::from_u64(*j as u64);
                num = num.mul(&xj);
                den = den.mul(&xj.sub(&xi));
            }
        }
        acc = acc.add(&d.mul(&num.mul(&den.invert())));
    }
    Ok(acc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dkg_and_threshold_open() {
        let (k, n) = (2usize, 3usize);
        let deals: Vec<Deal> = (0..n).map(|_| deal(k, n)).collect();
        let commits: Vec<Vec<Point>> = deals.iter().map(|d| d.commitments.clone()).collect();
        let shares: Vec<Scalar> = (1..=n as u32)
            .map(|i| {
                deals.iter().fold(Scalar::ZERO, |acc, d| {
                    assert!(verify_share(&d.commitments, i, &d.shares[i as usize - 1]));
                    acc.add(&d.shares[i as usize - 1])
                })
            })
            .collect();
        let a = group_key(&commits);
        let member = Point::mul_base(&Scalar::random());
        let r = Scalar::random();
        let (c1, c2) = (Point::mul_base(&r), member.add(&a.mul(&r)));
        let mut parts = vec![];
        for i in [1u32, 3] {
            let (d, proof) = partial_decrypt(b"req", &shares[i as usize - 1], &c1);
            assert!(verify_partial(b"req", &verification_share(&commits, i), &c1, &d, &proof));
            parts.push((i, d));
        }
        assert!(c2.sub(&combine(&parts).unwrap()).eq(&member));
        assert!(!c2.sub(&combine(&parts[..1]).unwrap()).eq(&member));
        let (d, proof) = partial_decrypt(b"req", &Scalar::random(), &c1);
        assert!(!verify_partial(b"req", &verification_share(&commits, 2), &c1, &d, &proof));
    }
}
