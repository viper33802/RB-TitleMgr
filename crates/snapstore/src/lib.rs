//! Deduplicated, compressed snapshots of the data-file pair.
//!
//! Each file is cut into content-defined chunks (FastCDC, ~16 KB average), every chunk is
//! stored once (zstd) and named by its SHA-256. A snapshot is a list of chunk hashes per file,
//! so every snapshot restores on its own (no diff chain) and deleting one never breaks another.
//! Content-defined boundaries matter for inventory.data: inserting an 18-byte record shifts
//! the rest of the file, which only changes the chunk around the insert.
//!
//! Layout under the store root:
//! ```text
//! packs/<id>.pack        concatenated zstd frames (one pack per snapshot that added data)
//! packs/<id>.idx         binary index: [sha256 32][offset u64][clen u32][ulen u32] per block
//! snapshots/<id>.chunks  chunk list: [sha256 32][ulen u32] per chunk, files concatenated
//! snapshots/<id>.json    snapshot metadata - written last, it is the commit point
//! full/<id>/<name>.zst   one independent compressed copy of the oldest snapshot (baseline)
//! full/<id>/done         written after the copy verified
//! ```
//! Every file is written to `*.tmp`, synced, then renamed, so a crash leaves either the old
//! state or the new one; leftovers are removed by [`Store::open`] / [`Store::gc`].

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MIN_CHUNK: usize = 4 * 1024;
pub const AVG_CHUNK: usize = 16 * 1024;
pub const MAX_CHUNK: usize = 64 * 1024;
const ZSTD_LEVEL: i32 = 3;
/// Repack a pack once this share of its bytes is no longer referenced.
const REPACK_DEAD_SHARE: f64 = 0.30;

pub type Hash = [u8; 32];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("snapshot {0} not found")]
    NotFound(String),
    #[error("{0} changed while it was being backed up; try again")]
    Changed(String),
    #[error("backup data is damaged: {0}")]
    Corrupt(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A file to include in a snapshot.
#[derive(Debug, Clone)]
pub struct Source<'a> {
    /// Stable name inside the snapshot ("profile.data", "inventory.data").
    pub name: &'a str,
    pub path: &'a Path,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    /// Where the file was when the snapshot was taken (restore target by default).
    pub source: String,
    pub size: u64,
    pub sha256: String,
    pub chunks: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    /// Local time, display only.
    pub created: String,
    /// "before" (first change of a session), "after" (Finish), "manual", "pre-restore".
    pub kind: String,
    /// Change summary / free text.
    pub note: String,
    /// File identity: profile generated_on, inventory created-on / machine, ...
    pub meta: BTreeMap<String, String>,
    pub files: Vec<FileEntry>,
    /// Compressed bytes this snapshot added to the store.
    pub added_bytes: u64,
    /// Set by [`Store::list`]: the oldest snapshot, kept with an independent full copy.
    #[serde(default, skip_serializing)]
    pub baseline: bool,
}

#[derive(Debug, Clone, Copy)]
struct Loc {
    pack: u64,
    off: u64,
    clen: u32,
    ulen: u32,
}

const IDX_REC: usize = 32 + 8 + 4 + 4;
const CHUNK_REC: usize = 32 + 4;

pub struct Store {
    root: PathBuf,
    index: HashMap<Hash, Loc>,
    /// pack id -> file name stem
    packs: HashMap<u64, String>,
    next_pack: u64,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub snapshots: usize,
    pub blocks: usize,
    pub bad_blocks: usize,
    pub bad_snapshots: Vec<String>,
    pub full_copy_ok: Option<bool>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Policy {
    /// Keep at most this many snapshots (baseline included); 0 = no count limit.
    pub keep: usize,
    /// Keep the store under this many bytes; 0 = no size limit.
    pub max_bytes: u64,
}

fn hex(h: &[u8]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha(data: &[u8]) -> Hash {
    Sha256::digest(data).into()
}

fn now_id() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn tmp_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = tmp_of(path);
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    if let Some(d) = path.parent() {
        sync_dir(d);
    }
    Ok(())
}

/// Read-only view of a file (empty files cannot be mapped).
enum View {
    Map(memmap2::Mmap),
    Empty,
}

impl View {
    fn open(path: &Path) -> Result<(View, SystemTime, u64)> {
        let f = File::open(path)?;
        let md = f.metadata()?;
        let v = if md.len() == 0 {
            View::Empty
        } else {
            // SAFETY: read-only mapping; the snapshot re-checks size/mtime afterwards.
            View::Map(unsafe { memmap2::Mmap::map(&f)? })
        };
        Ok((v, md.modified()?, md.len()))
    }
    fn bytes(&self) -> &[u8] {
        match self {
            View::Map(m) => m,
            View::Empty => &[],
        }
    }
}

/// Splits data into chunks (offset, len).
pub fn chunk_bounds(data: &[u8]) -> Vec<(usize, usize)> {
    if data.is_empty() {
        return Vec::new();
    }
    fastcdc::v2020::FastCDC::new(data, MIN_CHUNK, AVG_CHUNK, MAX_CHUNK)
        .map(|c| (c.offset, c.length))
        .collect()
}

struct PackWriter {
    id: u64,
    path: PathBuf,
    file: BufWriter<File>,
    entries: Vec<(Hash, Loc)>,
    off: u64,
}

impl Store {
    pub fn open(root: impl AsRef<Path>) -> Result<Store> {
        let root = root.as_ref().to_path_buf();
        for d in ["packs", "snapshots", "full"] {
            fs::create_dir_all(root.join(d))?;
        }
        // leftovers from an interrupted write
        for d in ["packs", "snapshots"] {
            for e in fs::read_dir(root.join(d))? {
                let p = e?.path();
                if p.extension().is_some_and(|x| x == "tmp") {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        let mut st = Store { root, index: HashMap::new(), packs: HashMap::new(), next_pack: 0 };
        st.load_index()?;
        Ok(st)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn load_index(&mut self) -> Result<()> {
        self.index.clear();
        self.packs.clear();
        let dir = self.root.join("packs");
        let mut idx_files = HashSet::new();
        for e in fs::read_dir(&dir)? {
            let p = e?.path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else { continue };
            match p.extension().and_then(|x| x.to_str()) {
                Some("idx") => {
                    if !dir.join(format!("{stem}.pack")).exists() {
                        let _ = fs::remove_file(&p); // index without data is meaningless
                        continue;
                    }
                    idx_files.insert(stem.clone());
                    let Ok(pid) = stem.parse::<u64>() else { continue };
                    let raw = fs::read(&p)?;
                    for r in raw.chunks_exact(IDX_REC) {
                        let mut h = [0u8; 32];
                        h.copy_from_slice(&r[..32]);
                        let loc = Loc {
                            pack: pid,
                            off: u64::from_le_bytes(r[32..40].try_into().unwrap()),
                            clen: u32::from_le_bytes(r[40..44].try_into().unwrap()),
                            ulen: u32::from_le_bytes(r[44..48].try_into().unwrap()),
                        };
                        self.index.insert(h, loc);
                    }
                    self.packs.insert(pid, stem);
                    self.next_pack = self.next_pack.max(pid + 1);
                }
                _ => {}
            }
        }
        // pack data without an index was never committed
        for e in fs::read_dir(&dir)? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "pack") {
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
                if !idx_files.contains(stem) {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        Ok(())
    }

    fn new_id(&self) -> u64 {
        let mut id = now_id().max(self.next_pack);
        while self.root.join("snapshots").join(format!("{id}.json")).exists()
            || self.root.join("packs").join(format!("{id}.pack")).exists()
        {
            id += 1;
        }
        id
    }

    fn pack_writer(&self, id: u64) -> Result<PackWriter> {
        let path = self.root.join("packs").join(format!("{id}.pack"));
        let file = BufWriter::new(File::create(tmp_of(&path))?);
        Ok(PackWriter { id, path, file, entries: Vec::new(), off: 0 })
    }

    /// Syncs, re-reads and verifies every block, then commits pack + index.
    fn commit_pack(&mut self, pw: PackWriter) -> Result<()> {
        let PackWriter { id, path, file, entries, .. } = pw;
        if entries.is_empty() {
            drop(file);
            let _ = fs::remove_file(tmp_of(&path));
            return Ok(());
        }
        let f = file.into_inner().map_err(|e| Error::Io(e.into_error()))?;
        f.sync_all()?;
        drop(f);
        // read back: every block must decompress to its hash
        let mut rd = BufReader::new(File::open(tmp_of(&path))?);
        let mut buf = Vec::new();
        for (h, loc) in &entries {
            buf.resize(loc.clen as usize, 0);
            rd.seek(SeekFrom::Start(loc.off))?;
            rd.read_exact(&mut buf)?;
            let data = zstd::bulk::decompress(&buf, loc.ulen as usize)?;
            if sha(&data) != *h {
                return Err(Error::Corrupt(format!("block {} failed read-back", hex(h))));
            }
        }
        fs::rename(tmp_of(&path), &path)?;
        let mut idx = Vec::with_capacity(entries.len() * IDX_REC);
        for (h, loc) in &entries {
            idx.extend_from_slice(h);
            idx.extend_from_slice(&loc.off.to_le_bytes());
            idx.extend_from_slice(&loc.clen.to_le_bytes());
            idx.extend_from_slice(&loc.ulen.to_le_bytes());
        }
        write_atomic(&self.root.join("packs").join(format!("{id}.idx")), &idx)?;
        for (h, loc) in entries {
            self.index.insert(h, loc);
        }
        self.packs.insert(id, id.to_string());
        self.next_pack = self.next_pack.max(id + 1);
        Ok(())
    }

    /// Takes a snapshot of `sources`. Only chunks not already stored are written.
    pub fn snapshot(
        &mut self,
        sources: &[Source],
        kind: &str,
        note: &str,
        created: &str,
        meta: BTreeMap<String, String>,
    ) -> Result<Snapshot> {
        let id = self.new_id();
        let mut pw = self.pack_writer(id)?;
        let mut pending: HashSet<Hash> = HashSet::new();
        let mut chunk_list = Vec::new();
        let mut files = Vec::new();
        for src in sources {
            let (view, mtime, len) = View::open(src.path)?;
            let data = view.bytes();
            let bounds = chunk_bounds(data);
            let n = bounds.len() as u32;
            let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
            let index = &self.index;
            let whole_hex = std::thread::scope(|scope| -> Result<String> {
                // whole-file SHA-256 runs alongside the chunk work
                let whole = scope.spawn(|| hex(&Sha256::digest(data)));
                // batches of ~64 MB: hash + compress new chunks in parallel, write in order
                for batch in bounds.chunks(4096) {
                    let per = batch.len().div_ceil(threads);
                    let parts: Vec<Vec<(Hash, Option<Vec<u8>>)>> = std::thread::scope(|s2| {
                        let hs: Vec<_> = batch
                            .chunks(per.max(1))
                            .map(|part| {
                                s2.spawn(move || {
                                    part.iter()
                                        .map(|&(off, clen)| {
                                            let c = &data[off..off + clen];
                                            let h = sha(c);
                                            let z = (!index.contains_key(&h))
                                                .then(|| zstd::bulk::compress(c, ZSTD_LEVEL))
                                                .transpose();
                                            z.map(|z| (h, z))
                                        })
                                        .collect::<std::io::Result<Vec<_>>>()
                                })
                            })
                            .collect();
                        hs.into_iter().map(|h| h.join().expect("chunk worker")).collect::<std::io::Result<Vec<_>>>()
                    })?;
                    for ((h, z), &(_, clen)) in parts.into_iter().flatten().zip(batch) {
                        chunk_list.extend_from_slice(&h);
                        chunk_list.extend_from_slice(&(clen as u32).to_le_bytes());
                        if let Some(z) = z {
                            if pending.insert(h) {
                                pw.file.write_all(&z)?;
                                pw.entries.push((h, Loc { pack: id, off: pw.off, clen: z.len() as u32, ulen: clen as u32 }));
                                pw.off += z.len() as u64;
                            }
                        }
                    }
                }
                Ok(whole.join().expect("hash worker"))
            })?;
            let md = fs::metadata(src.path)?;
            if md.len() != len || md.modified()? != mtime {
                drop(pw.file);
                let _ = fs::remove_file(tmp_of(&pw.path));
                return Err(Error::Changed(src.name.to_string()));
            }
            files.push(FileEntry {
                name: src.name.to_string(),
                source: src.path.to_string_lossy().into_owned(),
                size: len,
                sha256: whole_hex,
                chunks: n,
            });
        }
        let added = pw.off;
        self.commit_pack(pw)?;
        let snap = Snapshot {
            id: id.to_string(),
            created: created.to_string(),
            kind: kind.to_string(),
            note: note.to_string(),
            meta,
            files,
            added_bytes: added,
            baseline: false,
        };
        let sdir = self.root.join("snapshots");
        write_atomic(&sdir.join(format!("{id}.chunks")), &chunk_list)?;
        write_atomic(&sdir.join(format!("{id}.json")), &serde_json::to_vec_pretty(&snap)?)?;
        Ok(snap)
    }

    /// All committed snapshots, oldest first; the first one is flagged as baseline.
    pub fn list(&self) -> Result<Vec<Snapshot>> {
        let mut v = Vec::new();
        for e in fs::read_dir(self.root.join("snapshots"))? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "json") {
                let s: Snapshot = serde_json::from_slice(&fs::read(&p)?)?;
                v.push(s);
            }
        }
        v.sort_by_key(|s| s.id.parse::<u64>().unwrap_or(0));
        if let Some(first) = v.first_mut() {
            first.baseline = true;
        }
        Ok(v)
    }

    pub fn get(&self, id: &str) -> Result<Snapshot> {
        self.list()?.into_iter().find(|s| s.id == id).ok_or_else(|| Error::NotFound(id.into()))
    }

    fn chunks_of(&self, id: &str) -> Result<Vec<(Hash, u32)>> {
        let raw = fs::read(self.root.join("snapshots").join(format!("{id}.chunks")))
            .map_err(|_| Error::NotFound(id.into()))?;
        Ok(raw
            .chunks_exact(CHUNK_REC)
            .map(|r| {
                let mut h = [0u8; 32];
                h.copy_from_slice(&r[..32]);
                (h, u32::from_le_bytes(r[32..36].try_into().unwrap()))
            })
            .collect())
    }

    fn read_block(&self, cache: &mut HashMap<u64, File>, h: &Hash) -> Result<Vec<u8>> {
        let loc = *self.index.get(h).ok_or_else(|| Error::Corrupt(format!("missing block {}", hex(h))))?;
        if let std::collections::hash_map::Entry::Vacant(e) = cache.entry(loc.pack) {
            let name = self.packs.get(&loc.pack).cloned().unwrap_or_else(|| loc.pack.to_string());
            e.insert(File::open(self.root.join("packs").join(format!("{name}.pack")))?);
        }
        let f = cache.get_mut(&loc.pack).unwrap();
        f.seek(SeekFrom::Start(loc.off))?;
        let mut buf = vec![0u8; loc.clen as usize];
        f.read_exact(&mut buf)?;
        let data = zstd::bulk::decompress(&buf, loc.ulen as usize)
            .map_err(|_| Error::Corrupt(format!("block {} does not decompress", hex(h))))?;
        if sha(&data) != *h {
            return Err(Error::Corrupt(format!("block {} hash mismatch", hex(h))));
        }
        Ok(data)
    }

    /// Streams one file of a snapshot into `out`, verifying every block and the whole-file
    /// hash. Returns the hex SHA-256 written.
    fn write_file_from_blocks(&self, id: &str, file: &str, out: &mut dyn Write) -> Result<String> {
        let snap = self.get(id)?;
        let chunks = self.chunks_of(id)?;
        let mut start = 0usize;
        let mut entry = None;
        for f in &snap.files {
            if f.name == file {
                entry = Some(f.clone());
                break;
            }
            start += f.chunks as usize;
        }
        let entry = entry.ok_or_else(|| Error::NotFound(format!("{id}/{file}")))?;
        let mut cache = HashMap::new();
        let mut whole = Sha256::new();
        for (h, _) in &chunks[start..start + entry.chunks as usize] {
            let data = self.read_block(&mut cache, h)?;
            whole.update(&data);
            out.write_all(&data)?;
        }
        let got = hex(&whole.finalize());
        if got != entry.sha256 {
            return Err(Error::Corrupt(format!("{file} of snapshot {id} does not match its hash")));
        }
        Ok(got)
    }

    fn full_dir(&self, id: &str) -> PathBuf {
        self.root.join("full").join(id)
    }

    fn has_full(&self, id: &str) -> bool {
        self.full_dir(id).join("done").exists()
    }

    fn write_file_from_full(&self, snap: &Snapshot, file: &str, out: &mut dyn Write) -> Result<String> {
        let entry = snap.files.iter().find(|f| f.name == file).ok_or_else(|| Error::NotFound(file.into()))?;
        let src = File::open(self.full_dir(&snap.id).join(format!("{file}.zst")))?;
        let mut dec = zstd::stream::read::Decoder::new(src)?;
        let mut whole = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = dec.read(&mut buf)?;
            if n == 0 {
                break;
            }
            whole.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        let got = hex(&whole.finalize());
        if got != entry.sha256 {
            return Err(Error::Corrupt(format!("full copy of {file} does not match its hash")));
        }
        Ok(got)
    }

    /// Restores files of snapshot `id`. `targets` maps file name -> destination path. Each
    /// file is rebuilt into `<dest>.tmp`, verified, synced, and only when every file is ready
    /// are they renamed into place. Falls back to the full copy if blocks are damaged.
    pub fn restore(&self, id: &str, targets: &[(&str, &Path)]) -> Result<()> {
        let snap = self.get(id)?;
        let mut ready = Vec::new();
        let result = (|| -> Result<()> {
            for (name, dest) in targets {
                let tmp = tmp_of(dest);
                let try_write = |from_full: bool| -> Result<()> {
                    let mut w = BufWriter::new(File::create(&tmp)?);
                    if from_full {
                        self.write_file_from_full(&snap, name, &mut w)?;
                    } else {
                        self.write_file_from_blocks(id, name, &mut w)?;
                    }
                    let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
                    f.sync_all()?;
                    Ok(())
                };
                match try_write(false) {
                    Ok(()) => {}
                    Err(Error::Corrupt(_)) if self.has_full(id) => try_write(true)?,
                    Err(e) => return Err(e),
                }
                ready.push((tmp, dest.to_path_buf()));
            }
            Ok(())
        })();
        if let Err(e) = result {
            for (tmp, _) in &ready {
                let _ = fs::remove_file(tmp);
            }
            for (_, dest) in targets {
                let _ = fs::remove_file(tmp_of(dest));
            }
            return Err(e);
        }
        for (tmp, dest) in &ready {
            fs::rename(tmp, dest)?;
            if let Some(d) = dest.parent() {
                sync_dir(d);
            }
        }
        Ok(())
    }

    /// Deletes a snapshot (and the blocks only it used).
    pub fn delete(&mut self, id: &str) -> Result<()> {
        let sdir = self.root.join("snapshots");
        let json = sdir.join(format!("{id}.json"));
        if !json.exists() {
            return Err(Error::NotFound(id.into()));
        }
        fs::remove_file(json)?; // commit point first
        let _ = fs::remove_file(sdir.join(format!("{id}.chunks")));
        let _ = fs::remove_dir_all(self.full_dir(id));
        self.gc()?;
        Ok(())
    }

    /// Removes unreferenced blocks: drops packs with no live block and repacks packs that
    /// are mostly dead. Also removes incomplete snapshots and stale full copies.
    pub fn gc(&mut self) -> Result<()> {
        let snaps = self.list()?;
        let ids: HashSet<String> = snaps.iter().map(|s| s.id.clone()).collect();
        let sdir = self.root.join("snapshots");
        for e in fs::read_dir(&sdir)? {
            let p = e?.path();
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
            if p.extension().is_some_and(|x| x == "chunks") && !ids.contains(&stem) {
                let _ = fs::remove_file(&p);
            }
        }
        let baseline = snaps.first().map(|s| s.id.clone());
        for e in fs::read_dir(self.root.join("full"))? {
            let p = e?.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
            if Some(&name) != baseline.as_ref() {
                let _ = fs::remove_dir_all(&p);
            }
        }
        let mut live: HashSet<Hash> = HashSet::new();
        for s in &snaps {
            for (h, _) in self.chunks_of(&s.id)? {
                live.insert(h);
            }
        }
        // per pack: live/dead bytes
        let mut per_pack: HashMap<u64, (u64, u64, Vec<(Hash, Loc)>)> = HashMap::new();
        for (h, loc) in &self.index {
            let e = per_pack.entry(loc.pack).or_default();
            if live.contains(h) {
                e.0 += loc.clen as u64;
                e.2.push((*h, *loc));
            } else {
                e.1 += loc.clen as u64;
            }
        }
        let pdir = self.root.join("packs");
        let mut cache = HashMap::new();
        let mut changed = false;
        for (pid, (live_b, dead_b, mut blocks)) in per_pack {
            if dead_b == 0 {
                continue;
            }
            let stem = self.packs.get(&pid).cloned().unwrap_or_else(|| pid.to_string());
            if live_b > 0 && (dead_b as f64) / ((live_b + dead_b) as f64) < REPACK_DEAD_SHARE {
                continue;
            }
            if live_b > 0 {
                blocks.sort_by_key(|(_, l)| l.off);
                let nid = self.new_id();
                let mut pw = self.pack_writer(nid)?;
                for (h, loc) in &blocks {
                    let data = self.read_block(&mut cache, h)?; // verifies the hash
                    let z = zstd::bulk::compress(&data, ZSTD_LEVEL)?;
                    pw.file.write_all(&z)?;
                    pw.entries.push((*h, Loc { pack: nid, off: pw.off, clen: z.len() as u32, ulen: loc.ulen }));
                    pw.off += z.len() as u64;
                }
                self.commit_pack(pw)?;
            }
            cache.remove(&pid);
            let _ = fs::remove_file(pdir.join(format!("{stem}.idx")));
            let _ = fs::remove_file(pdir.join(format!("{stem}.pack")));
            changed = true;
        }
        if changed {
            sync_dir(&pdir);
            self.load_index()?;
        }
        Ok(())
    }

    /// Makes sure the oldest snapshot has its independent full compressed copy.
    pub fn ensure_full_copy(&self) -> Result<()> {
        let snaps = self.list()?;
        let Some(base) = snaps.first() else { return Ok(()) };
        if self.has_full(&base.id) {
            return Ok(());
        }
        let dir = self.full_dir(&base.id);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        for f in &base.files {
            let path = dir.join(format!("{}.zst", f.name));
            let tmp = tmp_of(&path);
            {
                let mut enc = zstd::stream::write::Encoder::new(BufWriter::new(File::create(&tmp)?), ZSTD_LEVEL)?;
                let threads = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
                let _ = enc.multithread(threads.min(8));
                self.write_file_from_blocks(&base.id, &f.name, &mut enc)?;
                let w = enc.finish()?;
                let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
                f.sync_all()?;
            }
            fs::rename(&tmp, &path)?;
        }
        // verify the copy before marking it usable
        for f in &base.files {
            self.write_file_from_full(base, &f.name, &mut std::io::sink())?;
        }
        write_atomic(&dir.join("done"), base.id.as_bytes())?;
        Ok(())
    }

    /// Bytes used by the whole store.
    pub fn size(&self) -> Result<u64> {
        fn walk(p: &Path) -> std::io::Result<u64> {
            let mut n = 0;
            for e in fs::read_dir(p)? {
                let e = e?;
                let md = e.metadata()?;
                n += if md.is_dir() { walk(&e.path())? } else { md.len() };
            }
            Ok(n)
        }
        Ok(walk(&self.root)?)
    }

    /// Store size if only `keep_ids` remained (unique referenced blocks + lists + full copy).
    fn projected_size(&self, keep: &[&Snapshot]) -> Result<u64> {
        let mut seen: HashSet<Hash> = HashSet::new();
        let mut n = 0u64;
        for s in keep {
            let chunks = self.chunks_of(&s.id)?;
            n += (chunks.len() * CHUNK_REC) as u64 + 1024;
            for (h, _) in chunks {
                if seen.insert(h) {
                    if let Some(l) = self.index.get(&h) {
                        n += l.clen as u64 + IDX_REC as u64;
                    }
                }
            }
        }
        if let Some(base) = keep.first() {
            let dir = self.full_dir(&base.id);
            if self.has_full(&base.id) {
                for f in &base.files {
                    n += fs::metadata(dir.join(format!("{}.zst", f.name))).map(|m| m.len()).unwrap_or(0);
                }
            } else {
                // not built yet: estimate from the blocks it consists of
                n += self.added_for(base)?;
            }
        }
        Ok(n)
    }

    fn added_for(&self, s: &Snapshot) -> Result<u64> {
        let mut seen = HashSet::new();
        let mut n = 0;
        for (h, _) in self.chunks_of(&s.id)? {
            if seen.insert(h) {
                n += self.index.get(&h).map(|l| l.clen as u64).unwrap_or(0);
            }
        }
        Ok(n)
    }

    /// Applies retention: removes the oldest snapshots (never the baseline) until both limits
    /// hold, then garbage-collects and makes sure the baseline has its full copy.
    /// Returns the ids removed.
    pub fn prune(&mut self, policy: Policy) -> Result<Vec<String>> {
        let snaps = self.list()?;
        let mut keep: Vec<&Snapshot> = snaps.iter().collect();
        let mut removed = Vec::new();
        loop {
            if keep.len() <= 1 {
                break;
            }
            let over_count = policy.keep > 0 && keep.len() > policy.keep;
            let over_size = policy.max_bytes > 0 && self.projected_size(&keep)? > policy.max_bytes;
            if !over_count && !over_size {
                break;
            }
            removed.push(keep.remove(1).id.clone()); // index 0 is the baseline
        }
        let sdir = self.root.join("snapshots");
        for id in &removed {
            let _ = fs::remove_file(sdir.join(format!("{id}.json")));
            let _ = fs::remove_file(sdir.join(format!("{id}.chunks")));
        }
        self.gc()?;
        self.ensure_full_copy()?;
        Ok(removed)
    }

    /// Reads every block and checks every snapshot can be rebuilt; also checks the full copy.
    pub fn verify(&self) -> Result<VerifyReport> {
        let mut rep = VerifyReport::default();
        let mut cache = HashMap::new();
        let mut bad: HashSet<Hash> = HashSet::new();
        for h in self.index.keys() {
            rep.blocks += 1;
            if self.read_block(&mut cache, h).is_err() {
                bad.insert(*h);
            }
        }
        rep.bad_blocks = bad.len();
        let snaps = self.list()?;
        rep.snapshots = snaps.len();
        for s in &snaps {
            let ok = match self.chunks_of(&s.id) {
                Ok(ch) => ch.iter().all(|(h, _)| self.index.contains_key(h) && !bad.contains(h))
                    && ch.len() == s.files.iter().map(|f| f.chunks as usize).sum::<usize>(),
                Err(_) => false,
            };
            if !ok {
                rep.bad_snapshots.push(s.id.clone());
            }
        }
        if let Some(base) = snaps.first() {
            rep.full_copy_ok = Some(
                self.has_full(&base.id)
                    && base.files.iter().all(|f| self.write_file_from_full(base, &f.name, &mut std::io::sink()).is_ok()),
            );
        }
        Ok(rep)
    }
}
