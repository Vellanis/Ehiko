use crate::crypto::blake3;

pub const MIN: usize = 4 * 1024;
pub const AVG: usize = 16 * 1024;
pub const MAX: usize = 64 * 1024;

const MASK_S: u64 = !0u64 << (64 - 16);
const MASK_L: u64 = !0u64 << (64 - 12);

pub struct Chunker {
    gear: [u64; 256],
}

impl Chunker {
    pub fn new(secret: &[u8; 32]) -> Chunker {
        let mut raw = [0u8; 256 * 8];
        blake3::xof_parts("ehiko 2026 chunker gear", &[secret], &mut raw);
        let mut gear = [0u64; 256];
        for i in 0..256 {
            gear[i] = u64::from_le_bytes(raw[8 * i..8 * i + 8].try_into().unwrap());
        }
        Chunker { gear }
    }

    fn cut(&self, data: &[u8]) -> usize {
        if data.len() <= MIN {
            return data.len();
        }
        let n = data.len().min(MAX);
        let normal = n.min(AVG);
        let mut h = 0u64;
        let mut i = MIN;
        while i < normal {
            h = (h << 1).wrapping_add(self.gear[data[i] as usize]);
            if h & MASK_S == 0 {
                return i + 1;
            }
            i += 1;
        }
        while i < n {
            h = (h << 1).wrapping_add(self.gear[data[i] as usize]);
            if h & MASK_L == 0 {
                return i + 1;
            }
            i += 1;
        }
        n
    }

    pub fn chunks<'a>(&self, mut data: &'a [u8]) -> Vec<&'a [u8]> {
        let mut out = Vec::new();
        while !data.is_empty() {
            let c = self.cut(data);
            out.push(&data[..c]);
            data = &data[c..];
        }
        out
    }
}

pub fn padme(len: usize) -> usize {
    if len < 2 {
        return len.max(1);
    }
    let e = usize::BITS - 1 - len.leading_zeros();
    let s = usize::BITS - 1 - (e as usize).leading_zeros() + 1;
    let last = e - s;
    let mask = (1usize << last) - 1;
    (len + mask) & !mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pseudo(n: usize, seed: u8) -> Vec<u8> {
        let mut out = vec![0u8; n];
        blake3::xof_parts("test data", &[&[seed]], &mut out);
        out
    }

    #[test]
    fn insertion_only_disturbs_nearby_chunks() {
        let c = Chunker::new(&[1; 32]);
        let a = pseudo(1_000_000, 1);
        let mut b = a.clone();
        b.splice(500_000..500_000, b"inserted bytes here".iter().copied());
        let ca: std::collections::HashSet<&[u8]> = c.chunks(&a).into_iter().collect();
        let cb = c.chunks(&b);
        let shared = cb.iter().filter(|x| ca.contains(*x)).count();
        assert!(shared + 3 >= cb.len(), "only ~1-2 chunks should change ({shared}/{})", cb.len());
        assert!(cb.iter().all(|x| x.len() <= MAX));
        assert_eq!(cb.concat(), b);
    }

    #[test]
    fn keyed_boundaries_differ_between_repos() {
        let data = pseudo(500_000, 2);
        let x: Vec<usize> = Chunker::new(&[1; 32]).chunks(&data).iter().map(|c| c.len()).collect();
        let y: Vec<usize> = Chunker::new(&[2; 32]).chunks(&data).iter().map(|c| c.len()).collect();
        assert_ne!(x, y);
    }

    #[test]
    fn padme_bounds() {
        for n in [1usize, 2, 9, 100, 1000, 4097, 65536, 100_000] {
            let p = padme(n);
            assert!(p >= n && (p as f64) <= n as f64 * 1.13 + 1.0, "{n} -> {p}");
        }
    }
}
