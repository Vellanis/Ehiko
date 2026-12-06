const OUT_LEN: usize = 32;
const KEY_LEN: usize = 32;
const BLOCK_LEN: usize = 64;
const CHUNK_LEN: usize = 1024;

const CHUNK_START: u32 = 1 << 0;
const CHUNK_END: u32 = 1 << 1;
const PARENT: u32 = 1 << 2;
const ROOT: u32 = 1 << 3;
const KEYED_HASH: u32 = 1 << 4;
const DERIVE_KEY_CONTEXT: u32 = 1 << 5;
const DERIVE_KEY_MATERIAL: u32 = 1 << 6;

const IV: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];

const MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

#[inline(always)]
fn g(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(mx);
    state[d] = (state[d] ^ state[a]).rotate_right(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(12);
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(my);
    state[d] = (state[d] ^ state[a]).rotate_right(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(7);
}

#[inline(always)]
fn round(state: &mut [u32; 16], m: &[u32; 16]) {
    g(state, 0, 4, 8, 12, m[0], m[1]);
    g(state, 1, 5, 9, 13, m[2], m[3]);
    g(state, 2, 6, 10, 14, m[4], m[5]);
    g(state, 3, 7, 11, 15, m[6], m[7]);
    g(state, 0, 5, 10, 15, m[8], m[9]);
    g(state, 1, 6, 11, 12, m[10], m[11]);
    g(state, 2, 7, 8, 13, m[12], m[13]);
    g(state, 3, 4, 9, 14, m[14], m[15]);
}

#[inline(always)]
fn permute(m: &mut [u32; 16]) {
    let mut p = [0u32; 16];
    for i in 0..16 {
        p[i] = m[MSG_PERMUTATION[i]];
    }
    *m = p;
}

fn compress(cv: &[u32; 8], block: &[u32; 16], counter: u64, block_len: u32, flags: u32) -> [u32; 16] {
    let mut state = [
        cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
        IV[0], IV[1], IV[2], IV[3],
        counter as u32, (counter >> 32) as u32, block_len, flags,
    ];
    let mut m = *block;
    round(&mut state, &m);
    for _ in 0..6 {
        permute(&mut m);
        round(&mut state, &m);
    }
    for i in 0..8 {
        state[i] ^= state[i + 8];
        state[i + 8] ^= cv[i];
    }
    state
}

fn words_from_block(bytes: &[u8]) -> [u32; 16] {
    let mut buf = [0u8; BLOCK_LEN];
    buf[..bytes.len()].copy_from_slice(bytes);
    let mut w = [0u32; 16];
    for i in 0..16 {
        w[i] = u32::from_le_bytes(buf[4 * i..4 * i + 4].try_into().unwrap());
    }
    w
}

fn words_from_key(key: &[u8; KEY_LEN]) -> [u32; 8] {
    let mut w = [0u32; 8];
    for i in 0..8 {
        w[i] = u32::from_le_bytes(key[4 * i..4 * i + 4].try_into().unwrap());
    }
    w
}

#[derive(Clone)]
struct Output {
    cv: [u32; 8],
    block: [u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
}

impl Output {
    fn chaining_value(&self) -> [u32; 8] {
        let s = compress(&self.cv, &self.block, self.counter, self.block_len, self.flags);
        s[..8].try_into().unwrap()
    }

    fn root_bytes(&self, out: &mut [u8]) {
        let mut counter = 0u64;
        for chunk in out.chunks_mut(2 * OUT_LEN) {
            let s = compress(&self.cv, &self.block, counter, self.block_len, self.flags | ROOT);
            for (i, b) in chunk.iter_mut().enumerate() {
                *b = s[i / 4].to_le_bytes()[i % 4];
            }
            counter += 1;
        }
    }
}

fn parent_output(left: &[u32; 8], right: &[u32; 8], key: &[u32; 8], flags: u32) -> Output {
    let mut block = [0u32; 16];
    block[..8].copy_from_slice(left);
    block[8..].copy_from_slice(right);
    Output { cv: *key, block, counter: 0, block_len: BLOCK_LEN as u32, flags: PARENT | flags }
}

fn chunk_output(chunk: &[u8], key: &[u32; 8], counter: u64, flags: u32) -> Output {
    let mut cv = *key;
    let mut blocks: Vec<&[u8]> = chunk.chunks(BLOCK_LEN).collect();
    if blocks.is_empty() {
        blocks.push(&[]);
    }
    let last = blocks.len() - 1;
    for (i, b) in blocks.iter().enumerate() {
        let mut f = flags;
        if i == 0 {
            f |= CHUNK_START;
        }
        let words = words_from_block(b);
        if i == last {
            return Output { cv, block: words, counter, block_len: b.len() as u32, flags: f | CHUNK_END };
        }
        let s = compress(&cv, &words, counter, BLOCK_LEN as u32, f);
        cv = s[..8].try_into().unwrap();
    }
    unreachable!()
}

#[cfg(target_arch = "x86_64")]
macro_rules! rotr {
    ($or:ident, $srli:ident, $slli:ident, $x:expr, $r:literal) => {{
        let t = $x;
        $or($srli::<$r>(t), $slli::<{ 32 - $r }>(t))
    }};
}

#[cfg(target_arch = "x86_64")]
macro_rules! gv {
    ($s:ident, $add:ident, $xor:ident, $or:ident, $srli:ident, $slli:ident, $a:literal, $b:literal, $c:literal, $d:literal, $x:expr, $y:expr) => {
        $s[$a] = $add($add($s[$a], $s[$b]), $x);
        $s[$d] = rotr!($or, $srli, $slli, $xor($s[$d], $s[$a]), 16);
        $s[$c] = $add($s[$c], $s[$d]);
        $s[$b] = rotr!($or, $srli, $slli, $xor($s[$b], $s[$c]), 12);
        $s[$a] = $add($add($s[$a], $s[$b]), $y);
        $s[$d] = rotr!($or, $srli, $slli, $xor($s[$d], $s[$a]), 8);
        $s[$c] = $add($s[$c], $s[$d]);
        $s[$b] = rotr!($or, $srli, $slli, $xor($s[$b], $s[$c]), 7);
    };
}

#[cfg(target_arch = "x86_64")]
macro_rules! wide_chunks {
    ($name:ident, $feat:literal, $n:literal, $t:ty, $set1:ident, $loadu:ident, $storeu:ident, $add:ident, $xor:ident, $or:ident, $srli:ident, $slli:ident) => {
        #[target_feature(enable = $feat)]
        unsafe fn $name(input: &[u8], key: &[u32; 8], counter: u64, flags: u32, out: &mut [[u32; 8]]) {
            use std::arch::x86_64::*;
            unsafe {
                let mut cv = [$set1(0); 8];
                for i in 0..8 {
                    cv[i] = $set1(key[i] as i32);
                }
                let mut lo = [0u32; $n];
                let mut hi = [0u32; $n];
                for l in 0..$n {
                    let c = counter + l as u64;
                    lo[l] = c as u32;
                    hi[l] = (c >> 32) as u32;
                }
                let lo = $loadu(lo.as_ptr() as *const $t);
                let hi = $loadu(hi.as_ptr() as *const $t);
                for b in 0..CHUNK_LEN / BLOCK_LEN {
                    let mut m = [$set1(0); 16];
                    for w in 0..16 {
                        let mut a = [0u32; $n];
                        for l in 0..$n {
                            let o = l * CHUNK_LEN + b * BLOCK_LEN + 4 * w;
                            a[l] = u32::from_le_bytes([input[o], input[o + 1], input[o + 2], input[o + 3]]);
                        }
                        m[w] = $loadu(a.as_ptr() as *const $t);
                    }
                    let mut f = flags;
                    if b == 0 {
                        f |= CHUNK_START;
                    }
                    if b == CHUNK_LEN / BLOCK_LEN - 1 {
                        f |= CHUNK_END;
                    }
                    let mut s = [
                        cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
                        $set1(IV[0] as i32), $set1(IV[1] as i32), $set1(IV[2] as i32), $set1(IV[3] as i32),
                        lo, hi, $set1(BLOCK_LEN as i32), $set1(f as i32),
                    ];
                    for r in 0..7 {
                        gv!(s, $add, $xor, $or, $srli, $slli, 0, 4, 8, 12, m[0], m[1]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 1, 5, 9, 13, m[2], m[3]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 2, 6, 10, 14, m[4], m[5]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 3, 7, 11, 15, m[6], m[7]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 0, 5, 10, 15, m[8], m[9]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 1, 6, 11, 12, m[10], m[11]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 2, 7, 8, 13, m[12], m[13]);
                        gv!(s, $add, $xor, $or, $srli, $slli, 3, 4, 9, 14, m[14], m[15]);
                        if r < 6 {
                            m = [m[2], m[6], m[3], m[10], m[7], m[0], m[4], m[13], m[1], m[11], m[12], m[5], m[9], m[14], m[15], m[8]];
                        }
                    }
                    for i in 0..8 {
                        cv[i] = $xor(s[i], s[i + 8]);
                    }
                }
                for i in 0..8 {
                    let mut a = [0u32; $n];
                    $storeu(a.as_mut_ptr() as *mut $t, cv[i]);
                    for l in 0..$n {
                        out[l][i] = a[l];
                    }
                }
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
wide_chunks!(chunks8_avx2, "avx2", 8, __m256i, _mm256_set1_epi32, _mm256_loadu_si256, _mm256_storeu_si256, _mm256_add_epi32, _mm256_xor_si256, _mm256_or_si256, _mm256_srli_epi32, _mm256_slli_epi32);

#[cfg(target_arch = "x86_64")]
wide_chunks!(chunks4_sse2, "sse2", 4, __m128i, _mm_set1_epi32, _mm_loadu_si128, _mm_storeu_si128, _mm_add_epi32, _mm_xor_si128, _mm_or_si128, _mm_srli_epi32, _mm_slli_epi32);

const WIDE: usize = 8 * CHUNK_LEN;

fn full_chunk_cvs(input: &[u8], key: &[u32; 8], counter: u64, flags: u32) -> Vec<[u32; 8]> {
    let n = input.len() / CHUNK_LEN;
    let mut out = vec![[0u32; 8]; n];
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            while n - done >= 8 {
                unsafe { chunks8_avx2(&input[done * CHUNK_LEN..(done + 8) * CHUNK_LEN], key, counter + done as u64, flags, &mut out[done..done + 8]) };
                done += 8;
            }
        }
        while n - done >= 4 {
            unsafe { chunks4_sse2(&input[done * CHUNK_LEN..(done + 4) * CHUNK_LEN], key, counter + done as u64, flags, &mut out[done..done + 4]) };
            done += 4;
        }
    }
    while done < n {
        out[done] = chunk_output(&input[done * CHUNK_LEN..(done + 1) * CHUNK_LEN], key, counter + done as u64, flags).chaining_value();
        done += 1;
    }
    out
}

fn merge_cvs(cvs: &[[u32; 8]], key: &[u32; 8], flags: u32) -> [u32; 8] {
    if cvs.len() == 1 {
        return cvs[0];
    }
    let mut p = 1;
    while p * 2 < cvs.len() {
        p *= 2;
    }
    parent_output(&merge_cvs(&cvs[..p], key, flags), &merge_cvs(&cvs[p..], key, flags), key, flags).chaining_value()
}

fn small_subtree(input: &[u8], key: &[u32; 8], counter: u64, flags: u32) -> Output {
    let full = if input.len() % CHUNK_LEN == 0 { input.len() } else { input.len() - input.len() % CHUNK_LEN };
    let mut cvs = full_chunk_cvs(&input[..full], key, counter, flags);
    if full < input.len() {
        cvs.push(chunk_output(&input[full..], key, counter + cvs.len() as u64, flags).chaining_value());
    }
    let mut p = 1;
    while p * 2 < cvs.len() {
        p *= 2;
    }
    parent_output(&merge_cvs(&cvs[..p], key, flags), &merge_cvs(&cvs[p..], key, flags), key, flags)
}

#[derive(Clone)]
struct ChunkState {
    cv: [u32; 8],
    counter: u64,
    buf: [u8; BLOCK_LEN],
    buf_len: usize,
    blocks_done: usize,
    flags: u32,
}

impl ChunkState {
    fn new(key: &[u32; 8], counter: u64, flags: u32) -> Self {
        ChunkState { cv: *key, counter, buf: [0; BLOCK_LEN], buf_len: 0, blocks_done: 0, flags }
    }
    fn len(&self) -> usize {
        BLOCK_LEN * self.blocks_done + self.buf_len
    }
    fn start_flag(&self) -> u32 {
        if self.blocks_done == 0 { CHUNK_START } else { 0 }
    }
    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.buf_len == BLOCK_LEN {
                let w = words_from_block(&self.buf);
                let s = compress(&self.cv, &w, self.counter, BLOCK_LEN as u32, self.flags | self.start_flag());
                self.cv = s[..8].try_into().unwrap();
                self.blocks_done += 1;
                self.buf = [0; BLOCK_LEN];
                self.buf_len = 0;
            }
            let take = (BLOCK_LEN - self.buf_len).min(input.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
            self.buf_len += take;
            input = &input[take..];
        }
    }
    fn output(&self) -> Output {
        Output {
            cv: self.cv,
            block: words_from_block(&self.buf[..self.buf_len]),
            counter: self.counter,
            block_len: self.buf_len as u32,
            flags: self.flags | self.start_flag() | CHUNK_END,
        }
    }
}

#[derive(Clone)]
pub struct Hasher {
    chunk: ChunkState,
    key: [u32; 8],
    stack: Vec<[u32; 8]>,
    flags: u32,
}

impl Hasher {
    fn with(key: [u32; 8], flags: u32) -> Self {
        Hasher { chunk: ChunkState::new(&key, 0, flags), key, stack: Vec::new(), flags }
    }
    pub fn new() -> Self {
        Self::with(IV, 0)
    }
    pub fn new_keyed(key: &[u8; KEY_LEN]) -> Self {
        Self::with(words_from_key(key), KEYED_HASH)
    }
    pub fn new_derive_key(context: &str) -> Self {
        let mut h = Self::with(IV, DERIVE_KEY_CONTEXT);
        h.update(context.as_bytes());
        let mut ck = [0u8; KEY_LEN];
        h.finalize_xof(&mut ck);
        Self::with(words_from_key(&ck), DERIVE_KEY_MATERIAL)
    }

    fn add_chunk_cv(&mut self, mut cv: [u32; 8], mut total_chunks: u64) {
        while total_chunks & 1 == 0 {
            let left = self.stack.pop().unwrap();
            cv = parent_output(&left, &cv, &self.key, self.flags).chaining_value();
            total_chunks >>= 1;
        }
        self.stack.push(cv);
    }

    pub fn update(&mut self, mut input: &[u8]) -> &mut Self {
        while !input.is_empty() {
            if self.chunk.len() == CHUNK_LEN {
                let cv = self.chunk.output().chaining_value();
                let total = self.chunk.counter + 1;
                self.add_chunk_cv(cv, total);
                self.chunk = ChunkState::new(&self.key, total, self.flags);
            }
            if self.chunk.len() == 0 && input.len() > WIDE {
                let n = ((input.len() - 1) / (WIDE)) * WIDE;
                let base = self.chunk.counter;
                for (i, cv) in full_chunk_cvs(&input[..n], &self.key, base, self.flags).into_iter().enumerate() {
                    self.add_chunk_cv(cv, base + i as u64 + 1);
                }
                self.chunk = ChunkState::new(&self.key, base + (n / CHUNK_LEN) as u64, self.flags);
                input = &input[n..];
                continue;
            }
            let take = (CHUNK_LEN - self.chunk.len()).min(input.len());
            self.chunk.update(&input[..take]);
            input = &input[take..];
        }
        self
    }

    pub fn finalize_xof(&self, out: &mut [u8]) {
        let mut output = self.chunk.output();
        for left in self.stack.iter().rev() {
            output = parent_output(left, &output.chaining_value(), &self.key, self.flags);
        }
        output.root_bytes(out);
    }

    pub fn finalize(&self) -> [u8; OUT_LEN] {
        let mut out = [0u8; OUT_LEN];
        self.finalize_xof(&mut out);
        out
    }
}

impl Default for Hasher {
    fn default() -> Self {
        Self::new()
    }
}

const PARALLEL_MIN: usize = 256 * 1024;

fn left_len(len: usize) -> usize {
    let full_chunks = (len - 1) / CHUNK_LEN;
    let mut p = 1usize;
    while p * 2 <= full_chunks {
        p *= 2;
    }
    p * CHUNK_LEN
}

fn subtree_output(input: &[u8], key: &[u32; 8], counter: u64, flags: u32, depth: u32) -> Output {
    if input.len() <= CHUNK_LEN {
        return chunk_output(input, key, counter, flags);
    }
    if input.len() <= WIDE {
        return small_subtree(input, key, counter, flags);
    }
    let l = left_len(input.len());
    let (a, b) = input.split_at(l);
    let right_counter = counter + (l / CHUNK_LEN) as u64;
    let (lo, ro) = if input.len() >= PARALLEL_MIN && depth > 0 {
        std::thread::scope(|s| {
            let h = s.spawn(|| subtree_output(a, key, counter, flags, depth - 1).chaining_value());
            let r = subtree_output(b, key, right_counter, flags, depth - 1).chaining_value();
            (h.join().unwrap(), r)
        })
    } else {
        (
            subtree_output(a, key, counter, flags, 0).chaining_value(),
            subtree_output(b, key, right_counter, flags, 0).chaining_value(),
        )
    };
    parent_output(&lo, &ro, key, flags)
}

fn thread_depth() -> u32 {
    let n = crate::util::cores();
    (usize::BITS - n.leading_zeros()).saturating_sub(1) + 1
}

fn tree_hash(input: &[u8], key: &[u32; 8], flags: u32) -> [u8; OUT_LEN] {
    let mut out = [0u8; OUT_LEN];
    subtree_output(input, key, 0, flags, thread_depth()).root_bytes(&mut out);
    out
}

pub fn hash(input: &[u8]) -> [u8; OUT_LEN] {
    tree_hash(input, &IV, 0)
}

pub fn keyed_hash(key: &[u8; KEY_LEN], input: &[u8]) -> [u8; OUT_LEN] {
    tree_hash(input, &words_from_key(key), KEYED_HASH)
}

pub fn derive_key(context: &str, material: &[u8]) -> [u8; OUT_LEN] {
    let mut ch = Hasher::with(IV, DERIVE_KEY_CONTEXT);
    ch.update(context.as_bytes());
    let ck = ch.finalize();
    tree_hash(material, &words_from_key(&ck), DERIVE_KEY_MATERIAL)
}

pub fn hash_parts(domain: &str, parts: &[&[u8]]) -> [u8; OUT_LEN] {
    let mut h = Hasher::new_derive_key(domain);
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize()
}

pub fn xof_parts(domain: &str, parts: &[&[u8]], out: &mut [u8]) {
    let mut h = Hasher::new_derive_key(domain);
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize_xof(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    const KEY: &[u8; 32] = b"whats the Elvish word for friend";
    const CTX: &str = "BLAKE3 2019-12-27 16:29:52 test vectors context";

    fn input(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    const VECTORS: &[(usize, &str, &str, &str)] = &[
        (0, "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
            "92b2b75604ed3c761f9d6f62392c8a9227ad0ea3f09573e783f1498a4ed60d26",
            "2cc39783c223154fea8dfb7c1b1660f2ac2dcbd1c1de8277b0b0dd39b7e50d7d"),
        (1, "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213",
            "6d7878dfff2f485635d39013278ae14f1454b8c0a3a2d34bc1ab38228a80c95b",
            "b3e2e340a117a499c6cf2398a19ee0d29cca2bb7404c73063382693bf66cb06c"),
        (1024, "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7",
            "75c46f6f3d9eb4f55ecaaee480db732e6c2105546f1e675003687c31719c7ba4",
            "7356cd7720d5b66b6d0697eb3177d9f8d73a4a5c5e968896eb6a689684302706"),
        (1025, "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
            "357dc55de0c7e382c900fd6e320acc04146be01db6a8ce7210b7189bd664ea69",
            "effaa245f065fbf82ac186839a249707c3bddf6d3fdda22d1b95a3c970379bcb"),
        (2049, "5f4d72f40d7a5f82b15ca2b2e44b1de3c2ef86c426c95c1af0b6879522563030",
            "9f29700902f7c86e514ddc4df1e3049f258b2472b6dd5267f61bf13983b78dd5",
            "2ea477c5515cc3dd606512ee72bb3e0e758cfae7232826f35fb98ca1bcbdf273"),
        (8193, "bab6c09cb8ce8cf459261398d2e7aef35700bf488116ceb94a36d0f5f1b7bc3b",
            "954a2a75420c8d6547e3ba5b98d963e6fa6491addc8c023189cc519821b4a1f5",
            "af1e0346e389b17c23200270a64aa4e1ead98c61695d917de7d5b00491c9b0f1"),
        (102400, "bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085",
            "1c35d1a5811083fd7119f5d5d1ba027b4d01c0c6c49fb6ff2cf75393ea5db4a7",
            "4652cff7a3f385a6103b5c260fc1593e13c778dbe608efb092fe7ee69df6e9c6"),
    ];

    #[test]
    fn official_vectors_tree_path() {
        for &(n, h, k, d) in VECTORS {
            let inp = input(n);
            assert_eq!(hex(&hash(&inp)), h, "hash len {n}");
            assert_eq!(hex(&keyed_hash(KEY, &inp)), k, "keyed len {n}");
            assert_eq!(hex(&derive_key(CTX, &inp)), d, "derive len {n}");
        }
    }

    #[test]
    fn official_vectors_incremental_path() {
        for &(n, h, k, d) in VECTORS {
            let inp = input(n);
            let mut a = Hasher::new();
            let mut b = Hasher::new_keyed(KEY);
            let mut c = Hasher::new_derive_key(CTX);
            for piece in inp.chunks(37) {
                a.update(piece);
                b.update(piece);
                c.update(piece);
            }
            assert_eq!(hex(&a.finalize()), h);
            assert_eq!(hex(&b.finalize()), k);
            assert_eq!(hex(&c.finalize()), d);
            let mut whole = Hasher::new_keyed(KEY);
            whole.update(&inp);
            assert_eq!(hex(&whole.finalize()), k, "whole keyed len {n}");
        }
    }

    #[test]
    fn paths_agree_on_many_lengths_including_parallel() {
        for n in [0, 63, 64, 65, 1023, 2048, 3073, 7169, 8192, 8193, 9216, 16384, 16385, 65537, 300_000, 1_048_577, 3_000_001] {
            let inp = input(n);
            let mut h = Hasher::new();
            h.update(&inp);
            assert_eq!(hash(&inp), h.finalize(), "len {n}");
        }
    }

    #[test]
    fn xof_prefix_consistent() {
        let mut long = [0u8; 131];
        let mut h = Hasher::new();
        h.update(b"abc");
        h.finalize_xof(&mut long);
        assert_eq!(&long[..32], &h.finalize());
    }
}
