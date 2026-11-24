//! Backups: deduplicated snapshots of profile.data + inventory.data in the app data folder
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
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::{
    data::{open_from_settings, Shared},
    settings::{self, BackupSettings, Settings},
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

pub fn backup_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    let d = app.path().app_data_dir().map_err(err)?.join("backups");
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
}

fn with_store<T>(app: &AppHandle, b: &Backups, f: impl FnOnce(&mut Store) -> snapstore::Result<T>) -> CmdResult<T> {
    let mut g = b.store.lock().map_err(err)?;
    if g.is_none() {
        *g = Some(Store::open(backup_dir(app)?).map_err(err)?);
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

fn take(app: &AppHandle, b: &Backups, state: &Shared, kind: &str, note: &str, maintain: bool) -> CmdResult<Snapshot> {
    let s = settings::load(app);
    let src = sources(&s);
    if src.is_empty() {
        return Err("no data files are selected".into());
    }
    let meta = meta(state);
    // hold the data lock for reading: no write can run while the files are copied
    let _guard = state.read().map_err(err)?;
    let srcs: Vec<Source> = src.iter().map(|(n, p)| Source { name: n, path: p }).collect();
    let snap = with_store(app, b, |st| st.snapshot(&srcs, kind, note, &now(), meta))?;
    drop(_guard);
    if maintain {
        maintain_in_background(app, b, s.backups.clone());
    }
    Ok(snap)
}

/// Retention + baseline full copy, off the command thread (the full copy takes seconds).
fn maintain_in_background(app: &AppHandle, b: &Backups, s: BackupSettings) {
    let store = b.store.clone();
    let dir = match backup_dir(app) {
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
#[allow(dead_code)] // write commands land with the Add discs workflow
pub fn ensure_session_backup(app: &AppHandle, b: &Backups, state: &Shared) -> CmdResult<()> {
    if b.session_done.load(Ordering::SeqCst) {
        return Ok(());
    }
    if settings::load(app).backups.enabled {
        take(app, b, state, "before", "Automatic, before the first change of this session", true)?;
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

#[tauri::command(async)]
pub fn backups_status(app: AppHandle, b: State<Backups>) -> CmdResult<BackupStatus> {
    let s = settings::load(&app);
    let (snaps, size) = with_store(&app, &b, |st| Ok((st.list()?, st.size()?)))?;
    Ok(BackupStatus {
        settings: s.backups,
        folder: backup_dir(&app)?.to_string_lossy().into_owned(),
        size_bytes: size,
        baseline_id: snaps.first().map(|s| s.id.clone()),
        snapshots: snaps.into_iter().rev().collect(),
    })
}

#[tauri::command(async)]
pub fn backups_save_settings(app: AppHandle, b: State<Backups>, backups: BackupSettings) -> CmdResult<BackupStatus> {
    let mut s = settings::load(&app);
    s.backups = backups;
    settings::save(&app, &s)?;
    if s.backups.enabled {
        maintain_in_background(&app, &b, s.backups.clone());
    }
    backups_status(app, b)
}

#[tauri::command(async)]
pub fn backup_now(app: AppHandle, b: State<Backups>, state: State<Shared>) -> CmdResult<Snapshot> {
    take(&app, &b, &state, "manual", "Backed up from Settings", true)
}

#[tauri::command(async)]
pub fn backup_restore(app: AppHandle, b: State<Backups>, state: State<Shared>, id: String) -> CmdResult<()> {
    let s = settings::load(&app);
    let src = sources(&s);
    let snap = with_store(&app, &b, |st| st.get(&id))?;
    let targets: Vec<(&str, &Path)> = src
        .iter()
        .filter(|(n, _)| snap.files.iter().any(|f| f.name == *n))
        .map(|(n, p)| (*n, p.as_path()))
        .collect();
    if targets.is_empty() {
        return Err("select the data files in Settings first".into());
    }
    // keep the current state so the restore itself can be undone
    if src.iter().all(|(_, p)| p.exists()) {
        take(&app, &b, &state, "pre-restore", &format!("Automatic, before restoring {}", snap.created), false)?;
    }
    // close the files (Windows cannot replace a mapped file), restore, reopen
    let mut st = state.write().map_err(err)?;
    open_from_settings(&mut st, &Settings::default());
    let r = with_store(&app, &b, |store| store.restore(&id, &targets));
    open_from_settings(&mut st, &s);
    drop(st);
    maintain_in_background(&app, &b, s.backups.clone());
    r
}

#[tauri::command(async)]
pub fn backup_delete(app: AppHandle, b: State<Backups>, id: String) -> CmdResult<BackupStatus> {
    with_store(&app, &b, |st| {
        st.delete(&id)?;
        st.ensure_full_copy()
    })?;
    backups_status(app, b)
}

#[tauri::command(async)]
pub fn backup_verify(app: AppHandle, b: State<Backups>) -> CmdResult<VerifyReport> {
    with_store(&app, &b, |st| st.verify())
}

#[tauri::command(async)]
pub fn backup_open_folder(app: AppHandle) -> CmdResult<()> {
    let d = backup_dir(&app)?;
    app.opener().open_path(d.to_string_lossy(), None::<&str>).map_err(err)
}
