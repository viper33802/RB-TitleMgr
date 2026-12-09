//! Backups: deduplicated snapshots of profile.data + inventory.data in the host's backup folder
//! (`crates/snapstore`, design in docs/backups.md).
//!
//! * A "before" snapshot is taken automatically before the first change of a session
//!   ([`ensure_session_backup`], called by every write command).
//! * Retention (count and/or size) and the baseline's full copy run in the background after
//!   each snapshot.
//! * Restore first snapshots the current files ("pre-restore"), so it can be undone.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use serde::Serialize;
use snapstore::{Policy, Snapshot, Source, Store, VerifyReport};
use crate::{
    data::{open_from_settings, Shared},
    settings::{BackupSettings, Settings},
    Ctx, DataFile,
};

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Default)]
pub struct Backups {
    store: Arc<Mutex<Option<Store>>>,
    /// A "before" snapshot was taken (or not needed) in this app session.
    session_done: AtomicBool,
}

fn with_store<T>(cx: &Ctx, f: impl FnOnce(&mut Store) -> snapstore::Result<T>) -> CmdResult<T> {
    let mut g = cx.backups.store.lock().map_err(err)?;
    if g.is_none() {
        *g = Some(Store::open(cx.backup_dir()?).map_err(err)?);
    }
    f(g.as_mut().unwrap()).map_err(err)
}

fn policy(s: &BackupSettings) -> Policy {
    Policy { keep: s.keep as usize, max_bytes: (s.max_gb.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64 }
}

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn sources(s: &Settings) -> Vec<(&'static str, PathBuf)> {
    let mut v = Vec::new();
    if !s.profile_path.is_empty() {
        v.push(("profile.data", PathBuf::from(&s.profile_path)));
    }
    if !s.inventory_path.is_empty() {
        v.push(("inventory.data", PathBuf::from(&s.inventory_path)));
    }
    v
}

/// Identity of the file pair, shown with each snapshot and used to warn about mismatched pairs.
fn meta(state: &Shared) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(st) = state.read() {
        if let Some(a) = st.inventory() {
            let h = a.header();
            m.insert("inventoryMachine".into(), h.origin_machine.clone());
            m.insert("inventoryCreated".into(), h.created_on.clone());
            m.insert("inventoryRecords".into(), a.len().to_string());
        }
    }
    m
}

pub(crate) fn take(cx: &Ctx, kind: &str, note: &str, maintain: bool) -> CmdResult<Snapshot> {
    let state = &cx.state;
    let s = cx.settings();
    let src = sources(&s);
    if src.is_empty() {
        return Err("no data files are selected".into());
    }
    let meta = meta(state);
    // hold the data lock for reading: no write can run while the files are copied
    let _guard = state.read().map_err(err)?;
    let srcs: Vec<Source> = src.iter().map(|(n, p)| Source { name: n, path: p }).collect();
    let snap = with_store(cx, |st| st.snapshot(&srcs, kind, note, &now(), meta))?;
    drop(_guard);
    if maintain {
        maintain_in_background(cx, s.backups.clone());
    }
    Ok(snap)
}

/// Retention + baseline full copy, off the command thread (the full copy takes seconds).
fn maintain_in_background(cx: &Ctx, s: BackupSettings) {
    let store = cx.backups.store.clone();
    let dir = match cx.backup_dir() {
        Ok(d) => d,
        Err(_) => return,
    };
    std::thread::spawn(move || {
        let Ok(mut g) = store.lock() else { return };
        if g.is_none() {
            *g = Store::open(&dir).ok();
        }
        if let Some(st) = g.as_mut() {
            if let Err(e) = st.prune(policy(&s)) {
                eprintln!("backup maintenance: {e}");
            }
        }
    });
}

/// Called by every command that changes a data file, before it writes. Takes the session's
/// "before" snapshot once (if backups are enabled).
pub fn ensure_session_backup(cx: &Ctx) -> CmdResult<()> {
    let b = &cx.backups;
    if b.session_done.load(Ordering::SeqCst) {
        return Ok(());
    }
    if cx.settings().backups.enabled {
        take(cx, "before", "Automatic, before the first change of this session", true)?;
    }
    b.session_done.store(true, Ordering::SeqCst);
    Ok(())
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    settings: BackupSettings,
    folder: String,
    size_bytes: u64,
    snapshots: Vec<Snapshot>,
    /// Snapshot json has `baseline` skipped on serialize; send it separately.
    baseline_id: Option<String>,
}

pub fn backups_status(cx: &Ctx) -> CmdResult<BackupStatus> {
    let s = cx.settings();
    let (snaps, size) = with_store(cx, |st| Ok((st.list()?, st.size()?)))?;
    Ok(BackupStatus {
        settings: s.backups,
        folder: cx.backup_dir()?.to_string_lossy().into_owned(),
        size_bytes: size,
        baseline_id: snaps.first().map(|s| s.id.clone()),
        snapshots: snaps.into_iter().rev().collect(),
    })
}

pub fn backups_save_settings(cx: &Ctx, backups: BackupSettings) -> CmdResult<BackupStatus> {
    let mut s = cx.settings();
    s.backups = backups;
    cx.host.save_settings(&s)?;
    let s = cx.settings();
    if s.backups.enabled {
        maintain_in_background(cx, s.backups.clone());
    }
    backups_status(cx)
}

pub fn backup_now(cx: &Ctx) -> CmdResult<Snapshot> {
    take(cx, "manual", "Backed up from Settings", true)
}

pub fn backup_restore(cx: &Ctx, id: String) -> CmdResult<()> {
    let s = cx.settings();
    let src = sources(&s);
    let snap = with_store(cx, |st| st.get(&id))?;
    let targets: Vec<(&str, &Path)> = src
        .iter()
        .filter(|(n, _)| snap.files.iter().any(|f| f.name == *n))
        .map(|(n, p)| (*n, p.as_path()))
        .collect();
    if targets.is_empty() {
        return Err("select the data files in Settings first".into());
    }
    let files: Vec<DataFile> = targets.iter().map(|(n, _)| if *n == "profile.data" { DataFile::Profile } else { DataFile::Inventory }).collect();
    cx.gated(&files, || {
        // keep the current state so the restore itself can be undone
        if src.iter().all(|(_, p)| p.exists()) {
            take(cx, "pre-restore", &format!("Automatic, before restoring {}", snap.created), false)?;
        }
        // close the files (Windows cannot replace a mapped file), restore, reopen
        let mut st = cx.state.write().map_err(err)?;
        open_from_settings(&mut st, &Settings::default());
        let r = with_store(cx, |store| store.restore(&id, &targets));
        open_from_settings(&mut st, &s);
        r
    })?;
    maintain_in_background(cx, s.backups.clone());
    Ok(())
}

pub fn backup_delete(cx: &Ctx, id: String) -> CmdResult<BackupStatus> {
    with_store(cx, |st| {
        st.delete(&id)?;
        st.ensure_full_copy()
    })?;
    backups_status(cx)
}

pub fn backup_verify(cx: &Ctx) -> CmdResult<VerifyReport> {
    with_store(cx, |st| st.verify())
}

pub fn backup_open_folder(cx: &Ctx) -> CmdResult<()> {
    cx.host.open_path(&cx.backup_dir()?)
}
