const RC: [u64; 24] = [
    0x0000000000000001,
    0x0000000000008082,
    0x800000000000808a,
    0x8000000080008000,
    0x000000000000808b,
    0x0000000080000001,
    0x8000000080008081,
    0x8000000000008009,
    0x000000000000008a,
    0x0000000000000088,
    0x0000000080008009,
    0x000000008000000a,
    0x000000008000808b,
    0x800000000000008b,
    0x8000000000008089,
    0x8000000000008003,
    0x8000000000008002,
    0x8000000000000080,
    0x000000000000800a,
    0x800000008000000a,
    0x8000000080008081,
    0x8000000000008080,
    0x0000000080000001,
    0x8000000080008008,
];

const ROT: [u32; 25] = [0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56, 14];

fn keccak_f(a: &mut [u64; 25]) {
    for rc in RC {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                a[x + 5 * y] ^= d;
            }
        }
        let mut b = [0u64; 25];
        for x in 0..5 {
            for y in 0..5 {
                b[y + 5 * ((2 * x + 3 * y) % 5)] = a[x + 5 * y].rotate_left(ROT[x + 5 * y]);
            }
        }
        for x in 0..5 {
            for y in 0..5 {
                a[x + 5 * y] = b[x + 5 * y] ^ (!b[(x + 1) % 5 + 5 * y] & b[(x + 2) % 5 + 5 * y]);
            }
        }
        a[0] ^= rc;
    }
}

#[derive(Clone)]
pub struct Sponge {
    state: [u64; 25],
    rate: usize,
    pos: usize,
    pad: u8,
    squeezing: bool,
}

impl Sponge {
    fn new(rate: usize, pad: u8) -> Sponge {
        Sponge { state: [0; 25], rate, pos: 0, pad, squeezing: false }
    }

    pub fn shake128() -> Sponge {
        Sponge::new(168, 0x1f)
    }

    pub fn shake256() -> Sponge {
        Sponge::new(136, 0x1f)
    }

    fn xor_byte(&mut self, i: usize, b: u8) {
        self.state[i / 8] ^= (b as u64) << (8 * (i % 8));
    }

    fn byte(&self, i: usize) -> u8 {
        (self.state[i / 8] >> (8 * (i % 8))) as u8
    }

    pub fn absorb(&mut self, data: &[u8]) -> &mut Self {
        for &b in data {
            self.xor_byte(self.pos, b);
            self.pos += 1;
            if self.pos == self.rate {
                keccak_f(&mut self.state);
                self.pos = 0;
            }
        }
        self
    }

    fn finish(&mut self) {
        if !self.squeezing {
            self.xor_byte(self.pos, self.pad);
            self.xor_byte(self.rate - 1, 0x80);
            keccak_f(&mut self.state);
            self.pos = 0;
            self.squeezing = true;
        }
    }

    pub fn squeeze(&mut self, out: &mut [u8]) {
        self.finish();
        for o in out.iter_mut() {
            if self.pos == self.rate {
                keccak_f(&mut self.state);
                self.pos = 0;
            }
            *o = self.byte(self.pos);
            self.pos += 1;
        }
    }

    pub fn squeeze_vec(&mut self, n: usize) -> Vec<u8> {
        let mut v = vec![0u8; n];
        self.squeeze(&mut v);
        v
    }
}

pub fn sha3_256(parts: &[&[u8]]) -> [u8; 32] {
    let mut s = Sponge::new(136, 0x06);
    for p in parts {
        s.absorb(p);
    }
    let mut o = [0u8; 32];
    s.squeeze(&mut o);
    o
}

pub fn sha3_512(parts: &[&[u8]]) -> [u8; 64] {
    let mut s = Sponge::new(72, 0x06);
    for p in parts {
        s.absorb(p);
    }
    let mut o = [0u8; 64];
    s.squeeze(&mut o);
    o
}

pub fn shake256(parts: &[&[u8]], n: usize) -> Vec<u8> {
    let mut s = Sponge::shake256();
    for p in parts {
        s.absorb(p);
    }
    s.squeeze_vec(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    #[test]
    fn known_answers() {
        assert_eq!(hex(&sha3_256(&[b""])), "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a");
        assert_eq!(hex(&sha3_256(&[b"abc"])), "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532");
        assert_eq!(hex(&sha3_512(&[b""])), "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26");
        assert_eq!(hex(&Sponge::shake128().squeeze_vec(32)), "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26");
        assert_eq!(hex(&shake256(&[b""], 64)), "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762fd75dc4ddd8c0f200cb05019d67b592f6fc821c49479ab48640292eacb3b7c4be");
    }

    #[test]
    fn long_inputs_cross_block() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let mut s = Sponge::shake128();
        s.absorb(&data[..300]).absorb(&data[300..]);
        let a = s.squeeze_vec(500);
        let mut t = Sponge::shake128();
        t.absorb(&data);
        let mut b = t.squeeze_vec(200);
        b.extend(t.squeeze_vec(300));
        assert_eq!(a, b);
    }
}
