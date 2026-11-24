//! Crash safety for [`crate::write::apply`]: before any page of the database is overwritten,
//! the current contents of every page about to change (and the current file length) are
//! written to `<file>.rbtm-journal` and synced. After the pages are written and synced the
//! journal is deleted. If the app dies in between, [`recover`] puts the old pages back, so a
//! write transaction (one workflow step: add title, add format, ...) is all-or-nothing.
//!
//! Journal format: `"RBTMJNL1"`, old length u64, record count u32, then per record
//! `offset u64, len u32, bytes`, then an FNV-1a 64 checksum of everything before it. A journal
//! with a bad checksum was never completed, which means the database was not touched yet.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use crate::{write::Changes, Error, Result};

const MAGIC: &[u8; 8] = b"RBTMJNL1";

pub fn journal_path(db: &Path) -> PathBuf {
    let mut s = db.as_os_str().to_owned();
    s.push(".rbtm-journal");
    PathBuf::from(s)
}

fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn sync_parent(p: &Path) {
    #[cfg(unix)]
    if let Some(d) = p.parent() {
        if let Ok(f) = File::open(if d.as_os_str().is_empty() { Path::new(".") } else { d }) {
            let _ = f.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = p;
}

/// Writes and syncs the undo journal for `changes` (pre-images of every page that exists
/// in the file now). Exposed for crash tests; use [`apply_journaled`].
#[doc(hidden)]
pub fn write_journal(path: &Path, changes: &Changes) -> Result<()> {
    let jp = journal_path(path);
    if jp.exists() {
        return Err(Error::Journal(format!("{} exists - recover before writing", jp.display())));
    }
    let mut f = File::open(path)?;
    let old_len = f.metadata()?.len();
    let mut buf = Vec::new();
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&old_len.to_le_bytes());
    let recs: Vec<(u64, usize)> = changes
        .pages
        .iter()
        .filter(|(off, _)| **off < old_len)
        .map(|(off, page)| (*off, page.len().min((old_len - off) as usize)))
        .collect();
    buf.extend_from_slice(&(recs.len() as u32).to_le_bytes());
    for (off, len) in recs {
        let mut page = vec![0u8; len];
        f.seek(SeekFrom::Start(off))?;
        f.read_exact(&mut page)?;
        buf.extend_from_slice(&off.to_le_bytes());
        buf.extend_from_slice(&(len as u32).to_le_bytes());
        buf.extend_from_slice(&page);
    }
    let sum = fnv(&buf);
    buf.extend_from_slice(&sum.to_le_bytes());
    let mut j = File::create(&jp)?;
    j.write_all(&buf)?;
    j.sync_all()?;
    sync_parent(&jp);
    Ok(())
}

/// Applies `changes` to the file all-or-nothing (see module docs).
pub fn apply_journaled(path: impl AsRef<Path>, changes: &Changes) -> Result<()> {
    let path = path.as_ref();
    write_journal(path, changes)?;
    crate::write::apply(path, changes)?;
    fs::remove_file(journal_path(path))?;
    sync_parent(path);
    Ok(())
}

/// Rolls back an interrupted write, if a journal is present. Returns true if pages were
/// restored. Call before opening the database.
pub fn recover(path: impl AsRef<Path>) -> Result<bool> {
    let path = path.as_ref();
    let jp = journal_path(path);
    let raw = match fs::read(&jp) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let valid = raw.len() >= 28 && &raw[..8] == MAGIC && {
        let (body, sum) = raw.split_at(raw.len() - 8);
        fnv(body) == u64::from_le_bytes(sum.try_into().unwrap())
    };
    if !valid {
        // never completed: the database was not touched
        fs::remove_file(&jp)?;
        return Ok(false);
    }
    let old_len = u64::from_le_bytes(raw[8..16].try_into().unwrap());
    let n = u32::from_le_bytes(raw[16..20].try_into().unwrap()) as usize;
    let mut f = OpenOptions::new().write(true).open(path)?;
    let mut p = 20;
    for _ in 0..n {
        let off = u64::from_le_bytes(raw[p..p + 8].try_into().unwrap());
        let len = u32::from_le_bytes(raw[p + 8..p + 12].try_into().unwrap()) as usize;
        p += 12;
        f.seek(SeekFrom::Start(off))?;
        f.write_all(&raw[p..p + len])?;
        p += len;
    }
    f.set_len(old_len)?;
    f.sync_all()?;
    drop(f);
    fs::remove_file(&jp)?;
    sync_parent(path);
    Ok(true)
}
