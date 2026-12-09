use crate::crypto::ed25519::SigningKey;
use crate::crypto::{Point, Scalar};
use crate::util::{hex, unhex32, Result};
use crate::{bail, err};
use std::fs;
use std::path::PathBuf;

pub struct Identity {
    pub account: String,
    pub key: SigningKey,
}

impl Identity {
    pub fn from_seed(account: &str, seed: &[u8; 32]) -> Identity {
        Identity { account: account.to_string(), key: SigningKey::from_seed(seed) }
    }

    pub fn generate(account: &str) -> Identity {
        Identity { account: account.to_string(), key: SigningKey::generate() }
    }

    pub fn secret(&self) -> Scalar {
        self.key.scalar()
    }

    pub fn public(&self) -> [u8; 32] {
        self.key.public
    }

    pub fn point(&self) -> Point {
        Point::decompress(&self.key.public).expect("own key valid")
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        self.key.sign(msg)
    }

    fn kem_seed(&self) -> [u8; 64] {
        let seed = self.key.seed();
        let a = crate::crypto::blake3::derive_key("ehiko 2026 ml-kem seed d", &seed);
        let b = crate::crypto::blake3::derive_key("ehiko 2026 ml-kem seed z", &seed);
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    }

    pub fn kem_public(&self) -> Vec<u8> {
        crate::crypto::mlkem::keygen_from_seed(&self.kem_seed()).0
    }

    pub fn kem_secret(&self) -> Vec<u8> {
        crate::crypto::mlkem::keygen_from_seed(&self.kem_seed()).1
    }
}

pub fn home() -> PathBuf {
    if let Ok(h) = std::env::var("EHIKO_HOME") {
        return PathBuf::from(h);
    }
    let order: &[&str] = if cfg!(windows) { &["USERPROFILE", "HOME"] } else { &["HOME", "USERPROFILE"] };
    let base = order
        .iter()
        .find_map(|v| std::env::var_os(v).filter(|x| !x.is_empty()))
        .map(PathBuf::from)
        .expect("can't find your home folder: set EHIKO_HOME");
    base.join(".ehiko")
}

fn path() -> PathBuf {
    home().join("identity")
}

#[cfg(windows)]
mod dpapi {
    use crate::err;
    use crate::util::Result;
    use std::ffi::c_void;

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(input: *const Blob, desc: *const u16, entropy: *const Blob, reserved: *mut c_void, prompt: *mut c_void, flags: u32, out: *mut Blob) -> i32;
        fn CryptUnprotectData(input: *const Blob, desc: *mut *mut u16, entropy: *const Blob, reserved: *mut c_void, prompt: *mut c_void, flags: u32, out: *mut Blob) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
    }

    const UI_FORBIDDEN: u32 = 0x1;
    const ENTROPY: &[u8] = b"ehiko identity v1";

    fn run(data: &[u8], protect: bool) -> Result<Vec<u8>> {
        let input = Blob { len: data.len() as u32, data: data.as_ptr() as *mut u8 };
        let entropy = Blob { len: ENTROPY.len() as u32, data: ENTROPY.as_ptr() as *mut u8 };
        let mut out = Blob { len: 0, data: std::ptr::null_mut() };
        let ok = unsafe {
            if protect {
                CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
            }
        };
        if ok == 0 || out.data.is_null() {
            return Err(err!("Windows data protection failed ({})", std::io::Error::last_os_error()));
        }
        let v = unsafe { std::slice::from_raw_parts(out.data, out.len as usize).to_vec() };
        unsafe {
            std::ptr::write_bytes(out.data, 0, out.len as usize);
            LocalFree(out.data as *mut c_void);
        }
        Ok(v)
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
        run(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
        run(data, false)
    }
}

const PROTECTED: &[u8] = b"EHDP";

#[cfg(windows)]
fn encode_file(body: &[u8]) -> Result<Vec<u8>> {
    Ok([PROTECTED, &dpapi::protect(body)?].concat())
}

#[cfg(not(windows))]
fn encode_file(body: &[u8]) -> Result<Vec<u8>> {
    Ok(body.to_vec())
}

#[cfg(windows)]
fn decode_file(raw: &[u8]) -> Result<(Vec<u8>, bool)> {
    match raw.strip_prefix(PROTECTED) {
        Some(b) => Ok((dpapi::unprotect(b).map_err(|e| err!("can't unlock your identity: {} — it can only be opened by the Windows account that saved it; use `ehiko recover` with your recovery code", e.0))?, false)),
        None => Ok((raw.to_vec(), true)),
    }
}

#[cfg(not(windows))]
fn decode_file(raw: &[u8]) -> Result<(Vec<u8>, bool)> {
    if raw.starts_with(PROTECTED) {
        bail!("this identity file was protected by Windows and can't be opened here — use `ehiko recover` with your recovery code");
    }
    Ok((raw.to_vec(), false))
}

pub fn save(id: &Identity) -> Result<()> {
    let h = home();
    fs::create_dir_all(&h)?;
    let p = path();
    let body = format!("{}\n{}\n", id.account, hex(&id.key.seed()));
    crate::repo::replace_file(&p, &encode_file(body.as_bytes())?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn load() -> Result<Identity> {
    let raw = fs::read(path()).map_err(|_| err!("not logged in — run `ehiko login` (or `ehiko start` for a local-only identity)"))?;
    let (body, legacy) = decode_file(&raw)?;
    let body = String::from_utf8(body).map_err(|_| err!("corrupt identity file"))?;
    let mut it = body.lines();
    let account = it.next().unwrap_or("").to_string();
    let seed = it.next().and_then(unhex32).ok_or_else(|| err!("corrupt identity file"))?;
    let id = Identity::from_seed(&account, &seed);
    if legacy {
        save(&id)?;
    }
    Ok(id)
}

pub fn exists() -> bool {
    path().exists()
}

pub fn remove() -> Result<()> {
    let p = path();
    if p.exists() {
        let len = fs::metadata(&p)?.len() as usize;
        fs::write(&p, vec![0u8; len])?;
        fs::remove_file(&p)?;
        Ok(())
    } else {
        bail!("not logged in")
    }
}
