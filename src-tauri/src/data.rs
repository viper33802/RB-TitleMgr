//! Data access for the UI: opens profile.data / inventory.data and exposes the read commands.
//! Writes go through `profile_write` (profile.data) and `session` (inventory.data).

use std::{collections::HashMap, sync::RwLock};

use base64::Engine;
use plc_archive::Archive;
use rbrecord::{Table as Rec, Value as RV};
use serde::Serialize;
use tauri::{AppHandle, State};
use vistadb3::{Database, Value};

use crate::settings::{self, Settings};

#[derive(Default)]
pub struct AppState {
    pub(crate) db: Option<Database>,
    pub(crate) inv: Option<Archive>,
    /// ProductCatalog id -> long_name, for labelling inventory rows
    pub(crate) title_names: HashMap<u32, String>,
    pub(crate) errors: Vec<String>,
    /// Records out of barcode order in inventory.data and a few sample barcodes, checked when the
    /// file is opened (#13). Every barcode lookup binary-searches the file, so while this is
    /// non-zero lookups can miss barcodes that are there.
    pub(crate) inv_unsorted: (u64, Vec<String>),
    /// Size + modification time when the app opened (or last wrote) each file; a write refuses
    /// to run if the file changed outside the app in between.
    pub(crate) profile_fp: Option<Fingerprint>,
    pub(crate) inv_fp: Option<Fingerprint>,
}

pub type Shared = RwLock<AppState>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fingerprint {
    pub len: u64,
    pub mtime_ns: u128,
}

pub fn fingerprint(path: &str) -> Option<Fingerprint> {
    let m = std::fs::metadata(path).ok()?;
    let mtime_ns = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(Fingerprint { len: m.len(), mtime_ns })
}

impl AppState {
    pub fn inventory(&self) -> Option<&Archive> {
        self.inv.as_ref()
    }

    /// Why barcodes can't be assigned right now: inventory.data is out of order (#13).
    pub(crate) fn unsorted_error(&self) -> Option<String> {
        let (n, sample) = &self.inv_unsorted;
        (*n > 0).then(|| {
            format!(
                "inventory.data is out of order ({n} record(s) out of place, e.g. barcode {}), so barcode lookups are unreliable. \
                 Run Tools > Maintenance > Sort inventory.data first.",
                sample.first().map(String::as_str).unwrap_or("?")
            )
        })
    }

    /// Title ids that inventory.data has records for (one pass; empty if it is not open).
    /// New titles never get one of these ids, even when profile.data has no entry for it (#14).
    pub(crate) fn inventory_title_ids(&self) -> std::collections::HashSet<i64> {
        self.inv.as_ref().map(|a| a.title_counts().into_keys().map(i64::from).collect()).unwrap_or_default()
    }

    pub(crate) fn load_title_names(&mut self) {
        self.title_names = self
            .db
            .as_ref()
            .map(|db| {
                records(db, "ProductCatalog")
                    .into_iter()
                    .filter_map(|(k, r)| Some((k.parse().ok()?, r.get("long_name").map(RV::display).unwrap_or_default())))
                    .collect()
            })
            .unwrap_or_default();
    }
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ------------------------------------------------------------------ status / settings

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    name: String,
    rows: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    profile_open: bool,
    tables: Vec<TableInfo>,
    inventory_open: bool,
    inventory_records: u64,
    inventory_origin: String,
    inventory_created: String,
    /// Records out of barcode order (0 = sorted), checked when the file was opened (#13).
    inventory_out_of_order: u64,
    inventory_unsorted_sample: Vec<String>,
    errors: Vec<String>,
}

fn status_of(st: &AppState) -> Status {
    let h = st.inv.as_ref().map(|a| a.header());
    Status {
        profile_open: st.db.is_some(),
        tables: st
            .db
            .as_ref()
            .map(|db| db.tables().iter().map(|t| TableInfo { name: t.name.clone(), rows: t.row_count }).collect())
            .unwrap_or_default(),
        inventory_open: st.inv.is_some(),
        inventory_records: st.inv.as_ref().map(|a| a.len()).unwrap_or(0),
        inventory_origin: h.as_ref().map(|h| h.origin_machine.clone()).unwrap_or_default(),
        inventory_created: h.map(|h| h.created_on).unwrap_or_default(),
        inventory_out_of_order: st.inv_unsorted.0,
        inventory_unsorted_sample: st.inv_unsorted.1.clone(),
        errors: st.errors.clone(),
    }
}

pub fn open_from_settings(st: &mut AppState, s: &Settings) {
    st.errors.clear();
    st.db = None;
    st.inv = None;
    st.title_names.clear();
    st.profile_fp = None;
    st.inv_fp = None;
    st.inv_unsorted = (0, Vec::new());
    if !s.profile_path.is_empty() {
        // roll back a change that was interrupted by a crash or power loss
        match vistadb3::recover(&s.profile_path) {
            Ok(true) => st.errors.push("profile.data: a change was interrupted (crash or power loss) and has been undone; the file is as it was before that change".into()),
            Ok(false) => {}
            Err(e) => st.errors.push(format!("profile.data recovery: {e}")),
        }
        match Database::open(&s.profile_path) {
            Ok(db) => {
                st.db = Some(db);
                st.load_title_names();
                st.profile_fp = fingerprint(&s.profile_path);
            }
            Err(e) => st.errors.push(format!("profile.data: {e}")),
        }
    }
    if !s.inventory_path.is_empty() {
        match Archive::open(&s.inventory_path) {
            Ok(a) => {
                st.inv_unsorted = a.count_out_of_order();
                st.inv = Some(a);
                st.inv_fp = fingerprint(&s.inventory_path);
            }
            Err(e) => st.errors.push(format!("inventory.data: {e}")),
        }
    }
}

#[tauri::command(async)]
pub fn get_settings(app: AppHandle) -> Settings {
    settings::load(&app)
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, state: State<Shared>, settings: Settings) -> CmdResult<Status> {
    settings::save(&app, &settings)?;
    let mut st = state.write().map_err(err)?;
    open_from_settings(&mut st, &settings);
    Ok(status_of(&st))
}

/// Saves only the appearance part (no data files are re-opened).
#[tauri::command(async)]
pub fn appearance_save(app: AppHandle, appearance: settings::Appearance) -> CmdResult<()> {
    let mut s = settings::load(&app);
    s.appearance = appearance;
    settings::save(&app, &s)?;
    Ok(())
}

#[tauri::command(async)]
pub fn status(state: State<Shared>) -> CmdResult<Status> {
    let st = state.read().map_err(err)?;
    Ok(status_of(&st))
}

// ------------------------------------------------------------------ generic tables

#[derive(Serialize)]
pub struct TableRows {
    columns: Vec<String>,
    rows: Vec<HashMap<String, String>>,
}

fn value_display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Text(s) => s.clone(),
        Value::Bytes(b) => format!("<{} bytes>", b.len()),
        Value::DateTime(t) => vistadb3::format_datetime_ticks(*t),
    }
}

/// Rows of any table. `Value` record text is flattened to one column per record field.
#[tauri::command(async)]
pub fn table_rows(state: State<Shared>, name: String) -> CmdResult<TableRows> {
    let st = state.read().map_err(err)?;
    let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
    let t = db.table(&name).ok_or_else(|| format!("no table {name}"))?;
    let mut columns: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
    let value_idx = t.columns.iter().position(|c| c.name == "Value" && c.ty == vistadb3::ColumnType::NText);
    let mut rows = Vec::with_capacity(t.row_count as usize);
    for r in db.scan(t) {
        let r = r.map_err(err)?;
        let mut m = HashMap::new();
        for (c, v) in t.columns.iter().zip(&r.values) {
            m.insert(c.name.clone(), value_display(v));
        }
        if let Some(rec) = value_idx.and_then(|i| r.values[i].as_str()).and_then(|s| Rec::parse(s).ok()) {
            for f in rec.fields() {
                if let rbrecord::Key::Name(k) = &f.key {
                    let col = format!("Value.{k}");
                    if !columns.contains(&col) {
                        columns.push(col.clone());
                    }
                    m.insert(col, f.value.display());
                }
            }
        }
        rows.push(m);
    }
    Ok(TableRows { columns, rows })
}

// ------------------------------------------------------------------ titles

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleRow {
    product_id: i64,
    long_name: String,
    sort_name: String,
    product_type_id: i64,
    product_type: String,
    product_family: String,
    rating: String,
    release_date: String,
    studio: String,
    genres: String,
    running_time: String,
    stars: Option<i64>,
    image_file: String,
    sell_thru: Option<bool>,
    closed_captioned: Option<bool>,
}

pub(crate) fn records(db: &Database, table: &str) -> Vec<(String, Rec)> {
    let Some(t) = db.table(table) else { return Vec::new() };
    db.scan(t)
        .filter_map(|r| r.ok())
        .filter_map(|r| {
            let key = r.values.first().and_then(Value::as_str)?.to_string();
            let rec = r.values.get(1).and_then(Value::as_str).and_then(|s| Rec::parse(s).ok())?;
            Some((key, rec))
        })
        .collect()
}

fn lookup(db: &Database, table: &str, field: &str) -> HashMap<i64, String> {
    records(db, table)
        .into_iter()
        .filter_map(|(k, r)| Some((k.parse().ok()?, r.get(field)?.display())))
        .collect()
}

fn str_of(r: &Rec, k: &str) -> String {
    r.get(k).map(RV::display).unwrap_or_default()
}

/// "20080108000100" -> "2008-01-08"
fn short_date(s: &str) -> String {
    if s.len() >= 8 && s[..8].bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..8])
    } else {
        s.to_string()
    }
}

#[tauri::command(async)]
pub fn titles(state: State<Shared>) -> CmdResult<Vec<TitleRow>> {
    let st = state.read().map_err(err)?;
    let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
    let types = lookup(db, "ProductType", "product_type_name");
    let type_family: HashMap<i64, i64> = records(db, "ProductType")
        .into_iter()
        .filter_map(|(k, r)| Some((k.parse().ok()?, r.get("product_family_id")?.as_i64()?)))
        .collect();
    let families = lookup(db, "ProductFamily", "product_family_name");
    let ratings = lookup(db, "ProductRating", "name");
    let genres = lookup(db, "Genres", "genre_name");
    let out = records(db, "ProductCatalog")
        .into_iter()
        .map(|(k, r)| {
            let ptid = r.get("product_type_id").and_then(RV::as_i64).unwrap_or(0);
            let genre_names: Vec<String> = r
                .get("genres")
                .and_then(RV::as_table)
                .map(|g| {
                    g.indexed()
                        .filter(|(_, v)| v.as_bool() != Some(false))
                        .filter_map(|(k, _)| k.as_i64())
                        .map(|id| genres.get(&id).cloned().unwrap_or_else(|| id.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            TitleRow {
                product_id: r.get("product_id").and_then(RV::as_i64).or_else(|| k.parse().ok()).unwrap_or(0),
                long_name: str_of(&r, "long_name"),
                sort_name: str_of(&r, "sort_name"),
                product_type_id: ptid,
                product_type: types.get(&ptid).cloned().unwrap_or_default(),
                product_family: type_family.get(&ptid).and_then(|f| families.get(f)).cloned().unwrap_or_default(),
                rating: r.get("rating_id").and_then(RV::as_i64).and_then(|i| ratings.get(&i).cloned()).unwrap_or_default(),
                release_date: short_date(&str_of(&r, "release_date")),
                studio: str_of(&r, "studio"),
                genres: genre_names.join(", "),
                running_time: str_of(&r, "running_time"),
                stars: r.get("stars").and_then(RV::as_i64),
                image_file: str_of(&r, "image_file"),
                sell_thru: r.get("sell_thru").and_then(RV::as_bool),
                closed_captioned: r.get("closed_captioned").and_then(RV::as_bool),
            }
        })
        .collect();
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleDetail {
    key: String,
    fields: Vec<(String, String)>,
    raw: String,
}

#[tauri::command(async)]
pub fn title_detail(state: State<Shared>, product_id: String) -> CmdResult<Option<TitleDetail>> {
    let st = state.read().map_err(err)?;
    let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
    let t = db.table("ProductCatalog").ok_or("no ProductCatalog table")?;
    let Some(row) = db.find_by_key(t, &product_id).map_err(err)? else { return Ok(None) };
    let raw = row.values.get(1).and_then(Value::as_str).unwrap_or_default().to_string();
    let rec = Rec::parse(&raw).map_err(err)?;
    let fields = rec
        .fields()
        .iter()
        .filter_map(|f| match &f.key {
            rbrecord::Key::Name(k) => Some((k.clone(), f.value.display())),
            _ => None,
        })
        .collect();
    Ok(Some(TitleDetail { key: product_id, fields, raw }))
}

/// Poster/art from the Cache table as a data URL.
#[tauri::command(async)]
pub fn cache_image(state: State<Shared>, name: String) -> CmdResult<Option<String>> {
    let st = state.read().map_err(err)?;
    let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
    let Some(t) = db.table("Cache") else { return Ok(None) };
    let Some(row) = db.find_by_key(t, &name).map_err(err)? else { return Ok(None) };
    let data_idx = t.columns.iter().position(|c| c.name == "Data").ok_or("Cache has no Data column")?;
    match &row.values[data_idx] {
        Value::Bytes(b) if !b.is_empty() => {
            let mime = if b.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
            Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b))))
        }
        _ => Ok(None),
    }
}

// ------------------------------------------------------------------ inventory

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvRow {
    index: u64,
    barcode: String,
    title_id: u32,
    title: String,
    status: &'static str,
    rentals: u32,
}

fn inv_row(st: &AppState, index: u64, i: plc_archive::Inventory) -> InvRow {
    InvRow {
        index,
        title: st.title_names.get(&i.title_id).cloned().unwrap_or_default(),
        barcode: i.barcode,
        title_id: i.title_id,
        status: i.code.name(),
        rentals: i.total_rental_count,
    }
}

#[tauri::command(async)]
pub fn inventory_page(state: State<Shared>, start: u64, count: u64) -> CmdResult<Vec<InvRow>> {
    let st = state.read().map_err(err)?;
    let a = st.inv.as_ref().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    Ok(a.range(start, count.min(5000)).into_iter().enumerate().map(|(i, r)| inv_row(&st, start + i as u64, r)).collect())
}

/// Exact barcode match, or (if none) the insertion position so the grid can jump near it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvFind {
    found: Option<InvRow>,
    position: u64,
}

#[tauri::command(async)]
pub fn inventory_find(state: State<Shared>, barcode: String) -> CmdResult<InvFind> {
    let st = state.read().map_err(err)?;
    let a = st.inv.as_ref().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    Ok(match a.search(barcode.trim()) {
        Ok(i) => InvFind { found: a.get(i).map(|r| inv_row(&st, i, r)), position: i },
        Err(i) => InvFind { found: None, position: i },
    })
}

#[tauri::command(async)]
pub fn inventory_by_title(state: State<Shared>, title_id: u32) -> CmdResult<Vec<InvRow>> {
    let st = state.read().map_err(err)?;
    let a = st.inv.as_ref().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    Ok(a.find_by_title(title_id).into_iter().map(|(i, r)| inv_row(&st, i, r)).collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvSearch {
    rows: Vec<InvRow>,
    total: u64,
    /// titles matched by a name search
    titles: usize,
}

/// Filter inventory: `mode` = "barcode" (prefix), "titleId" (exact) or "title" (name contains,
/// case-insensitive). At most `limit` rows are returned; `total` counts all matches.
#[tauri::command(async)]
pub fn inventory_search(state: State<Shared>, mode: String, query: String, limit: usize) -> CmdResult<InvSearch> {
    let st = state.read().map_err(err)?;
    let a = st.inv.as_ref().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    let q = query.trim();
    let limit = limit.clamp(1, 20_000);
    let (hits, total, titles) = match mode.as_str() {
        "barcode" => {
            if !q.bytes().all(|b| b.is_ascii_digit()) || q.is_empty() {
                return Err("barcode search takes digits".into());
            }
            let (h, t) = a.find_by_barcode_prefix(q, limit);
            (h, t, 0)
        }
        "titleId" => {
            let id: u32 = q.parse().map_err(|_| "title ID must be a number")?;
            let (h, t) = a.find_by_titles(&[id].into_iter().collect(), limit);
            (h, t, 1)
        }
        "title" => {
            if q.is_empty() {
                return Err("enter part of a title".into());
            }
            let needle = q.to_lowercase();
            let ids: std::collections::HashSet<u32> =
                st.title_names.iter().filter(|(_, n)| n.to_lowercase().contains(&needle)).map(|(id, _)| *id).collect();
            if ids.is_empty() {
                (Vec::new(), 0, 0)
            } else {
                let n = ids.len();
                let (h, t) = a.find_by_titles(&ids, limit);
                (h, t, n)
            }
        }
        m => return Err(format!("unknown search mode {m}")),
    };
    Ok(InvSearch { rows: hits.into_iter().map(|(i, r)| inv_row(&st, i, r)).collect(), total, titles })
}
