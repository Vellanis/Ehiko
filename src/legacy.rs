use crate::crypto::{blake3, chacha, seal};
use crate::identity::Identity;
use crate::repo::{OpEntry, Snapshot, State, DOT};
use crate::store::objects::TreeEntry;
use crate::store::{Id, Object, ObjectStore, Version};
use crate::util::{Dec, Result};
use crate::{bail, err};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const WORK: &str = ".ehiko-converting";
const STALE: u64 = 15;
const KEPT_PLAIN: &[&str] = &["journal", "id", "ai-permissions", "cover.every"];
const TEAM_FILES: &[&str] = &["remote", "chain", "checkpoint", "tokens", "delegation", "peers", "validator", "host", "outbox", "ai-share-key"];

struct Keys {
    id_key: [u8; 32],
    local_key: [u8; 32],
    epochs: Vec<(u32, [u8; 32])>,
}

impl Keys {
    fn decode(b: &[u8]) -> Result<Keys> {
        let mut d = Dec::new(b);
        let chunker_secret = d.arr32()?;
        let n = d.u32()? as usize;
        let mut epochs = Vec::with_capacity(n.min(1024));
        for _ in 0..n {
            let e = d.u32()?;
            let master = d.arr32()?;
            epochs.push((e, blake3::derive_key("ehiko 2026 object encryption", &master)));
        }
        d.finish()?;
        if epochs.is_empty() {
            bail!("the old project's key file is empty");
        }
        Ok(Keys {
            id_key: blake3::derive_key("ehiko 2026 object id", &chunker_secret),
            local_key: blake3::derive_key("ehiko 2026 local state", &chunker_secret),
            epochs,
        })
    }

    fn local(&self, dot: &Path, name: &str) -> Result<Option<Vec<u8>>> {
        let Ok(b) = fs::read(dot.join(name)) else { return Ok(None) };
        seal::sym_open(&self.local_key, name.as_bytes(), &b).map(Some).map_err(|_| err!("can't read the old project's {name} file"))
    }
}

struct Old<'a> {
    dir: PathBuf,
    keys: &'a Keys,
}

impl Old<'_> {
    fn get(&self, id: &Id) -> Result<Object> {
        let h = crate::util::hex(id);
        let blob = fs::read(self.dir.join(&h[..2]).join(&h[2..])).map_err(|_| err!("the old project is missing a saved piece ({})", crate::util::short(id)))?;
        if blob.len() < 4 + 24 + 16 + 4 {
            bail!("a saved piece of the old project is damaged ({})", crate::util::short(id));
        }
        let epoch = u32::from_le_bytes(blob[..4].try_into().unwrap());
        let key = self.keys.epochs.iter().find(|e| e.0 == epoch).map(|e| e.1).ok_or_else(|| err!("the old project has no key for part of its history"))?;
        let nonce: [u8; 24] = blob[4..28].try_into().unwrap();
        let mut aad = b"ehiko object".to_vec();
        aad.extend_from_slice(id);
        aad.extend_from_slice(&epoch.to_le_bytes());
        let padded = chacha::open(&key, &nonce, &aad, &blob[28..]).map_err(|_| err!("a saved piece of the old project is damaged ({})", crate::util::short(id)))?;
        let n = u32::from_le_bytes(padded[..4].try_into().unwrap()) as usize;
        if n + 4 > padded.len() {
            bail!("a saved piece of the old project is damaged ({})", crate::util::short(id));
        }
        let plain = &padded[4..4 + n];
        if blake3::keyed_hash(&self.keys.id_key, plain) != *id {
            bail!("a saved piece of the old project is damaged ({})", crate::util::short(id));
        }
        Object::decode(plain)
    }
}

fn children(o: &Object) -> Vec<Id> {
    match o {
        Object::Chunk(_) => Vec::new(),
        Object::File { .. } => Vec::new(),
        Object::Tree(es) => es.iter().map(|e| e.id).collect(),
        Object::Version(v) => {
            let mut c = vec![v.tree];
            c.extend(v.parents.iter().copied());
            c.extend(v.predecessor);
            c
        }
    }
}

struct Converter<'a> {
    old: Old<'a>,
    new: &'a ObjectStore,
    map: HashMap<Id, Id>,
    alive: PathBuf,
    beat: SystemTime,
}

impl Converter<'_> {
    fn heartbeat(&mut self) {
        if self.beat.elapsed().unwrap_or_default() > Duration::from_secs(1) {
            let _ = fs::write(&self.alive, b"");
            self.beat = SystemTime::now();
        }
    }

    fn convert(&mut self, root: &Id) -> Result<Id> {
        let mut stack: Vec<(Id, Option<Object>)> = vec![(*root, None)];
        while let Some((id, loaded)) = stack.pop() {
            if self.map.contains_key(&id) {
                continue;
            }
            match loaded {
                None => {
                    let o = self.old.get(&id)?;
                    let kids: Vec<Id> = children(&o).into_iter().filter(|k| !self.map.contains_key(k)).collect();
                    stack.push((id, Some(o)));
                    for k in kids {
                        stack.push((k, None));
                    }
                }
                Some(o) => {
                    let m = |k: &Id| self.map.get(k).copied().ok_or_else(|| err!("the old project's history loops back on itself"));
                    let n = match o {
                        Object::Chunk(b) => Object::Chunk(b),
                        Object::File { mode, size, chunks } => {
                            let mut data = Vec::with_capacity(size as usize);
                            for k in &chunks {
                                self.heartbeat();
                                match self.old.get(k)? {
                                    Object::Chunk(b) => data.extend_from_slice(&b),
                                    _ => bail!("a saved file in the old project is damaged"),
                                }
                            }
                            if data.len() as u64 != size {
                                bail!("a saved file in the old project is damaged");
                            }
                            let nid = self.new.put_file(&data, mode)?;
                            self.map.insert(id, nid);
                            self.heartbeat();
                            continue;
                        }
                        Object::Tree(es) => Object::Tree(es.into_iter().map(|e| Ok(TreeEntry { id: m(&e.id)?, ..e })).collect::<Result<_>>()?),
                        Object::Version(v) => Object::Version(Version {
                            tree: m(&v.tree)?,
                            parents: v.parents.iter().map(m).collect::<Result<_>>()?,
                            predecessor: v.predecessor.as_ref().map(m).transpose()?,
                            ..v
                        }),
                    };
                    let nid = self.new.put(&n)?;
                    self.map.insert(id, nid);
                    self.heartbeat();
                }
            }
        }
        Ok(self.map[root])
    }

    fn state(&mut self, s: &State) -> Result<State> {
        let mut out = s.clone();
        for v in out.branches.values_mut() {
            *v = self.convert(v)?;
        }
        out.head = s.head.as_ref().map(|h| self.convert(h)).transpose()?;
        out.merging = match &s.merging {
            Some((id, label)) => Some((self.convert(id)?, label.clone())),
            None => None,
        };
        if let Some(m) = out.moving.as_mut() {
            m.orig_head = self.convert(&m.orig_head)?;
            m.base = self.convert(&m.base)?;
            m.current_old = m.current_old.as_ref().map(|c| self.convert(c)).transpose()?;
            m.remaining = m.remaining.iter().map(|r| self.convert(r)).collect::<Result<_>>()?;
        }
        let mut versions = BTreeSet::new();
        for v in &s.versions {
            if let Ok(n) = self.convert(v) {
                versions.insert(n);
            }
        }
        out.versions = versions;
        Ok(out)
    }

    fn snapshot(&mut self, s: &Snapshot) -> Result<Snapshot> {
        let state = self.state(&State::decode(&s.state)?)?;
        Ok(Snapshot { state: state.encode(), wc: self.convert(&s.wc)? })
    }
}

fn quiet_for(work: &Path) -> Option<Duration> {
    let touched = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let last = [touched(&work.join("alive")), touched(&work.join("format")), touched(work)].into_iter().flatten().max()?;
    SystemTime::now().duration_since(last).ok()
}

pub fn wait_for_swap(root: &Path) -> bool {
    let work = root.join(WORK);
    let dot = root.join(DOT);
    let start = SystemTime::now();
    while work.is_dir() && start.elapsed().unwrap_or_default() < Duration::from_secs(STALE * 4) {
        if crate::repo::is_project(root) {
            return true;
        }
        if work.join("format").is_file() && !dot.exists() && quiet_for(&work).is_some_and(|d| d > Duration::from_secs(STALE)) {
            let _ = fs::rename(&work, &dot);
            continue;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::repo::is_project(root)
}

pub fn is_old(dot: &Path) -> bool {
    dot.join("keyring").is_file() && !dot.join("format").exists()
}

fn take_lock(root: &Path) -> Result<PathBuf> {
    let work = root.join(WORK);
    let start = SystemTime::now();
    loop {
        if fs::create_dir(&work).is_ok() {
            return Ok(work);
        }
        if quiet_for(&work).is_some_and(|d| d > Duration::from_secs(STALE)) {
            let dot = root.join(DOT);
            if work.join("format").is_file() && !dot.exists() {
                let _ = fs::rename(&work, &dot);
            } else {
                let _ = fs::remove_dir_all(&work);
            }
            continue;
        }
        if start.elapsed().unwrap_or_default() > Duration::from_secs(STALE * 4) {
            bail!("another ehiko is converting this project from the old format right now; try again in a moment");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn aside_name(root: &Path) -> PathBuf {
    let mut p = root.join(".ehiko-unused-old");
    let mut n = 1;
    while p.exists() {
        n += 1;
        p = root.join(format!(".ehiko-unused-old-{n}"));
    }
    p
}

const OTHER: &str = "this project was made with another Ehiko identity than the one on this computer now";

fn open_with(sealed: &[u8], id: &Identity) -> Option<Vec<u8>> {
    seal::open_any(&id.secret(), &id.kem_secret(), b"ehiko keyring", sealed).ok()
}

fn from_words(sealed: &[u8], w: &str) -> Result<Vec<u8>> {
    let (seed, _) = crate::identity::recovery_from(w).map_err(|e| err!("{}", e.0))?;
    open_with(sealed, &Identity::from_seed("old", &seed)).ok_or_else(|| err!("that belongs to a different identity than the one that made this project"))
}

fn unlock(sealed: &[u8], id: &Identity, words: Option<&str>) -> Result<Vec<u8>> {
    if let Some(kb) = open_with(sealed, id) {
        return Ok(kb);
    }
    if let Some(w) = words {
        return from_words(sealed, w);
    }
    if !crate::guide::interactive() {
        bail!("{OTHER}. If you have that identity's recovery words, recovery password or identity key, run ehiko convert --words \"...\". Otherwise delete the .ehiko folder in the project and run ehiko start again; your files stay, but the old history is lost");
    }
    eprintln!("{OTHER}. Its recovery words, recovery password or identity key (the code older versions showed with ehiko recovery-code) can open the old history. Your identity on this computer stays as it is.");
    for _ in 0..3 {
        let w = crate::netcli::hidden_line("recovery words, recovery password or identity key of that identity (Enter to stop): ")?;
        if w.trim().is_empty() {
            break;
        }
        match from_words(sealed, &w) {
            Ok(kb) => return Ok(kb),
            Err(e) => eprintln!("{}", e.0),
        }
    }
    bail!("nothing was changed. To start over without the old history, delete the .ehiko folder in the project and run ehiko start again; your files stay")
}

const OLD: &str = "this project was made by ehiko 0.14 or older";

pub fn offer(root: &Path, id: &Identity) -> Result<()> {
    if !crate::guide::interactive() {
        bail!("{OLD}. To keep its history, run ehiko convert. To start over without it, delete the .ehiko folder in the project and run ehiko start again; your files stay");
    }
    eprintln!("{OLD}. Ehiko can convert it to the new format, which doesn't encrypt files, and keep its saved versions.");
    let a = crate::guide::ask("Convert it now? (yes/no) ")?.to_lowercase();
    if a == "y" || a == "yes" {
        convert(root, id, None)?;
        return Ok(());
    }
    bail!("nothing was changed. Run ehiko convert when you want to keep its history in the new format")
}

pub fn convert_cmd(a: &crate::cli::Args) -> Result<()> {
    let root = crate::repo::find_root(&crate::cli::cwd())?;
    if !is_old(&root.join(DOT)) {
        println!("this project already uses the new format, so there's nothing to convert");
        return Ok(());
    }
    let id = crate::identity::load()?;
    if !convert(&root, &id, a.get("--words"))? {
        println!("this project already uses the new format, so there's nothing to convert");
    }
    Ok(())
}

pub fn convert(root: &Path, id: &Identity, words: Option<&str>) -> Result<bool> {
    let dot = root.join(DOT);
    if !is_old(&dot) {
        return Ok(false);
    }
    let sealed = fs::read(dot.join("keyring")).map_err(|_| err!("can't read the old project's key file"))?;
    let kb = unlock(&sealed, id, words)?;
    let work = take_lock(root)?;
    if !is_old(&dot) {
        let _ = fs::remove_dir_all(&work);
        return Ok(false);
    }
    let r = convert_locked(root, &dot, &work, &kb);
    if r.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    r.map(|_| true)
}

fn convert_locked(root: &Path, dot: &Path, work: &Path, kb: &[u8]) -> Result<()> {
    let keys = Keys::decode(kb)?;
    let state = State::decode(&keys.local(dot, "state")?.ok_or_else(|| err!("the old project has no state file"))?)?;
    let ops = match keys.local(dot, "oplog")? {
        Some(b) => crate::repo::dec_ops(&b).unwrap_or_default(),
        None => Vec::new(),
    };
    let result = (|| -> Result<(usize, bool)> {
        let new = ObjectStore::open(&work.join("objects"))?;
        new.begin_batch();
        let mut c = Converter { old: Old { dir: dot.join("objects"), keys: &keys }, new: &new, map: HashMap::new(), alive: work.join("alive"), beat: SystemTime::now() };
        let state = c.state(&state)?;
        let mut kept = Vec::new();
        for o in &ops {
            if let (Ok(before), Ok(after)) = (c.snapshot(&o.before), c.snapshot(&o.after)) {
                kept.push(OpEntry { name: o.name.clone(), before, after, undone: o.undone });
            }
        }
        new.finish_batch()?;
        fs::write(work.join("state"), state.encode())?;
        fs::write(work.join("oplog"), crate::repo::enc_ops(&kept))?;
        for f in KEPT_PLAIN {
            if let Ok(b) = fs::read(dot.join(f)) {
                fs::write(work.join(f), b)?;
            }
        }
        let _ = fs::remove_file(work.join("alive"));
        fs::write(work.join(".gitignore"), "*\n")?;
        fs::write(work.join("format"), crate::repo::FORMAT_TEXT)?;
        let team = TEAM_FILES.iter().any(|f| dot.join(f).exists());
        Ok((state.versions.len(), team))
    })();
    let (count, team) = match result {
        Ok(r) => r,
        Err(e) => {
            bail!("can't convert this project from the old format: {e}. Nothing was changed. To start over without the old history, delete the .ehiko folder in the project and run ehiko start again; your files stay");
        }
    };
    let aside = aside_name(root);
    if let Err(e) = fs::rename(dot, &aside) {
        bail!("can't convert this project from the old format: the .ehiko folder is in use ({e}). Close other programs using it and try again");
    }
    if let Err(e) = fs::rename(work, dot) {
        let _ = fs::rename(&aside, dot);
        bail!("can't convert this project from the old format: {e}");
    }
    let _ = fs::write(aside.join(".gitignore"), "*\n");
    let name = aside.file_name().unwrap_or_default().to_string_lossy().to_string();
    let s = if count == 1 { "" } else { "s" };
    eprintln!("converted this project from the old ehiko format and kept its {count} saved version{s}. The old copy is in {name}; delete that folder once your project looks right");
    if team {
        eprintln!("the old team link can't be carried over. To work with others again, run ehiko invite");
    }
    Ok(())
}
