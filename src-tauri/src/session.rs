//! The disc-labelling session (docs/workflow.md): title commands, barcode choice, labels, and
//! the inventory.data changes, which are **held in `session.json`** and written in one pass at
//! Finish (docs/backups.md):
//!
//! * new barcodes and reused barcodes are pending edits; the app treats them as already present
//!   (next free barcode, "in use" checks, barcode options);
//! * Finish writes a new inventory.data with all edits (`plc_archive::rewrite`), checks it,
//!   renames it over the old file, then takes the "after" backup snapshot;
//! * the session file survives a crash, so pending edits are offered again on the next launch.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
};

use plc_archive::{Archive, Inventory, StatusCode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::{
    backups_cmd::{ensure_session_backup, take, Backups},
    catalog::{self, Lookups, PlanResult, TitleSpec},
    data::{fingerprint, Fingerprint, Shared},
    labels_cmd::{load_sheet, save_sheet},
    profile_write::{apply_plan, check_writable},
    settings,
};

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ------------------------------------------------------------------ session file

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Previous {
    pub title_id: u32,
    pub status: String,
    pub rentals: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvEdit {
    pub barcode: String,
    pub title_id: u32,
    pub title: String,
    /// "new" (not in inventory.data) or "reuse" (existing record rewritten: title, Known, 0)
    pub kind: String,
    pub previous: Option<Previous>,
    /// Sheet position of the label this edit belongs to.
    pub position: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub time: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub started: String,
    pub profile_path: String,
    pub inventory_path: String,
    /// inventory.data as it was when the first edit was queued; Finish refuses if it changed.
    pub inventory_fp: Option<Fingerprint>,
    pub edits: Vec<InvEdit>,
    pub log: Vec<LogEntry>,
}

#[derive(Default)]
pub struct Sessions(Mutex<Option<Session>>);

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn data_dir(app: &AppHandle) -> Res<PathBuf> {
    let d = app.path().app_data_dir().map_err(err)?;
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
}

fn session_file(app: &AppHandle) -> Res<PathBuf> {
    Ok(data_dir(app)?.join("session.json"))
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Res<()> {
    use std::io::Write;
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp).map_err(err)?;
    f.write_all(bytes).map_err(err)?;
    f.sync_all().map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

/// Runs `f` on the current session (loaded from disk, created if missing) and saves it.
fn with_session<T>(app: &AppHandle, sessions: &Sessions, f: impl FnOnce(&mut Session) -> Res<T>) -> Res<T> {
    let mut g = sessions.0.lock().map_err(err)?;
    if g.is_none() {
        let file = session_file(app)?;
        *g = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    }
    if g.is_none() {
        let s = settings::load(app);
        *g = Some(Session {
            id: chrono::Local::now().format("%Y%m%d-%H%M%S").to_string(),
            started: now(),
            profile_path: s.profile_path,
            inventory_path: s.inventory_path,
            inventory_fp: None,
            edits: Vec::new(),
            log: Vec::new(),
        });
    }
    let s = g.as_mut().unwrap();
    let out = f(s)?;
    write_atomic(&session_file(app)?, &serde_json::to_vec_pretty(s).map_err(err)?)?;
    Ok(out)
}

fn peek_session(app: &AppHandle, sessions: &Sessions) -> Res<Option<Session>> {
    let mut g = sessions.0.lock().map_err(err)?;
    if g.is_none() {
        *g = std::fs::read(session_file(app)?).ok().and_then(|b| serde_json::from_slice(&b).ok());
    }
    Ok(g.clone())
}

/// After the app itself rewrites inventory.data outside Finish (e.g. Maintenance > Sort), move
/// an open session's fingerprint along so Finish does not mistake it for an outside change.
pub(crate) fn refresh_inventory_fingerprint(app: &AppHandle, sessions: &Sessions, path: &str) -> Res<()> {
    if peek_session(app, sessions)?.is_some_and(|s| s.inventory_fp.is_some()) {
        with_session(app, sessions, |s| {
            s.inventory_fp = fingerprint(path);
            Ok(())
        })?;
    }
    Ok(())
}

pub(crate) fn log(app: &AppHandle, sessions: &Sessions, text: &str) -> Res<()> {
    with_session(app, sessions, |s| {
        s.log.push(LogEntry { time: now(), text: text.to_string() });
        Ok(())
    })
}

// ------------------------------------------------------------------ title commands

#[tauri::command(async)]
pub fn catalog_lookups(state: State<Shared>) -> Res<Lookups> {
    let st = state.read().map_err(err)?;
    Ok(catalog::lookups(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMember {
    product_id: i64,
    long_name: String,
    product_type_id: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleGroup {
    group_id: Option<i64>,
    group_name: String,
    members: Vec<GroupMember>,
}

/// The title's rollup group and its formats (what "add format to group" works from).
#[tauri::command(async)]
pub fn title_group(state: State<Shared>, product_id: i64) -> Res<TitleGroup> {
    let st = state.read().map_err(err)?;
    let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
    let member = |id: i64| -> Res<Option<GroupMember>> {
        Ok(catalog::record(db, "ProductCatalog", &id.to_string())?.map(|r| GroupMember {
            product_id: id,
            long_name: r.get("long_name").map(rbrecord::Value::display).unwrap_or_default(),
            product_type_id: r.get("product_type_id").and_then(rbrecord::Value::as_i64).unwrap_or(0),
        }))
    };
    match catalog::rollup_group(db, product_id) {
        Some((gid, g)) => {
            let ids: Vec<i64> = g.get("product_id_list").and_then(rbrecord::Value::as_table).map(|t| t.list().filter_map(rbrecord::Value::as_i64).collect()).unwrap_or_default();
            let mut members = Vec::new();
            for id in ids {
                members.extend(member(id)?);
            }
            Ok(TitleGroup { group_id: Some(gid), group_name: g.get("product_group_name").map(rbrecord::Value::display).unwrap_or_default(), members })
        }
        None => Ok(TitleGroup { group_id: None, group_name: String::new(), members: member(product_id)?.into_iter().collect() }),
    }
}

#[tauri::command(async)]
pub fn create_title(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    spec: TitleSpec,
    poster_path: Option<String>,
) -> Res<PlanResult> {
    let poster = match poster_path.filter(|p| !p.trim().is_empty()) {
        Some(p) => Some(catalog::poster_from_bytes(&std::fs::read(&p).map_err(|e| format!("poster: {e}"))?)?),
        None => None,
    };
    let plan = {
        let st = state.read().map_err(err)?;
        catalog::plan_new_title(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, &spec, poster.as_ref(), &st.inventory_title_ids())?
    };
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    Ok(plan.result)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovePreview {
    #[serde(flatten)]
    removal: catalog::Removal,
    /// inventory.data records for the removed ids (they stay, and stop renting)
    barcodes: u64,
    /// barcodes queued in Add discs for the removed ids (removal is refused while there are any)
    pending: usize,
}

fn remove_check(app: &AppHandle, state: &Shared, sessions: &Sessions, product_id: i64, whole_group: bool) -> Res<(catalog::Plan, RemovePreview)> {
    let st = state.read().map_err(err)?;
    let (plan, removal) = catalog::plan_remove(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, product_id, whole_group)?;
    let ids: HashSet<u32> = removal.titles.iter().filter_map(|(id, _)| u32::try_from(*id).ok()).collect();
    let barcodes = st.inventory().map(|a| a.find_by_titles(&ids, 0).1).unwrap_or(0);
    let pending = pending(app, sessions)?.values().filter(|e| ids.contains(&e.title_id)).count();
    Ok((plan, RemovePreview { removal, barcodes, pending }))
}

/// What removing a format (or the whole title group) would take out of profile.data (#17).
#[tauri::command(async)]
pub fn remove_preview(app: AppHandle, state: State<Shared>, sessions: State<Sessions>, product_id: i64, whole_group: bool) -> Res<RemovePreview> {
    Ok(remove_check(&app, &state, &sessions, product_id, whole_group)?.1)
}

/// Remove a format, or the whole title group, from profile.data (session backup, journaled).
#[tauri::command(async)]
pub fn remove_title(app: AppHandle, backups: State<Backups>, state: State<Shared>, sessions: State<Sessions>, product_id: i64, whole_group: bool) -> Res<PlanResult> {
    let (plan, p) = remove_check(&app, &state, &sessions, product_id, whole_group)?;
    if p.pending > 0 {
        return Err(format!("{} barcode(s) queued in Add discs are for this title; remove those labels (or Finish) first", p.pending));
    }
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    Ok(plan.result)
}

/// Existing titles with the same name and year as the one about to be created (#7).
#[tauri::command(async)]
pub fn title_duplicates(state: State<Shared>, product_type_id: i64, title: String, release_date: String) -> Res<Vec<catalog::Duplicate>> {
    let st = state.read().map_err(err)?;
    catalog::find_duplicates(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, product_type_id, &title, &release_date)
}

#[tauri::command(async)]
pub fn add_format(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    member_id: i64,
    product_type_id: i64,
) -> Res<PlanResult> {
    let plan = {
        let st = state.read().map_err(err)?;
        catalog::plan_add_format(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, member_id, product_type_id, &st.inventory_title_ids())?
    };
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    Ok(plan.result)
}

#[tauri::command(async)]
pub fn title_edit_get(state: State<Shared>, product_id: i64) -> Res<catalog::TitleEdit> {
    let st = state.read().map_err(err)?;
    catalog::edit_data(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, product_id)
}

#[tauri::command(async)]
pub fn title_update(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    edit: catalog::TitleEdit,
    poster_path: Option<String>,
    all_formats: bool,
) -> Res<catalog::TitleEdit> {
    let poster = match poster_path.filter(|p| !p.trim().is_empty()) {
        Some(p) => Some(catalog::poster_from_bytes(&std::fs::read(&p).map_err(|e| format!("poster: {e}"))?)?),
        None => None,
    };
    let plan = {
        let st = state.read().map_err(err)?;
        catalog::plan_edit_title(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, &edit, poster.as_ref(), all_formats)?
    };
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    title_edit_get(state, edit.product_id)
}

#[tauri::command(async)]
pub fn title_carousel(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    product_id: i64,
    add: bool,
) -> Res<catalog::TitleEdit> {
    let today = chrono::Local::now().format("%Y%m%d%H%M%S").to_string(); // time of day orders same-day moves
    let plan = {
        let st = state.read().map_err(err)?;
        catalog::plan_carousel(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, product_id, add, &today)?
    };
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    title_edit_get(state, product_id)
}

#[tauri::command(async)]
pub fn title_groups(state: State<Shared>) -> Res<Vec<catalog::GroupRow>> {
    let st = state.read().map_err(err)?;
    Ok(catalog::group_rows(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?))
}

#[tauri::command(async)]
pub fn carousel_view(state: State<Shared>) -> Res<catalog::CarouselView> {
    let st = state.read().map_err(err)?;
    Ok(catalog::carousel_view(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?))
}

#[tauri::command(async)]
pub fn carousel_front(app: AppHandle, backups: State<Backups>, state: State<Shared>, sessions: State<Sessions>, product_id: i64) -> Res<()> {
    let today = chrono::Local::now().format("%Y%m%d%H%M%S").to_string(); // time of day orders same-day moves
    let plan = {
        let st = state.read().map_err(err)?;
        catalog::plan_carousel_front(st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?, product_id, &today)?
    };
    apply_plan(&app, &backups, &state, &sessions, &plan)
}

/// Poster preview (262x370 JPEG as a data URL) for a file the user picked.
#[tauri::command(async)]
pub fn poster_preview(path: String) -> Res<String> {
    use base64::Engine;
    let p = catalog::poster_from_bytes(&std::fs::read(&path).map_err(err)?)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&p.jpeg)))
}

// ------------------------------------------------------------------ barcodes

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeOption {
    barcode: String,
    status: String,
    rentals: u32,
    /// Known, not on the sheet, not used in this session
    suitable: bool,
    note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeOptions {
    options: Vec<BarcodeOption>,
    next_free: Option<String>,
}

fn sheet_barcodes(app: &AppHandle) -> HashSet<String> {
    load_sheet(app).into_iter().map(|l| l.barcode).collect()
}

pub(crate) fn pending(app: &AppHandle, sessions: &Sessions) -> Res<HashMap<String, InvEdit>> {
    Ok(peek_session(app, sessions)?.map(|s| s.edits.into_iter().map(|e| (e.barcode.clone(), e)).collect()).unwrap_or_default())
}

/// Next barcode >= start that is free in inventory.data, not pending and not on the sheet.
pub(crate) fn next_free(inv: &Archive, start: &str, taken: &HashSet<String>) -> Res<String> {
    let mut b = inv.next_free_barcode(start.trim()).map_err(err)?;
    while taken.contains(&b) {
        let width = b.len();
        let n = b.parse::<u64>().map_err(err)? + 1;
        b = inv.next_free_barcode(&format!("{n:0width$}")).map_err(err)?;
    }
    Ok(b)
}

/// The title's existing barcodes (suitable ones first, lowest rental count first) and the next
/// free new barcode. Pending session edits count as already written.
#[tauri::command(async)]
pub fn barcode_options(app: AppHandle, state: State<Shared>, sessions: State<Sessions>, product_id: u32) -> Res<BarcodeOptions> {
    let st = state.read().map_err(err)?;
    let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    let edits = pending(&app, &sessions)?;
    let on_sheet = sheet_barcodes(&app);
    let mut options: Vec<BarcodeOption> = inv
        .find_by_title(product_id)
        .into_iter()
        .filter(|(_, r)| edits.get(&r.barcode).is_none_or(|e| e.title_id == product_id))
        .map(|(_, r)| {
            let used = edits.contains_key(&r.barcode) || on_sheet.contains(&r.barcode);
            let suitable = r.code == StatusCode::Known && !used;
            let note = if edits.contains_key(&r.barcode) {
                "given to a disc, waiting to be saved".to_string()
            } else if on_sheet.contains(&r.barcode) {
                "on the sheet".to_string()
            } else {
                String::new()
            };
            BarcodeOption { barcode: r.barcode, status: r.code.name().to_string(), rentals: r.total_rental_count, suitable, note }
        })
        .collect();
    // barcodes reassigned to this title earlier in the session
    for e in edits.values().filter(|e| e.title_id == product_id) {
        if !options.iter().any(|o| o.barcode == e.barcode) {
            options.push(BarcodeOption { barcode: e.barcode.clone(), status: "Known".into(), rentals: 0, suitable: false, note: "given to a disc, waiting to be saved".into() });
        }
    }
    options.sort_by(|a, b| b.suitable.cmp(&a.suitable).then(a.rentals.cmp(&b.rentals)).then(a.barcode.cmp(&b.barcode)));
    let start = settings::load(&app).labels.barcode_start;
    let taken: HashSet<String> = edits.keys().cloned().chain(on_sheet).collect();
    // an unsorted file can hide used barcodes from the search (#13)
    let next_free = if st.unsorted_error().is_some() { None } else { next_free(inv, if start.trim().is_empty() { "200000000" } else { &start }, &taken).ok() };
    Ok(BarcodeOptions { options, next_free })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeCheck {
    /// "new" | "same" (this title) | "other" (another title: reuse reassigns it) | "invalid"
    state: String,
    message: String,
}

#[tauri::command(async)]
pub fn barcode_check(app: AppHandle, state: State<Shared>, sessions: State<Sessions>, barcode: String, product_id: u32) -> Res<BarcodeCheck> {
    let b = barcode.trim();
    if labels::validate_barcode(b).is_err() {
        return Ok(BarcodeCheck { state: "invalid".into(), message: "1-10 digits".into() });
    }
    if sheet_barcodes(&app).contains(b) {
        return Ok(BarcodeCheck { state: "invalid".into(), message: "already on the sheet".into() });
    }
    if let Some(e) = pending(&app, &sessions)?.get(b) {
        return Ok(BarcodeCheck { state: "invalid".into(), message: format!("already given to {} (waiting to be saved)", e.title) });
    }
    let st = state.read().map_err(err)?;
    let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    if st.unsorted_error().is_some() {
        return Ok(BarcodeCheck { state: "invalid".into(), message: "can't check: inventory.data is out of order (Tools > Maintenance > Sort inventory.data)".into() });
    }
    Ok(match inv.find(b) {
        None => BarcodeCheck { state: "new".into(), message: "new barcode".into() },
        Some((_, r)) if r.title_id == product_id => {
            BarcodeCheck { state: "same".into(), message: format!("this title's barcode ({}, {} rentals)", r.code.name(), r.total_rental_count) }
        }
        Some((_, r)) => {
            let owner = match st.db.as_ref().and_then(|db| catalog::title_label(db, r.title_id.into())) {
                Some(label) => format!("{} {label}", r.title_id),
                // #7/#14: barcodes can outlive their title (removed by the legacy app or by hand)
                None => format!("title {}, which has no catalog entry (left over from a removed title)", r.title_id),
            };
            BarcodeCheck {
                state: "other".into(),
                message: format!("belongs to {owner} ({}, {} rentals); adding it reassigns the barcode", r.code.name(), r.total_rental_count),
            }
        }
    })
}

// ------------------------------------------------------------------ discs

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    active: bool,
    started: String,
    new_barcodes: usize,
    reused_barcodes: usize,
    edits: Vec<InvEdit>,
    log: Vec<LogEntry>,
    /// The session was left unfinished by an earlier run of the app.
    from_earlier_run: bool,
    /// The selected files differ from the ones the session was started with.
    files_changed: bool,
}

fn view(app: &AppHandle, s: Option<Session>, earlier: bool) -> SessionView {
    let set = settings::load(app);
    match s {
        Some(s) => SessionView {
            active: true,
            new_barcodes: s.edits.iter().filter(|e| e.kind == "new").count(),
            reused_barcodes: s.edits.iter().filter(|e| e.kind == "reuse").count(),
            files_changed: s.profile_path != set.profile_path || s.inventory_path != set.inventory_path,
            started: s.started,
            edits: s.edits,
            log: s.log,
            from_earlier_run: earlier,
        },
        None => SessionView {
            active: false,
            started: String::new(),
            new_barcodes: 0,
            reused_barcodes: 0,
            edits: Vec::new(),
            log: Vec::new(),
            from_earlier_run: false,
            files_changed: false,
        },
    }
}

/// Set once per app run: whether a session file existed when the app started.
#[derive(Default)]
pub struct StartupSession(pub Mutex<Option<bool>>);

#[tauri::command(async)]
pub fn session_get(app: AppHandle, sessions: State<Sessions>, startup: State<StartupSession>) -> Res<SessionView> {
    let s = peek_session(&app, &sessions)?;
    let earlier = {
        let mut g = startup.0.lock().map_err(err)?;
        *g.get_or_insert(s.as_ref().is_some_and(|s| !s.edits.is_empty() || !s.log.is_empty()))
    };
    Ok(view(&app, s, earlier))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscResult {
    sheet: Vec<labels::Label>,
    session: SessionView,
    message: String,
}

/// Put a disc's label on the sheet and queue its inventory.data change (if any).
#[tauri::command(async)]
pub fn disc_add(
    app: AppHandle,
    state: State<Shared>,
    sessions: State<Sessions>,
    product_id: u32,
    barcode: String,
    position: u32,
    format_id: u32,
) -> Res<DiscResult> {
    let b = barcode.trim().to_string();
    labels::validate_barcode(&b).map_err(err)?;
    let s = settings::load(&app);
    check_writable(&s.inventory_path, "inventory.data")?;
    s.labels.layout.origin(position).map_err(err)?;
    if !s.labels.formats.iter().any(|f| f.id == format_id) {
        return Err(format!("unknown label format {format_id}"));
    }
    let mut sheet = load_sheet(&app);
    if sheet.iter().any(|l| l.position == position) {
        return Err(format!("position {position} is already used"));
    }
    if sheet.iter().any(|l| l.barcode == b) {
        return Err(format!("{b} is already on the sheet"));
    }
    let (title, edit) = {
        let st = state.read().map_err(err)?;
        let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
        if let Some(e) = st.unsorted_error() {
            return Err(e);
        }
        let title = st.title_names.get(&product_id).cloned().ok_or_else(|| format!("title {product_id} is not in profile.data"))?;
        let existing = inv.find(&b).map(|(_, r)| r);
        let edit = match existing {
            Some(r) if r.title_id == product_id && r.code == StatusCode::Known && r.total_rental_count == 0 => None,
            Some(r) => Some(InvEdit {
                barcode: b.clone(),
                title_id: product_id,
                title: title.clone(),
                kind: "reuse".into(),
                previous: Some(Previous { title_id: r.title_id, status: r.code.name().into(), rentals: r.total_rental_count }),
                position,
            }),
            None => Some(InvEdit { barcode: b.clone(), title_id: product_id, title: title.clone(), kind: "new".into(), previous: None, position }),
        };
        (title, edit)
    };
    let inv_path = s.inventory_path.clone();
    let current_fp = fingerprint(&inv_path);
    let message = with_session(&app, &sessions, |sess| {
        if sess.edits.iter().any(|e| e.barcode == b) {
            return Err(format!("{b} is already given to another disc (waiting to be saved)"));
        }
        if sess.inventory_path != inv_path {
            return Err("the barcodes waiting to be saved were given with a different inventory.data; click Finish or discard them (Add discs) first".into());
        }
        let msg = match &edit {
            Some(e) if e.kind == "new" => format!("{b} (new) -> {title}"),
            Some(e) => {
                let p = e.previous.as_ref().unwrap();
                format!("{b} reused ({} {}, {} rentals) -> {title}", p.title_id, p.status, p.rentals)
            }
            None => format!("{b} -> {title} (already correct in inventory.data)"),
        };
        if let Some(e) = edit {
            if sess.inventory_fp.is_none() {
                sess.inventory_fp = current_fp;
            }
            sess.edits.push(e);
        }
        sess.log.push(LogEntry { time: now(), text: format!("label #{position}: {msg}") });
        Ok(msg)
    })?;
    sheet.push(labels::Label { position, barcode: b, format_id, title });
    sheet.sort_by_key(|l| l.position);
    save_sheet(&app, &sheet)?;
    Ok(DiscResult { sheet, session: view(&app, peek_session(&app, &sessions)?, false), message })
}

/// Remove a label; its queued inventory.data change (if any) is dropped with it.
#[tauri::command(async)]
pub fn disc_remove(app: AppHandle, sessions: State<Sessions>, position: u32) -> Res<DiscResult> {
    let mut sheet = load_sheet(&app);
    let removed = sheet.iter().find(|l| l.position == position).cloned();
    sheet.retain(|l| l.position != position);
    save_sheet(&app, &sheet)?;
    let mut message = String::new();
    if let Some(l) = removed {
        if peek_session(&app, &sessions)?.is_some() {
            with_session(&app, &sessions, |s| {
                let before = s.edits.len();
                s.edits.retain(|e| !(e.position == position && e.barcode == l.barcode));
                if s.edits.len() != before {
                    s.log.push(LogEntry { time: now(), text: format!("label #{position} removed; barcode {} will not be saved", l.barcode) });
                }
                Ok(())
            })?;
        }
        message = format!("Removed {} from position {position}.", l.barcode);
    }
    Ok(DiscResult { sheet, session: view(&app, peek_session(&app, &sessions)?, false), message })
}

// ------------------------------------------------------------------ finish / discard

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishReport {
    new_barcodes: usize,
    reused_barcodes: usize,
    inventory_records: u64,
    log: Vec<LogEntry>,
    backup: Option<String>,
    warnings: Vec<String>,
}

fn archive_session(app: &AppHandle, s: &Session) -> Res<()> {
    let dir = data_dir(app)?.join("sessions");
    std::fs::create_dir_all(&dir).map_err(err)?;
    write_atomic(&dir.join(format!("{}.json", s.id)), &serde_json::to_vec_pretty(s).map_err(err)?)?;
    let _ = std::fs::remove_file(session_file(app)?);
    Ok(())
}

/// Replaces inventory.data atomically: `build(src, tmp)` writes the new file and returns how many
/// records it added; the new file must have that many more records, be in sort order and pass
/// `verify`; then it is renamed over the old one. On any failure the old file is untouched.
/// Returns the new record count.
pub(crate) fn replace_inventory(
    state: &Shared,
    path: &str,
    build: impl FnOnce(&str, &str) -> Res<u64>,
    verify: impl FnOnce(&Archive) -> Res<()>,
) -> Res<u64> {
    let mut st = state.write().map_err(err)?;
    let before = st.inv.as_ref().map(|a| a.len()).ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    st.inv = None; // release the memory map before replacing the file
    let tmp = format!("{path}.rbtm-new");
    let result = (|| -> Res<u64> {
        let added = build(path, &tmp)?;
        let a = Archive::open(&tmp).map_err(err)?;
        if a.len() != before + added {
            return Err(format!("record count {} != {} + {}", a.len(), before, added));
        }
        if let Err(i) = a.verify_sorted() {
            // Say whether the change did this or the file was already out of order
            let (n, sample) = Archive::open(path).map_err(err)?.count_out_of_order();
            if n > 0 {
                return Err(format!(
                    "inventory.data was already out of order before this change ({n} record(s) out of place, e.g. barcode {}). \
                     Run Tools > Maintenance > Sort inventory.data, then try again; pending changes are kept.",
                    sample.first().map(String::as_str).unwrap_or("?")
                ));
            }
            return Err(format!("new file is out of order at record {i}"));
        }
        verify(&a)?;
        Ok(a.len())
    })();
    let fail = |st: &mut crate::data::AppState, e: String| {
        let _ = std::fs::remove_file(&tmp);
        st.inv = Archive::open(path).ok();
        Err(format!("inventory.data was not changed: {e}"))
    };
    let n = match result {
        Ok(n) => n,
        Err(e) => return fail(&mut st, e),
    };
    if let Err(e) = std::fs::rename(&tmp, path) {
        return fail(&mut st, e.to_string());
    }
    st.inv = Some(Archive::open(path).map_err(err)?);
    st.inv_fp = fingerprint(path);
    st.inv_unsorted = (0, Vec::new()); // the new file passed verify_sorted above
    Ok(n)
}

/// A pending edit that no longer matches inventory.data as it is now (#12).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub barcode: String,
    pub position: u32,
    /// The title the label is for.
    pub title: String,
    /// What the session recorded when the label was added.
    pub expected: String,
    /// What inventory.data has now.
    pub found: String,
}

fn describe(r: Option<&Inventory>, names: &HashMap<u32, String>) -> String {
    match r {
        None => "not in inventory.data".into(),
        Some(r) => {
            let name = names.get(&r.title_id).map(|n| format!(" {n}")).unwrap_or_default();
            format!("title {}{name} ({}, {} rentals)", r.title_id, r.code.name(), r.total_rental_count)
        }
    }
}

/// Pending edits whose barcode changed in inventory.data since they were queued: a "new" barcode
/// that now exists, or a "reuse" whose record no longer matches `previous`. A record that already
/// holds exactly what the edit would write is not a conflict. `inv` must be sorted.
pub(crate) fn pending_conflicts(inv: &Archive, edits: &[InvEdit], names: &HashMap<u32, String>) -> Vec<Conflict> {
    edits
        .iter()
        .filter_map(|e| {
            let now = inv.find(&e.barcode).map(|(_, r)| r);
            if now.as_ref().is_some_and(|r| r.title_id == e.title_id && r.code == StatusCode::Known && r.total_rental_count == 0) {
                return None;
            }
            let (ok, expected) = match (&e.previous, &now) {
                (None, None) => (true, String::new()),
                (None, Some(_)) => (false, "a new barcode (not in inventory.data)".to_string()),
                (Some(p), Some(r)) => (
                    r.title_id == p.title_id && r.code.name() == p.status && r.total_rental_count == p.rentals,
                    format!("title {} ({}, {} rentals)", p.title_id, p.status, p.rentals),
                ),
                (Some(p), None) => (false, format!("title {} ({}, {} rentals)", p.title_id, p.status, p.rentals)),
            };
            (!ok).then(|| Conflict { barcode: e.barcode.clone(), position: e.position, title: e.title.clone(), expected, found: describe(now.as_ref(), names) })
        })
        .collect()
}

/// Refuses when inventory.data is out of order (lookups are unreliable), else returns the conflicts.
fn check_pending(state: &Shared, sess: &Session) -> Res<Vec<Conflict>> {
    let st = state.read().map_err(err)?;
    let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    let (n, sample) = inv.count_out_of_order();
    if n > 0 {
        return Err(format!(
            "inventory.data is out of order ({n} record(s) out of place, e.g. barcode {}), so pending barcodes cannot be checked. \
             Run Tools > Maintenance > Sort inventory.data first; pending changes are kept.",
            sample.first().map(String::as_str).unwrap_or("?")
        ));
    }
    Ok(pending_conflicts(inv, &sess.edits, &st.title_names))
}

/// Pending edits that no longer match inventory.data (empty = Finish can write).
#[tauri::command(async)]
pub fn session_conflicts(app: AppHandle, state: State<Shared>, sessions: State<Sessions>) -> Res<Vec<Conflict>> {
    match peek_session(&app, &sessions)? {
        Some(s) => check_pending(&state, &s),
        None => Ok(Vec::new()),
    }
}

/// Accept inventory.data as it is now for one conflicting barcode: the edit is re-based on the
/// current record (it becomes a reuse of that record, or a new barcode if it is gone), so Finish
/// writes the label's title over whatever is there. Logged.
#[tauri::command(async)]
pub fn session_accept_conflict(app: AppHandle, state: State<Shared>, sessions: State<Sessions>, barcode: String) -> Res<SessionView> {
    let b = barcode.trim().to_string();
    let (current, found) = {
        let st = state.read().map_err(err)?;
        let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
        if inv.count_out_of_order().0 > 0 {
            return Err("inventory.data is out of order; sort it first (Tools > Maintenance > Sort inventory.data)".into());
        }
        let current = inv.find(&b).map(|(_, r)| r);
        let found = describe(current.as_ref(), &st.title_names);
        (current, found)
    };
    with_session(&app, &sessions, |s| {
        let e = s.edits.iter_mut().find(|e| e.barcode == b).ok_or_else(|| format!("{b} is not pending in this session"))?;
        match &current {
            Some(r) => {
                e.kind = "reuse".into();
                e.previous = Some(Previous { title_id: r.title_id, status: r.code.name().into(), rentals: r.total_rental_count });
            }
            None => {
                e.kind = "new".into();
                e.previous = None;
            }
        }
        let text = format!("label #{}: {b} accepted as it is in inventory.data now ({found}); Finish writes it to {}", e.position, e.title);
        s.log.push(LogEntry { time: now(), text });
        Ok(())
    })?;
    Ok(view(&app, peek_session(&app, &sessions)?, false))
}

pub(crate) fn pending_barcodes(app: &AppHandle, sessions: &Sessions) -> Res<usize> {
    Ok(peek_session(app, sessions)?.map(|s| s.edits.len()).unwrap_or(0))
}

/// Write all pending inventory.data changes in one pass and close the session.
#[tauri::command(async)]
pub fn session_finish(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
) -> Res<FinishReport> {
    let Some(sess) = peek_session(&app, &sessions)? else { return Err("there are no barcodes waiting to be saved".into()) };
    let set = settings::load(&app);
    if sess.inventory_path != set.inventory_path || sess.profile_path != set.profile_path {
        return Err("the data files open now are not the ones these barcodes were given with; select those files again in Settings, or discard the waiting barcodes".into());
    }
    let mut warnings = Vec::new();
    let path = set.inventory_path.clone();
    let records;
    if !sess.edits.is_empty() {
        check_writable(&path, "inventory.data")?;
        if sess.inventory_fp.is_some() && sess.inventory_fp != fingerprint(&path) {
            return Err("inventory.data was changed by another program (or replaced) after you started giving discs barcodes; nothing was saved. Discard the waiting barcodes, or restore a backup (Settings > Backups).".into());
        }
        // Every pending barcode must still be what it was when its label was added (#12)
        let conflicts = check_pending(&state, &sess)?;
        if !conflicts.is_empty() {
            return Err(format!(
                "{} pending barcode(s) no longer match inventory.data; nothing was written. Remove those labels or accept the file as it is now, then Finish again.",
                conflicts.len()
            ));
        }
        ensure_session_backup(&app, &backups, &state)?;
        let upserts: Vec<Inventory> = sess
            .edits
            .iter()
            .map(|e| Inventory { barcode: e.barcode.clone(), title_id: e.title_id, code: StatusCode::Known, total_rental_count: 0 })
            .collect();
        let r = replace_inventory(&state, &path, |src, tmp| plc_archive::rewrite(src, tmp, &upserts).map(|r| r.inserted).map_err(err), |a| {
            for u in &upserts {
                if a.find(&u.barcode).map(|(_, x)| x) != Some(u.clone()) {
                    return Err(format!("{} does not read back from the new file", u.barcode));
                }
            }
            Ok(())
        })?;
        records = r;
    } else {
        records = state.read().map_err(err)?.inventory().map(|a| a.len()).unwrap_or(0);
    }
    // whole-file check of profile.data (every node page re-encodes identically)
    {
        let st = state.read().map_err(err)?;
        if let Some(db) = st.db.as_ref() {
            match db.verify_reencode() {
                Ok(rep) if !rep.1.is_empty() => warnings.push(format!("profile.data check: {} pages differ on re-encode", rep.1.len())),
                Err(e) => warnings.push(format!("profile.data check failed: {e}")),
                _ => {}
            }
        }
    }
    let new_n = sess.edits.iter().filter(|e| e.kind == "new").count();
    let reuse_n = sess.edits.len() - new_n;
    let note = format!("Finish: {new_n} new and {reuse_n} reused barcodes, {} log entries", sess.log.len());
    let backup = if set.backups.enabled {
        match take(&app, &backups, &state, "after", &note, true) {
            Ok(s) => Some(s.created),
            Err(e) => {
                warnings.push(format!("the after-finish backup failed: {e}"));
                None
            }
        }
    } else {
        None
    };
    let mut done = sess.clone();
    done.log.push(LogEntry { time: now(), text: note });
    archive_session(&app, &done)?;
    *sessions.0.lock().map_err(err)? = None;
    Ok(FinishReport { new_barcodes: new_n, reused_barcodes: reuse_n, inventory_records: records, log: done.log, backup, warnings })
}

/// Drop the pending inventory.data changes (e.g. an unfinished session from an earlier run).
/// profile.data changes already made stay; labels on the sheet are kept.
#[tauri::command(async)]
pub fn session_discard(app: AppHandle, sessions: State<Sessions>) -> Res<SessionView> {
    if let Some(mut s) = peek_session(&app, &sessions)? {
        s.log.push(LogEntry { time: now(), text: format!("discarded {} pending barcode changes", s.edits.len()) });
        s.edits.clear();
        archive_session(&app, &s)?;
    }
    *sessions.0.lock().map_err(err)? = None;
    Ok(view(&app, None, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn inv(b: &str, t: u32, code: StatusCode, rentals: u32) -> Inventory {
        Inventory { barcode: b.into(), title_id: t, code, total_rental_count: rentals }
    }

    fn edit(b: &str, t: u32, previous: Option<Previous>) -> InvEdit {
        let kind = if previous.is_some() { "reuse" } else { "new" };
        InvEdit { barcode: b.into(), title_id: t, title: format!("T{t}"), kind: kind.into(), previous, position: 1 }
    }

    fn prev(t: u32, status: &str, rentals: u32) -> Option<Previous> {
        Some(Previous { title_id: t, status: status.into(), rentals })
    }

    /// #12: pending edits are checked against the file as it is now
    #[test]
    fn pending_conflicts_detects_changed_barcodes() {
        let dir = std::env::temp_dir().join(format!("rbtm-conflicts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("inv.data");
        let _ = std::fs::remove_file(&p);
        plc_archive::create(&p, "TEST", "20261127000000").unwrap();
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        for r in [
            inv("200000010", 300047, StatusCode::Known, 4), // exists although queued as new
            inv("200000020", 300050, StatusCode::Known, 0), // queued as new, already exactly the target
            inv("200000030", 300060, StatusCode::Damaged, 2), // reuse, unchanged
            inv("200000040", 300070, StatusCode::Known, 9), // reuse, changed since queued
        ] {
            f.write_all(&r.encode().unwrap()).unwrap();
        }
        drop(f);
        let a = Archive::open(&p).unwrap();
        let names: HashMap<u32, String> = [(300047, "The Enforcer".to_string())].into();
        let edits = [
            edit("200000005", 300043, None),                         // new, still absent: ok
            edit("200000010", 300043, None),                         // new, now exists: conflict
            edit("200000020", 300050, None),                         // already correct: ok
            edit("200000030", 300043, prev(300060, "Damaged", 2)),   // reuse unchanged: ok
            edit("200000040", 300043, prev(300070, "Known", 1)),     // reuse changed: conflict
            edit("200000050", 300043, prev(300080, "Known", 0)),     // reuse, record gone: conflict
        ];
        let c = pending_conflicts(&a, &edits, &names);
        assert_eq!(c.iter().map(|c| c.barcode.as_str()).collect::<Vec<_>>(), ["200000010", "200000040", "200000050"]);
        assert_eq!(c[0].expected, "a new barcode (not in inventory.data)");
        assert_eq!(c[0].found, "title 300047 The Enforcer (Known, 4 rentals)");
        assert_eq!(c[1].found, "title 300070 (Known, 9 rentals)");
        assert_eq!(c[2].found, "not in inventory.data");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #13: an out-of-order inventory.data is detected when it is opened, blocks barcode work,
    /// and a sorted file clears it
    #[test]
    fn unsorted_inventory_detected_on_open() {
        let dir = std::env::temp_dir().join(format!("rbtm-unsorted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("inv.data");
        let write = |order: &[&str]| {
            let _ = std::fs::remove_file(&p);
            plc_archive::create(&p, "TEST", "20261128000000").unwrap();
            let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
            for b in order {
                f.write_all(&inv(b, 300047, StatusCode::Known, 0).encode().unwrap()).unwrap();
            }
        };
        let settings = crate::settings::Settings { inventory_path: p.to_string_lossy().into(), ..Default::default() };
        let mut st = crate::data::AppState::default();
        write(&["200000010", "200000030", "200000020", "200000040"]);
        crate::data::open_from_settings(&mut st, &settings);
        assert_eq!(st.inv_unsorted, (1, vec!["200000020".to_string()]));
        assert!(st.unsorted_error().unwrap().contains("Sort inventory.data"));
        write(&["200000010", "200000020", "200000030", "200000040"]);
        crate::data::open_from_settings(&mut st, &settings);
        assert_eq!(st.inv_unsorted.0, 0);
        assert!(st.unsorted_error().is_none());
        st.inv = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
