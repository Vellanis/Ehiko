use super::blake3::Hasher;
use super::{Point, Scalar};
use crate::bail;
use crate::util::{Dec, Enc, Result};

#[derive(Clone, Debug)]
pub struct RingProof {
    pub c0: Scalar,
    pub s: Vec<Scalar>,
    pub t: Vec<Scalar>,
    pub tags: Vec<Point>,
    pub audit: Option<(Point, Point)>,
}

pub fn tag_base(context: &[u8]) -> Point {
    Point::hash("ehiko 2026 ring tag base", &[context])
}

struct Transcript {
    prefix: Hasher,
}

impl Transcript {
    fn new(msg: &[u8], ring: &[Point], bases: &[Point], tags: &[Point], audit: &Option<(Point, Point)>, auditor: Option<&Point>) -> Self {
        let mut h = Hasher::new_derive_key("ehiko 2026 ring challenge");
        h.update(&(msg.len() as u64).to_le_bytes()).update(msg);
        h.update(&(ring.len() as u64).to_le_bytes());
        for c in Point::compress_batch(ring) {
            h.update(&c);
        }
        h.update(&(bases.len() as u64).to_le_bytes());
        for (b, t) in bases.iter().zip(tags) {
            h.update(&b.compress()).update(&t.compress());
        }
        match (audit, auditor) {
            (Some((c1, c2)), Some(a)) => {
                h.update(&[1]).update(&a.compress()).update(&c1.compress()).update(&c2.compress());
            }
            _ => {
                h.update(&[0]);
            }
        }
        Transcript { prefix: h }
    }

    fn challenge(&self, i: usize, commits: &[Point]) -> Scalar {
        let mut h = self.prefix.clone();
        h.update(&(i as u64).to_le_bytes());
        for c in Point::compress_batch(commits) {
            h.update(&c);
        }
        let mut out = [0u8; 64];
        h.finalize_xof(&mut out);
        Scalar::from_bytes_wide(&out)
    }
}

pub fn sign(
    msg: &[u8],
    ring: &[Point],
    index: usize,
    secret: &Scalar,
    bases: &[Point],
    auditor: Option<&Point>,
) -> Result<RingProof> {
    let n = ring.len();
    if n == 0 || index >= n {
        bail!("signer not in ring");
    }
    if !Point::mul_base(secret).eq(&ring[index]) {
        bail!("secret does not match ring key");
    }
    let tags: Vec<Point> = bases.iter().map(|b| b.mul(secret)).collect();
    let (audit, r) = match auditor {
        Some(a) => {
            let r = Scalar::random();
            (Some((Point::mul_base(&r), ring[index].add(&a.mul(&r)))), Some(r))
        }
        None => (None, None),
    };
    let tr = Transcript::new(msg, ring, bases, &tags, &audit, auditor);

    let alpha = Scalar::random();
    let beta = Scalar::random();
    let mut c = vec![Scalar::ZERO; n];
    let mut s = vec![Scalar::ZERO; n];
    let mut t = vec![Scalar::ZERO; if auditor.is_some() { n } else { 0 }];

    let mut commits = vec![Point::mul_base(&alpha)];
    commits.extend(bases.iter().map(|b| b.mul(&alpha)));
    if let Some(a) = auditor {
        commits.push(Point::mul_base(&beta));
        commits.push(a.mul(&beta));
    }
    c[(index + 1) % n] = tr.challenge(index, &commits);

    let mut i = (index + 1) % n;
    while i != index {
        s[i] = Scalar::random();
        let mut cm = vec![Point::vartime_double_mul_base(&s[i], &c[i], &ring[i])];
        for (b, tag) in bases.iter().zip(&tags) {
            cm.push(Point::vartime_double_mul(&s[i], b, &c[i], tag));
        }
        if let (Some(a), Some((c1, c2))) = (auditor, &audit) {
            t[i] = Scalar::random();
            cm.push(Point::vartime_double_mul_base(&t[i], &c[i], c1));
            cm.push(Point::vartime_double_mul(&t[i], a, &c[i], &c2.sub(&ring[i])));
        }
        c[(i + 1) % n] = tr.challenge(i, &cm);
        i = (i + 1) % n;
    }
    s[index] = alpha.sub(&c[index].mul(secret));
    if let Some(r) = r {
        t[index] = beta.sub(&c[index].mul(&r));
    }
    Ok(RingProof { c0: c[0], s, t, tags, audit })
}

pub fn verify(msg: &[u8], ring: &[Point], bases: &[Point], auditor: Option<&Point>, p: &RingProof) -> bool {
    verify_impl(msg, ring, bases, auditor, p, true)
}

fn verify_impl(msg: &[u8], ring: &[Point], bases: &[Point], auditor: Option<&Point>, p: &RingProof, check_torsion: bool) -> bool {
    let n = ring.len();
    if n == 0 || p.s.len() != n || p.tags.len() != bases.len() {
        return false;
    }
    if auditor.is_some() != p.audit.is_some() || (auditor.is_some() && p.t.len() != n) {
        return false;
    }
    if check_torsion && p.tags.iter().any(|t| t.is_identity() || !t.is_torsion_free()) {
        return false;
    }
    if let Some((c1, c2)) = &p.audit {
        if !c1.is_torsion_free() || !c2.is_torsion_free() {
            return false;
        }
    }
    let tr = Transcript::new(msg, ring, bases, &p.tags, &p.audit, auditor);
    let mut c = p.c0;
    for i in 0..n {
        let mut cm = vec![Point::vartime_double_mul_base(&p.s[i], &c, &ring[i])];
        for (b, tag) in bases.iter().zip(&p.tags) {
            cm.push(Point::vartime_double_mul(&p.s[i], b, &c, tag));
        }
        if let (Some(a), Some((c1, c2))) = (auditor, &p.audit) {
            cm.push(Point::vartime_double_mul_base(&p.t[i], &c, c1));
            cm.push(Point::vartime_double_mul(&p.t[i], a, &c, &c2.sub(&ring[i])));
        }
        c = tr.challenge(i, &cm);
    }
    c == p.c0
}

impl RingProof {
    pub fn encode(&self, e: &mut Enc) {
        e.raw(&self.c0.to_bytes());
        e.u32(self.s.len() as u32);
        for x in &self.s {
            e.raw(&x.to_bytes());
        }
        e.u32(self.t.len() as u32);
        for x in &self.t {
            e.raw(&x.to_bytes());
        }
        e.u32(self.tags.len() as u32);
        for x in &self.tags {
            e.raw(&x.compress());
        }
        match &self.audit {
            Some((a, b)) => {
                e.u8(1).raw(&a.compress()).raw(&b.compress());
            }
            None => {
                e.u8(0);
            }
        }
    }

    pub fn decode(d: &mut Dec) -> Result<RingProof> {
        let sc = |d: &mut Dec| -> Result<Scalar> {
            Scalar::from_canonical(&d.arr32()?).ok_or_else(|| crate::err!("non-canonical scalar"))
        };
        let pt = |d: &mut Dec| -> Result<Point> {
            Point::decompress(&d.arr32()?).ok_or_else(|| crate::err!("bad point"))
        };
        let c0 = sc(d)?;
        let n = d.u32()? as usize;
        if n > 100_000 {
            bail!("ring too large");
        }
        let s = (0..n).map(|_| sc(d)).collect::<Result<Vec<_>>>()?;
        let nt = d.u32()? as usize;
        if nt != 0 && nt != n {
            bail!("bad audit responses");
        }
        let t = (0..nt).map(|_| sc(d)).collect::<Result<Vec<_>>>()?;
        let k = d.u32()? as usize;
        if k > 64 {
            bail!("too many tags");
        }
        let tags = (0..k).map(|_| pt(d)).collect::<Result<Vec<_>>>()?;
        let audit = match d.u8()? {
            0 => None,
            _ => Some((pt(d)?, pt(d)?)),
        };
        Ok(RingProof { c0, s, t, tags, audit })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut e = Enc::new();
        self.encode(&mut e);
        e.finish()
    }

    pub fn tag_id(&self, j: usize) -> [u8; 32] {
        self.tags[j].compress()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(n: usize) -> (Vec<Scalar>, Vec<Point>) {
        let sk: Vec<Scalar> = (0..n).map(|_| Scalar::random()).collect();
        let pk = sk.iter().map(Point::mul_base).collect();
        (sk, pk)
    }

    #[test]
    fn sign_verify_and_tamper() {
        let (sk, pk) = ring(5);
        let bases = vec![tag_base(b"vote/abc")];
        let p = sign(b"hello", &pk, 3, &sk[3], &bases, None).unwrap();
        assert!(verify(b"hello", &pk, &bases, None, &p));
        assert!(!verify(b"hellp", &pk, &bases, None, &p));
        assert!(!verify(b"hello", &pk, &[tag_base(b"vote/abd")], None, &p));
        let q = RingProof::decode(&mut Dec::new(&p.to_bytes())).unwrap();
        assert!(verify(b"hello", &pk, &bases, None, &q));
        let outsider = Scalar::random();
        assert!(sign(b"x", &pk, 0, &outsider, &bases, None).is_err());
    }

    #[test]
    fn linkable_within_context_unlinkable_across() {
        let (sk, pk) = ring(4);
        let vote = vec![tag_base(b"vote/v1")];
        let a = sign(b"m1", &pk, 1, &sk[1], &vote, None).unwrap();
        let b = sign(b"m2", &pk, 1, &sk[1], &vote, None).unwrap();
        let c = sign(b"m3", &pk, 2, &sk[2], &vote, None).unwrap();
        assert_eq!(a.tag_id(0), b.tag_id(0), "same member, same context links");
        assert_ne!(a.tag_id(0), c.tag_id(0), "different members differ");
        let like = vec![tag_base(b"like/v1")];
        let d = sign(b"m4", &pk, 1, &sk[1], &like, None).unwrap();
        assert_ne!(a.tag_id(0), d.tag_id(0), "same member, other context unlinkable");
    }

    #[test]
    fn audit_ciphertext_opens_to_signer() {
        let (sk, pk) = ring(6);
        let a_sk = Scalar::random();
        let a_pk = Point::mul_base(&a_sk);
        let bases = vec![tag_base(b"thread/t")];
        let p = sign(b"comment", &pk, 4, &sk[4], &bases, Some(&a_pk)).unwrap();
        assert!(verify(b"comment", &pk, &bases, Some(&a_pk), &p));
        assert!(!verify(b"comment", &pk, &bases, None, &p));
        let (c1, c2) = p.audit.unwrap();
        let opened = c2.sub(&c1.mul(&a_sk));
        assert!(opened.eq(&pk[4]));
    }

    #[test]
    fn audit_cannot_point_at_someone_else() {
        let (sk, pk) = ring(3);
        let a_pk = Point::mul_base(&Scalar::random());
        let bases = vec![tag_base(b"c")];
        let mut p = sign(b"m", &pk, 2, &sk[2], &bases, Some(&a_pk)).unwrap();
        let (c1, c2) = p.audit.unwrap();
        p.audit = Some((c1, c2.sub(&pk[2]).add(&pk[0])));
        assert!(!verify(b"m", &pk, &bases, Some(&a_pk), &p));
    }

    #[test]
    fn forged_nullifier_attack_needs_subgroup_check() {
        let (sk, pk) = ring(3);
        let base = tag_base(b"vote/x");
        let mut enc = super::super::field::Fe::ONE.neg().to_bytes();
        enc[31] &= 0x7f;
        let torsion = Point::decompress(&enc).unwrap();
        let honest = base.mul(&sk[0]);
        let forged_tag = honest.add(&torsion);
        let g = Point::basepoint();
        let forged = loop {
            let tags = vec![forged_tag];
            let tr = Transcript::new(b"m", &pk, &[base], &tags, &None, None);
            let alpha = Scalar::random();
            let mut c = vec![Scalar::ZERO; 3];
            let mut s = vec![Scalar::ZERO; 3];
            c[1] = tr.challenge(0, &[Point::mul_base(&alpha), base.mul(&alpha)]);
            for i in [1usize, 2] {
                s[i] = Scalar::random();
                let cm = [Point::vartime_double_mul(&s[i], &g, &c[i], &pk[i]),
                          Point::vartime_double_mul(&s[i], &base, &c[i], &forged_tag)];
                c[(i + 1) % 3] = tr.challenge(i, &cm);
            }
            s[0] = alpha.sub(&c[0].mul(&sk[0]));
            let p = RingProof { c0: c[0], s, t: vec![], tags, audit: None };
            if verify_impl(b"m", &pk, &[base], None, &p, false) {
                break p;
            }
        };
        assert_ne!(forged.tag_id(0), honest.compress(), "attacker got a fresh nullifier");
        assert!(!verify(b"m", &pk, &[base], None, &forged), "subgroup check must reject it");
    }

    #[test]
    fn small_order_tag_rejected() {
        let (sk, pk) = ring(3);
        let bases = vec![tag_base(b"vote/x")];
        let mut p = sign(b"m", &pk, 0, &sk[0], &bases, None).unwrap();
        let mut enc = super::super::field::Fe::ONE.neg().to_bytes();
        enc[31] &= 0x7f;
        let torsion = Point::decompress(&enc).unwrap();
        p.tags[0] = p.tags[0].add(&torsion);
        assert!(!verify(b"m", &pk, &bases, None, &p));
    }
}
