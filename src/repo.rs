use crate::crypto::{blake3, rng};
use crate::identity::Identity;
use crate::store::objects::{build_tree, flatten, MODE_FILE};
#[cfg(unix)]
use crate::store::objects::MODE_EXEC;
use crate::store::{Flat, Id, ObjectStore, Version};
use crate::util::{hex, Dec, Enc, Result};
use crate::{bail, err};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DOT: &str = ".ehiko";

pub fn vshort(id: &Id) -> String {
    hex(&id[..6])
}

pub fn cshort(id: &Id) -> String {
    id[..6].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'k' + n) as char).collect()
}

fn change_prefix_to_hex(s: &str) -> Option<String> {
    if s.is_empty() || !s.bytes().all(|c| (b'k'..=b'z').contains(&c)) {
        return None;
    }
    Some(s.bytes().map(|c| char::from_digit((c - b'k') as u32, 16).unwrap()).collect())
}

#[derive(Clone, Debug, Default)]
pub struct MoveState {
    pub branch: String,
    pub orig_head: Id,
    pub remaining: Vec<Id>,
    pub base: Id,
    pub current_old: Option<Id>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub current: String,
    pub branches: BTreeMap<String, Id>,
    pub head: Option<Id>,
    pub merging: Option<(Id, String)>,
    pub moving: Option<MoveState>,
    pub versions: BTreeSet<Id>,
}

fn enc_ids(e: &mut Enc, v: &[Id]) {
    e.u32(v.len() as u32);
    for x in v {
        e.raw(x);
    }
}

fn dec_ids(d: &mut Dec) -> Result<Vec<Id>> {
    let n = d.u32()? as usize;
    (0..n).map(|_| d.arr32()).collect()
}

impl State {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        e.str(&self.current).u32(self.branches.len() as u32);
        for (k, v) in &self.branches {
            e.str(k).raw(v);
        }
        e.opt32(&self.head);
        match &self.merging {
            Some((id, label)) => {
                e.u8(1).raw(id).str(label);
            }
            None => {
                e.u8(0);
            }
        }
        match &self.moving {
            Some(m) => {
                e.u8(1).str(&m.branch).raw(&m.orig_head).raw(&m.base).opt32(&m.current_old);
                enc_ids(&mut e, &m.remaining);
            }
            None => {
                e.u8(0);
            }
        }
        enc_ids(&mut e, &self.versions.iter().copied().collect::<Vec<_>>());
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<State> {
        let mut d = Dec::new(b);
        let current = d.str()?;
        let n = d.u32()? as usize;
        let mut branches = BTreeMap::new();
        for _ in 0..n {
            let k = d.str()?;
            branches.insert(k, d.arr32()?);
        }
        let head = d.opt32()?;
        let merging = match d.u8()? {
            0 => None,
            _ => Some((d.arr32()?, d.str()?)),
        };
        let moving = match d.u8()? {
            0 => None,
            _ => Some(MoveState {
                branch: d.str()?,
                orig_head: d.arr32()?,
                base: d.arr32()?,
                current_old: d.opt32()?,
                remaining: dec_ids(&mut d)?,
            }),
        };
        let versions = dec_ids(&mut d)?.into_iter().collect();
        d.finish()?;
        Ok(State { current, branches, head, merging, moving, versions })
    }
}

#[derive(Clone)]
pub struct Snapshot {
    pub state: Vec<u8>,
    pub wc: Id,
}

#[derive(Clone)]
pub struct OpEntry {
    pub name: String,
    pub before: Snapshot,
    pub after: Snapshot,
    pub undone: bool,
}

pub(crate) fn enc_ops(ops: &[OpEntry]) -> Vec<u8> {
    let mut e = Enc::new();
    e.u32(ops.len() as u32);
    for o in ops {
        e.str(&o.name).bytes(&o.before.state).raw(&o.before.wc).bytes(&o.after.state).raw(&o.after.wc).u8(o.undone as u8);
    }
    e.finish()
}

pub(crate) fn dec_ops(b: &[u8]) -> Result<Vec<OpEntry>> {
    let mut d = Dec::new(b);
    let n = d.u32()? as usize;
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(OpEntry {
            name: d.str()?,
            before: Snapshot { state: d.bytes()?, wc: d.arr32()? },
            after: Snapshot { state: d.bytes()?, wc: d.arr32()? },
            undone: d.u8()? != 0,
        });
    }
    Ok(v)
}

pub struct Ignore {
    pats: Vec<(String, bool)>,
}

pub fn glob(p: &[u8], s: &[u8]) -> bool {
    match (p.first(), s.first()) {
        (None, None) => true,
        (Some(b'*'), _) if p.get(1) == Some(&b'*') => {
            let rest = if p.get(2) == Some(&b'/') { &p[3..] } else { &p[2..] };
            (0..=s.len()).any(|i| glob(rest, &s[i..]))
        }
        (Some(b'*'), _) => {
            let mut i = 0;
            loop {
                if glob(&p[1..], &s[i..]) {
                    return true;
                }
                if i >= s.len() || s[i] == b'/' {
                    return false;
                }
                i += 1;
            }
        }
        (Some(b'?'), Some(c)) if *c != b'/' => glob(&p[1..], &s[1..]),
        (Some(a), Some(b)) if a == b => glob(&p[1..], &s[1..]),
        _ => false,
    }
}

pub fn replace_file(target: &Path, data: &[u8]) -> Result<()> {
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = target.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), rng::below(u64::MAX)));
    fs::write(&tmp, data)?;
    let mut last = None;
    for attempt in 0..8 {
        match fs::rename(&tmp, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last.map(Into::into).unwrap_or_else(|| err!("couldn't replace {}", target.display())))
}

const EDITOR_TEMP: &[&str] = &["~$*", "~WRL*.tmp", ".~lock.*", "*.swp", "*.swx", "*~", "#*#", ".DS_Store", "Thumbs.db", "desktop.ini"];

impl Ignore {
    pub fn load(root: &Path) -> Ignore {
        let mut pats: Vec<(String, bool)> = EDITOR_TEMP.iter().map(|p| (p.to_string(), false)).collect();
        let text = [".ehikoignore", ".gitignore"].iter().filter_map(|f| fs::read_to_string(root.join(f)).ok()).collect::<Vec<_>>().join("\n");
        {
            let t = text;
            for l in t.lines() {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') || l.starts_with('!') {
                    continue;
                }
                let l = l.strip_prefix("**/").unwrap_or(l);
                let dir_only = l.ends_with('/');
                pats.push((l.trim_end_matches('/').trim_start_matches('/').to_string(), dir_only));
            }
        }
        Ignore { pats }
    }

    pub fn ignored(&self, rel: &str, is_dir: bool) -> bool {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        self.pats.iter().any(|(p, dir_only)| {
            if *dir_only && !is_dir {
                return false;
            }
            if p.contains('/') { glob(p.as_bytes(), rel.as_bytes()) } else { glob(p.as_bytes(), name.as_bytes()) }
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Stat {
    size: u64,
    mtime: u128,
    ino: u64,
    mode: u8,
}

fn stat_of(m: &fs::Metadata) -> Stat {
    let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    #[cfg(unix)]
    let (ino, mode) = {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        (m.ino(), if m.permissions().mode() & 0o111 != 0 { MODE_EXEC } else { MODE_FILE })
    };
    #[cfg(not(unix))]
    let (ino, mode) = (0u64, MODE_FILE);
    Stat { size: m.len(), mtime, ino, mode }
}

pub struct Repo {
    pub root: PathBuf,
    pub dot: PathBuf,
    pub store: ObjectStore,
    pub state: State,
    pub id: Identity,
}

const FORMAT: &str = "format";
pub(crate) const FORMAT_TEXT: &[u8] = b"ehiko plain 1\n";

pub fn is_project(dir: &Path) -> bool {
    let dot = dir.join(DOT);
    if !dot.join(FORMAT).is_file() && !dot.join("keyring").is_file() {
        return false;
    }
    let home = crate::identity::home();
    match (dot.canonicalize(), home.canonicalize()) {
        (Ok(a), Ok(b)) => a != b,
        _ => dot != home,
    }
}

pub fn find_root(start: &Path) -> Result<PathBuf> {
    let mut p = start.canonicalize()?;
    loop {
        if is_project(&p) || (p.join(crate::legacy::WORK).is_dir() && crate::legacy::wait_for_swap(&p)) {
            return Ok(p);
        }
        if !p.pop() {
            bail!("not inside an Ehiko project");
        }
    }
}

pub fn make_room(root: &Path) -> Result<()> {
    let dot = root.join(DOT);
    if dot.join(FORMAT).is_file() {
        bail!("this folder is already an ehiko project");
    }
    if dot.join("keyring").is_file() {
        bail!("this folder is already an ehiko project, made by ehiko 0.14 or older. To keep its history, run  ehiko convert. To start over without it, delete the .ehiko folder and run  ehiko start  again");
    }
    if !dot.exists() {
        return Ok(());
    }
    let home = crate::identity::home();
    let same = match (dot.canonicalize(), home.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => dot == home,
    };
    if same {
        bail!("this is your home folder, where ehiko keeps your identity; start the project in a folder inside it");
    }
    let mut n = 1;
    let mut aside = root.join(".ehiko-unused");
    while aside.exists() {
        n += 1;
        aside = root.join(format!(".ehiko-unused-{n}"));
    }
    fs::rename(&dot, &aside)?;
    let _ = fs::write(aside.join(".gitignore"), "*\n");
    eprintln!("moved an unfinished {DOT} folder aside to {}", aside.file_name().unwrap_or_default().to_string_lossy());
    Ok(())
}

fn git_exclude(start: &Path) -> Option<(PathBuf, String)> {
    let mut dir = start.to_path_buf();
    let mut rel: Vec<String> = Vec::new();
    loop {
        let g = dir.join(".git");
        if g.is_dir() {
            return Some((g.join("info").join("exclude"), prefix(&rel)));
        }
        if g.is_file() {
            let text = fs::read_to_string(&g).ok()?;
            let gd = text.lines().find_map(|l| l.strip_prefix("gitdir:")).map(|x| PathBuf::from(x.trim()))?;
            let gd = if gd.is_absolute() { gd } else { dir.join(gd) };
            let common = match fs::read_to_string(gd.join("commondir")) {
                Ok(c) => {
                    let c = PathBuf::from(c.trim());
                    if c.is_absolute() { c } else { gd.join(c) }
                }
                Err(_) => gd,
            };
            return Some((common.join("info").join("exclude"), prefix(&rel)));
        }
        let name = dir.file_name()?.to_string_lossy().to_string();
        rel.insert(0, name);
        if !dir.pop() {
            return None;
        }
    }
}

fn prefix(rel: &[String]) -> String {
    rel.iter().map(|p| format!("{p}/")).collect()
}

pub fn hide_from_git(root: &Path) {
    let gi = root.join(DOT).join(".gitignore");
    if !gi.exists() {
        let _ = fs::write(&gi, "*\n");
    }
    let Some((exclude, pre)) = git_exclude(root) else { return };
    let pre = pre.replace(['*', '?', '[', '\\', '!', '#'], "?");
    let want: Vec<String> = [crate::policy::FILE, ".ehikoignore", ".ehiko-unused*/"].iter().map(|f| format!("/{pre}{f}")).collect();
    let have = fs::read_to_string(&exclude).unwrap_or_default();
    let missing: Vec<&String> = want.iter().filter(|w| !have.lines().any(|l| l.trim() == w.as_str())).collect();
    if missing.is_empty() {
        return;
    }
    let mut out = have.clone();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !have.contains("# ehiko") {
        out.push_str("# ehiko\n");
    }
    for m in missing {
        out.push_str(m);
        out.push('\n');
    }
    if let Some(d) = exclude.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(&exclude, out);
}

fn check_format(dot: &Path) -> Result<()> {
    match fs::read(dot.join(FORMAT)) {
        Ok(b) if b == FORMAT_TEXT => Ok(()),
        Ok(_) => bail!("this project was made by a newer ehiko; run `ehiko upgrade`"),
        Err(_) => bail!("this project's .ehiko folder is incomplete. Delete it and run  ehiko start  again; your files stay"),
    }
}

fn settled<T>(abs: &Path, f: impl Fn() -> std::io::Result<T>) -> std::io::Result<Option<T>> {
    let mut last = None;
    for i in 0..6u32 {
        match f() {
            Ok(d) => return Ok(Some(d)),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied) => {
                if fs::symlink_metadata(abs).is_err_and(|m| m.kind() == std::io::ErrorKind::NotFound) {
                    return Ok(None);
                }
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20u64 << i));
            }
            Err(e) => return Err(e),
        }
    }
    match last {
        Some(e) => Err(e),
        None => Ok(None),
    }
}

fn read_settled(abs: &Path) -> std::io::Result<Option<Vec<u8>>> {
    settled(abs, || fs::read(abs))
}

impl Repo {
    pub fn create(root: &Path, id: Identity) -> Result<Repo> {
        let dot = root.join(DOT);
        make_room(root)?;
        fs::create_dir_all(dot.join("objects"))?;
        fs::write(dot.join(FORMAT), FORMAT_TEXT)?;
        let store = ObjectStore::open(&dot.join("objects"))?;
        let state = State { current: "main".into(), ..Default::default() };
        crate::net::set_reader(&id.key);
        let r = Repo { root: root.canonicalize()?, dot, store, state, id };
        hide_from_git(&r.root);
        r.save()?;
        r.write_local("oplog", &enc_ops(&[]))?;
        Ok(r)
    }

    pub fn open(start: &Path, id: Identity) -> Result<Repo> {
        let root = find_root(start)?;
        let dot = root.join(DOT);
        if crate::legacy::is_old(&dot) {
            crate::legacy::offer(&root, &id)?;
        }
        check_format(&dot)?;
        hide_from_git(&root);
        let store = ObjectStore::open(&dot.join("objects"))?;
        crate::net::set_reader(&id.key);
        let mut r = Repo { root, dot, store, state: State::default(), id };
        r.state = State::decode(&r.read_local("state")?)?;
        Ok(r)
    }

    pub fn read_local(&self, name: &str) -> Result<Vec<u8>> {
        fs::read(self.dot.join(name)).map_err(|_| err!("missing {name}"))
    }

    pub fn read_local_opt(&self, name: &str) -> Result<Option<Vec<u8>>> {
        if self.dot.join(name).exists() { Ok(Some(self.read_local(name)?)) } else { Ok(None) }
    }

    pub fn write_local(&self, name: &str, data: &[u8]) -> Result<()> {
        replace_file(&self.dot.join(name), data)
    }

    pub fn save(&self) -> Result<()> {
        self.write_local("state", &self.state.encode())?;
        let _ = self.store.tidy();
        crate::backup::maybe(self);
        Ok(())
    }

    pub fn save_versions(&mut self) -> Result<()> {
        let mut disk = match self.read_local_opt("state")? {
            Some(b) => State::decode(&b)?,
            None => self.state.clone(),
        };
        disk.versions.extend(self.state.versions.iter().copied());
        self.write_local("state", &disk.encode())?;
        let _ = self.store.tidy();
        self.state = disk;
        crate::backup::maybe(self);
        Ok(())
    }

    pub fn reload(&mut self) -> Result<()> {
        self.store = ObjectStore::open(&self.dot.join("objects"))?;
        self.state = State::decode(&self.read_local("state")?)?;
        Ok(())
    }

    pub fn version(&self, id: &Id) -> Result<Version> {
        self.store.version(id)
    }

    pub fn ancestors(&self, id: &Id) -> Result<HashSet<Id>> {
        let mut seen = HashSet::new();
        let mut stack = vec![*id];
        while let Some(x) = stack.pop() {
            if seen.insert(x) {
                stack.extend(self.version(&x)?.parents);
            }
        }
        Ok(seen)
    }

    pub fn is_ancestor(&self, a: &Id, b: &Id) -> Result<bool> {
        Ok(self.ancestors(b)?.contains(a))
    }

    pub fn merge_base(&self, a: &Id, b: &Id) -> Result<Option<Id>> {
        let anc = self.ancestors(a)?;
        let mut q = VecDeque::from([*b]);
        let mut seen = HashSet::new();
        while let Some(x) = q.pop_front() {
            if anc.contains(&x) {
                return Ok(Some(x));
            }
            if seen.insert(x) {
                q.extend(self.version(&x)?.parents);
            }
        }
        Ok(None)
    }

    pub fn tree_flat(&self, version: Option<&Id>) -> Result<Flat> {
        match version {
            Some(v) => flatten(&self.store, &self.version(v)?.tree),
            None => Ok(Flat::new()),
        }
    }

    pub fn head_flat(&self) -> Result<Flat> {
        self.tree_flat(self.state.head.as_ref())
    }

    pub fn resolve(&self, r: &str) -> Result<Id> {
        if r == "@" {
            return self.state.head.ok_or_else(|| err!("nothing recorded yet"));
        }
        if let Some(id) = self.state.branches.get(r) {
            return Ok(*id);
        }
        if let Some(name) = r.strip_prefix("server/") {
            if let Some(id) = crate::client::remote_branch(self, name)? {
                return Ok(id);
            }
        }
        if r.len() >= 4 {
            if r.bytes().all(|c| c.is_ascii_hexdigit()) {
                let m: Vec<&Id> = self.state.versions.iter().filter(|v| hex(&v[..]).starts_with(&r.to_lowercase())).collect();
                match m.len() {
                    1 => return Ok(*m[0]),
                    n if n > 1 => bail!("'{r}' is ambiguous"),
                    _ => {}
                }
            }
            if let Some(h) = change_prefix_to_hex(r) {
                let mut found: Vec<Id> = Vec::new();
                for v in &self.state.versions {
                    if hex(&self.version(v)?.change).starts_with(&h) {
                        found.push(*v);
                    }
                }
                let replaced: HashSet<Id> = found.iter().filter_map(|v| self.version(v).ok()?.predecessor).collect();
                let heads: Vec<Id> = found.into_iter().filter(|v| !replaced.contains(v)).collect();
                match heads.len() {
                    1 => return Ok(heads[0]),
                    n if n > 1 => bail!("change '{r}' has {n} competing versions; use a version id"),
                    _ => {}
                }
            }
        }
        bail!("unknown reference '{r}' (try a branch name, a version id, or a change id)")
    }

    fn load_stat(&self) -> BTreeMap<String, (Stat, Id)> {
        let mut m = BTreeMap::new();
        if let Ok(Some(b)) = self.read_local_opt("stat") {
            let mut d = Dec::new(&b);
            if let Ok(n) = d.u32() {
                for _ in 0..n {
                    let r = (|| -> Result<(String, Stat, Id)> {
                        let p = d.str()?;
                        let size = d.u64()?;
                        let hi = d.u64()? as u128;
                        let lo = d.u64()? as u128;
                        let ino = d.u64()?;
                        let mode = d.u8()?;
                        Ok((p, Stat { size, mtime: hi << 64 | lo, ino, mode }, d.arr32()?))
                    })();
                    match r {
                        Ok((p, s, id)) => {
                            m.insert(p, (s, id));
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        m
    }

    fn save_stat(&self, m: &BTreeMap<String, (Stat, Id)>) -> Result<()> {
        let mut e = Enc::new();
        e.u32(m.len() as u32);
        for (p, (s, id)) in m {
            e.str(p).u64(s.size).u64((s.mtime >> 64) as u64).u64(s.mtime as u64).u64(s.ino).u8(s.mode).raw(id);
        }
        self.write_local("stat", &e.finish())
    }

    fn walk(&self, ign: &Ignore, skipped: &std::sync::Mutex<Vec<String>>) -> Result<Vec<(String, PathBuf, fs::Metadata)>> {
        let mut out = Vec::new();
        let mut stack = vec![(String::new(), self.root.clone())];
        while let Some((rel, dir)) = stack.pop() {
            let mut entries: Vec<_> = match settled(&dir, || fs::read_dir(&dir)) {
                Ok(Some(list)) => list.flatten().collect(),
                Ok(None) if !rel.is_empty() => {
                    skipped.lock().unwrap().push(format!("{rel}/"));
                    continue;
                }
                Ok(None) => return Err(err!("can't read the folder {}: it was removed", crate::util::display_path(&dir))),
                Err(e) => return Err(err!("can't read the folder {}: {e}", crate::util::display_path(&dir))),
            };
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().to_string();
                if name == DOT || name == ".git" || name.starts_with(".ehiko-unused") {
                    continue;
                }
                let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    if !ign.ignored(&r, true) {
                        stack.push((r, e.path()));
                    }
                } else if ft.is_file() && !ign.ignored(&r, false) {
                    let path = e.path();
                    match settled(&path, || e.metadata()) {
                        Ok(Some(m)) => out.push((r, path, m)),
                        Ok(None) => skipped.lock().unwrap().push(r),
                        Err(x) => return Err(err!("can't read {r}: {x}")),
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn snapshot(&self) -> Result<(Id, Flat)> {
        let _wait = crate::util::spin("reading your files");
        let ign = Ignore::load(&self.root);
        let skipped = std::sync::Mutex::new(Vec::new());
        let files = self.walk(&ign, &skipped)?;
        let cache = self.load_stat();
        let head_modes = if cfg!(unix) { None } else { Some(self.head_flat()?) };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let mut flat = Flat::new();
        let mut todo = Vec::new();
        for (rel, abs, meta) in files {
            let mut st = stat_of(&meta);
            if let Some((mode, _)) = head_modes.as_ref().and_then(|h| h.get(&rel)) {
                st.mode = *mode;
            }
            match cache.get(&rel) {
                Some((s, id)) if *s == st => {
                    flat.insert(rel, (st.mode, *id));
                }
                _ => todo.push((rel, abs, st)),
            }
        }
        let threads = crate::util::cores().min(todo.len().max(1));
        if todo.len() >= 256 {
            self.store.begin_batch();
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results: Vec<Result<Vec<(String, Stat, Id)>>> = std::thread::scope(|sc| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let (todo, next, skipped) = (&todo, &next, &skipped);
                    sc.spawn(move || {
                        let mut v = Vec::new();
                        loop {
                            let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some((rel, abs, st)) = todo.get(k) else { break };
                            let data = match read_settled(abs) {
                                Ok(Some(d)) => d,
                                Ok(None) => {
                                    skipped.lock().unwrap().push(rel.clone());
                                    continue;
                                }
                                Err(x) => return Err(err!("can't read {rel}: {x}")),
                            };
                            v.push((rel.clone(), *st, self.store.put_file(&data, st.mode)?));
                        }
                        Ok(v)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut new_cache = BTreeMap::new();
        for (p, (mode, id)) in &flat {
            if let Some((s, _)) = cache.get(p) {
                new_cache.insert(p.clone(), (*s, *id));
            }
            let _ = mode;
        }
        let skipped = skipped.into_inner().unwrap_or_default();
        if let Some(first) = skipped.first() {
            let more = skipped.len() - 1;
            let rest = if more == 0 { String::new() } else { format!(" and {more} more") };
            eprintln!("note: skipped {first}{rest}, {} while Ehiko was reading {}", if more == 0 { "which disappeared" } else { "which all disappeared" }, if more == 0 { "it" } else { "them" });
        }
        for r in results {
            for (rel, st, id) in r? {
                if now.saturating_sub(st.mtime) > 2_000_000_000 {
                    new_cache.insert(rel.clone(), (st, id));
                }
                flat.insert(rel, (st.mode, id));
            }
        }
        let _ = self.save_stat(&new_cache);
        let tree = build_tree(&self.store, &flat);
        self.store.finish_batch()?;
        Ok((tree?, flat))
    }

    pub fn materialize(&self, from: &Flat, to: &Flat) -> Result<()> {
        for p in from.keys() {
            if !to.contains_key(p) {
                let abs = self.root.join(p);
                let _ = fs::remove_file(&abs);
                let mut d = abs.parent().map(|x| x.to_path_buf());
                while let Some(dir) = d {
                    if dir == self.root || fs::remove_dir(&dir).is_err() {
                        break;
                    }
                    d = dir.parent().map(|x| x.to_path_buf());
                }
            }
        }
        for (p, (mode, id)) in to {
            if from.get(p) == Some(&(*mode, *id)) && self.root.join(p).exists() {
                continue;
            }
            let (_, data) = self.store.read_file(id)?;
            let abs = self.root.join(p);
            if let Some(par) = abs.parent() {
                fs::create_dir_all(par)?;
            }
            let tmp = abs.with_file_name(format!(".ehiko-tmp-{}", rng::below(u64::MAX)));
            fs::write(&tmp, &data)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&tmp, fs::Permissions::from_mode(if *mode == MODE_EXEC { 0o755 } else { 0o644 }))?;
            }
            fs::rename(&tmp, &abs)?;
        }
        Ok(())
    }

    pub fn is_clean(&self) -> Result<bool> {
        let (_, wc) = self.snapshot()?;
        Ok(wc == self.head_flat()?)
    }

    pub fn require_clean(&self) -> Result<()> {
        if !self.is_clean()? {
            bail!("you have unrecorded changes — `ehiko record` or `ehiko discard` first");
        }
        Ok(())
    }

    pub fn begin_op(&self) -> Result<Snapshot> {
        let (wc, _) = self.snapshot()?;
        Ok(Snapshot { state: self.state.encode(), wc })
    }

    pub fn commit_op(&mut self, name: &str, before: Snapshot) -> Result<()> {
        self.save()?;
        let (wc, _) = self.snapshot()?;
        let mut ops = dec_ops(&self.read_local("oplog")?)?;
        ops.push(OpEntry { name: name.to_string(), before, after: Snapshot { state: self.state.encode(), wc }, undone: false });
        let skip = ops.len().saturating_sub(500);
        self.write_local("oplog", &enc_ops(&ops[skip..]))
    }

    pub fn ops(&self) -> Result<Vec<OpEntry>> {
        dec_ops(&self.read_local("oplog")?)
    }

    pub fn undo(&mut self, force: bool) -> Result<String> {
        let mut ops = self.ops()?;
        let i = ops.iter().rposition(|o| !o.undone).ok_or_else(|| err!("nothing to undo"))?;
        let (cur_wc, cur_flat) = self.snapshot()?;
        if cur_wc != ops[i].after.wc && !force {
            bail!("files changed since `{}` — record or discard them, or use `ehiko undo --force`", ops[i].name);
        }
        let target = flatten(&self.store, &ops[i].before.wc)?;
        self.materialize(&cur_flat, &target)?;
        self.state = State::decode(&ops[i].before.state)?;
        self.save()?;
        ops[i].undone = true;
        let name = ops[i].name.clone();
        self.write_local("oplog", &enc_ops(&ops))?;
        Ok(name)
    }

    pub fn new_change_id() -> Id {
        blake3::hash_parts("ehiko 2026 change id", &[&rng::bytes32()])
    }

    pub fn write_version(&mut self, v: &Version) -> Result<Id> {
        let id = self.store.put(&crate::store::Object::Version(v.clone()))?;
        self.state.versions.insert(id);
        Ok(id)
    }

    pub fn set_head(&mut self, id: Id) {
        self.state.head = Some(id);
        let cur = self.state.current.clone();
        self.state.branches.insert(cur, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globbing() {
        assert!(glob(b"*.o", b"main.o"));
        assert!(!glob(b"*.o", b"dir/main.o"));
        assert!(glob(b"src/**/*.rs", b"src/a/b/c.rs"));
        assert!(glob(b"src/**/*.rs", b"src/c.rs"));
        assert!(glob(b"target", b"target"));
        assert!(!glob(b"ta?get", b"ta/get"));
    }

    #[test]
    fn change_ids_use_letters() {
        let id = [0xab; 32];
        assert_eq!(cshort(&id), "uvuvuvuvuvuv");
        assert_eq!(change_prefix_to_hex("uvuv").unwrap(), "abab");
    }
}
