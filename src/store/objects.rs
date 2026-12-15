use super::chunker::Chunker;
use super::deflate;
use crate::crypto::{blake3, rng};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Id = [u8; 32];

pub const MODE_FILE: u8 = 0;
pub const MODE_EXEC: u8 = 1;
pub const MODE_DIR: u8 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct TreeEntry {
    pub name: String,
    pub mode: u8,
    pub id: Id,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub change: Id,
    pub tree: Id,
    pub parents: Vec<Id>,
    pub predecessor: Option<Id>,
    pub title: String,
    pub description: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Chunk(Vec<u8>),
    File { mode: u8, size: u64, chunks: Vec<Id> },
    Tree(Vec<TreeEntry>),
    Version(Version),
}

impl Object {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        match self {
            Object::Chunk(b) => {
                e.u8(1).raw(b);
            }
            Object::File { mode, size, chunks } => {
                e.u8(2).u8(*mode).u64(*size).u32(chunks.len() as u32);
                for c in chunks {
                    e.raw(c);
                }
            }
            Object::Tree(entries) => {
                e.u8(3).u32(entries.len() as u32);
                for t in entries {
                    e.str(&t.name).u8(t.mode).raw(&t.id);
                }
            }
            Object::Version(v) => {
                e.u8(4).raw(&v.change).raw(&v.tree).u32(v.parents.len() as u32);
                for p in &v.parents {
                    e.raw(p);
                }
                e.opt32(&v.predecessor).str(&v.title).str(&v.description).str(&v.note);
            }
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Object> {
        let mut d = Dec::new(b);
        let o = match d.u8()? {
            1 => return Ok(Object::Chunk(b[1..].to_vec())),
            2 => {
                let mode = d.u8()?;
                let size = d.u64()?;
                let n = d.u32()? as usize;
                let chunks = (0..n).map(|_| d.arr32()).collect::<Result<_>>()?;
                Object::File { mode, size, chunks }
            }
            3 => {
                let n = d.u32()? as usize;
                let mut entries = Vec::with_capacity(n);
                for _ in 0..n {
                    let name = d.str()?;
                    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
                        bail!("unsafe tree entry name");
                    }
                    let mode = d.u8()?;
                    if mode > MODE_DIR {
                        bail!("bad tree entry mode");
                    }
                    entries.push(TreeEntry { name, mode, id: d.arr32()? });
                }
                Object::Tree(entries)
            }
            4 => {
                let change = d.arr32()?;
                let tree = d.arr32()?;
                let n = d.u32()? as usize;
                let parents = (0..n).map(|_| d.arr32()).collect::<Result<_>>()?;
                Object::Version(Version {
                    change,
                    tree,
                    parents,
                    predecessor: d.opt32()?,
                    title: d.str()?,
                    description: d.str()?,
                    note: d.str()?,
                })
            }
            k => bail!("unknown object kind {k}"),
        };
        d.finish()?;
        Ok(o)
    }
}

pub const MAX_OBJECT: usize = 64 << 20;

const RAW: u8 = 0;
const PACKED: u8 = 1;

pub fn object_id(plain: &[u8]) -> Id {
    blake3::hash_parts("ehiko 2026 object", &[plain])
}

fn worth_compressing(plain: &[u8]) -> bool {
    if plain.len() < 64 {
        return false;
    }
    if plain.len() <= 8192 {
        return true;
    }
    let sample = &plain[plain.len() / 2 - 2048..plain.len() / 2 + 2048];
    deflate::compress(sample).len() < sample.len() * 9 / 10
}

pub fn pack_blob(plain: &[u8]) -> Vec<u8> {
    if worth_compressing(plain) {
        let c = deflate::compress(plain);
        if c.len() + 8 < plain.len() {
            let mut out = Vec::with_capacity(c.len() + 1);
            out.push(PACKED);
            out.extend_from_slice(&c);
            return out;
        }
    }
    let mut out = Vec::with_capacity(plain.len() + 1);
    out.push(RAW);
    out.extend_from_slice(plain);
    out
}

pub fn unpack_blob(blob: &[u8]) -> Result<Vec<u8>> {
    match blob.split_first() {
        Some((&RAW, rest)) => Ok(rest.to_vec()),
        Some((&PACKED, rest)) => deflate::decompress(rest, MAX_OBJECT),
        _ => bail!("this object was stored by an older ehiko or is damaged"),
    }
}

const PACK_MAGIC: &[u8; 4] = b"EHP1";
const INDEX_MAGIC: &[u8; 4] = b"EHI1";
const PACK_AT: usize = 512;
const MERGE_AT: usize = 8;

struct Pack {
    path: PathBuf,
    ids: Vec<Id>,
    spans: Vec<(u64, u32)>,
}

impl Pack {
    fn load(index: &Path) -> Result<Pack> {
        let b = fs::read(index)?;
        let mut d = Dec::new(&b);
        if d.raw(4)? != INDEX_MAGIC {
            bail!("not an object index");
        }
        let n = d.u32()? as usize;
        let mut ids = Vec::with_capacity(n);
        let mut spans = Vec::with_capacity(n);
        for _ in 0..n {
            ids.push(d.arr32()?);
            spans.push((d.u64()?, d.u32()?));
        }
        d.finish()?;
        if ids.windows(2).any(|w| w[0] >= w[1]) {
            bail!("object index is out of order");
        }
        Ok(Pack { path: index.with_extension("pack"), ids, spans })
    }

    fn find(&self, id: &Id) -> Option<(u64, u32)> {
        self.ids.binary_search(id).ok().map(|i| self.spans[i])
    }

    fn read(&self, at: (u64, u32)) -> Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = fs::File::open(&self.path)?;
        f.seek(SeekFrom::Start(at.0))?;
        let mut out = vec![0u8; at.1 as usize];
        f.read_exact(&mut out)?;
        Ok(out)
    }
}

const BATCH_LIMIT: usize = 64 << 20;

#[derive(Default)]
struct Batch {
    items: BTreeMap<Id, Vec<u8>>,
    size: usize,
}

pub struct ObjectStore {
    dir: PathBuf,
    chunker: &'static Chunker,
    packs: std::sync::RwLock<Vec<Pack>>,
    batch: std::sync::Mutex<Option<Batch>>,
}

impl ObjectStore {
    pub fn open(dir: &Path) -> Result<ObjectStore> {
        fs::create_dir_all(dir)?;
        let s = ObjectStore { dir: dir.to_path_buf(), chunker: Chunker::shared(), packs: std::sync::RwLock::new(Vec::new()), batch: std::sync::Mutex::new(None) };
        s.rescan();
        Ok(s)
    }

    fn pack_dir(&self) -> PathBuf {
        self.dir.join("packs")
    }

    pub fn begin_batch(&self) {
        let mut b = self.batch.lock().unwrap();
        if b.is_none() {
            *b = Some(Batch::default());
        }
    }

    pub fn finish_batch(&self) -> Result<()> {
        let taken = self.batch.lock().unwrap().take();
        if let Some(b) = taken {
            self.write_pack(b.items)?;
        }
        Ok(())
    }

    fn write_pack(&self, items: BTreeMap<Id, Vec<u8>>) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(self.pack_dir())?;
        let name = format!("{:016x}", rng::below(u64::MAX));
        let pack_path = self.pack_dir().join(format!("{name}.pack"));
        let idx_path = self.pack_dir().join(format!("{name}.idx"));
        let mut body = Vec::with_capacity(items.values().map(|b| b.len()).sum::<usize>() + 4);
        body.extend_from_slice(PACK_MAGIC);
        let mut idx = Enc::new();
        idx.raw(INDEX_MAGIC).u32(items.len() as u32);
        for (id, blob) in &items {
            idx.raw(id).u64(body.len() as u64).u32(blob.len() as u32);
            body.extend_from_slice(blob);
        }
        fs::write(pack_path.with_extension("tmp"), &body)?;
        fs::rename(pack_path.with_extension("tmp"), &pack_path)?;
        fs::write(idx_path.with_extension("itmp"), idx.finish())?;
        fs::rename(idx_path.with_extension("itmp"), &idx_path)?;
        self.rescan();
        Ok(())
    }

    fn rescan(&self) {
        let mut found = Vec::new();
        if let Ok(rd) = fs::read_dir(self.pack_dir()) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "idx") && p.with_extension("pack").exists() {
                    if let Ok(pack) = Pack::load(&p) {
                        found.push(pack);
                    }
                }
            }
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        *self.packs.write().unwrap() = found;
    }

    fn packed(&self, id: &Id) -> Option<Vec<u8>> {
        for attempt in 0..2 {
            {
                let g = self.packs.read().unwrap();
                for p in g.iter() {
                    if let Some(at) = p.find(id) {
                        if let Ok(b) = p.read(at) {
                            return Some(b);
                        }
                    }
                }
            }
            if attempt == 0 {
                self.rescan();
            }
        }
        None
    }

    fn in_pack(&self, id: &Id) -> bool {
        self.packs.read().unwrap().iter().any(|p| p.find(id).is_some())
    }

    fn loose(&self) -> Vec<(Id, PathBuf)> {
        let mut out = Vec::new();
        let Ok(top) = fs::read_dir(&self.dir) else { return out };
        for d in top.flatten() {
            let name = d.file_name().to_string_lossy().to_string();
            if name.len() != 2 {
                continue;
            }
            let Ok(rd) = fs::read_dir(d.path()) else { continue };
            for f in rd.flatten() {
                let rest = f.file_name().to_string_lossy().to_string();
                if let Some(id) = crate::util::unhex32(&format!("{name}{rest}")) {
                    out.push((id, f.path()));
                }
            }
        }
        out
    }

    pub fn tidy(&self) -> Result<bool> {
        let packs = self.packs.read().unwrap().len();
        let loose = self.loose();
        if loose.len() < PACK_AT && packs < MERGE_AT {
            return Ok(false);
        }
        fs::create_dir_all(self.pack_dir())?;
        let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.pack_dir().join("lock"))?;
        if lock.try_lock().is_err() {
            return Ok(false);
        }
        self.rescan();
        let old: Vec<PathBuf> = if self.packs.read().unwrap().len() >= MERGE_AT { self.packs.read().unwrap().iter().map(|p| p.path.clone()).collect() } else { Vec::new() };
        enum From {
            Loose(PathBuf),
            Packed(usize, (u64, u32)),
        }
        let packs = self.packs.read().unwrap();
        let mut items: BTreeMap<Id, From> = BTreeMap::new();
        for (k, p) in packs.iter().enumerate().filter(|(_, p)| old.contains(&p.path)) {
            for (i, id) in p.ids.iter().enumerate() {
                items.insert(*id, From::Packed(k, p.spans[i]));
            }
        }
        for (id, path) in &loose {
            items.insert(*id, From::Loose(path.clone()));
        }
        if items.is_empty() {
            return Ok(false);
        }
        let name = format!("{:016x}", rng::below(u64::MAX));
        let pack_path = self.pack_dir().join(format!("{name}.pack"));
        let idx_path = self.pack_dir().join(format!("{name}.idx"));
        let mut out = std::io::BufWriter::new(fs::File::create(pack_path.with_extension("tmp"))?);
        let mut idx = Enc::new();
        idx.raw(INDEX_MAGIC);
        let mut at = PACK_MAGIC.len() as u64;
        let mut count = 0u32;
        let mut entries = Enc::new();
        std::io::Write::write_all(&mut out, PACK_MAGIC)?;
        for (id, from) in &items {
            let blob = match from {
                From::Loose(p) => match fs::read(p) {
                    Ok(b) => b,
                    Err(_) => continue,
                },
                From::Packed(k, span) => packs[*k].read(*span)?,
            };
            std::io::Write::write_all(&mut out, &blob)?;
            entries.raw(id).u64(at).u32(blob.len() as u32);
            at += blob.len() as u64;
            count += 1;
        }
        drop(packs);
        std::io::Write::flush(&mut out)?;
        drop(out);
        idx.u32(count).raw(&entries.finish());
        fs::rename(pack_path.with_extension("tmp"), &pack_path)?;
        fs::write(idx_path.with_extension("itmp"), idx.finish())?;
        fs::rename(idx_path.with_extension("itmp"), &idx_path)?;
        self.rescan();
        for (_, path) in &loose {
            let _ = fs::remove_file(path);
        }
        for p in &old {
            let _ = fs::remove_file(p.with_extension("idx"));
            let _ = fs::remove_file(p);
        }
        self.rescan();
        Ok(true)
    }

    fn path(&self, id: &Id) -> PathBuf {
        let h = crate::util::hex(id);
        self.dir.join(&h[..2]).join(&h[2..])
    }

    pub fn has(&self, id: &Id) -> bool {
        self.batch.lock().unwrap().as_ref().is_some_and(|b| b.items.contains_key(id)) || self.path(id).exists() || self.in_pack(id)
    }

    fn unseal(&self, id: &Id, blob: &[u8]) -> Result<Vec<u8>> {
        let plain = unpack_blob(blob)?;
        if object_id(&plain) != *id {
            bail!("object {} is damaged", crate::util::short(id));
        }
        Ok(plain)
    }

    fn write_atomic(&self, id: &Id, blob: &[u8]) -> Result<()> {
        let p = self.path(id);
        if self.has(id) {
            return Ok(());
        }
        let full = {
            let mut g = self.batch.lock().unwrap();
            match g.as_mut() {
                Some(b) => {
                    b.size += blob.len();
                    b.items.insert(*id, blob.to_vec());
                    if b.size >= BATCH_LIMIT { Some(std::mem::take(&mut b.items)) } else { None }
                }
                None => None,
            }
        };
        if self.batch.lock().unwrap().is_some() {
            if let Some(items) = full {
                if let Some(b) = self.batch.lock().unwrap().as_mut() {
                    b.size = 0;
                }
                self.write_pack(items)?;
            }
            return Ok(());
        }
        fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension(format!("tmp{}", rng::below(u64::MAX)));
        fs::write(&tmp, blob)?;
        fs::rename(&tmp, &p)?;
        Ok(())
    }

    pub fn put(&self, o: &Object) -> Result<Id> {
        let plain = o.encode();
        let id = object_id(&plain);
        if !self.has(&id) {
            self.write_atomic(&id, &pack_blob(&plain))?;
        }
        Ok(id)
    }

    pub fn put_blob(&self, id: &Id, blob: &[u8]) -> Result<()> {
        if self.has(id) {
            return Ok(());
        }
        let plain = self.unseal(id, blob)?;
        Object::decode(&plain)?;
        self.write_atomic(id, blob)
    }

    pub fn blob(&self, id: &Id) -> Result<Vec<u8>> {
        if let Some(b) = self.batch.lock().unwrap().as_ref().and_then(|b| b.items.get(id).cloned()) {
            return Ok(b);
        }
        match fs::read(self.path(id)) {
            Ok(b) => Ok(b),
            Err(_) => self.packed(id).ok_or_else(|| err!("missing object {}", crate::util::short(id))),
        }
    }

    pub fn get(&self, id: &Id) -> Result<Object> {
        Object::decode(&self.unseal(id, &self.blob(id)?)?)
    }

    pub fn version(&self, id: &Id) -> Result<Version> {
        match self.get(id)? {
            Object::Version(v) => Ok(v),
            _ => bail!("{} is not a version", crate::util::short(id)),
        }
    }

    pub fn put_file(&self, data: &[u8], mode: u8) -> Result<Id> {
        let mut chunks = Vec::new();
        for c in self.chunker.chunks(data) {
            chunks.push(self.put(&Object::Chunk(c.to_vec()))?);
        }
        self.put(&Object::File { mode, size: data.len() as u64, chunks })
    }

    pub fn read_file(&self, id: &Id) -> Result<(u8, Vec<u8>)> {
        match self.get(id)? {
            Object::File { mode, size, chunks } => {
                let mut out = Vec::with_capacity(size as usize);
                for c in &chunks {
                    match self.get(c)? {
                        Object::Chunk(b) => out.extend_from_slice(&b),
                        _ => bail!("file references a non-chunk"),
                    }
                }
                if out.len() as u64 != size {
                    bail!("file size mismatch");
                }
                Ok((mode, out))
            }
            _ => bail!("not a file object"),
        }
    }

    pub fn reachable(&self, root: &Id, out: &mut std::collections::BTreeSet<Id>) -> Result<()> {
        let mut stack = vec![*root];
        while let Some(id) = stack.pop() {
            if !out.insert(id) {
                continue;
            }
            match self.get(&id)? {
                Object::Chunk(_) => {}
                Object::File { chunks, .. } => stack.extend(chunks),
                Object::Tree(es) => stack.extend(es.iter().map(|e| e.id)),
                Object::Version(v) => {
                    stack.push(v.tree);
                    stack.extend(v.parents);
                    stack.extend(v.predecessor);
                }
            }
        }
        Ok(())
    }
}

pub type Flat = BTreeMap<String, (u8, Id)>;

pub fn flatten(store: &ObjectStore, tree: &Id) -> Result<Flat> {
    let mut out = Flat::new();
    fn walk(s: &ObjectStore, id: &Id, prefix: &str, out: &mut Flat) -> Result<()> {
        match s.get(id)? {
            Object::Tree(es) => {
                for e in es {
                    let p = if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) };
                    if e.mode == MODE_DIR {
                        walk(s, &e.id, &p, out)?;
                    } else {
                        out.insert(p, (e.mode, e.id));
                    }
                }
                Ok(())
            }
            _ => bail!("not a tree"),
        }
    }
    walk(store, tree, "", &mut out)?;
    Ok(out)
}

pub fn build_tree(store: &ObjectStore, flat: &Flat) -> Result<Id> {
    #[derive(Default)]
    struct Node {
        files: BTreeMap<String, (u8, Id)>,
        dirs: BTreeMap<String, Node>,
    }
    let mut root = Node::default();
    for (path, (mode, id)) in flat {
        let parts: Vec<&str> = path.split('/').collect();
        let mut n = &mut root;
        for d in &parts[..parts.len() - 1] {
            n = n.dirs.entry(d.to_string()).or_default();
        }
        n.files.insert(parts[parts.len() - 1].to_string(), (*mode, *id));
    }
    fn write(s: &ObjectStore, n: &Node) -> Result<Id> {
        let mut es = Vec::new();
        for (name, child) in &n.dirs {
            es.push(TreeEntry { name: name.clone(), mode: MODE_DIR, id: write(s, child)? });
        }
        for (name, (mode, id)) in &n.files {
            es.push(TreeEntry { name: name.clone(), mode: *mode, id: *id });
        }
        es.sort_by(|a, b| a.name.cmp(&b.name));
        s.put(&Object::Tree(es))
    }
    write(store, &root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ehiko-test-{name}-{}", rng::below(u64::MAX)));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn store_roundtrip_dedup_compression_and_tamper() {
        let d = tmp("objects");
        let s = ObjectStore::open(&d).unwrap();
        let data: Vec<u8> = include_bytes!("objects.rs").repeat(8);
        let a = s.put_file(&data, MODE_FILE).unwrap();
        let b = s.put_file(&data, MODE_FILE).unwrap();
        assert_eq!(a, b);
        assert_eq!(s.read_file(&a).unwrap().1, data);
        let mut ids = std::collections::BTreeSet::new();
        s.reachable(&a, &mut ids).unwrap();
        let stored: usize = ids.iter().map(|i| s.blob(i).unwrap().len()).sum();
        assert!(stored * 3 < data.len(), "stored {stored} of {}", data.len());
        let chunk = ids.iter().find(|i| matches!(s.get(i), Ok(Object::Chunk(_)))).copied().unwrap();
        let blob = s.blob(&chunk).unwrap();
        let other = ObjectStore::open(&tmp("objects2")).unwrap();
        let mut bad = blob.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(other.put_blob(&chunk, &bad).is_err());
        assert!(other.put_blob(&a, &blob).is_err());
        assert!(other.put_blob(&chunk, &blob).is_ok());
        assert!(unpack_blob(&[9, 1, 2]).is_err());
        let mut noise = vec![0u8; 50_000];
        blake3::xof_parts("noise", &[b"z"], &mut noise);
        assert_eq!(pack_blob(&noise)[0], RAW, "data that doesn't shrink is stored as it is");
        assert_eq!(unpack_blob(&pack_blob(&noise)).unwrap(), noise);
    }

    #[test]
    fn packing_keeps_every_object_readable() {
        let d = tmp("pack");
        let s = ObjectStore::open(&d).unwrap();
        let mut files = Vec::new();
        for i in 0..PACK_AT + 40 {
            let text = format!("file {i}\n").repeat(i % 7 + 1);
            files.push((s.put_file(text.as_bytes(), MODE_FILE).unwrap(), text));
        }
        assert!(s.tidy().unwrap());
        assert!(s.loose().is_empty());
        let other = ObjectStore::open(&d).unwrap();
        for (id, text) in &files {
            assert_eq!(other.read_file(id).unwrap().1, text.as_bytes());
            assert!(other.has(id));
        }
        let again = s.put_file(b"file 3\n", MODE_FILE).unwrap();
        assert!(s.loose().is_empty() || s.read_file(&again).is_ok());
        for k in 0..MERGE_AT {
            let extra: Vec<(Id, String)> = (0..PACK_AT).map(|i| {
                let t = format!("round {k} item {i}\n");
                (s.put_file(t.as_bytes(), MODE_FILE).unwrap(), t)
            }).collect();
            s.tidy().unwrap();
            for (id, t) in extra.iter().step_by(97) {
                assert_eq!(s.read_file(id).unwrap().1, t.as_bytes());
            }
        }
        assert!(s.packs.read().unwrap().len() < MERGE_AT);
        s.begin_batch();
        let batched = s.put_file(b"written in a batch", MODE_FILE).unwrap();
        assert_eq!(s.read_file(&batched).unwrap().1, b"written in a batch");
        assert!(!s.path(&batched).exists());
        s.finish_batch().unwrap();
        assert_eq!(ObjectStore::open(&d).unwrap().read_file(&batched).unwrap().1, b"written in a batch");
        for (id, text) in files.iter().step_by(13) {
            assert_eq!(ObjectStore::open(&d).unwrap().read_file(id).unwrap().1, text.as_bytes());
        }
    }

    #[test]
    fn flat_tree_roundtrip() {
        let s = ObjectStore::open(&tmp("tree")).unwrap();
        let mut flat = Flat::new();
        flat.insert("a.txt".into(), (MODE_FILE, s.put_file(b"a", MODE_FILE).unwrap()));
        flat.insert("src/x/y.rs".into(), (MODE_EXEC, s.put_file(b"y", MODE_EXEC).unwrap()));
        flat.insert("src/z.rs".into(), (MODE_FILE, s.put_file(b"z", MODE_FILE).unwrap()));
        let t = build_tree(&s, &flat).unwrap();
        assert_eq!(flatten(&s, &t).unwrap(), flat);
    }

    #[test]
    fn same_content_has_same_id_everywhere() {
        let x = ObjectStore::open(&tmp("same1")).unwrap();
        let y = ObjectStore::open(&tmp("same2")).unwrap();
        assert_eq!(x.put_file(b"shared text", MODE_FILE).unwrap(), y.put_file(b"shared text", MODE_FILE).unwrap());
    }
}
