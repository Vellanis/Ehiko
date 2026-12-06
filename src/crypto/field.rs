const MASK: u64 = (1 << 51) - 1;

#[derive(Clone, Copy, Debug)]
pub struct Fe(pub [u64; 5]);

impl Fe {
    pub const ZERO: Fe = Fe([0; 5]);
    pub const ONE: Fe = Fe([1, 0, 0, 0, 0]);

    pub fn from_u64(v: u64) -> Fe {
        Fe([v & MASK, v >> 51, 0, 0, 0])
    }

    pub fn from_bytes(b: &[u8; 32]) -> Fe {
        let l = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        Fe([
            l(0) & MASK,
            (l(6) >> 3) & MASK,
            (l(12) >> 6) & MASK,
            (l(19) >> 1) & MASK,
            (l(24) >> 12) & MASK,
        ])
    }

    fn carry(mut h: [u64; 5]) -> [u64; 5] {
        for _ in 0..2 {
            let c0 = h[0] >> 51;
            h[0] &= MASK;
            h[1] += c0;
            let c1 = h[1] >> 51;
            h[1] &= MASK;
            h[2] += c1;
            let c2 = h[2] >> 51;
            h[2] &= MASK;
            h[3] += c2;
            let c3 = h[3] >> 51;
            h[3] &= MASK;
            h[4] += c3;
            let c4 = h[4] >> 51;
            h[4] &= MASK;
            h[0] += c4 * 19;
        }
        h
    }

    #[inline(always)]
    fn carry1(mut h: [u64; 5]) -> [u64; 5] {
        let c0 = h[0] >> 51;
        h[0] &= MASK;
        h[1] += c0;
        let c1 = h[1] >> 51;
        h[1] &= MASK;
        h[2] += c1;
        let c2 = h[2] >> 51;
        h[2] &= MASK;
        h[3] += c2;
        let c3 = h[3] >> 51;
        h[3] &= MASK;
        h[4] += c3;
        let c4 = h[4] >> 51;
        h[4] &= MASK;
        h[0] += c4 * 19;
        h
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        let mut h = Fe::carry(self.0);
        let mut q = (h[0] + 19) >> 51;
        q = (h[1] + q) >> 51;
        q = (h[2] + q) >> 51;
        q = (h[3] + q) >> 51;
        q = (h[4] + q) >> 51;
        h[0] += 19 * q;
        h[1] += h[0] >> 51;
        h[0] &= MASK;
        h[2] += h[1] >> 51;
        h[1] &= MASK;
        h[3] += h[2] >> 51;
        h[2] &= MASK;
        h[4] += h[3] >> 51;
        h[3] &= MASK;
        h[4] &= MASK;
        let w = [
            h[0] | (h[1] << 51),
            (h[1] >> 13) | (h[2] << 38),
            (h[2] >> 26) | (h[3] << 25),
            (h[3] >> 39) | (h[4] << 12),
        ];
        let mut out = [0u8; 32];
        for i in 0..4 {
            out[8 * i..8 * i + 8].copy_from_slice(&w[i].to_le_bytes());
        }
        out
    }

    pub fn add(&self, o: &Fe) -> Fe {
        let a = self.0;
        let b = o.0;
        Fe(Fe::carry1([a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3], a[4] + b[4]]))
    }

    pub fn sub(&self, o: &Fe) -> Fe {
        const P4_0: u64 = 4 * ((1 << 51) - 19);
        const P4_I: u64 = 4 * ((1 << 51) - 1);
        let a = self.0;
        let b = o.0;
        Fe(Fe::carry1([
            a[0] + P4_0 - b[0],
            a[1] + P4_I - b[1],
            a[2] + P4_I - b[2],
            a[3] + P4_I - b[3],
            a[4] + P4_I - b[4],
        ]))
    }

    pub fn neg(&self) -> Fe {
        Fe::ZERO.sub(self)
    }

    pub fn mul(&self, o: &Fe) -> Fe {
        let a = self.0;
        let b = o.0;
        let m = |x: u64, y: u64| (x as u128) * (y as u128);
        let b1 = b[1] * 19;
        let b2 = b[2] * 19;
        let b3 = b[3] * 19;
        let b4 = b[4] * 19;
        let c0 = m(a[0], b[0]) + m(a[1], b4) + m(a[2], b3) + m(a[3], b2) + m(a[4], b1);
        let mut c1 = m(a[0], b[1]) + m(a[1], b[0]) + m(a[2], b4) + m(a[3], b3) + m(a[4], b2);
        let mut c2 = m(a[0], b[2]) + m(a[1], b[1]) + m(a[2], b[0]) + m(a[3], b4) + m(a[4], b3);
        let mut c3 = m(a[0], b[3]) + m(a[1], b[2]) + m(a[2], b[1]) + m(a[3], b[0]) + m(a[4], b4);
        let mut c4 = m(a[0], b[4]) + m(a[1], b[3]) + m(a[2], b[2]) + m(a[3], b[1]) + m(a[4], b[0]);
        let mut r = [0u64; 5];
        c1 += c0 >> 51;
        r[0] = (c0 as u64) & MASK;
        c2 += c1 >> 51;
        r[1] = (c1 as u64) & MASK;
        c3 += c2 >> 51;
        r[2] = (c2 as u64) & MASK;
        c4 += c3 >> 51;
        r[3] = (c3 as u64) & MASK;
        let carry = (c4 >> 51) as u64;
        r[4] = (c4 as u64) & MASK;
        r[0] += carry * 19;
        r[1] += r[0] >> 51;
        r[0] &= MASK;
        Fe(r)
    }

    pub fn square(&self) -> Fe {
        let a = self.0;
        let m = |x: u64, y: u64| (x as u128) * (y as u128);
        let d0 = a[0] * 2;
        let d1 = a[1] * 2;
        let a3_19 = a[3] * 19;
        let a4_19 = a[4] * 19;
        let c0 = m(a[0], a[0]) + m(d1, a4_19) + m(a[2] * 2, a3_19);
        let mut c1 = m(d0, a[1]) + m(a[2] * 2, a4_19) + m(a[3], a3_19);
        let mut c2 = m(d0, a[2]) + m(a[1], a[1]) + m(a[3] * 2, a4_19);
        let mut c3 = m(d0, a[3]) + m(d1, a[2]) + m(a[4], a4_19);
        let mut c4 = m(d0, a[4]) + m(d1, a[3]) + m(a[2], a[2]);
        let mut r = [0u64; 5];
        c1 += c0 >> 51;
        r[0] = (c0 as u64) & MASK;
        c2 += c1 >> 51;
        r[1] = (c1 as u64) & MASK;
        c3 += c2 >> 51;
        r[2] = (c2 as u64) & MASK;
        c4 += c3 >> 51;
        r[3] = (c3 as u64) & MASK;
        let carry = (c4 >> 51) as u64;
        r[4] = (c4 as u64) & MASK;
        r[0] += carry * 19;
        r[1] += r[0] >> 51;
        r[0] &= MASK;
        Fe(r)
    }

    pub fn pow2k(&self, k: u32) -> Fe {
        let mut x = *self;
        for _ in 0..k {
            x = x.square();
        }
        x
    }

    fn pow22501(&self) -> (Fe, Fe) {
        let t0 = self.square();
        let t1 = t0.square().square();
        let t2 = self.mul(&t1);
        let t3 = t0.mul(&t2);
        let t4 = t3.square();
        let t5 = t2.mul(&t4);
        let t7 = t5.pow2k(5).mul(&t5);
        let t9 = t7.pow2k(10).mul(&t7);
        let t11 = t9.pow2k(20).mul(&t9);
        let t13 = t11.pow2k(10).mul(&t7);
        let t15 = t13.pow2k(50).mul(&t13);
        let t17 = t15.pow2k(100).mul(&t15);
        let t19 = t17.pow2k(50).mul(&t13);
        (t19, t3)
    }

    pub fn invert(&self) -> Fe {
        let (t19, t3) = self.pow22501();
        t19.pow2k(5).mul(&t3)
    }

    pub fn pow_p58(&self) -> Fe {
        let (t19, _) = self.pow22501();
        t19.pow2k(2).mul(self)
    }

    fn pow_p14(&self) -> Fe {
        let (t19, _) = self.pow22501();
        t19.pow2k(3).mul(&self.square().mul(self))
    }

    pub fn is_zero(&self) -> bool {
        self.to_bytes() == [0u8; 32]
    }

    pub fn is_negative(&self) -> bool {
        self.to_bytes()[0] & 1 == 1
    }

    pub fn eq(&self, o: &Fe) -> bool {
        crate::util::ct_eq(&self.to_bytes(), &o.to_bytes())
    }

    pub fn select(a: &Fe, b: &Fe, choice: bool) -> Fe {
        let m = 0u64.wrapping_sub(choice as u64);
        let mut r = [0u64; 5];
        for i in 0..5 {
            r[i] = (a.0[i] & !m) | (b.0[i] & m);
        }
        Fe(r)
    }
}

use std::sync::OnceLock;

pub fn sqrt_m1() -> Fe {
    static C: OnceLock<Fe> = OnceLock::new();
    *C.get_or_init(|| Fe::from_u64(2).pow_p14())
}

pub fn edwards_d() -> Fe {
    static C: OnceLock<Fe> = OnceLock::new();
    *C.get_or_init(|| Fe::from_u64(121665).neg().mul(&Fe::from_u64(121666).invert()))
}

pub fn edwards_2d() -> Fe {
    static C: OnceLock<Fe> = OnceLock::new();
    *C.get_or_init(|| edwards_d().add(&edwards_d()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    #[test]
    fn constants() {
        assert_eq!(hex(&edwards_d().to_bytes()), "a3785913ca4deb75abd841414d0a700098e879777940c78c73fe6f2bee6c0352");
        let i = sqrt_m1();
        assert!(i.square().eq(&Fe::ONE.neg()));
    }

    #[test]
    fn inverse_and_roundtrip() {
        let mut b = [7u8; 32];
        b[31] = 0x3f;
        let x = Fe::from_bytes(&b);
        assert!(x.mul(&x.invert()).eq(&Fe::ONE));
        assert_eq!(x.to_bytes(), b);
        let mut p = [0xffu8; 32];
        p[0] = 0xed;
        p[31] = 0x7f;
        assert!(Fe::from_bytes(&p).is_zero());
    }
}
