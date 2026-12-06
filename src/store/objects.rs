use super::chunker::{padme, Chunker};
use crate::crypto::{blake3, chacha, rng};
use crate::util::{Dec, Enc, Result};
use crate::{bail, err};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Id = [u8; 32];

#[derive(Clone)]
pub struct KeyEpoch {
    pub epoch: u32,
    pub master: [u8; 32],
}

#[derive(Clone)]
pub struct Keyring {
    pub chunker_secret: [u8; 32],
    pub epochs: Vec<KeyEpoch>,
}

impl Drop for Keyring {
    fn drop(&mut self) {
        crate::util::wipe(&mut self.chunker_secret);
        for e in self.epochs.iter_mut() {
            crate::util::wipe(&mut e.master);
        }
    }
}

impl Keyring {
    pub fn generate() -> Keyring {
        Keyring { chunker_secret: rng::bytes32(), epochs: vec![KeyEpoch { epoch: 0, master: rng::bytes32() }] }
    }

    pub fn current(&self) -> &KeyEpoch {
        self.epochs.last().expect("keyring has no epochs")
    }

    fn find(&self, epoch: u32) -> Result<&KeyEpoch> {
        self.epochs.iter().find(|e| e.epoch == epoch).ok_or_else(|| err!("no key for epoch {epoch} (removed from the group?)"))
    }

    fn derive(&self, epoch: u32, purpose: &str) -> Result<[u8; 32]> {
        Ok(blake3::derive_key(purpose, &self.find(epoch)?.master))
    }

    pub fn enc_key(&self, epoch: u32) -> Result<[u8; 32]> {
        self.derive(epoch, "ehiko 2026 object encryption")
    }

    pub fn id_key(&self) -> [u8; 32] {
        blake3::derive_key("ehiko 2026 object id", &self.chunker_secret)
    }

    pub fn payload_key(&self, epoch: u32) -> Result<[u8; 32]> {
        self.derive(epoch, "ehiko 2026 action payload")
    }

    pub fn local_key(&self) -> [u8; 32] {
        blake3::derive_key("ehiko 2026 local state", &self.chunker_secret)
    }

    pub fn add_epoch(&mut self, master: [u8; 32]) -> u32 {
        let epoch = self.current().epoch + 1;
        self.epochs.push(KeyEpoch { epoch, master });
        epoch
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::new();
        e.raw(&self.chunker_secret).u32(self.epochs.len() as u32);
        for k in &self.epochs {
            e.u32(k.epoch).raw(&k.master);
        }
        e.finish()
    }

    pub fn decode(b: &[u8]) -> Result<Keyring> {
        let mut d = Dec::new(b);
        let chunker_secret = d.arr32()?;
        let n = d.u32()? as usize;
        let mut epochs = Vec::with_capacity(n);
        for _ in 0..n {
            epochs.push(KeyEpoch { epoch: d.u32()?, master: d.arr32()? });
        }
        d.finish()?;
        if epochs.is_empty() {
            bail!("empty keyring");
        }
        Ok(Keyring { chunker_secret, epochs })
    }

    pub fn absorb(&mut self, other: &Keyring) {
        for k in &other.epochs {
            if !self.epochs.iter().any(|e| e.epoch == k.epoch) {
                self.epochs.push(k.clone());
            }
        }
        self.epochs.sort_by_key(|e| e.epoch);
    }
}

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

pub struct ObjectStore {
    dir: PathBuf,
    pub keys: Keyring,
    chunker: Chunker,
}

impl ObjectStore {
    pub fn open(dir: &Path, keys: Keyring) -> Result<ObjectStore> {
        fs::create_dir_all(dir)?;
        let chunker = Chunker::new(&keys.chunker_secret);
        Ok(ObjectStore { dir: dir.to_path_buf(), keys, chunker })
    }

    fn path(&self, id: &Id) -> PathBuf {
        let h = crate::util::hex(id);
        self.dir.join(&h[..2]).join(&h[2..])
    }

    pub fn has(&self, id: &Id) -> bool {
        self.path(id).exists()
    }

    fn aad(id: &Id, epoch: u32) -> Vec<u8> {
        let mut a = b"ehiko object".to_vec();
        a.extend_from_slice(id);
        a.extend_from_slice(&epoch.to_le_bytes());
        a
    }

    fn seal(&self, id: &Id, plain: &[u8]) -> Result<Vec<u8>> {
        let epoch = self.keys.current().epoch;
        let mut padded = Vec::with_capacity(padme(plain.len() + 4));
        padded.extend_from_slice(&(plain.len() as u32).to_le_bytes());
        padded.extend_from_slice(plain);
        padded.resize(padme(plain.len() + 4), 0);
        let nonce = rng::bytes24();
        let mut out = epoch.to_le_bytes().to_vec();
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&chacha::seal(&self.keys.enc_key(epoch)?, &nonce, &Self::aad(id, epoch), &padded));
        Ok(out)
    }

    fn unseal(&self, id: &Id, blob: &[u8]) -> Result<Vec<u8>> {
        if blob.len() < 4 + 24 + 16 + 4 {
            bail!("object blob too short");
        }
        let epoch = u32::from_le_bytes(blob[..4].try_into().unwrap());
        let nonce: [u8; 24] = blob[4..28].try_into().unwrap();
        let padded = chacha::open(&self.keys.enc_key(epoch)?, &nonce, &Self::aad(id, epoch), &blob[28..])
            .map_err(|_| err!("object {} failed authentication", crate::util::short(id)))?;
        let n = u32::from_le_bytes(padded[..4].try_into().unwrap()) as usize;
        if n + 4 > padded.len() {
            bail!("bad object padding");
        }
        let plain = padded[4..4 + n].to_vec();
        if blake3::keyed_hash(&self.keys.id_key(), &plain) != *id {
            bail!("object id mismatch");
        }
        Ok(plain)
    }

    fn write_atomic(&self, id: &Id, blob: &[u8]) -> Result<()> {
        let p = self.path(id);
        if p.exists() {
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
        let id = blake3::keyed_hash(&self.keys.id_key(), &plain);
        if !self.has(&id) {
            self.write_atomic(&id, &self.seal(&id, &plain)?)?;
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
        fs::read(self.path(id)).map_err(|_| err!("missing object {}", crate::util::short(id)))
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
    fn store_roundtrip_dedup_and_tamper() {
        let d = tmp("objects");
        let s = ObjectStore::open(&d, Keyring::generate()).unwrap();
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let a = s.put_file(&data, MODE_FILE).unwrap();
        let b = s.put_file(&data, MODE_FILE).unwrap();
        assert_eq!(a, b);
        assert_eq!(s.read_file(&a).unwrap().1, data);
        let blob = s.blob(&a).unwrap();
        assert!(!blob.windows(16).any(|w| data.windows(16).next() == Some(w)));
        let mut bad = blob.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        let other = ObjectStore::open(&tmp("objects2"), s.keys.clone()).unwrap();
        assert!(other.put_blob(&a, &bad).is_err());
        assert!(other.put_blob(&a, &blob).is_ok());
        let stranger = ObjectStore::open(&tmp("objects3"), Keyring::generate()).unwrap();
        assert!(stranger.put_blob(&a, &blob).is_err());
    }

    #[test]
    fn flat_tree_roundtrip() {
        let s = ObjectStore::open(&tmp("tree"), Keyring::generate()).unwrap();
        let mut flat = Flat::new();
        flat.insert("a.txt".into(), (MODE_FILE, s.put_file(b"a", MODE_FILE).unwrap()));
        flat.insert("src/x/y.rs".into(), (MODE_EXEC, s.put_file(b"y", MODE_EXEC).unwrap()));
        flat.insert("src/z.rs".into(), (MODE_FILE, s.put_file(b"z", MODE_FILE).unwrap()));
        let t = build_tree(&s, &flat).unwrap();
        assert_eq!(flatten(&s, &t).unwrap(), flat);
    }

    #[test]
    fn rotated_keys_still_read_old_objects() {
        let s = ObjectStore::open(&tmp("rot"), Keyring::generate()).unwrap();
        let old = s.put_file(b"before rotation", MODE_FILE).unwrap();
        let mut keys = s.keys.clone();
        keys.add_epoch(rng::bytes32());
        let s2 = ObjectStore::open(&tmp("rot2"), keys).unwrap();
        let mut all = std::collections::BTreeSet::new();
        s.reachable(&old, &mut all).unwrap();
        for id in &all {
            s2.put_blob(id, &s.blob(id).unwrap()).unwrap();
        }
        let new = s2.put_file(b"after rotation", MODE_FILE).unwrap();
        assert_eq!(s2.put_file(b"before rotation", MODE_FILE).unwrap(), old, "unchanged content keeps its id across rotation");
        assert_eq!(s2.read_file(&old).unwrap().1, b"before rotation");
        let s3 = ObjectStore::open(&tmp("rot3"), s.keys.clone()).unwrap();
        assert!(s3.put_blob(&new, &s2.blob(&new).unwrap()).is_err());
    }
}
