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
        Some(b) => Ok((dpapi::unprotect(b).map_err(|e| err!("can't unlock your identity: {} — it can only be opened by the Windows account that saved it; use `ehiko recover` with your recovery password or recovery words", e.0))?, false)),
        None => Ok((raw.to_vec(), true)),
    }
}

#[cfg(not(windows))]
fn decode_file(raw: &[u8]) -> Result<(Vec<u8>, bool)> {
    if raw.starts_with(PROTECTED) {
        bail!("this identity file was protected by Windows and can't be opened here — use `ehiko recover` with your recovery password or recovery words");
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
            bail!("Ehiko is locked. Run ehiko unlock and type your password");
        }
        let pw = ask_password("password to unlock Ehiko: ")?;
        return unlock(&pw);
    }
    bail!("there's no Ehiko identity on this computer yet")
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

pub const RECOVERY_MIN: usize = 12;

pub fn normalize_recovery(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn recovery_password_ok(text: &str) -> bool {
    normalize_recovery(text).chars().count() >= RECOVERY_MIN
}

const RECOVERY_PARAMS: crate::crypto::argon2::Params = crate::crypto::argon2::Params { t_cost: 3, m_kib: 256 * 1024, lanes: 1 };

fn recovery_params() -> crate::crypto::argon2::Params {
    match std::env::var("EHIKO_ARGON2_KIB").ok().and_then(|v| v.parse().ok()) {
        Some(m) => crate::crypto::argon2::Params { m_kib: m, ..RECOVERY_PARAMS },
        None => RECOVERY_PARAMS,
    }
}

fn derive_recovery(password: &str, p: &crate::crypto::argon2::Params) -> [u8; 32] {
    let out = crate::crypto::argon2::argon2id(normalize_recovery(password).as_bytes(), b"ehiko recovery password 1", b"", b"ehiko recovery", p, 32);
    let mut k = [0u8; 32];
    k.copy_from_slice(&out);
    k
}

pub fn seed_from_recovery_password(password: &str) -> [u8; 32] {
    let _wait = crate::util::spin("working out your identity from the recovery password");
    derive_recovery(password, &recovery_params())
}

pub fn looks_like_words(text: &str) -> bool {
    let all = crate::words::all();
    let t: Vec<String> = text.split_whitespace().map(|w| w.trim_end_matches(['.', ',']).to_lowercase()).filter(|w| w.parse::<u32>().is_err()).collect();
    let known = t.iter().filter(|w| all.contains(&w.as_str())).count();
    t.len() >= 12 && known * 5 >= t.len() * 4
}

fn numbered_words(text: &str) -> Option<String> {
    let t: Vec<&str> = text.split_whitespace().collect();
    let n_max = crate::words::COUNT;
    let mut found: Vec<Option<&str>> = vec![None; n_max];
    for p in t.windows(2) {
        if let Some(n) = p[0].strip_suffix('.').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=n_max).contains(n)) {
            if p[1].chars().all(|c| c.is_alphabetic()) && found[n - 1].is_none() {
                found[n - 1] = Some(p[1]);
            }
        }
    }
    let count = found.iter().take_while(|w| w.is_some()).count();
    if found[count..].iter().any(|w| w.is_some()) || (count != n_max && count != crate::words::OLD_COUNT) {
        return None;
    }
    Some(found[..count].iter().map(|w| w.unwrap()).collect::<Vec<_>>().join(" "))
}

pub enum Recovery {
    Words,
    OldWords,
    Password,
}

pub fn recovery_from(text: &str) -> crate::util::Result<([u8; 32], Recovery)> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if compact.len() == 64 && compact.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut seed = [0u8; 32];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = u8::from_str_radix(&compact[i * 2..i * 2 + 2], 16).map_err(|_| crate::err!("that identity key isn't valid"))?;
        }
        return Ok((seed, Recovery::OldWords));
    }
    let words = numbered_words(text).or_else(|| looks_like_words(text).then(|| text.to_string()));
    if let Some(w) = words {
        let d = crate::words::decode_words(&w)?;
        return Ok((d.seed, if d.old { Recovery::OldWords } else { Recovery::Words }));
    }
    if !recovery_password_ok(text) {
        crate::bail!("that is neither recovery words nor a recovery password of at least {RECOVERY_MIN} characters");
    }
    Ok((seed_from_recovery_password(text), Recovery::Password))
}

pub fn seed_from_recovery(text: &str) -> crate::util::Result<([u8; 32], bool)> {
    let (seed, kind) = recovery_from(text)?;
    Ok((seed, !matches!(kind, Recovery::Password)))
}

pub const OLD_WORDS_NOTE: &str = "these are 24 recovery words from an older Ehiko. Their check misses about 1 typo in 256, so write down your new 26 words: ehiko recovery-code";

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

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use crate::crypto::argon2::Params;

    const FAST: Params = Params { t_cost: 1, m_kib: 64, lanes: 1 };

    fn fast(p: &str) -> [u8; 32] {
        derive_recovery(p, &FAST)
    }

    fn words_for(byte: u8) -> String {
        crate::words::encode(&[byte; 32]).join(" ")
    }

    #[test]
    fn identity_keys_printed_by_early_versions_bring_the_same_identity_back() {
        let seed: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(5));
        let hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        let dashed = hex.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-");
        for text in [hex.clone(), dashed.clone(), hex.to_uppercase(), format!("  {dashed}\n")] {
            let (got, kind) = recovery_from(&text).unwrap();
            assert_eq!(got, seed, "{text}");
            assert!(matches!(kind, Recovery::OldWords));
        }
        assert!(matches!(recovery_from(&hex[..62]).unwrap().1, Recovery::Password), "a shorter key is read as a password");
    }

    #[test]
    fn the_derivation_stays_the_same_across_versions() {
        assert_eq!(crate::util::hex(&derive_recovery("my dog Rex ate the 2nd draft", &RECOVERY_PARAMS)), "5a5c2adc19ec7535487ad8e251a3dd92b6a7de434cefb1ade334b5c09edfd9be");
        assert_eq!((RECOVERY_PARAMS.t_cost, RECOVERY_PARAMS.m_kib, RECOVERY_PARAMS.lanes), (3, 256 * 1024, 1));
    }

    #[test]
    fn spaces_and_line_endings_around_and_between_words_do_not_matter() {
        assert_eq!(normalize_recovery("  my dog\tRex ate \r\n"), "my dog Rex ate");
        let k = fast("my dog Rex ate the 2nd draft");
        for v in [" my dog Rex ate the 2nd draft", "my dog Rex ate the 2nd draft \r\n", "my dog Rex\tate the 2nd draft", "\nmy dog Rex ate the 2nd\u{a0}draft"] {
            assert_eq!(fast(v), k, "{v:?}");
        }
    }

    #[test]
    fn letters_case_and_punctuation_do_matter() {
        let k = fast("my dog Rex ate the 2nd draft");
        for v in ["My dog Rex ate the 2nd draft", "my dog rex ate the 2nd draft", "my dog Rex ate the 2nd draft.", "my dog Rex ate the 2nd drafts", "mydog Rex ate the 2nd draft"] {
            assert_ne!(fast(v), k, "{v:?}");
        }
    }

    #[test]
    fn different_passwords_give_different_keys_and_none_is_all_zero() {
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..40 {
            let k = fast(&format!("recovery sentence number {i}"));
            assert_ne!(k, [0u8; 32]);
            assert!(seen.insert(k), "two passwords gave the same key at {i}");
        }
    }

    #[test]
    fn the_length_rule_counts_characters_after_spaces_are_tidied() {
        assert!(!recovery_password_ok(""));
        assert!(!recovery_password_ok("            "));
        assert!(!recovery_password_ok("abcdefghijk"));
        assert!(recovery_password_ok("abcdefghijkl"));
        assert!(!recovery_password_ok("  abcdefghijk  "));
        assert!(!recovery_password_ok("ab    cdefghi"));
        assert!(recovery_password_ok("ab cdefghijk"));
        assert!(!recovery_password_ok("пароль-моеж"));
        assert!(recovery_password_ok("пароль-моежк"));
        assert!(!recovery_password_ok("🔑🔑🔑🔑🔑🔑🔑🔑🔑🔑🔑"));
        assert!(recovery_password_ok("🔑🔑🔑🔑🔑🔑🔑🔑🔑🔑🔑🔑"));
        assert!(recovery_password_ok(&"x".repeat(5000)));
    }

    #[test]
    fn very_long_and_unusual_passwords_work() {
        let long = "a long line ".repeat(800);
        assert_eq!(fast(&long), fast(long.trim()));
        assert_ne!(fast(&long), fast(&"a long line ".repeat(799)));
        assert_ne!(fast("Grüße aus Tallinn 2026"), fast("Gruße aus Tallinn 2026"));
    }

    #[test]
    fn recovery_words_are_recognised_however_they_are_pasted() {
        let w = words_for(7);
        let list: Vec<&str> = w.split(' ').collect();
        assert!(looks_like_words(&w));
        assert!(looks_like_words(&w.to_uppercase()));
        assert!(looks_like_words(&list.join("\n")));
        assert!(looks_like_words(&list.join(",  ")));
        assert!(looks_like_words(&crate::words::grid(&[7u8; 32])));
        let numbered: String = list.iter().enumerate().map(|(i, x)| format!("{}. {x}\r\n", i + 1)).collect();
        assert!(looks_like_words(&numbered));
        for text in [w.clone(), w.to_uppercase(), numbered.clone(), crate::words::grid(&[7u8; 32])] {
            let (seed, words) = seed_from_recovery(&text).unwrap();
            assert!(words);
            assert_eq!(seed, [7u8; 32]);
        }
    }

    #[test]
    fn the_whole_printed_list_with_its_explanation_can_be_pasted() {
        let seed = [11u8; 32];
        let list = crate::words::encode(&seed);
        let grid = crate::words::grid(&seed);
        let pasted = format!("These 26 words are your identity key. Anyone who has them can act as you.\n\n{grid}\nwhen they're stored safely: ehiko recovery-code --saved\n");
        assert!(!looks_like_words(&pasted));
        assert_eq!(seed_from_recovery(&pasted).unwrap(), (seed, true));
        let column: String = list.iter().enumerate().rev().map(|(i, w)| format!("{}. {w}\n", i + 1)).collect();
        assert_eq!(seed_from_recovery(&column).unwrap(), (seed, true));
        let missing: String = list.iter().enumerate().filter(|(i, _)| *i != 13).map(|(i, w)| format!("{}. {w} ", i + 1)).collect();
        assert!(seed_from_recovery(&missing).is_err(), "23 numbered words must not turn into a password");
        let mut wrong = list.clone();
        wrong[3] = "zzzzzz";
        let typo: String = wrong.iter().enumerate().map(|(i, w)| format!("{}. {w} ", i + 1)).collect();
        assert!(seed_from_recovery(&typo).is_err());
        let (_, words) = seed_from_recovery("Step 1. open the box, step 2. read the note inside it").unwrap();
        assert!(!words, "a sentence with a few numbers is still a recovery password");
    }

    #[test]
    fn old_24_word_lists_written_by_earlier_versions_still_bring_the_same_identity_back() {
        let old = "written oracular disk friendly edit wheel regress oblique always nonce whoever hazard capital beaver bypass mere mixed amended moose coming manifest speak cabin minimum";
        let seed = derive_recovery("My Dog Rex ate the 2nd draft", &Params { t_cost: 3, m_kib: 1024, lanes: 1 });
        let (got, kind) = recovery_from(old).unwrap();
        assert_eq!(got, seed);
        assert!(matches!(kind, Recovery::OldWords));
        let numbered: String = old.split(' ').enumerate().map(|(i, w)| format!("{}. {w}  ", i + 1)).collect();
        assert!(matches!(recovery_from(&numbered).unwrap(), (s, Recovery::OldWords) if s == seed));
        let new = crate::words::encode(&seed).join(" ");
        assert!(matches!(recovery_from(&new).unwrap(), (s, Recovery::Words) if s == seed), "the new 26 words are the same identity");
        assert_eq!(new.split(' ').take(23).collect::<Vec<_>>(), old.split(' ').take(23).collect::<Vec<_>>());
    }

    #[test]
    fn a_numbered_list_of_the_wrong_length_is_not_cut_short() {
        let w = crate::words::encode(&[4u8; 32]);
        let first25: String = w.iter().take(25).enumerate().map(|(i, x)| format!("{}. {x} ", i + 1)).collect();
        assert!(recovery_from(&first25).is_err());
        let gap: String = w.iter().enumerate().filter(|(i, _)| *i != 2).map(|(i, x)| format!("{}. {x} ", i + 1)).collect();
        assert!(recovery_from(&gap).is_err());
        for k in 0u8..=255 {
            let seed = [k; 32];
            let first24: String = crate::words::encode(&seed).iter().take(24).copied().collect::<Vec<_>>().join(" ");
            if let Ok((got, _)) = recovery_from(&first24) {
                assert_eq!(got, seed, "if the first 24 new words pass as an old list, they still hold the whole key");
            }
        }
    }

    #[test]
    fn sentences_are_not_mistaken_for_recovery_words() {
        assert!(!looks_like_words("my dog Rex ate the 2nd draft of the plan"));
        assert!(!looks_like_words("1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24"));
        let w = words_for(9);
        let eleven: Vec<&str> = w.split(' ').take(11).collect();
        assert!(!looks_like_words(&eleven.join(" ")));
        let (_, words) = seed_from_recovery(&eleven.join(" ")).unwrap();
        assert!(!words, "eleven list words are long enough to be a recovery password");
        let (_, words) = seed_from_recovery("my dog Rex ate the 2nd draft of the plan").unwrap();
        assert!(!words);
    }

    #[test]
    fn mistyped_recovery_words_fail_and_never_become_a_password() {
        let w = words_for(3);
        let mut list: Vec<String> = w.split(' ').map(String::from).collect();
        list.swap(0, 1);
        assert!(seed_from_recovery(&list.join(" ")).is_err());
        let mut list: Vec<String> = w.split(' ').map(String::from).collect();
        list[5] = "zzzzzz".into();
        let e = seed_from_recovery(&list.join(" ")).unwrap_err();
        assert!(e.0.contains("word 6"), "{}", e.0);
        let list: Vec<&str> = w.split(' ').take(23).collect();
        assert!(seed_from_recovery(&list.join(" ")).is_err());
        let mut list: Vec<&str> = w.split(' ').collect();
        list.push(list[0]);
        assert!(seed_from_recovery(&list.join(" ")).is_err());
    }

    #[test]
    fn short_answers_are_refused_with_a_clear_reason() {
        for t in ["", "   ", "short", "abcdefghijk", " a b c d e f "] {
            let e = seed_from_recovery(t).unwrap_err();
            assert!(e.0.contains("neither recovery words nor a recovery password"), "{t:?}: {}", e.0);
        }
    }
}
