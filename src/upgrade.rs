use crate::cli::Args;
use crate::crypto::blake3;
use crate::crypto::ed25519::{self, SigningKey};
use crate::util::{hex, unhex, unhex32, Result};
use crate::{bail, err};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_FEED: &str = "https://github.com/Vellanis/Ehiko/releases/latest/download/manifest.txt";

pub fn platform() -> String {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    format!("{os}-{arch}")
}

fn release_key() -> Option<[u8; 32]> {
    if cfg!(debug_assertions) {
        if let Ok(k) = std::env::var("EHIKO_RELEASE_PUBKEY") {
            return unhex32(k.trim());
        }
    }
    option_env!("EHIKO_RELEASE_PUBKEY").and_then(unhex32)
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(|c: char| c == '.' || c == '-').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(a: &str, b: &str) -> bool {
    let (x, y) = (parse_version(a), parse_version(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

pub struct Manifest {
    pub version: String,
    pub files: Vec<(String, String, [u8; 32], u64)>,
}

fn signed_part(text: &str) -> Option<(&str, &str)> {
    let i = text.rfind("\nsig ")?;
    Some((&text[..i + 1], text[i + 5..].trim()))
}

pub fn parse_manifest(text: &str, key: &[u8; 32]) -> Result<Manifest> {
    let text = text.replace("\r\n", "\n");
    let (body, sig) = signed_part(&text).ok_or_else(|| err!("the release manifest isn't signed"))?;
    let sig: [u8; 64] = unhex(sig).and_then(|s| s.try_into().ok()).ok_or_else(|| err!("bad signature in the release manifest"))?;
    if !ed25519::verify(key, body.as_bytes(), &sig) {
        bail!("the release manifest's signature doesn't match the ehiko release key — refusing to update");
    }
    let mut lines = body.lines();
    if lines.next() != Some("ehiko-release 1") {
        bail!("unknown release manifest format");
    }
    let mut version = String::new();
    let mut files = Vec::new();
    for l in lines {
        let f: Vec<&str> = l.split_whitespace().collect();
        match f.first() {
            Some(&"version") if f.len() == 2 => version = f[1].to_string(),
            Some(&"file") if f.len() == 5 || f.len() == 6 => {
                let h = unhex32(f[3]).ok_or_else(|| err!("bad hash in manifest"))?;
                files.push((f[1].to_string(), f[2].to_string(), h, f[4].parse().map_err(|_| err!("bad size in manifest"))?));
            }
            _ => {}
        }
    }
    if version.is_empty() {
        bail!("the manifest has no version");
    }
    Ok(Manifest { version, files })
}

fn fetch(url: &str, out: &Path) -> Result<()> {
    let _wait = crate::util::spin("downloading");
    if let Some(p) = url.strip_prefix("file://") {
        fs::copy(p, out).map_err(|e| err!("can't read {p}: {e}"))?;
        return Ok(());
    }
    if !url.contains("://") {
        fs::copy(url, out).map_err(|e| err!("can't read {url}: {e}"))?;
        return Ok(());
    }
    let ok = Command::new("curl").args(["-fsSL", "--proto", "=https", "--tlsv1.2", "-o"]).arg(out).arg(url).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        bail!("couldn't download {url} (needs curl, which comes with Windows 10+, macOS and most Linux)");
    }
    Ok(())
}

fn base_of(url: &str) -> String {
    match url.rfind('/') {
        Some(i) => url[..=i].to_string(),
        None => String::new(),
    }
}

pub fn run(a: &Args) -> Result<()> {
    let key = release_key().ok_or_else(|| err!("this copy of ehiko was built without a release key, so it can't check updates — download the newest version from the project page instead"))?;
    let feed = std::env::var("EHIKO_UPDATE_URL").unwrap_or_else(|_| DEFAULT_FEED.to_string());
    let tmp = std::env::temp_dir().join(format!("ehiko-manifest-{}", std::process::id()));
    fetch(&feed, &tmp)?;
    let text = fs::read_to_string(&tmp).map_err(|_| err!("the release manifest isn't text"))?;
    let _ = fs::remove_file(&tmp);
    let m = parse_manifest(&text, &key)?;
    if !newer(&m.version, VERSION) {
        println!("ehiko {VERSION} is up to date");
        return Ok(());
    }
    let plat = platform();
    let Some((_, name, hash, size)) = m.files.iter().find(|(p, _, _, _)| *p == plat) else {
        bail!("ehiko {} is out, but there's no build for {plat} in it", m.version);
    };
    if a.has("--check") {
        println!("ehiko {} is available (you have {VERSION}) — install it with  ehiko upgrade", m.version);
        return Ok(());
    }
    let exe: PathBuf = match std::env::var("EHIKO_UPGRADE_TARGET") {
        Ok(p) if cfg!(debug_assertions) => PathBuf::from(p),
        _ => std::env::current_exe()?,
    };
    let dir = exe.parent().ok_or_else(|| err!("can't find where ehiko is installed"))?;
    let new = dir.join(format!(".ehiko-new-{}", std::process::id()));
    let url = if name.contains("://") { name.clone() } else { format!("{}{name}", base_of(&feed)) };
    println!("downloading ehiko {} for {plat}…", m.version);
    fetch(&url, &new)?;
    let data = fs::read(&new)?;
    if data.len() as u64 != *size || blake3::hash(&data) != *hash {
        let _ = fs::remove_file(&new);
        bail!("the download doesn't match the signed release (wrong size or hash) — nothing was changed");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    }
    let old = exe.with_extension("old");
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| err!("can't replace {} ({e}) — try again with permission to change that folder", exe.display()))?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        bail!("couldn't put the new version in place ({e}) — kept the old one");
    }
    println!("updated ehiko {VERSION} → {} (signature and hash checked; the previous version is kept as {})", m.version, old.file_name().unwrap().to_string_lossy());
    Ok(())
}

pub fn release(a: &Args) -> Result<()> {
    match a.arg(0, "release subcommand (keygen, sign)")? {
        "keygen" => {
            let out = PathBuf::from(a.get("--out").unwrap_or("ehiko-release.key"));
            if out.exists() {
                bail!("{} already exists — refusing to overwrite a release key", out.display());
            }
            let k = SigningKey::generate();
            fs::write(&out, hex(&k.seed()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&out, fs::Permissions::from_mode(0o600))?;
            }
            println!("release signing key written to {} — keep it offline (a hardware token or an encrypted vault)", out.display());
            println!("public key (build releases with EHIKO_RELEASE_PUBKEY set to this):\n{}", hex(&k.public));
        }
        "sign" => {
            let keyf = a.get("--key").ok_or_else(|| err!("--key FILE required"))?;
            let version = a.get("--version").ok_or_else(|| err!("--version X.Y.Z required"))?;
            let dir = PathBuf::from(a.arg(1, "folder with the release files (named ehiko-PLATFORM or ehiko-PLATFORM.exe)")?);
            let seed = unhex32(fs::read_to_string(keyf)?.trim()).ok_or_else(|| err!("bad key file"))?;
            let k = SigningKey::from_seed(&seed);
            let mut body = format!("ehiko-release 1\nversion {version}\n");
            let mut names: Vec<String> = fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("ehiko-") && !n.ends_with(".txt") && !n.ends_with(".json")).collect();
            names.sort();
            for n in &names {
                let plat = n.trim_start_matches("ehiko-").trim_end_matches(".exe").to_string();
                let data = fs::read(dir.join(n))?;
                body.push_str(&format!("file {plat} {n} {} {} {}\n", hex(&blake3::hash(&data)), data.len(), hex(&crate::crypto::sha512::sha512(&data))));
            }
            let sig = k.sign(body.as_bytes());
            let text = format!("{body}sig {}\n", hex(&sig));
            fs::write(dir.join("manifest.txt"), &text)?;
            println!("signed {} file{} into {}", names.len(), if names.len() == 1 { "" } else { "s" }, dir.join("manifest.txt").display());
        }
        other => bail!("unknown release subcommand '{other}'"),
    }
    Ok(())
}

pub fn sbom(a: &Args) -> Result<()> {
    let exe = std::env::current_exe()?;
    let hash = fs::read(&exe).map(|d| hex(&blake3::hash(&d))).unwrap_or_default();
    let serial = {
        let mut b = crate::crypto::rng::bytes32();
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let h = hex(&b[..16]);
        format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
    };
    let json = format!(
        "{{\n  \"bomFormat\": \"CycloneDX\",\n  \"specVersion\": \"1.5\",\n  \"serialNumber\": \"urn:uuid:{serial}\",\n  \"version\": 1,\n  \"metadata\": {{\n    \"tools\": [{{\"name\": \"ehiko sbom\", \"version\": \"{VERSION}\"}}],\n    \"component\": {{\n      \"type\": \"application\",\n      \"bom-ref\": \"ehiko\",\n      \"name\": \"ehiko\",\n      \"version\": \"{VERSION}\",\n      \"purl\": \"pkg:generic/ehiko@{VERSION}\",\n      \"description\": \"code hosting a team runs itself, with anonymous reviews; all cryptography implemented in-tree\",\n      \"hashes\": [{{\"alg\": \"BLAKE3\", \"content\": \"{hash}\"}}],\n      \"properties\": [{{\"name\": \"ehiko:platform\", \"value\": \"{}\"}}, {{\"name\": \"ehiko:third-party-dependencies\", \"value\": \"0\"}}]\n    }}\n  }},\n  \"components\": [],\n  \"dependencies\": [{{\"ref\": \"ehiko\", \"dependsOn\": []}}]\n}}\n",
        platform()
    );
    match a.get("--out") {
        Some(p) => {
            fs::write(p, &json)?;
            println!("wrote the software bill of materials to {p}");
        }
        None => print!("{json}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_manifests() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.1"));
        let k = SigningKey::from_seed(&[7; 32]);
        let body = format!("ehiko-release 1\nversion 1.2.3\nfile linux-x86_64 ehiko-linux-x86_64 {} 3\n", hex(&blake3::hash(b"abc")));
        let text = format!("{body}sig {}\n", hex(&k.sign(body.as_bytes())));
        let m = parse_manifest(&text, &k.public).unwrap();
        assert_eq!(m.version, "1.2.3");
        assert_eq!(m.files.len(), 1);
        assert!(parse_manifest(&text.replace("1.2.3", "1.2.4"), &k.public).is_err());
        assert!(parse_manifest(&text, &SigningKey::from_seed(&[8; 32]).public).is_err());
        let body6 = format!("ehiko-release 1\nversion 1.2.3\nfile linux-x86_64 ehiko-linux-x86_64 {} 3 {}\n", hex(&blake3::hash(b"abc")), hex(&crate::crypto::sha512::sha512(b"abc")));
        let text6 = format!("{body6}sig {}\n", hex(&k.sign(body6.as_bytes())));
        assert_eq!(parse_manifest(&text6, &k.public).unwrap().files.len(), 1);
    }
}
