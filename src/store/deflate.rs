use crate::bail;
use crate::util::Result;

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

const WINDOW: usize = 1 << 15;
const HASH_BITS: u32 = 15;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const BLOCK_TOKENS: usize = 1 << 16;

#[derive(Clone, Copy)]
struct Token {
    len: u16,
    dist: u16,
    lit: u8,
}

fn len_code(len: usize) -> usize {
    match LEN_BASE.binary_search(&(len as u16)) {
        Ok(i) => i,
        Err(i) => i - 1,
    }
}

fn dist_code(dist: usize) -> usize {
    match DIST_BASE.binary_search(&(dist as u16)) {
        Ok(i) => i,
        Err(i) => i - 1,
    }
}

struct Matcher<'a> {
    data: &'a [u8],
    head: Vec<u32>,
    prev: Vec<u32>,
    bits: u32,
    mask: usize,
    chain: usize,
    nice: usize,
}

impl<'a> Matcher<'a> {
    fn new(data: &'a [u8], chain: usize, nice: usize) -> Matcher<'a> {
        let span = data.len().next_power_of_two().clamp(1 << 10, WINDOW);
        let bits = span.trailing_zeros().min(HASH_BITS);
        Matcher { data, head: vec![u32::MAX; 1 << bits], prev: vec![u32::MAX; span], bits, mask: span - 1, chain, nice }
    }

    fn hash(&self, i: usize) -> usize {
        let d = self.data;
        let v = (d[i] as u32) | ((d[i + 1] as u32) << 8) | ((d[i + 2] as u32) << 16);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - self.bits)) as usize
    }

    fn insert(&mut self, i: usize) {
        if i + MIN_MATCH > self.data.len() {
            return;
        }
        let h = self.hash(i);
        self.prev[i & self.mask] = self.head[h];
        self.head[h] = i as u32;
    }

    fn longest(&self, i: usize, at_least: usize) -> (usize, usize) {
        let d = self.data;
        if i + MIN_MATCH > d.len() {
            return (0, 0);
        }
        let max = (d.len() - i).min(MAX_MATCH);
        let mut best = at_least.max(MIN_MATCH - 1);
        let mut best_dist = 0;
        let mut cand = self.head[self.hash(i)];
        let mut left = self.chain;
        while cand != u32::MAX && left > 0 {
            let c = cand as usize;
            if c >= i || i - c > self.mask {
                break;
            }
            if d[c + best.min(max - 1)] == d[i + best.min(max - 1)] && d[c] == d[i] {
                let n = match_len(d, c, i, max);
                if n > best {
                    best = n;
                    best_dist = i - c;
                    if n >= self.nice || n == max {
                        break;
                    }
                }
            }
            let next = self.prev[c & self.mask];
            if next != u32::MAX && next as usize >= c {
                break;
            }
            cand = next;
            left -= 1;
        }
        if best_dist == 0 {
            (0, 0)
        } else {
            (best, best_dist)
        }
    }
}

fn match_len(d: &[u8], a: usize, b: usize, max: usize) -> usize {
    let mut n = 0;
    while n + 8 <= max {
        let x = u64::from_le_bytes(d[a + n..a + n + 8].try_into().unwrap());
        let y = u64::from_le_bytes(d[b + n..b + n + 8].try_into().unwrap());
        let diff = x ^ y;
        if diff != 0 {
            return n + (diff.trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    while n < max && d[a + n] == d[b + n] {
        n += 1;
    }
    n
}

fn tokenize(data: &[u8]) -> Vec<Token> {
    let mut m = Matcher::new(data, 16, 64);
    let mut out = Vec::with_capacity(data.len() / 3 + 16);
    let mut i = 0;
    let lit = |b: u8| Token { len: 0, dist: 0, lit: b };
    while i < data.len() {
        let (len, dist) = m.longest(i, 0);
        if len >= MIN_MATCH {
            m.insert(i);
            if len < 16 && i + 1 < data.len() {
                let (l2, d2) = m.longest(i + 1, len);
                if l2 > len {
                    out.push(lit(data[i]));
                    i += 1;
                    m.insert(i);
                    for k in i + 1..i + l2 {
                        m.insert(k);
                    }
                    out.push(Token { len: l2 as u16, dist: d2 as u16, lit: 0 });
                    i += l2;
                    continue;
                }
            }
            for k in i + 1..i + len {
                m.insert(k);
            }
            out.push(Token { len: len as u16, dist: dist as u16, lit: 0 });
            i += len;
        } else {
            m.insert(i);
            out.push(lit(data[i]));
            i += 1;
        }
    }
    out
}

fn huffman_lengths(freq: &[u32], limit: u8) -> Vec<u8> {
    let n = freq.len();
    let mut f: Vec<u64> = freq.iter().map(|&x| x as u64).collect();
    loop {
        let used: Vec<usize> = (0..n).filter(|&i| f[i] > 0).collect();
        let mut lens = vec![0u8; n];
        if used.len() == 1 {
            lens[used[0]] = 1;
            return lens;
        }
        if used.is_empty() {
            return lens;
        }
        let mut weight: Vec<u64> = used.iter().map(|&i| f[i]).collect();
        let mut parent: Vec<usize> = vec![usize::MAX; used.len()];
        let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>> = (0..used.len()).map(|k| std::cmp::Reverse((weight[k], k))).collect();
        while heap.len() > 1 {
            let std::cmp::Reverse((wa, a)) = heap.pop().unwrap();
            let std::cmp::Reverse((wb, b)) = heap.pop().unwrap();
            let id = weight.len();
            weight.push(wa + wb);
            parent.push(usize::MAX);
            parent[a] = id;
            parent[b] = id;
            heap.push(std::cmp::Reverse((wa + wb, id)));
        }
        let mut depth = vec![0u8; weight.len()];
        for k in (0..weight.len()).rev() {
            if parent[k] != usize::MAX {
                depth[k] = depth[parent[k]] + 1;
            }
        }
        let max = (0..used.len()).map(|k| depth[k]).max().unwrap_or(0);
        if max <= limit {
            for (k, &i) in used.iter().enumerate() {
                lens[i] = depth[k];
            }
            return lens;
        }
        for x in f.iter_mut() {
            if *x > 0 {
                *x = (*x >> 1).max(1);
            }
        }
    }
}

fn canonical_codes(lens: &[u8]) -> Vec<u16> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u16; 16];
    let mut code = 0u16;
    for b in 1..16 {
        code = (code + count[b - 1]) << 1;
        next[b] = code;
    }
    let mut out = vec![0u16; lens.len()];
    for (i, &l) in lens.iter().enumerate() {
        if l > 0 {
            let c = next[l as usize];
            next[l as usize] += 1;
            out[i] = reverse(c, l);
        }
    }
    out
}

fn reverse(mut c: u16, l: u8) -> u16 {
    let mut r = 0u16;
    for _ in 0..l {
        r = (r << 1) | (c & 1);
        c >>= 1;
    }
    r
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    fn put(&mut self, v: u32, bits: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += bits;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

fn ensure_two(freq: &mut [u32]) {
    let used = freq.iter().filter(|&&x| x > 0).count();
    if used >= 2 {
        return;
    }
    let mut added = used;
    for x in freq.iter_mut() {
        if added >= 2 {
            break;
        }
        if *x == 0 {
            *x = 1;
            added += 1;
        }
    }
}

fn write_block(w: &mut BitWriter, tokens: &[Token], last: bool) {
    let mut lf = vec![0u32; 286];
    let mut df = vec![0u32; 30];
    for t in tokens {
        if t.len == 0 {
            lf[t.lit as usize] += 1;
        } else {
            lf[257 + len_code(t.len as usize)] += 1;
            df[dist_code(t.dist as usize)] += 1;
        }
    }
    lf[256] += 1;
    ensure_two(&mut lf);
    ensure_two(&mut df);
    let ll = huffman_lengths(&lf, 15);
    let dl = huffman_lengths(&df, 15);
    let hlit = (257..=286).rev().find(|&n| ll[n - 1] != 0).unwrap_or(257).max(257);
    let hdist = (1..=30).rev().find(|&n| dl[n - 1] != 0).unwrap_or(1).max(1);
    let mut all: Vec<u8> = ll[..hlit].to_vec();
    all.extend_from_slice(&dl[..hdist]);
    let mut rle: Vec<(u8, u8)> = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let v = all[i];
        let mut run = 1;
        while i + run < all.len() && all[i + run] == v {
            run += 1;
        }
        let mut left = run;
        if v == 0 {
            while left >= 11 {
                let k = left.min(138);
                rle.push((18, (k - 11) as u8));
                left -= k;
            }
            if left >= 3 {
                rle.push((17, (left - 3) as u8));
                left = 0;
            }
        } else {
            rle.push((v, 0));
            left -= 1;
            while left >= 3 {
                let k = left.min(6);
                rle.push((16, (k - 3) as u8));
                left -= k;
            }
        }
        for _ in 0..left {
            rle.push((v, 0));
        }
        i += run;
    }
    let mut cf = vec![0u32; 19];
    for &(s, _) in &rle {
        cf[s as usize] += 1;
    }
    ensure_two(&mut cf);
    let cl = huffman_lengths(&cf, 7);
    let cc = canonical_codes(&cl);
    let hclen = (4..=19).rev().find(|&n| cl[CL_ORDER[n - 1]] != 0).unwrap_or(4).max(4);
    w.put(last as u32, 1);
    w.put(2, 2);
    w.put((hlit - 257) as u32, 5);
    w.put((hdist - 1) as u32, 5);
    w.put((hclen - 4) as u32, 4);
    for &k in CL_ORDER.iter().take(hclen) {
        w.put(cl[k] as u32, 3);
    }
    for &(s, x) in &rle {
        w.put(cc[s as usize] as u32, cl[s as usize] as u32);
        match s {
            16 => w.put(x as u32, 2),
            17 => w.put(x as u32, 3),
            18 => w.put(x as u32, 7),
            _ => {}
        }
    }
    let lc = canonical_codes(&ll);
    let dc = canonical_codes(&dl);
    for t in tokens {
        if t.len == 0 {
            w.put(lc[t.lit as usize] as u32, ll[t.lit as usize] as u32);
        } else {
            let l = len_code(t.len as usize);
            w.put(lc[257 + l] as u32, ll[257 + l] as u32);
            w.put((t.len - LEN_BASE[l]) as u32, LEN_EXTRA[l] as u32);
            let d = dist_code(t.dist as usize);
            w.put(dc[d] as u32, dl[d] as u32);
            w.put((t.dist - DIST_BASE[d]) as u32, DIST_EXTRA[d] as u32);
        }
    }
    w.put(lc[256] as u32, ll[256] as u32);
}

pub fn compress(data: &[u8]) -> Vec<u8> {
    let tokens = tokenize(data);
    let mut w = BitWriter { out: Vec::with_capacity(data.len() / 2 + 64), acc: 0, n: 0 };
    if tokens.is_empty() {
        write_block(&mut w, &[], true);
    }
    let blocks: Vec<&[Token]> = tokens.chunks(BLOCK_TOKENS).collect();
    for (k, b) in blocks.iter().enumerate() {
        write_block(&mut w, b, k + 1 == blocks.len());
    }
    w.finish()
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u64,
    n: u32,
}

impl<'a> BitReader<'a> {
    fn refill(&mut self) {
        while self.n <= 56 {
            let b = if self.pos < self.data.len() { self.data[self.pos] } else { 0 };
            self.pos += 1;
            self.acc |= (b as u64) << self.n;
            self.n += 8;
        }
    }

    fn need(&mut self, bits: u32) -> Result<u32> {
        if self.n < bits {
            self.refill();
        }
        if self.consumed_bits() + bits as usize > self.data.len() * 8 {
            bail!("compressed data ends early");
        }
        let v = (self.acc & ((1u64 << bits) - 1)) as u32;
        self.acc >>= bits;
        self.n -= bits;
        Ok(v)
    }

    fn peek(&mut self, bits: u32) -> u32 {
        if self.n < bits {
            self.refill();
        }
        (self.acc & ((1u64 << bits) - 1)) as u32
    }

    fn skip(&mut self, bits: u32) -> Result<()> {
        if self.consumed_bits() + bits as usize > self.data.len() * 8 {
            bail!("compressed data ends early");
        }
        self.acc >>= bits;
        self.n -= bits;
        Ok(())
    }

    fn consumed_bits(&self) -> usize {
        self.pos * 8 - self.n as usize
    }

    fn align(&mut self) {
        let r = self.n % 8;
        self.acc >>= r;
        self.n -= r;
    }
}

const FAST: u32 = 10;

struct Decoder {
    fast: Vec<u32>,
    count: [u16; 16],
    symbols: Vec<u16>,
}

impl Decoder {
    fn new(lens: &[u8]) -> Result<Decoder> {
        let mut count = [0u16; 16];
        for &l in lens {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &c in count.iter().skip(1) {
            left = (left << 1) - c as i32;
            if left < 0 {
                bail!("bad compressed data: oversubscribed code");
            }
        }
        let mut offs = [0u16; 16];
        for b in 1..15 {
            offs[b + 1] = offs[b] + count[b];
        }
        let mut symbols = vec![0u16; lens.len()];
        for (s, &l) in lens.iter().enumerate() {
            if l > 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        let codes = canonical_codes(lens);
        let mut fast = vec![0u32; 1 << FAST];
        for (s, &l) in lens.iter().enumerate() {
            if l > 0 && l as u32 <= FAST {
                let step = 1usize << l;
                let mut k = codes[s] as usize;
                while k < fast.len() {
                    fast[k] = ((s as u32) << 4) | l as u32;
                    k += step;
                }
            }
        }
        Ok(Decoder { fast, count, symbols })
    }

    fn decode(&self, r: &mut BitReader) -> Result<usize> {
        let e = self.fast[r.peek(FAST) as usize];
        if e != 0 {
            r.skip(e & 15)?;
            return Ok((e >> 4) as usize);
        }
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= r.need(1)? as i32;
            let c = self.count[len] as i32;
            if code - c < first {
                return Ok(self.symbols[(index + (code - first)) as usize] as usize);
            }
            index += c;
            first += c;
            first <<= 1;
            code <<= 1;
        }
        bail!("bad compressed data: unknown code")
    }
}

fn fixed() -> (Decoder, Decoder) {
    let mut l = vec![8u8; 288];
    for x in l.iter_mut().take(256).skip(144) {
        *x = 9;
    }
    for x in l.iter_mut().take(280).skip(256) {
        *x = 7;
    }
    (Decoder::new(&l).unwrap(), Decoder::new(&[5u8; 30]).unwrap())
}

pub fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut r = BitReader { data, pos: 0, acc: 0, n: 0 };
    let mut out: Vec<u8> = Vec::with_capacity((data.len() * 3).min(limit));
    loop {
        let last = r.need(1)?;
        match r.need(2)? {
            0 => {
                r.align();
                let len = r.need(16)? as usize;
                let nlen = r.need(16)? as usize;
                if len != !nlen & 0xffff {
                    bail!("bad compressed data: stored length");
                }
                if out.len() + len > limit {
                    bail!("compressed data is larger than allowed");
                }
                for _ in 0..len {
                    out.push(r.need(8)? as u8);
                }
            }
            1 => {
                let (l, d) = fixed();
                inflate_block(&mut r, &mut out, &l, &d, limit)?;
            }
            2 => {
                let hlit = r.need(5)? as usize + 257;
                let hdist = r.need(5)? as usize + 1;
                let hclen = r.need(4)? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    bail!("bad compressed data: table sizes");
                }
                let mut cl = [0u8; 19];
                for &k in CL_ORDER.iter().take(hclen) {
                    cl[k] = r.need(3)? as u8;
                }
                let cd = Decoder::new(&cl)?;
                let mut lens = vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < lens.len() {
                    let s = cd.decode(&mut r)?;
                    let (v, n) = match s {
                        0..=15 => (s as u8, 1),
                        16 => {
                            if i == 0 {
                                bail!("bad compressed data: repeat with no previous length");
                            }
                            (lens[i - 1], 3 + r.need(2)? as usize)
                        }
                        17 => (0, 3 + r.need(3)? as usize),
                        _ => (0, 11 + r.need(7)? as usize),
                    };
                    if i + n > lens.len() {
                        bail!("bad compressed data: lengths overflow");
                    }
                    for x in lens.iter_mut().skip(i).take(n) {
                        *x = v;
                    }
                    i += n;
                }
                if lens[256] == 0 {
                    bail!("bad compressed data: no end-of-block code");
                }
                let l = Decoder::new(&lens[..hlit])?;
                let d = Decoder::new(&lens[hlit..])?;
                inflate_block(&mut r, &mut out, &l, &d, limit)?;
            }
            _ => bail!("bad compressed data: block type"),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

fn inflate_block(r: &mut BitReader, out: &mut Vec<u8>, l: &Decoder, d: &Decoder, limit: usize) -> Result<()> {
    loop {
        let s = l.decode(r)?;
        if s < 256 {
            if out.len() >= limit {
                bail!("compressed data is larger than allowed");
            }
            out.push(s as u8);
        } else if s == 256 {
            return Ok(());
        } else {
            let k = s - 257;
            if k >= 29 {
                bail!("bad compressed data: length code");
            }
            let len = LEN_BASE[k] as usize + r.need(LEN_EXTRA[k] as u32)? as usize;
            let dk = d.decode(r)?;
            if dk >= 30 {
                bail!("bad compressed data: distance code");
            }
            let dist = DIST_BASE[dk] as usize + r.need(DIST_EXTRA[dk] as u32)? as usize;
            if dist > out.len() {
                bail!("bad compressed data: distance too far back");
            }
            if out.len() + len > limit {
                bail!("compressed data is larger than allowed");
            }
            let start = out.len() - dist;
            if dist >= len {
                out.extend_from_within(start..start + len);
            } else {
                for j in 0..len {
                    let b = out[start + j];
                    out.push(b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) -> usize {
        let c = compress(data);
        assert_eq!(decompress(&c, data.len() + 1).unwrap(), data, "len {}", data.len());
        c.len()
    }

    #[test]
    fn roundtrips_many_shapes() {
        roundtrip(b"");
        roundtrip(b"a");
        roundtrip(b"ab");
        roundtrip(&[0u8; 100_000]);
        roundtrip(&(0..=255u8).collect::<Vec<_>>());
        let mut noise = vec![0u8; 70_000];
        crate::crypto::blake3::xof_parts("noise", &[b"x"], &mut noise);
        roundtrip(&noise);
        let src = include_bytes!("objects.rs");
        let n = roundtrip(src);
        assert!(n * 3 < src.len(), "source should shrink to under a third: {n} of {}", src.len());
        let mut mixed = src.to_vec();
        mixed.extend_from_slice(&noise[..5000]);
        mixed.extend_from_slice(src);
        roundtrip(&mixed);
    }

    #[test]
    fn rejects_bad_input_and_limits_size() {
        let c = compress(&[7u8; 50_000]);
        assert!(decompress(&c, 1000).is_err());
        assert!(decompress(&c[..c.len() / 2], 100_000).is_err());
        assert!(decompress(&[0xff, 0xff, 0xff], 100).is_err());
        let mut seed = [0u8; 4096];
        crate::crypto::blake3::xof_parts("fuzz", &[b"y"], &mut seed);
        for k in 0..seed.len() - 64 {
            let _ = decompress(&seed[k..k + 64], 1 << 16);
        }
    }

    #[test]
    fn reads_stored_and_fixed_blocks() {
        let stored = [1u8, 3, 0, 0xfc, 0xff, b'a', b'b', b'c'];
        assert_eq!(decompress(&stored, 10).unwrap(), b"abc");
        let fixed_abc = [0x4bu8, 0x4c, 0x4a, 0x06, 0x00];
        assert_eq!(decompress(&fixed_abc, 10).unwrap(), b"abc");
    }
}
