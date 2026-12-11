use crate::cli::Args;
use crate::crypto::rng;
use crate::repo::{is_project, Repo, DOT};
use crate::util::{hex, Result};
use crate::{bail, err};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EVERY: u64 = 600;
const SKIP: &[&str] = &["cover.lock"];

pub struct Info {
    pub key: String,
    pub dir: PathBuf,
    pub origin: PathBuf,
    pub name: String,
    pub time: u64,
    pub head: String,
}

pub fn root() -> PathBuf {
    crate::identity::home().join("backups")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn enabled() -> bool {
    !matches!(std::env::var("EHIKO_BACKUP").as_deref(), Ok("off") | Ok("0") | Ok("no"))
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn read_info(dir: &Path) -> Option<Info> {
    let text = fs::read_to_string(dir.join("info")).ok()?;
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.to_string());
    Some(Info {
        key: dir.file_name()?.to_string_lossy().to_string(),
        dir: dir.to_path_buf(),
        origin: PathBuf::from(get("origin")?),
        name: get("name").unwrap_or_default(),
        time: get("time").and_then(|t| t.parse().ok()).unwrap_or(0),
        head: get("head").unwrap_or_default(),
    })
}

fn write_info(i: &Info) -> Result<()> {
    let tmp = i.dir.join("info.tmp");
    fs::write(&tmp, format!("origin={}\nname={}\ntime={}\nhead={}\n", i.origin.display(), i.name, i.time, i.head))?;
    fs::rename(&tmp, i.dir.join("info"))?;
    Ok(())
}

pub fn list() -> Vec<Info> {
    let mut v: Vec<Info> = fs::read_dir(root()).map(|it| it.flatten().filter_map(|e| read_info(&e.path())).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.time.cmp(&a.time).then(a.name.cmp(&b.name)));
    v
}

fn project_key(dot: &Path) -> Result<String> {
    let p = dot.join("id");
    if let Ok(s) = fs::read_to_string(&p) {
        let s = s.trim();
        if s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Ok(s.to_string());
        }
    }
    let k = hex(&rng::bytes32()[..16]);
    fs::write(&p, &k)?;
    Ok(k)
}

fn private_dir(d: &Path) -> Result<()> {
    fs::create_dir_all(d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub fn maybe(r: &Repo) {
    if enabled() {
        let _ = take(r, false);
    }
}

pub fn take(r: &Repo, force: bool) -> Result<bool> {
    let mut key = project_key(&r.dot)?;
    let mut dir = root().join(&key);
    let head = r.state.head.map(|h| hex(&h)).unwrap_or_default();
    if let Some(i) = read_info(&dir) {
        if !same(&i.origin, &r.root) {
            let copy = is_project(&i.origin) && fs::read_to_string(i.origin.join(DOT).join("id")).map(|s| s.trim() == key).unwrap_or(false);
            if copy {
                let _ = fs::remove_file(r.dot.join("id"));
                key = project_key(&r.dot)?;
                dir = root().join(&key);
            }
        } else if !force && i.head == head && now() < i.time + EVERY {
            return Ok(false);
        }
    }
    private_dir(&root())?;
    private_dir(&dir)?;
    let lock = dir.join("lock");
    let fresh = fs::metadata(&lock).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(600)).unwrap_or(false);
    if fresh && fs::OpenOptions::new().write(true).create_new(true).open(&lock).is_err() {
        return Ok(false);
    }
    fs::write(&lock, b"")?;
    let res = sync(&r.dot, &dir.join("files"));
    let _ = fs::remove_file(&lock);
    res?;
    let name = r.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    write_info(&Info { key: key.clone(), dir: dir.clone(), origin: r.root.clone(), name, time: now(), head })?;
    Ok(true)
}

fn skip(name: &str) -> bool {
    name.ends_with(".tmp") || SKIP.contains(&name)
}

fn newer(src: &fs::Metadata, dst: &Path) -> bool {
    match fs::metadata(dst) {
        Ok(d) => d.len() != src.len() || matches!((src.modified(), d.modified()), (Ok(a), Ok(b)) if a > b),
        Err(_) => true,
    }
}

fn copy_file(src: &Path, dst: &Path) -> Result<()> {
    let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dst.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::copy(src, &tmp)?;
    fs::rename(&tmp, dst)?;
    Ok(())
}

pub fn sync(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(src)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| (e.file_type().map(|t| t.is_dir()).unwrap_or(false), e.file_name()));
    let mut keep = std::collections::HashSet::new();
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if skip(&name) {
            continue;
        }
        keep.insert(name.clone());
        let ft = e.file_type()?;
        let to = dst.join(&name);
        if ft.is_dir() {
            if to.is_file() {
                fs::remove_file(&to)?;
            }
            sync(&e.path(), &to)?;
        } else if ft.is_file() {
            if to.is_dir() {
                fs::remove_dir_all(&to)?;
            }
            let meta = e.metadata()?;
            if newer(&meta, &to) {
                match copy_file(&e.path(), &to) {
                    Ok(()) => {}
                    Err(_) if !e.path().exists() => {}
                    Err(x) => return Err(x),
                }
            }
        }
    }
    for e in fs::read_dir(dst)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if keep.contains(&name) {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
    }
    Ok(())
}

fn ago(t: u64) -> String {
    let s = now().saturating_sub(t);
    match s {
        0..=89 => "just now".into(),
        90..=5399 => format!("{} minutes ago", (s + 30) / 60),
        5400..=129_599 => format!("{} hours ago", (s + 1800) / 3600),
        _ => format!("{} days ago", (s + 43_200) / 86_400),
    }
}

fn pick<'a>(all: &'a [Info], a: &Args) -> Result<&'a Info> {
    if a.has("--here") {
        let here = crate::cli::cwd();
        return all.iter().find(|i| same(&i.origin, &here)).ok_or_else(|| err!("there is no backup of a project that was in this folder (see  ehiko backups)"));
    }
    let want = a.arg(0, "which backup to bring back (see  ehiko backups)")?;
    if let Ok(n) = want.parse::<usize>() {
        if n >= 1 && n <= all.len() {
            return Ok(&all[n - 1]);
        }
        bail!("there is no backup number {n} (see  ehiko backups)");
    }
    let hits: Vec<&Info> = all.iter().filter(|i| i.name == want || i.key.starts_with(want)).collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => bail!("there is no backup called '{want}' (see  ehiko backups)"),
        _ => bail!("more than one backup is called '{want}'; use its number from  ehiko backups"),
    }
}

pub fn show() -> Result<()> {
    let all = list();
    {
        if all.is_empty() {
            println!("there are no backups yet. ehiko keeps one for each project on this computer after you save.");
            return Ok(());
        }
        println!("backups of your projects, newest first:");
        for (n, i) in all.iter().enumerate() {
            let state = if is_project(&i.origin) { "" } else { "  (the folder is gone)" };
            println!("  {}  {}  saved {}  {}{state}", n + 1, i.name, ago(i.time), crate::util::display_path(&i.origin));
        }
        println!("bring one back with  ehiko bring-back NUMBER  (add  --into FOLDER  to choose where)");
    }
    Ok(())
}

pub fn bring_back(a: &Args) -> Result<()> {
    let all = list();
    let info = pick(&all, a)?;
    let target = match a.get("--into") {
        Some(f) => PathBuf::from(f),
        None if !is_project(&info.origin) => info.origin.clone(),
        None => bail!("the project is still in {}. Use  --into FOLDER  to bring back a second copy", crate::util::display_path(&info.origin)),
    };
    if is_project(&target) {
        bail!("{} already has an ehiko project", crate::util::display_path(&target));
    }
    fs::create_dir_all(&target)?;
    crate::repo::make_room(&target)?;
    sync(&info.dir.join("files"), &target.join(DOT))?;
    let mut r = Repo::open(&target, crate::identity::load()?)?;
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let mut want = wc.clone();
    want.extend(r.head_flat()?);
    let n = want.iter().filter(|(p, e)| wc.get(*p) != Some(e)).count();
    r.materialize(&wc, &want)?;
    r.commit_op("bring the project back from a backup", before)?;
    let _ = take(&r, true);
    println!("brought back {} into {} with {n} file{} and its history up to the backup from {}", info.name, crate::util::display_path(&r.root), if n == 1 { "" } else { "s" }, ago(info.time));
    Ok(())
}
