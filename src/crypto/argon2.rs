const IV: [u64; 8] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
    0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
];

const SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

fn b2_compress(h: &mut [u64; 8], block: &[u8; 128], t: u128, last: bool) {
    let mut m = [0u64; 16];
    for i in 0..16 {
        m[i] = u64::from_le_bytes(block[8 * i..8 * i + 8].try_into().unwrap());
    }
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&IV);
    v[12] ^= t as u64;
    v[13] ^= (t >> 64) as u64;
    if last {
        v[14] = !v[14];
    }
    let g = |v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64| {
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
        v[d] = (v[d] ^ v[a]).rotate_right(32);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(24);
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
        v[d] = (v[d] ^ v[a]).rotate_right(16);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(63);
    };
    for s in SIGMA.iter() {
        g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

pub fn blake2b(outlen: usize, parts: &[&[u8]]) -> Vec<u8> {
    assert!((1..=64).contains(&outlen));
    let mut h = IV;
    h[0] ^= 0x01010000 ^ outlen as u64;
    let data: Vec<u8> = parts.concat();
    let mut t: u128 = 0;
    let mut chunks = data.chunks(128).peekable();
    if data.is_empty() {
        b2_compress(&mut h, &[0u8; 128], 0, true);
    }
    while let Some(c) = chunks.next() {
        let mut block = [0u8; 128];
        block[..c.len()].copy_from_slice(c);
        t += c.len() as u128;
        b2_compress(&mut h, &block, t, chunks.peek().is_none());
    }
    let mut out = Vec::with_capacity(64);
    for w in h {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out.truncate(outlen);
    out
}

fn h_prime(outlen: usize, input: &[u8]) -> Vec<u8> {
    let len = (outlen as u32).to_le_bytes();
    if outlen <= 64 {
        return blake2b(outlen, &[&len, input]);
    }
    let r = outlen.div_ceil(32) - 2;
    let mut out = Vec::with_capacity(outlen);
    let mut v = blake2b(64, &[&len, input]);
    out.extend_from_slice(&v[..32]);
    for _ in 1..r {
        v = blake2b(64, &[&v]);
        out.extend_from_slice(&v[..32]);
    }
    let last = blake2b(outlen - 32 * r, &[&v]);
    out.extend_from_slice(&last);
    out
}

type Block = [u64; 128];

#[inline(always)]
fn gb(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize) {
    let f = |x: u64, y: u64| x.wrapping_add(y).wrapping_add(2u64.wrapping_mul(x & 0xffffffff).wrapping_mul(y & 0xffffffff));
    v[a] = f(v[a], v[b]);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = f(v[c], v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = f(v[a], v[b]);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = f(v[c], v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

fn perm(v: &mut [u64; 16]) {
    gb(v, 0, 4, 8, 12);
    gb(v, 1, 5, 9, 13);
    gb(v, 2, 6, 10, 14);
    gb(v, 3, 7, 11, 15);
    gb(v, 0, 5, 10, 15);
    gb(v, 1, 6, 11, 12);
    gb(v, 2, 7, 8, 13);
    gb(v, 3, 4, 9, 14);
}

fn compress_g(x: &Block, y: &Block) -> Block {
    let mut r = [0u64; 128];
    for i in 0..128 {
        r[i] = x[i] ^ y[i];
    }
    let mut z = r;
    for row in 0..8 {
        let mut v = [0u64; 16];
        v.copy_from_slice(&z[16 * row..16 * row + 16]);
        perm(&mut v);
        z[16 * row..16 * row + 16].copy_from_slice(&v);
    }
    for col in 0..8 {
        let mut v = [0u64; 16];
        for k in 0..8 {
            v[2 * k] = z[2 * col + 16 * k];
            v[2 * k + 1] = z[2 * col + 16 * k + 1];
        }
        perm(&mut v);
        for k in 0..8 {
            z[2 * col + 16 * k] = v[2 * k];
            z[2 * col + 16 * k + 1] = v[2 * k + 1];
        }
    }
    for i in 0..128 {
        z[i] ^= r[i];
    }
    z
}

fn block_from_bytes(b: &[u8]) -> Block {
    let mut out = [0u64; 128];
    for i in 0..128 {
        out[i] = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
    }
    out
}

pub struct Params {
    pub t_cost: u32,
    pub m_kib: u32,
    pub lanes: u32,
}

impl Params {
    pub fn login() -> Params {
        Params { t_cost: 3, m_kib: 256 * 1024, lanes: 1 }
    }
}

pub fn argon2id(password: &[u8], salt: &[u8], secret: &[u8], ad: &[u8], p: &Params, outlen: usize) -> Vec<u8> {
    let lanes = p.lanes as usize;
    let le = |v: usize| (v as u32).to_le_bytes();
    let h0 = blake2b(64, &[
        &le(lanes), &le(outlen), &le(p.m_kib as usize), &le(p.t_cost as usize), &le(0x13), &le(2),
        &le(password.len()), password, &le(salt.len()), salt,
        &le(secret.len()), secret, &le(ad.len()), ad,
    ]);
    let m = 4 * lanes * (p.m_kib as usize / (4 * lanes));
    let q = m / lanes;
    let seg = q / 4;
    let mut mem: Vec<Block> = vec![[0u64; 128]; m];
    for l in 0..lanes {
        for j in 0..2 {
            let mut inp = h0.clone();
            inp.extend_from_slice(&le(j));
            inp.extend_from_slice(&le(l));
            mem[l * q + j] = block_from_bytes(&h_prime(1024, &inp));
        }
    }
    let zero = [0u64; 128];
    for r in 0..p.t_cost as usize {
        for s in 0..4 {
            for l in 0..lanes {
                let independent = r == 0 && s < 2;
                let mut input = [0u64; 128];
                let mut addresses = [0u64; 128];
                if independent {
                    input[0] = r as u64;
                    input[1] = l as u64;
                    input[2] = s as u64;
                    input[3] = m as u64;
                    input[4] = p.t_cost as u64;
                    input[5] = 2;
                }
                let start_i = if r == 0 && s == 0 { 2 } else { 0 };
                if independent && start_i != 0 {
                    input[6] += 1;
                    addresses = compress_g(&zero, &compress_g(&zero, &input));
                }
                for i in start_i..seg {
                    let col = s * seg + i;
                    let cur = l * q + col;
                    let prev = if col == 0 { l * q + q - 1 } else { cur - 1 };
                    let rand = if independent {
                        if i % 128 == 0 {
                            input[6] += 1;
                            addresses = compress_g(&zero, &compress_g(&zero, &input));
                        }
                        addresses[i % 128]
                    } else {
                        mem[prev][0]
                    };
                    let j1 = rand & 0xffffffff;
                    let j2 = rand >> 32;
                    let ref_lane = if r == 0 && s == 0 { l } else { (j2 % lanes as u64) as usize };
                    let w = if ref_lane == l {
                        if r == 0 { s * seg + i - 1 } else { q - seg + i - 1 }
                    } else {
                        let base = if r == 0 { s * seg } else { q - seg };
                        if i == 0 { base - 1 } else { base }
                    } as u64;
                    let x = (j1 * j1) >> 32;
                    let y = (w * x) >> 32;
                    let zz = w - 1 - y;
                    let start = if r == 0 || s == 3 { 0 } else { (s + 1) * seg } as u64;
                    let ref_col = ((start + zz) % q as u64) as usize;
                    let new = compress_g(&mem[prev], &mem[ref_lane * q + ref_col]);
                    if r == 0 {
                        mem[cur] = new;
                    } else {
                        for k in 0..128 {
                            mem[cur][k] ^= new[k];
                        }
                    }
                }
            }
        }
    }
    let mut c = mem[q - 1];
    for l in 1..lanes {
        for k in 0..128 {
            c[k] ^= mem[l * q + q - 1][k];
        }
    }
    let mut cb = Vec::with_capacity(1024);
    for w in c {
        cb.extend_from_slice(&w.to_le_bytes());
    }
    for blk in mem.iter_mut() {
        for w in blk.iter_mut() {
            unsafe { std::ptr::write_volatile(w, 0) };
        }
    }
    h_prime(outlen, &cb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    #[test]
    fn blake2b_abc() {
        assert_eq!(hex(&blake2b(64, &[b"abc"])), "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923");
        assert_eq!(hex(&blake2b(64, &[b""])), "786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce");
    }

    #[test]
    fn rfc9106_argon2id() {
        let tag = argon2id(&[1u8; 32], &[2u8; 16], &[3u8; 8], &[4u8; 12], &Params { t_cost: 3, m_kib: 32, lanes: 4 }, 32);
        assert_eq!(hex(&tag), "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659");
    }
}
