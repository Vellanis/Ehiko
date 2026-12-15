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
    pub fn shared() -> &'static Chunker {
        static C: std::sync::OnceLock<Chunker> = std::sync::OnceLock::new();
        C.get_or_init(Chunker::new)
    }

    fn new() -> Chunker {
        let mut raw = [0u8; 256 * 8];
        blake3::xof_parts("ehiko 2026 chunker gear", &[], &mut raw);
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
        let c = Chunker::new();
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
}
