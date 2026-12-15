use crate::crypto::ed25519::SigningKey;
use crate::crypto::{Point, Scalar};
use crate::util::{hex, unhex32, Result};
use crate::{bail, err};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

fn write_plain(id: &Identity) -> Result<()> {
    let h = home();
    fs::create_dir_all(&h)?;
    let p = path();
    crate::repo::replace_file(&p, &encode_file(&body_of(id))?)?;
    private_file(&p)
}

fn private_file(p: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o600))?;
    }
    let _ = p;
    Ok(())
}

fn wipe_file(p: &Path) -> bool {
    match fs::metadata(p) {
        Ok(m) => {
            let _ = fs::write(p, vec![0u8; m.len() as usize]);
            fs::remove_file(p).is_ok()
        }
        Err(_) => false,
    }
}

fn body_of(id: &Identity) -> Vec<u8> {
    format!("{}\n{}\n", id.account, hex(&id.key.seed())).into_bytes()
}

fn parse_body(body: &[u8]) -> Result<Identity> {
    let body = std::str::from_utf8(body).map_err(|_| err!("corrupt identity file"))?;
    let mut it = body.lines();
    let account = it.next().unwrap_or("").to_string();
    let seed = it.next().and_then(unhex32).ok_or_else(|| err!("corrupt identity file"))?;
    Ok(Identity::from_seed(&account, &seed))
}

pub fn save(id: &Identity) -> Result<()> {
    if vault_path().exists() {
        let key = vault_key()?;
        let v = Vault::read(&vault_path())?;
        v.with_body(&key, id).write(&vault_path())?;
        return use_mode(id, &key);
    }
    write_plain(id)
}

pub fn load() -> Result<Identity> {
    let id = load_inner()?;
    crate::net::set_reader(&id.key);
    Ok(id)
}

fn load_inner() -> Result<Identity> {
    if path().exists() {
        let raw = fs::read(path()).map_err(|_| err!("can't read your identity file"))?;
        let (body, legacy) = decode_file(&raw)?;
        let id = parse_body(&body)?;
        if legacy {
            write_plain(&id)?;
        }
        return Ok(id);
    }
    if vault_path().exists() {
        if let Some((_, id)) = read_session() {
            return Ok(id);
        }
        if std::env::var("EHIKO_UNLOCK").is_err() && !crate::guide::interactive() {
            bail!("Ehiko is locked. Run  ehiko unlock  and type your password");
        }
        let pw = ask_password("password to unlock Ehiko: ")?;
        return unlock(&pw);
    }
    bail!("not logged in — run `ehiko login` (or `ehiko start` for a local-only identity)")
}

pub fn peek() -> Option<Identity> {
    if path().exists() {
        let raw = fs::read(path()).ok()?;
        return parse_body(&decode_file(&raw).ok()?.0).ok();
    }
    read_session().map(|(_, id)| id)
}

pub fn exists() -> bool {
    path().exists() || vault_path().exists()
}

pub fn remove() -> Result<()> {
    let had = exists();
    wipe_file(&path());
    wipe_file(&vault_path());
    lock();
    if !had {
        bail!("not logged in")
    }
    Ok(())
}

const VAULT: &[u8; 4] = b"EHV1";

pub fn vault_path() -> PathBuf {
    home().join("identity.vault")
}

pub fn has_password() -> bool {
    vault_path().exists()
}

pub fn mode() -> String {
    crate::config::get_or_default("ask-password")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn kdf(password: &[u8], salt: &[u8; 16], m_kib: u32, t_cost: u32) -> [u8; 32] {
    let _wait = crate::util::spin("checking your password");
    let p = crate::crypto::argon2::Params { t_cost, m_kib, lanes: 1 };
    let out = crate::crypto::argon2::argon2id(password, salt, b"", b"ehiko identity vault", &p, 32);
    let mut k = [0u8; 32];
    k.copy_from_slice(&out);
    k
}

pub struct Vault {
    m_kib: u32,
    t_cost: u32,
    salt: [u8; 16],
    wrapped: Vec<u8>,
    body: Vec<u8>,
}

impl Vault {
    fn create(id: &Identity, key: &[u8; 32], password: &[u8]) -> Vault {
        let p = crate::crypto::oprf::params();
        let mut salt = [0u8; 16];
        crate::crypto::rng::fill(&mut salt);
        let pk = kdf(password, &salt, p.m_kib, p.t_cost);
        Vault {
            m_kib: p.m_kib,
            t_cost: p.t_cost,
            salt,
            wrapped: crate::crypto::seal::sym_seal(&pk, b"ehiko vault key", key),
            body: crate::crypto::seal::sym_seal(key, b"ehiko identity", &body_of(id)),
        }
    }

    fn with_body(&self, key: &[u8; 32], id: &Identity) -> Vault {
        Vault { m_kib: self.m_kib, t_cost: self.t_cost, salt: self.salt, wrapped: self.wrapped.clone(), body: crate::crypto::seal::sym_seal(key, b"ehiko identity", &body_of(id)) }
    }

    pub fn read(p: &Path) -> Result<Vault> {
        let b = fs::read(p).map_err(|_| err!("can't read {}", crate::util::display_path(p)))?;
        let bad = || err!("{} isn't an Ehiko password file", crate::util::display_path(p));
        if b.len() < 32 || &b[..4] != VAULT {
            return Err(bad());
        }
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let (m_kib, t_cost) = (u(4), u(8));
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&b[12..28]);
        let wl = u(28) as usize;
        if b.len() < 32 + wl || m_kib == 0 || t_cost == 0 || m_kib > 4 * 1024 * 1024 || t_cost > 64 {
            return Err(bad());
        }
        Ok(Vault { m_kib, t_cost, salt, wrapped: b[32..32 + wl].to_vec(), body: b[32 + wl..].to_vec() })
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = VAULT.to_vec();
        out.extend_from_slice(&self.m_kib.to_le_bytes());
        out.extend_from_slice(&self.t_cost.to_le_bytes());
        out.extend_from_slice(&self.salt);
        out.extend_from_slice(&(self.wrapped.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.wrapped);
        out.extend_from_slice(&self.body);
        out
    }

    fn write(&self, p: &Path) -> Result<()> {
        if let Some(d) = p.parent() {
            fs::create_dir_all(d)?;
        }
        crate::repo::replace_file(p, &self.encode())?;
        private_file(p)
    }

    pub fn open(&self, password: &[u8]) -> Result<([u8; 32], Identity)> {
        let pk = kdf(password, &self.salt, self.m_kib, self.t_cost);
        let k = crate::crypto::seal::sym_open(&pk, b"ehiko vault key", &self.wrapped).map_err(|_| err!("wrong password"))?;
        let key: [u8; 32] = k.try_into().map_err(|_| err!("corrupt password file"))?;
        let body = crate::crypto::seal::sym_open(&key, b"ehiko identity", &self.body).map_err(|_| err!("corrupt password file"))?;
        Ok((key, parse_body(&body)?))
    }
}

fn session_path() -> PathBuf {
    let tag = hex(&crate::crypto::blake3::hash(home().to_string_lossy().as_bytes())[..8]);
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()) {
        Some(d) => d.join(format!("ehiko-session-{tag}")),
        None => home().join("session"),
    }
}

fn vault_hash() -> Option<[u8; 32]> {
    fs::read(vault_path()).ok().map(|b| crate::crypto::blake3::hash(&b))
}

fn read_session() -> Option<([u8; 32], Identity)> {
    let raw = fs::read(session_path()).ok()?;
    let ok = (|| {
        let (b, _) = decode_file(&raw).ok()?;
        if b.len() < 72 {
            return None;
        }
        let until = u64::from_le_bytes(b[..8].try_into().ok()?);
        if until <= now() || Some(<[u8; 32]>::try_from(&b[8..40]).ok()?) != vault_hash() {
            return None;
        }
        let key: [u8; 32] = b[40..72].try_into().ok()?;
        Some((key, parse_body(&b[72..]).ok()?))
    })();
    if ok.is_none() {
        wipe_file(&session_path());
    }
    ok
}

fn write_session(key: &[u8; 32], id: &Identity) -> Result<()> {
    let hours: u64 = crate::config::get_or_default("unlock-hours").parse().unwrap_or(8);
    if mode() != "session" || hours == 0 {
        lock();
        return Ok(());
    }
    let Some(h) = vault_hash() else { return Ok(()) };
    let mut b = (now() + hours * 3600).to_le_bytes().to_vec();
    b.extend_from_slice(&h);
    b.extend_from_slice(key);
    b.extend_from_slice(&body_of(id));
    let p = session_path();
    fs::create_dir_all(p.parent().unwrap_or(Path::new(".")))?;
    crate::repo::replace_file(&p, &encode_file(&b)?)?;
    private_file(&p)
}

pub fn session_left() -> Option<u64> {
    let raw = fs::read(session_path()).ok()?;
    let (b, _) = decode_file(&raw).ok()?;
    let until = u64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    read_session()?;
    Some(until.saturating_sub(now()))
}

pub fn lock() -> bool {
    wipe_file(&session_path())
}

pub fn ask_password(prompt: &str) -> Result<Vec<u8>> {
    if let Ok(p) = std::env::var("EHIKO_UNLOCK") {
        return Ok(p.into_bytes());
    }
    if !crate::guide::interactive() {
        bail!("this needs your Ehiko password: run it in a terminal");
    }
    Ok(crate::netcli::hidden_line(prompt)?.into_bytes())
}

pub fn unlock(password: &[u8]) -> Result<Identity> {
    let (key, id) = Vault::read(&vault_path())?.open(password)?;
    write_session(&key, &id)?;
    Ok(id)
}

fn vault_key() -> Result<[u8; 32]> {
    if let Some((k, _)) = read_session() {
        return Ok(k);
    }
    let pw = ask_password("your Ehiko password: ")?;
    Ok(Vault::read(&vault_path())?.open(&pw)?.0)
}

pub fn check_password(password: &[u8]) -> Result<Identity> {
    Ok(Vault::read(&vault_path())?.open(password)?.1)
}

fn use_mode(id: &Identity, key: &[u8; 32]) -> Result<()> {
    if mode() == "session" {
        write_session(key, id)?;
        wipe_file(&path());
        Ok(())
    } else {
        lock();
        write_plain(id)
    }
}

pub fn set_password(id: &Identity, old: Option<&[u8]>, new: &[u8]) -> Result<()> {
    let key = match (vault_path().exists(), old) {
        (false, _) => crate::crypto::rng::bytes32(),
        (true, Some(o)) => Vault::read(&vault_path())?.open(o)?.0,
        (true, None) => vault_key()?,
    };
    Vault::create(id, &key, new).write(&vault_path())?;
    use_mode(id, &key)
}

pub fn apply_mode() -> Result<()> {
    if !vault_path().exists() {
        return Ok(());
    }
    let id = load()?;
    let key = vault_key()?;
    use_mode(&id, &key)
}

pub fn adopt_vault(p: &Path, password: &[u8]) -> Result<Identity> {
    let b = fs::read(p)?;
    let (key, id) = Vault::read(p)?.open(password)?;
    fs::create_dir_all(home())?;
    crate::repo::replace_file(&vault_path(), &b)?;
    private_file(&vault_path())?;
    use_mode(&id, &key)?;
    Ok(id)
}

pub fn copy_vault_to(dir: &Path) -> Result<()> {
    if vault_path().exists() {
        fs::create_dir_all(dir)?;
        let to = dir.join("identity.vault");
        let b = fs::read(vault_path())?;
        if fs::read(&to).ok().as_deref() != Some(&b[..]) {
            crate::repo::replace_file(&to, &b)?;
        }
    }
    Ok(())
}
