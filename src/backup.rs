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
    pub owner: String,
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

pub fn folder() -> Option<PathBuf> {
    crate::config::get("backup-folder").filter(|f| f != "off" && !f.is_empty()).map(|f| PathBuf::from(f).join("ehiko-backups"))
}

pub fn roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if !enabled() {
        return v;
    }
    if crate::config::get_or_default("backup-here") != "off" {
        v.push(root());
    }
    v.extend(folder());
    v
}

fn folder_root(f: &str) -> PathBuf {
    let p = PathBuf::from(f);
    if p.join("ehiko-backups").is_dir() { p.join("ehiko-backups") } else { p }
}

pub fn check_folder(f: &str) -> Result<String> {
    let p = PathBuf::from(f);
    let p = if p.is_absolute() { p } else { crate::cli::cwd().join(p) };
    let dir = p.join("ehiko-backups");
    fs::create_dir_all(&dir).map_err(|e| err!("can't write to {}: {e}", crate::util::display_path(&p)))?;
    let test = dir.join(".write-test");
    fs::write(&test, b"").map_err(|e| err!("can't write to {}: {e}", crate::util::display_path(&p)))?;
    let _ = fs::remove_file(&test);
    Ok(crate::util::display_path(&p.canonicalize()?))
}

pub fn refresh_vaults() {
    if let Some(f) = folder() {
        let _ = crate::identity::copy_vault_to(&f);
    }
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
        owner: get("owner").unwrap_or_default(),
    })
}

fn write_info(i: &Info) -> Result<()> {
    let tmp = i.dir.join("info.tmp");
    fs::write(&tmp, format!("origin={}\nname={}\ntime={}\nhead={}\nowner={}\n", i.origin.display(), i.name, i.time, i.head, i.owner))?;
    fs::rename(&tmp, i.dir.join("info"))?;
    Ok(())
}

fn list_in(root: &Path) -> Vec<Info> {
    fs::read_dir(root).map(|it| it.flatten().filter_map(|e| read_info(&e.path())).collect()).unwrap_or_default()
}

pub fn list() -> Vec<Info> {
    let mut places = vec![root()];
    places.extend(folder());
    let mut v: Vec<Info> = Vec::new();
    for p in places {
        for i in list_in(&p) {
            match v.iter_mut().find(|x| x.key == i.key) {
                Some(x) if x.time >= i.time => {}
                Some(x) => *x = i,
                None => v.push(i),
            }
        }
    }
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
    if !roots().is_empty() {
        let _ = take(r, false);
    }
}

pub fn take(r: &Repo, force: bool) -> Result<bool> {
    let places = roots();
    let Some(first) = places.first() else { return Ok(false) };
    let mut key = project_key(&r.dot)?;
    let head = r.state.head.map(|h| hex(&h)).unwrap_or_default();
    if let Some(i) = read_info(&first.join(&key)) {
        if !same(&i.origin, &r.root) {
            let copy = is_project(&i.origin) && fs::read_to_string(i.origin.join(DOT).join("id")).map(|s| s.trim() == key).unwrap_or(false);
            if copy {
                let _ = fs::remove_file(r.dot.join("id"));
                key = project_key(&r.dot)?;
            }
        } else if !force && i.head == head && now() < i.time + EVERY {
            return Ok(false);
        }
    }
    if let Ok((tree, _)) = r.snapshot() {
        let _ = r.write_local("unsaved", &tree);
    }
    let name = r.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    let mut done = false;
    let mut first_err = None;
    for (n, place) in places.iter().enumerate() {
        match take_into(r, place, &key, &name, &head) {
            Ok(t) => done |= t,
            Err(e) if n == 0 => first_err = Some(e),
            Err(_) => {}
        }
        if n > 0 || *place != root() {
            let _ = crate::identity::copy_vault_to(place);
        }
    }
    match first_err {
        Some(e) if !done => Err(e),
        _ => Ok(done),
    }
}

fn take_into(r: &Repo, place: &Path, key: &str, name: &str, head: &str) -> Result<bool> {
    let dir = place.join(key);
    private_dir(place)?;
    private_dir(&dir)?;
    let lock = dir.join("lock");
    let fresh = fs::metadata(&lock).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(600)).unwrap_or(false);
    if fresh && fs::OpenOptions::new().write(true).create_new(true).open(&lock).is_err() {
        return Ok(false);
    }
    fs::write(&lock, b"")?;
    let wait = crate::util::spin("backing up");
    let res = sync(&r.dot, &dir.join("files"));
    wait.done();
    let _ = fs::remove_file(&lock);
    res?;
    write_info(&Info { key: key.to_string(), dir: dir.clone(), origin: r.root.clone(), name: name.to_string(), time: now(), head: head.to_string(), owner: crate::util::hex(&r.id.public()) })?;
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
    let mut entries: Vec<fs::DirEntry> = match fs::read_dir(src) {
        Ok(list) => list.flatten().collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    entries.sort_by_key(|e| (e.file_type().map(|t| t.is_dir()).unwrap_or(false), e.file_name()));
    let mut keep = std::collections::HashSet::new();
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if skip(&name) {
            continue;
        }
        keep.insert(name.clone());
        let Ok(ft) = e.file_type() else { continue };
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
            let Ok(meta) = e.metadata() else { continue };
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

fn place_of(i: &Info) -> String {
    match i.dir.parent() {
        Some(p) if same(p, &root()) => String::new(),
        Some(p) => format!("  in {}", crate::util::display_path(p.parent().unwrap_or(p))),
        None => String::new(),
    }
}

pub fn show(a: &Args) -> Result<()> {
    let all = match a.get("--from") {
        Some(f) => {
            let mut v = list_in(&folder_root(f));
            v.sort_by(|a, b| b.time.cmp(&a.time).then(a.name.cmp(&b.name)));
            v
        }
        None => list(),
    };
    if all.is_empty() {
        println!("there are no backups yet. ehiko keeps one for each project after you save.");
        return Ok(());
    }
    println!("backups of your projects, newest first:");
    for (n, i) in all.iter().enumerate() {
        let state = if is_project(&i.origin) { "" } else { "  (the folder is gone)" };
        println!("  {}  {}  saved {}  {}{state}{}", n + 1, i.name, ago(i.time), crate::util::display_path(&i.origin), place_of(i));
    }
    let from = a.get("--from").map(|f| format!(" --from {f}")).unwrap_or_default();
    println!("bring one back with  ehiko bring-back NUMBER{from}  (add  --into FOLDER  to choose where)");
    Ok(())
}

fn restore_identity(a: &Args, from: Option<&Path>, owner: &str) -> Result<crate::identity::Identity> {
    use crate::identity;
    if let Some(w) = a.get("--words") {
        let (seed, kind) = crate::identity::recovery_from(w)?;
        let words = !matches!(kind, crate::identity::Recovery::Password);
        let account = a.get("--account").unwrap_or("local");
        let id = identity::Identity::from_seed(account, &seed);
        if !owner.is_empty() && owner != crate::util::hex(&id.public()) {
            bail!("{} belong to a different identity than the one that made this backup. Check for a typo and try again", if words { "those recovery words" } else { "that recovery password" });
        }
        if !identity::exists() {
            identity::save(&id)?;
            let _ = crate::guide::mark_recovery(&kind);
            if matches!(kind, crate::identity::Recovery::OldWords) {
                println!("{}", crate::identity::OLD_WORDS_NOTE);
            }
        }
        return Ok(id);
    }
    if identity::exists() {
        if !identity::has_password() {
            return identity::load();
        }
        if identity::mode() == "session" && identity::session_left().is_some() {
            if let Some(id) = identity::peek() {
                return Ok(id);
            }
        }
        let pw = identity::ask_password("your Ehiko password: ")?;
        return if identity::mode() == "session" { identity::unlock(&pw) } else { identity::check_password(&pw) };
    }
    if let Some(v) = from.map(|f| f.join("identity.vault")).filter(|v| v.is_file()) {
        let pw = identity::ask_password("your Ehiko password: ")?;
        return identity::adopt_vault(&v, &pw);
    }
    bail!("this computer has no Ehiko identity yet. Add your recovery password or recovery words:  --words \"...\"")
}

pub fn bring_back(a: &Args) -> Result<()> {
    let from = a.get("--from").map(folder_root);
    let all = match &from {
        Some(f) => {
            let mut v = list_in(f);
            if v.is_empty() {
                bail!("there are no Ehiko backups in {}", crate::util::display_path(f));
            }
            v.sort_by(|a, b| b.time.cmp(&a.time).then(a.name.cmp(&b.name)));
            v
        }
        None => list(),
    };
    let info = pick(&all, a)?;
    let target = match a.get("--into") {
        Some(f) => PathBuf::from(f),
        None if !is_project(&info.origin) => info.origin.clone(),
        None => bail!("the project is still in {}. Use  --into FOLDER  to bring back a second copy", crate::util::display_path(&info.origin)),
    };
    if is_project(&target) {
        bail!("{} already has an ehiko project", crate::util::display_path(&target));
    }
    let id = restore_identity(a, from.as_deref(), &info.owner)?;
    fs::create_dir_all(&target)?;
    crate::repo::make_room(&target)?;
    let wait = crate::util::spin("bringing the project back");
    sync(&info.dir.join("files"), &target.join(DOT))?;
    wait.done();
    let mut r = match Repo::open(&target, id) {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_dir_all(target.join(DOT));
            bail!("{}. This backup was made with another identity: add the recovery password or recovery words of that identity with  --words", e.0);
        }
    };
    let before = r.begin_op()?;
    let (_, wc) = r.snapshot()?;
    let unsaved = r.read_local_opt("unsaved").ok().flatten().and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok());
    let mut want = wc.clone();
    let mut extra = 0;
    match unsaved.map(|t| crate::store::objects::flatten(&r.store, &t)) {
        Some(Ok(flat)) => {
            let head = r.head_flat()?;
            extra = flat.iter().filter(|(p, e)| head.get(*p) != Some(e)).count() + head.keys().filter(|p| !flat.contains_key(*p)).count();
            want.extend(flat);
        }
        _ => want.extend(r.head_flat()?),
    }
    let n = want.iter().filter(|(p, e)| wc.get(*p) != Some(e)).count();
    r.materialize(&wc, &want)?;
    r.commit_op("bring the project back from a backup", before)?;
    let _ = take(&r, true);
    println!("brought back {} into {} with {n} file{} and its history up to the backup from {}", info.name, crate::util::display_path(&r.root), if n == 1 { "" } else { "s" }, ago(info.time));
    if extra > 0 {
        println!("{extra} of them had unsaved edits, which are back as unsaved changes");
    }
    Ok(())
}
