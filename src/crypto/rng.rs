#[cfg(windows)]
mod os {
    use core::ffi::c_void;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, len: u32, flags: u32) -> i32;
    }

    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

    pub fn fill(buf: &mut [u8]) {
        for chunk in buf.chunks_mut(u32::MAX as usize) {
            let status = unsafe {
                BCryptGenRandom(core::ptr::null_mut(), chunk.as_mut_ptr(), chunk.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
            };
            assert!(status >= 0, "Windows randomness unavailable (BCryptGenRandom status {status:#x})");
        }
    }
}

#[cfg(not(windows))]
mod os {
    use std::fs::File;
    use std::io::Read;
    use std::sync::OnceLock;

    static URANDOM: OnceLock<File> = OnceLock::new();

    pub fn fill(buf: &mut [u8]) {
        let f = URANDOM.get_or_init(|| File::open("/dev/urandom").expect("cannot open /dev/urandom"));
        (&*f).read_exact(buf).expect("randomness unavailable");
    }
}

pub fn fill(buf: &mut [u8]) {
    os::fill(buf)
}

pub fn bytes32() -> [u8; 32] {
    let mut b = [0u8; 32];
    fill(&mut b);
    b
}

pub fn bytes64() -> [u8; 64] {
    let mut b = [0u8; 64];
    fill(&mut b);
    b
}

pub fn bytes24() -> [u8; 24] {
    let mut b = [0u8; 24];
    fill(&mut b);
    b
}

pub fn below(n: u64) -> u64 {
    assert!(n > 0);
    let zone = u64::MAX - (u64::MAX % n);
    loop {
        let mut b = [0u8; 8];
        fill(&mut b);
        let v = u64::from_le_bytes(b);
        if v < zone {
            return v % n;
        }
    }
}

pub fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        let j = below(i as u64 + 1) as usize;
        v.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_distinct_unbiased_output() {
        let a = bytes32();
        let b = bytes32();
        assert_ne!(a, b);
        let mut counts = [0u32; 4];
        for _ in 0..4000 {
            counts[below(4) as usize] += 1;
        }
        assert!(counts.iter().all(|&c| (800..1200).contains(&c)), "{counts:?}");
        let mut big = vec![0u8; 1 << 20];
        fill(&mut big);
        assert!(big.iter().filter(|&&x| x == 0).count() < 6000);
    }
}
