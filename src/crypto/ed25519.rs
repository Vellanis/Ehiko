use super::blake3;
use super::field::{edwards_2d, edwards_d, sqrt_m1, Fe};
use super::sha512::sha512_parts;
use crate::bail;
use crate::util::Result;
use std::sync::OnceLock;

const L: [u64; 4] = [0x5812631a5cf5d3ed, 0x14def9dea2f79cd6, 0, 0x1000000000000000];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scalar(pub [u64; 4]);

fn sub4(a: &[u64; 4], b: &[u64; 4]) -> ([u64; 4], u64) {
    let mut r = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(borrow);
        r[i] = d2;
        borrow = (b1 | b2) as u64;
    }
    (r, borrow)
}

fn select4(a: &[u64; 4], b: &[u64; 4], choose_b: u64) -> [u64; 4] {
    let m = 0u64.wrapping_sub(choose_b);
    let mut r = [0u64; 4];
    for i in 0..4 {
        r[i] = (a[i] & !m) | (b[i] & m);
    }
    r
}

fn reduce_wide(x: &[u64; 8]) -> [u64; 4] {
    let mut r = [0u64; 4];
    for i in (0..512).rev() {
        let bit = (x[i / 64] >> (i % 64)) & 1;
        let top = r[3] >> 63;
        r[3] = (r[3] << 1) | (r[2] >> 63);
        r[2] = (r[2] << 1) | (r[1] >> 63);
        r[1] = (r[1] << 1) | (r[0] >> 63);
        r[0] = (r[0] << 1) | bit;
        debug_assert_eq!(top, 0);
        let (d, borrow) = sub4(&r, &L);
        r = select4(&r, &d, 1 - borrow);
    }
    r
}

impl Scalar {
    pub const ZERO: Scalar = Scalar([0; 4]);
    pub const ONE: Scalar = Scalar([1, 0, 0, 0]);

    pub fn from_u64(v: u64) -> Scalar {
        Scalar([v, 0, 0, 0])
    }

    pub fn from_bytes_wide(b: &[u8; 64]) -> Scalar {
        let mut x = [0u64; 8];
        for i in 0..8 {
            x[i] = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
        }
        Scalar(reduce_wide(&x))
    }

    pub fn from_bytes_mod_order(b: &[u8; 32]) -> Scalar {
        let mut w = [0u8; 64];
        w[..32].copy_from_slice(b);
        Scalar::from_bytes_wide(&w)
    }

    pub fn from_canonical(b: &[u8; 32]) -> Option<Scalar> {
        let mut x = [0u64; 4];
        for i in 0..4 {
            x[i] = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
        }
        let (_, borrow) = sub4(&x, &L);
        if borrow == 1 { Some(Scalar(x)) } else { None }
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        for i in 0..4 {
            out[8 * i..8 * i + 8].copy_from_slice(&self.0[i].to_le_bytes());
        }
        out
    }

    pub fn add(&self, o: &Scalar) -> Scalar {
        let mut r = [0u64; 4];
        let mut carry = 0u64;
        for i in 0..4 {
            let (s1, c1) = self.0[i].overflowing_add(o.0[i]);
            let (s2, c2) = s1.overflowing_add(carry);
            r[i] = s2;
            carry = (c1 | c2) as u64;
        }
        let (d, borrow) = sub4(&r, &L);
        Scalar(select4(&r, &d, 1 - borrow))
    }

    pub fn neg(&self) -> Scalar {
        let (d, _) = sub4(&L, &self.0);
        let is_zero = (self.0 == [0; 4]) as u64;
        Scalar(select4(&d, &[0; 4], is_zero))
    }

    pub fn sub(&self, o: &Scalar) -> Scalar {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Scalar) -> Scalar {
        let mut w = [0u128; 8];
        for i in 0..4 {
            let mut carry = 0u128;
            for j in 0..4 {
                let t = w[i + j] + (self.0[i] as u128) * (o.0[j] as u128) + carry;
                w[i + j] = t & 0xffff_ffff_ffff_ffff;
                carry = t >> 64;
            }
            w[i + 4] += carry;
        }
        let mut x = [0u64; 8];
        for i in 0..8 {
            x[i] = w[i] as u64;
        }
        Scalar(reduce_wide(&x))
    }

    pub fn invert(&self) -> Scalar {
        let (e, _) = sub4(&L, &[2, 0, 0, 0]);
        let mut r = Scalar::ONE;
        for i in (0..253).rev() {
            r = r.mul(&r);
            if (e[i / 64] >> (i % 64)) & 1 == 1 {
                r = r.mul(self);
            }
        }
        r
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }

    pub fn random() -> Scalar {
        let mut b = [0u8; 64];
        super::rng::fill(&mut b);
        Scalar::from_bytes_wide(&b)
    }

    pub fn hash(domain: &str, parts: &[&[u8]]) -> Scalar {
        let mut out = [0u8; 64];
        blake3::xof_parts(domain, parts, &mut out);
        Scalar::from_bytes_wide(&out)
    }

    fn nibble(&self, i: usize) -> usize {
        ((self.0[i / 16] >> ((i % 16) * 4)) & 15) as usize
    }
}

#[derive(Clone, Copy, Debug)]
struct Cached {
    ypx: Fe,
    ymx: Fe,
    z2: Fe,
    t2d: Fe,
}

impl Cached {
    fn pick(t: &[Cached; 16], n: usize) -> Cached {
        let mut r = t[0];
        for (j, e) in t.iter().enumerate().skip(1) {
            let c = j == n;
            r = Cached {
                ypx: Fe::select(&r.ypx, &e.ypx, c),
                ymx: Fe::select(&r.ymx, &e.ymx, c),
                z2: Fe::select(&r.z2, &e.z2, c),
                t2d: Fe::select(&r.t2d, &e.t2d, c),
            };
        }
        r
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl Point {
    pub fn identity() -> Point {
        Point { x: Fe::ZERO, y: Fe::ONE, z: Fe::ONE, t: Fe::ZERO }
    }

    pub fn basepoint() -> Point {
        static B: OnceLock<Point> = OnceLock::new();
        *B.get_or_init(|| {
            let mut enc = [0x66u8; 32];
            enc[0] = 0x58;
            Point::decompress(&enc).expect("basepoint")
        })
    }

    pub fn add(&self, o: &Point) -> Point {
        let a = self.y.sub(&self.x).mul(&o.y.sub(&o.x));
        let b = self.y.add(&self.x).mul(&o.y.add(&o.x));
        let c = self.t.mul(&edwards_2d()).mul(&o.t);
        let d = self.z.add(&self.z).mul(&o.z);
        let e = b.sub(&a);
        let f = d.sub(&c);
        let g = d.add(&c);
        let h = b.add(&a);
        Point { x: e.mul(&f), y: g.mul(&h), t: e.mul(&h), z: f.mul(&g) }
    }

    fn cached(&self) -> Cached {
        Cached { ypx: self.y.add(&self.x), ymx: self.y.sub(&self.x), z2: self.z.add(&self.z), t2d: self.t.mul(&edwards_2d()) }
    }

    #[inline(always)]
    fn add_cached(&self, c: &Cached) -> Point {
        let a = self.y.sub(&self.x).mul(&c.ymx);
        let b = self.y.add(&self.x).mul(&c.ypx);
        let cc = self.t.mul(&c.t2d);
        let d = self.z.mul(&c.z2);
        let e = b.sub(&a);
        let f = d.sub(&cc);
        let g = d.add(&cc);
        let h = b.add(&a);
        Point { x: e.mul(&f), y: g.mul(&h), t: e.mul(&h), z: f.mul(&g) }
    }

    #[inline(always)]
    fn double_partial(&self) -> Point {
        let a = self.x.square();
        let b = self.y.square();
        let zz = self.z.square();
        let c = zz.add(&zz);
        let e = self.x.add(&self.y).square().sub(&a).sub(&b);
        let g = b.sub(&a);
        let f = g.sub(&c);
        let h = a.neg().sub(&b);
        Point { x: e.mul(&f), y: g.mul(&h), t: Fe::ZERO, z: f.mul(&g) }
    }

    pub fn double(&self) -> Point {
        let a = self.x.square();
        let b = self.y.square();
        let zz = self.z.square();
        let c = zz.add(&zz);
        let e = self.x.add(&self.y).square().sub(&a).sub(&b);
        let g = b.sub(&a);
        let f = g.sub(&c);
        let h = a.neg().sub(&b);
        Point { x: e.mul(&f), y: g.mul(&h), t: e.mul(&h), z: f.mul(&g) }
    }

    pub fn neg(&self) -> Point {
        Point { x: self.x.neg(), y: self.y, z: self.z, t: self.t.neg() }
    }

    pub fn sub(&self, o: &Point) -> Point {
        self.add(&o.neg())
    }

    fn table(&self) -> [Cached; 16] {
        let mut p = Point::identity();
        let mut t = [p.cached(); 16];
        let c = self.cached();
        for e in t.iter_mut().skip(1) {
            p = p.add_cached(&c);
            *e = p.cached();
        }
        t
    }

    pub fn mul(&self, s: &Scalar) -> Point {
        let t = self.table();
        let mut r = Point::identity();
        for i in (0..64).rev() {
            r = r.double_partial().double_partial().double_partial().double();
            r = r.add_cached(&Cached::pick(&t, s.nibble(i)));
        }
        r
    }

    fn mul_bits(&self, k: &[u8; 32]) -> Point {
        let mut s = [0u64; 4];
        for i in 0..4 {
            s[i] = u64::from_le_bytes(k[8 * i..8 * i + 8].try_into().unwrap());
        }
        self.mul(&Scalar(s))
    }

    fn base_rows() -> &'static [[Cached; 16]] {
        static T: OnceLock<Vec<[Cached; 16]>> = OnceLock::new();
        T.get_or_init(|| {
            let mut rows = Vec::with_capacity(64);
            let mut b = Point::basepoint();
            for _ in 0..64 {
                rows.push(b.table());
                b = b.double().double().double().double();
            }
            rows
        })
    }

    pub fn mul_base(s: &Scalar) -> Point {
        let mut r = Point::identity();
        for (i, row) in Point::base_rows().iter().enumerate() {
            r = r.add_cached(&Cached::pick(row, s.nibble(i)));
        }
        r
    }

    pub fn vartime_double_mul(a: &Scalar, pa: &Point, b: &Scalar, pb: &Point) -> Point {
        Point::double_mul_tables(a, &pa.table(), b, &pb.table())
    }

    pub fn vartime_mul(&self, s: &Scalar) -> Point {
        let t = self.table();
        let mut r = Point::identity();
        for i in (0..64).rev() {
            r = r.double_partial().double_partial().double_partial().double();
            let n = s.nibble(i);
            if n != 0 {
                r = r.add_cached(&t[n]);
            }
        }
        r
    }

    pub fn vartime_double_mul_base(a: &Scalar, b: &Scalar, pb: &Point) -> Point {
        Point::double_mul_tables(a, &Point::base_rows()[0], b, &pb.table())
    }

    fn double_mul_tables(a: &Scalar, ta: &[Cached; 16], b: &Scalar, tb: &[Cached; 16]) -> Point {
        let mut r = Point::identity();
        for i in (0..64).rev() {
            r = r.double_partial().double_partial().double_partial().double();
            let na = a.nibble(i);
            if na != 0 {
                r = r.add_cached(&ta[na]);
            }
            let nb = b.nibble(i);
            if nb != 0 {
                r = r.add_cached(&tb[nb]);
            }
        }
        r
    }

    pub fn mul_by_cofactor(&self) -> Point {
        self.double().double().double()
    }

    pub fn is_identity(&self) -> bool {
        self.x.is_zero() && self.y.eq(&self.z)
    }

    pub fn eq(&self, o: &Point) -> bool {
        self.x.mul(&o.z).eq(&o.x.mul(&self.z)) && self.y.mul(&o.z).eq(&o.y.mul(&self.z))
    }

    pub fn is_torsion_free(&self) -> bool {
        let mut s = [0u64; 4];
        s.copy_from_slice(&L);
        let mut r = Point::identity();
        for i in (0..253).rev() {
            r = r.double();
            if (s[i / 64] >> (i % 64)) & 1 == 1 {
                r = r.add(self);
            }
        }
        r.is_identity()
    }

    pub fn compress(&self) -> [u8; 32] {
        let zi = self.z.invert();
        let x = self.x.mul(&zi);
        let y = self.y.mul(&zi);
        let mut out = y.to_bytes();
        out[31] |= (x.is_negative() as u8) << 7;
        out
    }

    pub fn compress_batch(ps: &[Point]) -> Vec<[u8; 32]> {
        if ps.is_empty() {
            return Vec::new();
        }
        let mut acc = Vec::with_capacity(ps.len());
        let mut run = Fe::ONE;
        for p in ps {
            acc.push(run);
            run = run.mul(&p.z);
        }
        let mut inv = run.invert();
        let mut out = vec![[0u8; 32]; ps.len()];
        for i in (0..ps.len()).rev() {
            let zi = inv.mul(&acc[i]);
            inv = inv.mul(&ps[i].z);
            let x = ps[i].x.mul(&zi);
            let mut o = ps[i].y.mul(&zi).to_bytes();
            o[31] |= (x.is_negative() as u8) << 7;
            out[i] = o;
        }
        out
    }

    pub fn decompress(enc: &[u8; 32]) -> Option<Point> {
        let sign = enc[31] >> 7;
        let mut yb = *enc;
        yb[31] &= 0x7f;
        let y = Fe::from_bytes(&yb);
        if y.to_bytes() != yb {
            return None;
        }
        let yy = y.square();
        let u = yy.sub(&Fe::ONE);
        let v = edwards_d().mul(&yy).add(&Fe::ONE);
        let v3 = v.square().mul(&v);
        let v7 = v3.square().mul(&v);
        let mut x = u.mul(&v3).mul(&u.mul(&v7).pow_p58());
        let vxx = v.mul(&x.square());
        if vxx.eq(&u) {
        } else if vxx.eq(&u.neg()) {
            x = x.mul(&sqrt_m1());
        } else {
            return None;
        }
        if x.is_zero() && sign == 1 {
            return None;
        }
        if x.is_negative() as u8 != sign {
            x = x.neg();
        }
        Some(Point { x, y, z: Fe::ONE, t: x.mul(&y) })
    }

    pub fn decode_checked(enc: &[u8; 32]) -> Result<Point> {
        match Point::decompress(enc) {
            Some(p) if p.is_torsion_free() && !p.is_identity() => Ok(p),
            Some(_) => bail!("point not in prime-order subgroup"),
            None => bail!("invalid point encoding"),
        }
    }

    pub fn hash(domain: &str, parts: &[&[u8]]) -> Point {
        for ctr in 0u32.. {
            let c = ctr.to_le_bytes();
            let mut all: Vec<&[u8]> = parts.to_vec();
            all.push(&c);
            let candidate = blake3::hash_parts(domain, &all);
            if let Some(p) = Point::decompress(&candidate) {
                let q = p.mul_by_cofactor();
                if !q.is_identity() {
                    return q;
                }
            }
        }
        unreachable!()
    }
}

pub fn generator_h() -> Point {
    static H: OnceLock<Point> = OnceLock::new();
    *H.get_or_init(|| Point::hash("ehiko 2026 generator H", &[]))
}

#[derive(Clone)]
pub struct SigningKey {
    seed: [u8; 32],
    scalar_bits: [u8; 32],
    scalar: Scalar,
    prefix: [u8; 32],
    pub public: [u8; 32],
}

impl Drop for SigningKey {
    fn drop(&mut self) {
        crate::util::wipe(&mut self.seed);
        crate::util::wipe(&mut self.scalar_bits);
        crate::util::wipe(&mut self.prefix);
    }
}

impl SigningKey {
    pub fn from_seed(seed: &[u8; 32]) -> SigningKey {
        let h = sha512_parts(&[seed]);
        let mut a: [u8; 32] = h[..32].try_into().unwrap();
        a[0] &= 248;
        a[31] &= 127;
        a[31] |= 64;
        let public = Point::basepoint().mul_bits(&a).compress();
        SigningKey {
            seed: *seed,
            scalar_bits: a,
            scalar: Scalar::from_bytes_mod_order(&a),
            prefix: h[32..].try_into().unwrap(),
            public,
        }
    }

    pub fn generate() -> SigningKey {
        let mut seed = [0u8; 32];
        super::rng::fill(&mut seed);
        SigningKey::from_seed(&seed)
    }

    pub fn seed(&self) -> [u8; 32] {
        self.seed
    }

    pub fn scalar(&self) -> Scalar {
        self.scalar
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let r = Scalar::from_bytes_wide(&sha512_parts(&[&self.prefix, msg]));
        let rp = Point::mul_base(&r).compress();
        let k = Scalar::from_bytes_wide(&sha512_parts(&[&rp, &self.public, msg]));
        let s = r.add(&k.mul(&self.scalar));
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&rp);
        sig[32..].copy_from_slice(&s.to_bytes());
        sig
    }
}

pub fn verify(public: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let s = match Scalar::from_canonical(sig[32..].try_into().unwrap()) {
        Some(s) => s,
        None => return false,
    };
    let a = match Point::decompress(public) {
        Some(a) => a,
        None => return false,
    };
    let r_enc: [u8; 32] = sig[..32].try_into().unwrap();
    let k = Scalar::from_bytes_wide(&sha512_parts(&[&r_enc, public, msg]));
    let rp = Point::vartime_double_mul(&s, &Point::basepoint(), &k.neg(), &a);
    rp.compress() == r_enc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{hex, unhex};

    fn arr<const N: usize>(s: &str) -> [u8; N] {
        unhex(s).unwrap().try_into().unwrap()
    }

    #[test]
    fn rfc8032_test1_and_2() {
        let k = SigningKey::from_seed(&arr("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"));
        assert_eq!(hex(&k.public), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig = k.sign(b"");
        assert_eq!(hex(&sig), "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
        assert!(verify(&k.public, b"", &sig));

        let k2 = SigningKey::from_seed(&arr("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb"));
        assert_eq!(hex(&k2.public), "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let sig2 = k2.sign(&[0x72]);
        assert_eq!(hex(&sig2), "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00");
        assert!(verify(&k2.public, &[0x72], &sig2));
        assert!(!verify(&k2.public, &[0x73], &sig2));
        assert!(!verify(&k.public, &[0x72], &sig2));
    }

    #[test]
    fn group_laws() {
        let b = Point::basepoint();
        assert!(b.double().eq(&b.add(&b)));
        let a = Scalar::random();
        let c = Scalar::random();
        assert!(Point::mul_base(&a.add(&c)).eq(&Point::mul_base(&a).add(&Point::mul_base(&c))));
        assert!(Point::mul_base(&a.mul(&c)).eq(&Point::mul_base(&c).mul(&a)));
        assert!(Point::vartime_double_mul(&a, &b, &c, &generator_h())
            .eq(&Point::mul_base(&a).add(&generator_h().mul(&c))));
        assert!(b.is_torsion_free());
        assert!(generator_h().is_torsion_free());
        let p = Point::mul_base(&a);
        assert!(Point::decompress(&p.compress()).unwrap().eq(&p));
        for _ in 0..20 {
            let k = Scalar::random();
            assert!(Point::mul_base(&k).eq(&b.mul(&k)));
            assert!(generator_h().vartime_mul(&k).eq(&generator_h().mul(&k)));
            assert!(Point::mul_base(&k).eq(&Point::vartime_double_mul(&k, &b, &Scalar::from_u64(0), &b)));
        }
        let edge = Scalar::from_u64(0).sub(&Scalar::from_u64(1));
        assert!(Point::mul_base(&edge).add(&b).is_identity());
        assert!(Point::mul_base(&Scalar::from_u64(0)).is_identity());
        let pts: Vec<Point> = (0..5).map(|_| Point::mul_base(&Scalar::random()).add(&generator_h())).collect();
        assert_eq!(Point::compress_batch(&pts), pts.iter().map(|p| p.compress()).collect::<Vec<_>>());
        let (u, v) = (Scalar::random(), Scalar::random());
        assert!(Point::vartime_double_mul_base(&u, &v, &generator_h()).eq(&Point::vartime_double_mul(&u, &b, &v, &generator_h())));
        let x = Fe::from_bytes(&[0xff; 32]);
        assert!(x.square().eq(&x.mul(&x)));
    }

    #[test]
    fn scalar_field() {
        let a = Scalar::random();
        assert_eq!(a.mul(&a.invert()), Scalar::ONE);
        assert_eq!(a.add(&a.neg()), Scalar::ZERO);
        assert!(Scalar::from_canonical(&[0xff; 32]).is_none());
    }

    #[test]
    fn small_order_point_rejected() {
        let mut enc = Fe::ONE.neg().to_bytes();
        enc[31] &= 0x7f;
        let p = Point::decompress(&enc).unwrap();
        assert!(!p.is_torsion_free() || p.is_identity());
        assert!(Point::decode_checked(&enc).is_err());
    }
}
