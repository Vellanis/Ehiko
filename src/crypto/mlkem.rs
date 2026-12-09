use super::sha3::{sha3_256, sha3_512, shake256, Sponge};
use crate::bail;
use crate::util::Result;

const N: usize = 256;
const Q: u32 = 3329;
const K: usize = 3;
const ETA1: usize = 2;
const ETA2: usize = 2;
const DU: u32 = 10;
const DV: u32 = 4;

pub const EK_LEN: usize = 384 * K + 32;
pub const DK_LEN: usize = 768 * K + 96;
pub const CT_LEN: usize = 32 * (DU as usize * K + DV as usize);
pub const SEED_LEN: usize = 64;

type Poly = [u32; N];

fn bitrev7(mut x: u32) -> u32 {
    let mut r = 0;
    for _ in 0..7 {
        r = (r << 1) | (x & 1);
        x >>= 1;
    }
    r
}

fn pow_mod(mut b: u32, mut e: u32) -> u32 {
    let mut r = 1u64;
    let mut bb = b as u64;
    while e > 0 {
        if e & 1 == 1 {
            r = r * bb % Q as u64;
        }
        bb = bb * bb % Q as u64;
        e >>= 1;
    }
    b = r as u32;
    b
}

fn zetas() -> [u32; 128] {
    let mut z = [0u32; 128];
    for (i, v) in z.iter_mut().enumerate() {
        *v = pow_mod(17, bitrev7(i as u32));
    }
    z
}

fn gammas() -> [u32; 128] {
    let mut g = [0u32; 128];
    for (i, v) in g.iter_mut().enumerate() {
        *v = pow_mod(17, 2 * bitrev7(i as u32) + 1);
    }
    g
}

fn mulq(a: u32, b: u32) -> u32 {
    ((a as u64 * b as u64) % Q as u64) as u32
}

fn addq(a: u32, b: u32) -> u32 {
    (a + b) % Q
}

fn subq(a: u32, b: u32) -> u32 {
    (a + Q - b) % Q
}

fn ntt(f: &mut Poly, z: &[u32; 128]) {
    let mut k = 1;
    let mut len = 128;
    while len >= 2 {
        let mut start = 0;
        while start < N {
            let zeta = z[k];
            k += 1;
            for j in start..start + len {
                let t = mulq(zeta, f[j + len]);
                f[j + len] = subq(f[j], t);
                f[j] = addq(f[j], t);
            }
            start += 2 * len;
        }
        len /= 2;
    }
}

fn ntt_inv(f: &mut Poly, z: &[u32; 128]) {
    let mut k = 127;
    let mut len = 2;
    while len <= 128 {
        let mut start = 0;
        while start < N {
            let zeta = z[k];
            k -= 1;
            for j in start..start + len {
                let t = f[j];
                f[j] = addq(t, f[j + len]);
                f[j + len] = mulq(zeta, subq(f[j + len], t));
            }
            start += 2 * len;
        }
        len *= 2;
    }
    for v in f.iter_mut() {
        *v = mulq(*v, 3303);
    }
}

fn mul_ntt(f: &Poly, g: &Poly, gm: &[u32; 128]) -> Poly {
    let mut h = [0u32; N];
    for i in 0..128 {
        let (a0, a1, b0, b1) = (f[2 * i], f[2 * i + 1], g[2 * i], g[2 * i + 1]);
        h[2 * i] = addq(mulq(a0, b0), mulq(mulq(a1, b1), gm[i]));
        h[2 * i + 1] = addq(mulq(a0, b1), mulq(a1, b0));
    }
    h
}

fn add_poly(a: &Poly, b: &Poly) -> Poly {
    let mut c = [0u32; N];
    for i in 0..N {
        c[i] = addq(a[i], b[i]);
    }
    c
}

fn sample_ntt(rho: &[u8], j: u8, i: u8) -> Poly {
    let mut x = Sponge::shake128();
    x.absorb(rho).absorb(&[j, i]);
    let mut a = [0u32; N];
    let mut n = 0;
    let mut c = [0u8; 3];
    while n < N {
        x.squeeze(&mut c);
        let d1 = c[0] as u32 + 256 * (c[1] as u32 % 16);
        let d2 = c[1] as u32 / 16 + 16 * c[2] as u32;
        if d1 < Q {
            a[n] = d1;
            n += 1;
        }
        if d2 < Q && n < N {
            a[n] = d2;
            n += 1;
        }
    }
    a
}

fn cbd(b: &[u8], eta: usize) -> Poly {
    let bit = |k: usize| ((b[k / 8] >> (k % 8)) & 1) as u32;
    let mut f = [0u32; N];
    for (i, v) in f.iter_mut().enumerate() {
        let mut x = 0;
        let mut y = 0;
        for j in 0..eta {
            x += bit(2 * i * eta + j);
            y += bit(2 * i * eta + eta + j);
        }
        *v = subq(x, y);
    }
    f
}

fn prf(s: &[u8], b: u8, eta: usize) -> Vec<u8> {
    shake256(&[s, &[b]], 64 * eta)
}

fn encode(f: &Poly, d: u32, out: &mut Vec<u8>) {
    let mut acc: u64 = 0;
    let mut bits = 0;
    for &v in f.iter() {
        acc |= (v as u64) << bits;
        bits += d;
        while bits >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
}

fn decode(b: &[u8], d: u32) -> Poly {
    let mut f = [0u32; N];
    let mut acc: u64 = 0;
    let mut bits = 0;
    let mut idx = 0;
    let mask = (1u64 << d) - 1;
    for v in f.iter_mut() {
        while bits < d {
            acc |= (b[idx] as u64) << bits;
            idx += 1;
            bits += 8;
        }
        let x = (acc & mask) as u32;
        acc >>= d;
        bits -= d;
        *v = if d == 12 { x % Q } else { x };
    }
    f
}

fn compress(x: u32, d: u32) -> u32 {
    (((x as u64) << (d + 1)) + Q as u64).div_euclid(2 * Q as u64) as u32 & ((1 << d) - 1)
}

fn decompress(y: u32, d: u32) -> u32 {
    ((y as u64 * Q as u64 * 2 + (1u64 << d)) >> (d + 1)) as u32
}

fn compress_poly(f: &Poly, d: u32) -> Poly {
    let mut g = [0u32; N];
    for i in 0..N {
        g[i] = compress(f[i], d);
    }
    g
}

fn decompress_poly(f: &Poly, d: u32) -> Poly {
    let mut g = [0u32; N];
    for i in 0..N {
        g[i] = decompress(f[i], d);
    }
    g
}

struct Ctx {
    z: [u32; 128],
    g: [u32; 128],
}

impl Ctx {
    fn new() -> Ctx {
        Ctx { z: zetas(), g: gammas() }
    }

    fn matrix(&self, rho: &[u8]) -> [[Poly; K]; K] {
        let mut a = [[[0u32; N]; K]; K];
        for (i, row) in a.iter_mut().enumerate() {
            for (j, p) in row.iter_mut().enumerate() {
                *p = sample_ntt(rho, j as u8, i as u8);
            }
        }
        a
    }

    fn pke_keygen(&self, d: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
        let g = sha3_512(&[d, &[K as u8]]);
        let (rho, sigma) = (&g[..32], &g[32..]);
        let a = self.matrix(rho);
        let mut n = 0u8;
        let mut s = [[0u32; N]; K];
        for p in s.iter_mut() {
            *p = cbd(&prf(sigma, n, ETA1), ETA1);
            ntt(p, &self.z);
            n += 1;
        }
        let mut e = [[0u32; N]; K];
        for p in e.iter_mut() {
            *p = cbd(&prf(sigma, n, ETA1), ETA1);
            ntt(p, &self.z);
            n += 1;
        }
        let mut ek = Vec::with_capacity(EK_LEN);
        for i in 0..K {
            let mut t = e[i];
            for j in 0..K {
                t = add_poly(&t, &mul_ntt(&a[i][j], &s[j], &self.g));
            }
            encode(&t, 12, &mut ek);
        }
        ek.extend_from_slice(rho);
        let mut dk = Vec::with_capacity(384 * K);
        for p in s.iter() {
            encode(p, 12, &mut dk);
        }
        (ek, dk)
    }

    fn pke_encrypt(&self, ek: &[u8], m: &[u8; 32], r: &[u8; 32]) -> Vec<u8> {
        let mut t = [[0u32; N]; K];
        for (i, p) in t.iter_mut().enumerate() {
            *p = decode(&ek[384 * i..384 * (i + 1)], 12);
        }
        let rho = &ek[384 * K..];
        let a = self.matrix(rho);
        let mut n = 0u8;
        let mut y = [[0u32; N]; K];
        for p in y.iter_mut() {
            *p = cbd(&prf(r, n, ETA1), ETA1);
            ntt(p, &self.z);
            n += 1;
        }
        let mut e1 = [[0u32; N]; K];
        for p in e1.iter_mut() {
            *p = cbd(&prf(r, n, ETA2), ETA2);
            n += 1;
        }
        let e2 = cbd(&prf(r, n, ETA2), ETA2);
        let mut c = Vec::with_capacity(CT_LEN);
        for i in 0..K {
            let mut u = [0u32; N];
            for j in 0..K {
                u = add_poly(&u, &mul_ntt(&a[j][i], &y[j], &self.g));
            }
            ntt_inv(&mut u, &self.z);
            let u = add_poly(&u, &e1[i]);
            encode(&compress_poly(&u, DU), DU, &mut c);
        }
        let mut v = [0u32; N];
        for j in 0..K {
            v = add_poly(&v, &mul_ntt(&t[j], &y[j], &self.g));
        }
        ntt_inv(&mut v, &self.z);
        let mu = decompress_poly(&decode(m, 1), 1);
        let v = add_poly(&add_poly(&v, &e2), &mu);
        encode(&compress_poly(&v, DV), DV, &mut c);
        c
    }

    fn pke_decrypt(&self, dk: &[u8], c: &[u8]) -> [u8; 32] {
        let cu = 32 * DU as usize;
        let mut w = decompress_poly(&decode(&c[cu * K..], DV), DV);
        let mut acc = [0u32; N];
        for i in 0..K {
            let mut u = decompress_poly(&decode(&c[cu * i..cu * (i + 1)], DU), DU);
            ntt(&mut u, &self.z);
            let s = decode(&dk[384 * i..384 * (i + 1)], 12);
            acc = add_poly(&acc, &mul_ntt(&s, &u, &self.g));
        }
        ntt_inv(&mut acc, &self.z);
        for i in 0..N {
            w[i] = subq(w[i], acc[i]);
        }
        let mut m = Vec::with_capacity(32);
        encode(&compress_poly(&w, 1), 1, &mut m);
        m.try_into().unwrap()
    }
}

pub fn keygen_from_seed(seed: &[u8; SEED_LEN]) -> (Vec<u8>, Vec<u8>) {
    let ctx = Ctx::new();
    let d: [u8; 32] = seed[..32].try_into().unwrap();
    let (ek, dk_pke) = ctx.pke_keygen(&d);
    let mut dk = dk_pke;
    dk.extend_from_slice(&ek);
    dk.extend_from_slice(&sha3_256(&[&ek]));
    dk.extend_from_slice(&seed[32..]);
    (ek, dk)
}

fn check_ek(ek: &[u8]) -> Result<()> {
    if ek.len() != EK_LEN {
        bail!("bad ML-KEM key length");
    }
    for i in 0..K {
        let chunk = &ek[384 * i..384 * (i + 1)];
        let mut re = Vec::with_capacity(384);
        encode(&decode(chunk, 12), 12, &mut re);
        if re != chunk {
            bail!("bad ML-KEM key");
        }
    }
    Ok(())
}

pub fn encaps_with(ek: &[u8], m: &[u8; 32]) -> Result<([u8; 32], Vec<u8>)> {
    check_ek(ek)?;
    let ctx = Ctx::new();
    let g = sha3_512(&[m, &sha3_256(&[ek])]);
    let key: [u8; 32] = g[..32].try_into().unwrap();
    let r: [u8; 32] = g[32..].try_into().unwrap();
    Ok((key, ctx.pke_encrypt(ek, m, &r)))
}

pub fn encaps(ek: &[u8]) -> Result<([u8; 32], Vec<u8>)> {
    encaps_with(ek, &super::rng::bytes32())
}

pub fn decaps(dk: &[u8], c: &[u8]) -> Result<[u8; 32]> {
    if dk.len() != DK_LEN || c.len() != CT_LEN {
        bail!("bad ML-KEM input length");
    }
    let ctx = Ctx::new();
    let dk_pke = &dk[..384 * K];
    let ek = &dk[384 * K..768 * K + 32];
    let h = &dk[768 * K + 32..768 * K + 64];
    let z = &dk[768 * K + 64..];
    let m = ctx.pke_decrypt(dk_pke, c);
    let g = sha3_512(&[&m, h]);
    let key: [u8; 32] = g[..32].try_into().unwrap();
    let r: [u8; 32] = g[32..].try_into().unwrap();
    let reject: [u8; 32] = shake256(&[z, c], 32).try_into().unwrap();
    let c2 = ctx.pke_encrypt(ek, &m, &r);
    let mut diff = 0u8;
    for (a, b) in c.iter().zip(c2.iter()) {
        diff |= a ^ b;
    }
    let keep = ((diff as u16).wrapping_sub(1) >> 8) as u8;
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = (key[i] & keep) | (reject[i] & !keep);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_implicit_reject() {
        let mut seed = [0u8; 64];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = i as u8;
        }
        let (ek, dk) = keygen_from_seed(&seed);
        assert_eq!(ek.len(), EK_LEN);
        assert_eq!(dk.len(), DK_LEN);
        let (k, c) = encaps(&ek).unwrap();
        assert_eq!(c.len(), CT_LEN);
        assert_eq!(decaps(&dk, &c).unwrap(), k);
        let mut bad = c.clone();
        bad[5] ^= 1;
        let k2 = decaps(&dk, &bad).unwrap();
        assert_ne!(k2, k);
        assert_eq!(decaps(&dk, &bad).unwrap(), k2);
    }

    #[test]
    fn compress_matches_spec() {
        for x in 0..Q {
            for d in [1u32, 4, 10, 11] {
                let want = ((x as f64) * ((1u64 << d) as f64) / Q as f64).round() as u32 % (1 << d);
                assert_eq!(compress(x, d), want, "compress {x} {d}");
                let y = compress(x, d);
                let back = ((y as f64) * Q as f64 / ((1u64 << d) as f64)).round() as u32;
                assert_eq!(decompress(y, d), back, "decompress {y} {d}");
            }
        }
    }
}


#[cfg(test)]
mod openssl_vectors {
    use super::*;
    use crate::util::{hex, unhex};

    const EK_SHA3: &str = "a24e16d8f8f9383a95b77050f4d9fd2f5733eec1d63ef3c23ebf9918173669a7";
    const OUR_CT_SHA3: &str = "c220326639b36d93efde8b3a758c144d3ffb2cedbdbe002ab615e85b15332074";
    const OUR_KEY: &str = "4196f9d1f70a7fc16d9374f6d2cac7777b8fb7bfde3954392e07790cb29359f8";
    const OPENSSL_CT: &str = "26ef67536ebf56be70fde494a6d31e3dc25855fd852be6f3c2edf507597e6c24606d018156fcc6afcac319ff31764f76f5583e0c394c21f712f7ddecb8c42bda451f06083d4b865b680675690b988afae9d3bfa989801a1a2c954af43743e26972e7a6ed53fa9efade2b25c62f880544aa543678bbc959ec29e23868d1a9957bfb9bea3972ff174ccf825e23b3d2646667aebfbea7fb5f137ec465c3fccd97b155bd8d986eb0998ee419835827621d1f974d3f51c6165cd172c9beed4a619781781a2a29fb82b398bc123339e3b4748713c2c702fd079099966e9a531c522bc42efa1e467388685f4fa2e02bbde73fa170b2b5b7c1c99713f63c2debb1ce0e26c682f8189fc76b6c6f4a84839a836a20e7c4c2c7ab69ec58d9be13495cc3c2eb94b65fc51ad612a57289b4ad82742eb41455211b36e73d33d62a6ba3347d565a958ba00017a9fa6a20d41971d36eb78c09ecd6c46c7110b1d646e6fc5dc91d64e3440c5effa95ce5dff74ae9fa594ee942891658584440cbfdaddda7780db886184e9d311d799b707e3c7a1bd4c5f1e86bff4882d80d8048d43c686e9d8aab26e52b0b9f6eb7a9fa05271cb67f205ff2af4a00d20f40996e43ace5472a61717c2d0a207247dcce222cf569f771f82e9ca85cb39e4d4bbc5f6ea477d74c2a6b7bf70ae1dc9a3bf38e233a15c122fd785f5a1cd4054ad2c4a44da02551058b54a73ffe9a369d0a0a5f830ad8e01d442134222633f42b324781623f4dd691c6ec120ca8bd7be21106ba827bbbc773e47a801b919b946987b216ae58da469a680ecfbf5f536bc083f2381d7955f8fa04e4ea5c4fcc7e0d6df281f8f15112f60fbf23ab9f7b996ef24c61c5ba4e874960b98ad75ea52a7a3d9e68ef86e16e7c33233f75b73c188e6c3aa3d2804aa139abfb86894c5470268d68c7e9b276ff2b58986a82e41142b56f2e2b0dfe941f7680c15d4308ad78c9f8d6eb7f07cc3bd59aa18c1b85f98b2c48b190f258862016e02a0970638ab8fe0cdad0d2e86fbbc0d8024861b923ce94e3b59df954e292e8386f5e0b84566c4059379f2128e781180824a81a8da1a5d8f7dac10214c14f9cba215d43789b7f72fe6b3885df1a65581a476fc5ec20055c449a6cc79aacee795c637dc8a5718355dd69e30c59d2236a96f4a8c266bc04f788ea0ddbc7843bdf9a3cfb042e559523072dc1cc8acf826d2866c1921170b187ec71b92253a989d66451f003dd69a8bd637feac3dc6c80a274e8581ecc227405ed468d74c0363268e4dec487ce5e40afa89e7150d46981d1d3a6d3745dabd23f6b7f058f0794d406980807d852ad92588e827437d516101399bae49c0898627bd040dc73bb1ecdb27271eca4eb5b97274c07c8f3dc4f8a5cb2fa436d463076ebc3a7cec162eb6e5708c9c5fabe22dba24d83bb9b944b3e740bc7e05e1500fd8141a64e1f3ceb753e2b85f78e48d2f4a94098608608199f1251f372d483602a9ad4bca0db125dede8ba389fc7d4f87705bad8c3f65d97bfab118e6a";
    const OPENSSL_KEY: &str = "55f85b0dd835b84410304eb0a577049edfec4825b8002086a80876f756919f5a";

    fn seed() -> [u8; 64] {
        core::array::from_fn(|i| i as u8)
    }

    #[test]
    fn matches_openssl() {
        let (ek, dk) = keygen_from_seed(&seed());
        assert_eq!(hex(&sha3_256(&[&ek])), EK_SHA3);
        let m: [u8; 32] = core::array::from_fn(|i| (i * 3 + 1) as u8);
        let (k, c) = encaps_with(&ek, &m).unwrap();
        assert_eq!(hex(&sha3_256(&[&c])), OUR_CT_SHA3);
        assert_eq!(hex(&k), OUR_KEY);
        let ct = unhex(OPENSSL_CT).unwrap();
        assert_eq!(hex(&decaps(&dk, &ct).unwrap()), OPENSSL_KEY);
    }
}
