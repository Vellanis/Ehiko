use crate::bail;
use crate::util::{ct_eq, Result};

const SIGMA: [u32; 4] = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574];

#[inline(always)]
fn qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn rounds(s: &mut [u32; 16]) {
    for _ in 0..10 {
        qr(s, 0, 4, 8, 12);
        qr(s, 1, 5, 9, 13);
        qr(s, 2, 6, 10, 14);
        qr(s, 3, 7, 11, 15);
        qr(s, 0, 5, 10, 15);
        qr(s, 1, 6, 11, 12);
        qr(s, 2, 7, 8, 13);
        qr(s, 3, 4, 9, 14);
    }
}

fn le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

fn init(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u32; 16] {
    let mut s = [0u32; 16];
    s[..4].copy_from_slice(&SIGMA);
    for i in 0..8 {
        s[4 + i] = le(&key[4 * i..]);
    }
    s[12] = counter;
    for i in 0..3 {
        s[13 + i] = le(&nonce[4 * i..]);
    }
    s
}

pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let input = init(key, counter, nonce);
    let mut s = input;
    rounds(&mut s);
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[4 * i..4 * i + 4].copy_from_slice(&s[i].wrapping_add(input[i]).to_le_bytes());
    }
    out
}

const LANES: usize = 8;
type V = [u32; LANES];

#[inline(always)]
fn vadd(a: &mut V, b: &V) {
    for i in 0..LANES {
        a[i] = a[i].wrapping_add(b[i]);
    }
}

#[inline(always)]
fn vxor_rot(a: &mut V, b: &V, r: u32) {
    for i in 0..LANES {
        a[i] = (a[i] ^ b[i]).rotate_left(r);
    }
}

#[inline(always)]
fn vqr(s: &mut [V; 16], a: usize, b: usize, c: usize, d: usize) {
    let (sa, sb) = (s[a], s[b]);
    let mut x = sa;
    vadd(&mut x, &sb);
    s[a] = x;
    let mut y = s[d];
    vxor_rot(&mut y, &s[a], 16);
    s[d] = y;
    let mut z = s[c];
    vadd(&mut z, &s[d]);
    s[c] = z;
    let mut w = s[b];
    vxor_rot(&mut w, &s[c], 12);
    s[b] = w;
    let mut x = s[a];
    vadd(&mut x, &s[b]);
    s[a] = x;
    let mut y = s[d];
    vxor_rot(&mut y, &s[a], 8);
    s[d] = y;
    let mut z = s[c];
    vadd(&mut z, &s[d]);
    s[c] = z;
    let mut w = s[b];
    vxor_rot(&mut w, &s[c], 7);
    s[b] = w;
}

#[inline(always)]
fn xor_wide_body(input: &[u32; 16], data: &mut [u8]) {
    let mut s0 = [[0u32; LANES]; 16];
    for (i, w) in s0.iter_mut().enumerate() {
        *w = [input[i]; LANES];
    }
    for l in 0..LANES {
        s0[12][l] = input[12].wrapping_add(l as u32);
    }
    let mut s = s0;
    for _ in 0..10 {
        vqr(&mut s, 0, 4, 8, 12);
        vqr(&mut s, 1, 5, 9, 13);
        vqr(&mut s, 2, 6, 10, 14);
        vqr(&mut s, 3, 7, 11, 15);
        vqr(&mut s, 0, 5, 10, 15);
        vqr(&mut s, 1, 6, 11, 12);
        vqr(&mut s, 2, 7, 8, 13);
        vqr(&mut s, 3, 4, 9, 14);
    }
    for i in 0..16 {
        vadd(&mut s[i], &s0[i]);
    }
    for l in 0..LANES {
        let block = &mut data[64 * l..64 * l + 64];
        for i in 0..16 {
            let k = s[i][l].to_le_bytes();
            let b = &mut block[4 * i..4 * i + 4];
            let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) ^ u32::from_le_bytes(k);
            b.copy_from_slice(&v.to_le_bytes());
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn xor_wide_avx2(input: &[u32; 16], data: &mut [u8]) {
    xor_wide_body(input, data)
}

fn xor_wide(input: &[u32; 16], data: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        return unsafe { xor_wide_avx2(input, data) };
    }
    xor_wide_body(input, data)
}

pub fn chacha20_xor(key: &[u8; 32], nonce: &[u8; 12], counter: u32, data: &mut [u8]) {
    let mut input = init(key, counter, nonce);
    let mut wide = data.chunks_exact_mut(64 * LANES);
    for chunk in &mut wide {
        xor_wide(&input, chunk);
        input[12] = input[12].wrapping_add(LANES as u32);
    }
    let rest = wide.into_remainder();
    for (i, chunk) in rest.chunks_mut(64).enumerate() {
        let mut nb = [0u8; 12];
        for k in 0..3 {
            nb[4 * k..4 * k + 4].copy_from_slice(&input[13 + k].to_le_bytes());
        }
        let ks = chacha20_block(key, input[12].wrapping_add(i as u32), &nb);
        for (b, k) in chunk.iter_mut().zip(ks.iter()) {
            *b ^= k;
        }
    }
}

pub fn hchacha20(key: &[u8; 32], nonce: &[u8; 16]) -> [u8; 32] {
    let mut s = [0u32; 16];
    s[..4].copy_from_slice(&SIGMA);
    for i in 0..8 {
        s[4 + i] = le(&key[4 * i..]);
    }
    for i in 0..4 {
        s[12 + i] = le(&nonce[4 * i..]);
    }
    rounds(&mut s);
    let mut out = [0u8; 32];
    for (j, &i) in [0usize, 1, 2, 3, 12, 13, 14, 15].iter().enumerate() {
        out[4 * j..4 * j + 4].copy_from_slice(&s[i].to_le_bytes());
    }
    out
}

const M44: u64 = 0xfffffffffff;
const M42: u64 = 0x3ffffffffff;

fn le64(b: &[u8]) -> u64 {
    u64::from_le_bytes(b[..8].try_into().unwrap())
}

pub struct Poly1305 {
    r: [u64; 3],
    s: [u64; 2],
    h: [u64; 3],
    pad: [u64; 2],
    buf: [u8; 16],
    buf_len: usize,
}

impl Poly1305 {
    pub fn new(key: &[u8; 32]) -> Self {
        let t0 = le64(&key[0..]);
        let t1 = le64(&key[8..]);
        let r0 = t0 & 0xffc0fffffff;
        let r1 = ((t0 >> 44) | (t1 << 20)) & 0xfffffc0ffff;
        let r2 = (t1 >> 24) & 0x00ffffffc0f;
        Poly1305 { r: [r0, r1, r2], s: [r1 * 20, r2 * 20], h: [0; 3], pad: [le64(&key[16..]), le64(&key[24..])], buf: [0; 16], buf_len: 0 }
    }

    #[inline(always)]
    fn blocks(&mut self, data: &[u8], hibit: u64) {
        let [r0, r1, r2] = self.r.map(|x| x as u128);
        let [s1, s2] = self.s.map(|x| x as u128);
        let [mut h0, mut h1, mut h2] = self.h;
        for m in data.chunks_exact(16) {
            let t0 = le64(&m[0..]);
            let t1 = le64(&m[8..]);
            h0 += t0 & M44;
            h1 += ((t0 >> 44) | (t1 << 20)) & M44;
            h2 += ((t1 >> 24) & M42) | hibit;
            let (a0, a1, a2) = (h0 as u128, h1 as u128, h2 as u128);
            let d0 = a0 * r0 + a1 * s2 + a2 * s1;
            let mut d1 = a0 * r1 + a1 * r0 + a2 * s2;
            let mut d2 = a0 * r2 + a1 * r1 + a2 * r0;
            let mut c = (d0 >> 44) as u64;
            h0 = d0 as u64 & M44;
            d1 += c as u128;
            c = (d1 >> 44) as u64;
            h1 = d1 as u64 & M44;
            d2 += c as u128;
            c = (d2 >> 42) as u64;
            h2 = d2 as u64 & M42;
            h0 += c * 5;
            c = h0 >> 44;
            h0 &= M44;
            h1 += c;
        }
        self.h = [h0, h1, h2];
    }

    pub fn update(&mut self, mut data: &[u8]) {
        if self.buf_len > 0 {
            let take = (16 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 16 {
                let b = self.buf;
                self.blocks(&b, 1 << 40);
                self.buf_len = 0;
            }
        }
        let full = data.len() & !15;
        if full > 0 {
            self.blocks(&data[..full], 1 << 40);
            data = &data[full..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 16] {
        if self.buf_len > 0 {
            let mut b = [0u8; 16];
            b[..self.buf_len].copy_from_slice(&self.buf[..self.buf_len]);
            b[self.buf_len] = 1;
            self.blocks(&b, 0);
        }
        let [mut h0, mut h1, mut h2] = self.h;
        let mut c = h1 >> 44;
        h1 &= M44;
        h2 += c;
        c = h2 >> 42;
        h2 &= M42;
        h0 += c * 5;
        c = h0 >> 44;
        h0 &= M44;
        h1 += c;
        c = h1 >> 44;
        h1 &= M44;
        h2 += c;
        c = h2 >> 42;
        h2 &= M42;
        h0 += c * 5;
        c = h0 >> 44;
        h0 &= M44;
        h1 += c;

        let mut g0 = h0 + 5;
        c = g0 >> 44;
        g0 &= M44;
        let mut g1 = h1 + c;
        c = g1 >> 44;
        g1 &= M44;
        let mut g2 = (h2 + c).wrapping_sub(1 << 42);
        let mask = (g2 >> 63).wrapping_sub(1);
        g0 &= mask;
        g1 &= mask;
        g2 &= mask;
        h0 = (h0 & !mask) | g0;
        h1 = (h1 & !mask) | g1;
        h2 = (h2 & !mask) | g2;

        let [t0, t1] = self.pad;
        h0 += t0 & M44;
        c = h0 >> 44;
        h0 &= M44;
        h1 += (((t0 >> 44) | (t1 << 20)) & M44) + c;
        c = h1 >> 44;
        h1 &= M44;
        h2 += ((t1 >> 24) & M42) + c;
        h2 &= M42;
        let o0 = h0 | (h1 << 44);
        let o1 = (h1 >> 20) | (h2 << 24);
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&o0.to_le_bytes());
        out[8..].copy_from_slice(&o1.to_le_bytes());
        out
    }
}

pub fn poly1305(key: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let mut p = Poly1305::new(key);
    p.update(msg);
    p.finalize()
}

fn pad16(p: &mut Poly1305, len: usize) {
    if len % 16 != 0 {
        p.update(&[0u8; 16][..16 - len % 16]);
    }
}

fn tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let block0 = chacha20_block(key, 0, nonce);
    let mut p = Poly1305::new(block0[..32].try_into().unwrap());
    p.update(aad);
    pad16(&mut p, aad.len());
    p.update(ct);
    pad16(&mut p, ct.len());
    p.update(&(aad.len() as u64).to_le_bytes());
    p.update(&(ct.len() as u64).to_le_bytes());
    p.finalize()
}

pub fn chacha20poly1305_seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pt.len() + 16);
    out.extend_from_slice(pt);
    chacha20_xor(key, nonce, 1, &mut out);
    let t = tag(key, nonce, aad, &out);
    out.extend_from_slice(&t);
    out
}

pub fn chacha20poly1305_open(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 16 {
        bail!("ciphertext too short");
    }
    let (ct, t) = data.split_at(data.len() - 16);
    if !ct_eq(&tag(key, nonce, aad, ct), t) {
        bail!("authentication failed");
    }
    let mut out = ct.to_vec();
    chacha20_xor(key, nonce, 1, &mut out);
    Ok(out)
}

fn x_subkey(key: &[u8; 32], nonce: &[u8; 24]) -> ([u8; 32], [u8; 12]) {
    let sub = hchacha20(key, nonce[..16].try_into().unwrap());
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&nonce[16..]);
    (sub, n)
}

pub fn seal(key: &[u8; 32], nonce: &[u8; 24], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    let (k, n) = x_subkey(key, nonce);
    chacha20poly1305_seal(&k, &n, aad, pt)
}

pub fn open(key: &[u8; 32], nonce: &[u8; 24], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let (k, n) = x_subkey(key, nonce);
    chacha20poly1305_open(&k, &n, aad, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{hex, unhex};

    fn seq(start: u8, n: usize) -> Vec<u8> {
        (0..n).map(|i| start.wrapping_add(i as u8)).collect()
    }

    #[test]
    fn rfc8439_block() {
        let key: [u8; 32] = seq(0, 32).try_into().unwrap();
        let nonce: [u8; 12] = unhex("000000090000004a00000000").unwrap().try_into().unwrap();
        let b = chacha20_block(&key, 1, &nonce);
        assert_eq!(hex(&b[..32]), "10f1e7e4d13b5915500fdd1fa32071c4c7d1f4c733c068030422aa9ac3d46c4e");
    }

    #[test]
    fn rfc8439_poly1305() {
        let key: [u8; 32] = unhex("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b")
            .unwrap().try_into().unwrap();
        assert_eq!(hex(&poly1305(&key, b"Cryptographic Forum Research Group")), "a8061dc1305136c6c22b8baf0c0127a9");
    }

    const SUNSCREEN: &[u8] = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

    #[test]
    fn rfc8439_aead() {
        let key: [u8; 32] = seq(0x80, 32).try_into().unwrap();
        let nonce: [u8; 12] = unhex("070000004041424344454647").unwrap().try_into().unwrap();
        let aad = unhex("50515253c0c1c2c3c4c5c6c7").unwrap();
        let ct = chacha20poly1305_seal(&key, &nonce, &aad, SUNSCREEN);
        assert_eq!(hex(&ct[..16]), "d31a8d34648e60db7b86afbc53ef7ec2");
        assert_eq!(hex(&ct[ct.len() - 16..]), "1ae10b594f09e26a7e902ecbd0600691");
        assert_eq!(chacha20poly1305_open(&key, &nonce, &aad, &ct).unwrap(), SUNSCREEN);
    }

    #[test]
    fn wide_keystream_matches_single_blocks() {
        let key: [u8; 32] = seq(3, 32).try_into().unwrap();
        let nonce: [u8; 12] = seq(9, 12).try_into().unwrap();
        for (n, ctr) in [(0usize, 1u32), (63, 1), (511, 7), (512, 1), (513, 1), (1536 + 77, 2), (4096, u32::MAX - 3)] {
            let mut a = seq(1, n);
            let mut b = a.clone();
            chacha20_xor(&key, &nonce, ctr, &mut a);
            for (i, chunk) in b.chunks_mut(64).enumerate() {
                let ks = chacha20_block(&key, ctr.wrapping_add(i as u32), &nonce);
                for (x, k) in chunk.iter_mut().zip(ks.iter()) {
                    *x ^= k;
                }
            }
            assert_eq!(a, b, "len {n} counter {ctr}");
        }
    }

    #[test]
    fn poly1305_edge_vectors() {
        let cases: &[(&str, &str, &str)] = &[
            ("0200000000000000000000000000000000000000000000000000000000000000", "ffffffffffffffffffffffffffffffff", "03000000000000000000000000000000"),
            ("02000000000000000000000000000000ffffffffffffffffffffffffffffffff", "02000000000000000000000000000000", "03000000000000000000000000000000"),
            ("0100000000000000000000000000000000000000000000000000000000000000", "fffffffffffffffffffffffffffffffff0ffffffffffffffffffffffffffffff11000000000000000000000000000000", "05000000000000000000000000000000"),
            ("0100000000000000000000000000000000000000000000000000000000000000", "fffffffffffffffffffffffffffffffffbfefefefefefefefefefefefefefefe01010101010101010101010101010101", "00000000000000000000000000000000"),
            ("0200000000000000000000000000000000000000000000000000000000000000", "fdffffffffffffffffffffffffffffff", "faffffffffffffffffffffffffffffff"),
        ];
        for (k, m, t) in cases {
            let key: [u8; 32] = unhex(k).unwrap().try_into().unwrap();
            assert_eq!(hex(&poly1305(&key, &unhex(m).unwrap())), *t, "key {k}");
        }
    }

    #[test]
    fn poly1305_incremental_matches_one_shot() {
        let key: [u8; 32] = seq(0x55, 32).try_into().unwrap();
        let msg = seq(7, 1000);
        let one = poly1305(&key, &msg);
        for step in [1usize, 3, 15, 16, 17, 100] {
            let mut p = Poly1305::new(&key);
            for c in msg.chunks(step) {
                p.update(c);
            }
            assert_eq!(p.finalize(), one, "step {step}");
        }
    }

    #[test]
    fn hchacha20_vector() {
        let key: [u8; 32] = seq(0, 32).try_into().unwrap();
        let nonce: [u8; 16] = unhex("000000090000004a0000000031415927").unwrap().try_into().unwrap();
        assert_eq!(hex(&hchacha20(&key, &nonce)), "82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc");
    }

    #[test]
    fn xchacha_vector_and_tamper() {
        let key: [u8; 32] = seq(0x80, 32).try_into().unwrap();
        let nonce: [u8; 24] = seq(0x40, 24).try_into().unwrap();
        let aad = unhex("50515253c0c1c2c3c4c5c6c7").unwrap();
        let ct = seal(&key, &nonce, &aad, SUNSCREEN);
        assert_eq!(hex(&ct[..16]), "bd6d179d3e83d43b9576579493c0e939");
        assert_eq!(hex(&ct[ct.len() - 16..]), "c0875924c1c7987947deafd8780acf49");
        assert_eq!(open(&key, &nonce, &aad, &ct).unwrap(), SUNSCREEN);
        let mut bad = ct.clone();
        bad[5] ^= 1;
        assert!(open(&key, &nonce, &aad, &bad).is_err());
        assert!(open(&key, &nonce, b"other", &ct).is_err());
    }
}
