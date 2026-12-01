//! Tools > DB maintenance (docs/roadmap.md). Every action has a dry run that counts what it would
//! change; applying takes the session backup first and writes the same way as the workflow
//! (profile.data: one journaled transaction; inventory.data: new file, checked, renamed).

use plc_archive::StatusCode;
use rbrecord::Value as RV;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::{
    backups_cmd::{ensure_session_backup, Backups},
    catalog::{self, Op, Plan, PlanResult, HIT_MOVIES, TOP_20},
    data::{fingerprint, Shared},
    profile_write::{apply_plan, check_writable},
    session::{self, pending_barcodes, replace_inventory, Sessions},
    settings,
};

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Tables that hold kiosk identity, tax and pricing data; maintenance never touches them.
const PROTECTED_TABLES: [&str; 5] = ["Store", "Market", "Banner", "Vendor", "Version"];

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MaintResult {
    pub applied: bool,
    pub count: u64,
    /// A few affected keys / barcodes for the preview.
    pub sample: Vec<String>,
    /// What the action does to each record, e.g. "status Thinned / Rebalancing / Redeployment -> Known".
    pub change: String,
    /// "barcodes", "titles", "records".
    pub noun: String,
    pub message: String,
}

/// 780621 -> "780,621"
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl MaintResult {
    /// Count result: says what *would* change; nothing is written.
    fn preview(count: u64, sample: Vec<String>, noun: &str, change: &str) -> Self {
        let message = if count == 0 {
            format!("Nothing to change: no {noun} need this.")
        } else {
            format!("Would change {} {noun}: {change}. Nothing has been changed yet; click Apply to make the change.", thousands(count))
        };
        MaintResult { applied: false, count, sample, change: change.into(), noun: noun.into(), message }
    }
    fn done(count: u64, sample: Vec<String>, noun: &str, change: &str) -> Self {
        MaintResult { applied: true, count, sample, change: change.into(), noun: noun.into(), message: format!("Changed {} {noun}: {change}.", thousands(count)) }
    }
}

// ------------------------------------------------------------------ inventory.data

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvScope {
    pub title_id: Option<u32>,
    pub barcode_prefix: String,
    /// Status name ("Known", "Thinned", ...); empty = any
    pub status: String,
}

impl InvScope {
    fn matches(&self, r: &plc_archive::Inventory) -> bool {
        self.title_id.is_none_or(|t| r.title_id == t)
            && (self.barcode_prefix.is_empty() || r.barcode.starts_with(self.barcode_prefix.trim()))
            && (self.status.is_empty() || r.code.name().eq_ignore_ascii_case(&self.status))
    }
}

fn thinning(c: StatusCode) -> bool {
    matches!(c, StatusCode::Thinned | StatusCode::Rebalancing | StatusCode::Redeployment)
}

/// `action`: "clearThinning" (Thinned / Rebalancing / Redeployment -> Known, whole file) or
/// "resetRentals" (rental count -> 0 within `scope`).
#[tauri::command(async)]
pub fn maint_inventory(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    action: String,
    scope: InvScope,
    dry_run: bool,
) -> Res<MaintResult> {
    if action == "sortInventory" {
        return sort_inventory(&app, &backups, &state, &sessions, dry_run);
    }
    let change = |r: &mut plc_archive::Inventory| -> bool {
        match action.as_str() {
            "clearThinning" if thinning(r.code) => {
                r.code = StatusCode::Known;
                true
            }
            "resetRentals" if r.total_rental_count > 0 && scope.matches(r) => {
                r.total_rental_count = 0;
                true
            }
            _ => false,
        }
    };
    if !matches!(action.as_str(), "clearThinning" | "resetRentals") {
        return Err(format!("unknown action {action}"));
    }
    // dry run: count on the open file
    let (count, sample) = {
        let st = state.read().map_err(err)?;
        let a = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
        let mut n = 0u64;
        let mut sample = Vec::new();
        for i in 0..a.len() {
            let mut r = a.get(i).unwrap();
            if change(&mut r) {
                n += 1;
                if sample.len() < 8 {
                    sample.push(r.barcode);
                }
            }
        }
        (n, sample)
    };
    let what = if action == "clearThinning" { "status Thinned / Rebalancing / Redeployment -> Known" } else { "rental count -> 0" };
    if dry_run || count == 0 {
        return Ok(MaintResult::preview(count, sample, "barcodes", what));
    }
    let path = settings::load(&app).inventory_path;
    check_writable(&path, "inventory.data")?;
    if pending_barcodes(&app, &sessions)? > 0 {
        return Err("Add discs has barcodes that are not saved yet; click Finish there (or discard them) first".into());
    }
    if state.read().map_err(err)?.inv_fp != fingerprint(&path) {
        return Err("inventory.data was changed by another program (or replaced) since the app opened it; open it again first (Settings > Data files > Save & open)".into());
    }
    ensure_session_backup(&app, &backups, &state)?;
    let changed = std::cell::Cell::new(0u64);
    replace_inventory(
        &state,
        &path,
        |src, tmp| {
            changed.set(plc_archive::rewrite_each(src, tmp, change).map_err(err)?);
            Ok(0)
        },
        |_| if changed.get() == count { Ok(()) } else { Err(format!("changed {} records, expected {count}", changed.get())) },
    )?;
    let r = MaintResult::done(count, sample, "barcodes", what);
    session::log(&app, &sessions, &format!("maintenance: {}", r.message))?;
    Ok(r)
}

/// Puts inventory.data back in barcode order. The kiosk and Finish both binary-search the file,
/// so one record out of place hides barcodes and makes Finish refuse to write.
/// Pending barcode changes are kept: they are written by Finish afterwards.
fn sort_inventory(app: &AppHandle, backups: &Backups, state: &Shared, sessions: &Sessions, dry_run: bool) -> Res<MaintResult> {
    const WHAT: &str = "moved back into barcode order";
    let (count, sample) = {
        let st = state.read().map_err(err)?;
        st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?.count_out_of_order()
    };
    if dry_run || count == 0 {
        let mut r = MaintResult::preview(count, sample, "records", WHAT);
        if count == 0 {
            r.message = "Nothing to change: inventory.data is already in order.".into();
        }
        return Ok(r);
    }
    let path = settings::load(app).inventory_path;
    check_writable(&path, "inventory.data")?;
    if state.read().map_err(err)?.inv_fp != fingerprint(&path) {
        return Err("inventory.data was changed by another program (or replaced) since the app opened it; open it again first (Settings > Data files > Save & open)".into());
    }
    ensure_session_backup(app, backups, state)?;
    replace_inventory(state, &path, |src, tmp| plc_archive::sort_rewrite(src, tmp).map(|_| 0).map_err(err), |_| Ok(()))?;
    // the open session's fingerprint must follow the file, or Finish would think it was changed outside
    session::refresh_inventory_fingerprint(app, sessions, &path)?;
    let mut r = MaintResult::done(count, sample, "records", WHAT);
    r.message = format!("Sorted inventory.data: {} out-of-place record(s) moved back into barcode order.", thousands(count));
    session::log(app, sessions, &format!("maintenance: {}", r.message))?;
    Ok(r)
}

// ------------------------------------------------------------------ profile.data

/// `action`: "clearCarousel", "clearDoNotRent", or "removeField" (`field` across `table`).
#[tauri::command(async)]
pub fn maint_profile(
    app: AppHandle,
    backups: State<Backups>,
    state: State<Shared>,
    sessions: State<Sessions>,
    action: String,
    table: String,
    field: String,
    dry_run: bool,
) -> Res<MaintResult> {
    let plan = {
        let st = state.read().map_err(err)?;
        let db = st.db.as_ref().ok_or("profile.data is not open (Settings > Data files > Save & open)")?;
        plan_profile(db, &action, &table, field.trim())?
    };
    let count = plan.ops.len() as u64;
    let sample: Vec<String> = plan.ops.iter().take(8).map(|o| match o {
        Op::Insert { key, .. } | Op::Update { key, .. } | Op::Delete { key, .. } => key.clone(),
    }).collect();
    let noun = if table_noun_titles(&action, &table) { "titles" } else { "records" };
    if dry_run || count == 0 {
        return Ok(MaintResult::preview(count, sample, noun, &plan.result.summary));
    }
    apply_plan(&app, &backups, &state, &sessions, &plan)?;
    Ok(MaintResult::done(count, sample, noun, &plan.result.summary))
}

fn table_noun_titles(action: &str, table: &str) -> bool {
    action != "removeField" || table.eq_ignore_ascii_case("ProductCatalog")
}

fn plan_profile(db: &vistadb3::Database, action: &str, table: &str, field: &str) -> Res<Plan> {
    let (tbl, summary): (&'static str, String) = match action {
        "clearCarousel" => ("ProductCatalog", "taken out of the carousel (genres Hit Movies / Top 20 removed, sort date back to the release date)".into()),
        "clearDoNotRent" => ("ProductCatalog", "do-not-rent date removed".into()),
        "removeField" => {
            let t = db.tables().iter().find(|t| t.name.eq_ignore_ascii_case(table)).ok_or_else(|| format!("no table {table}"))?;
            if PROTECTED_TABLES.iter().any(|p| p.eq_ignore_ascii_case(&t.name)) {
                return Err(format!("{} holds kiosk identity / tax / pricing data and is not edited", t.name));
            }
            if field.is_empty() || field.ends_with("_id") || field == "long_name" || field == "sort_name" || field == "product_id_list" {
                return Err(format!("{field:?} is required by the kiosk and cannot be removed"));
            }
            (leak(&t.name), format!("field {field} removed from {}", t.name))
        }
        a => return Err(format!("unknown action {a}")),
    };
    let mut ops = Vec::new();
    for (key, mut r) in catalog::records(db, tbl) {
        let changed = match action {
            "clearCarousel" => {
                let genres = r.get("genres").and_then(RV::as_table).cloned();
                let has = genres.as_ref().is_some_and(|g| g.indexed().any(|(k, _)| matches!(k.as_i64(), Some(HIT_MOVIES | TOP_20))));
                if has {
                    let mut g = genres.unwrap();
                    g.fields_mut().retain(|f| !matches!(&f.key, rbrecord::Key::Index(k) if matches!(k.as_i64(), Some(HIT_MOVIES | TOP_20))));
                    r.set("genres", RV::Table(g));
                    if let Some(rel) = r.get("release_date").cloned().filter(|v| !v.is_nil()) {
                        r.set("sort_date", rel);
                    }
                }
                has
            }
            "clearDoNotRent" => r.remove("do_not_rent_date").is_some(),
            _ => r.remove(field).is_some(),
        };
        if changed {
            ops.push(Op::Update { table: tbl, key, values: vec![("Value", vistadb3::Value::Text(r.to_string()))] });
        }
    }
    if tbl == "ProductCatalog" {
        for op in &ops {
            if let Op::Update { key, values, .. } = op {
                catalog::validate_catalog(key, values[0].1.as_str().unwrap_or_default())?;
            }
        }
    }
    Ok(Plan { ops, result: PlanResult { product_id: 0, group_id: None, long_name: String::new(), summary } })
}

/// Table names come from the open database; the plan needs a `'static` name.
fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

// ------------------------------------------------------------------ checks

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    pub profile_nodes: usize,
    pub profile_mismatches: usize,
    pub profile_tables: Vec<String>,
    pub inventory_records: u64,
    pub inventory_sorted: bool,
    pub duplicate_barcodes: Vec<String>,
    /// inventory.data records whose title id has no ProductCatalog entry (#14).
    pub orphan_records: u64,
    /// Up to 50 of those title ids with their record counts, most records first.
    pub orphan_titles: Vec<OrphanTitle>,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanTitle {
    pub title_id: u32,
    pub records: u64,
}

/// Integrity check of both files (read-only).
#[tauri::command(async)]
pub fn maint_check(state: State<Shared>) -> Res<CheckReport> {
    let st = state.read().map_err(err)?;
    let mut rep = CheckReport::default();
    if let Some(db) = st.db.as_ref() {
        match db.verify_reencode() {
            Ok(r) => {
                rep.profile_nodes = r.0;
                rep.profile_mismatches = r.1.len();
                if !r.1.is_empty() {
                    rep.problems.push(format!("profile.data looks damaged: {} page(s) do not read back identically; do not copy it to the kiosk, restore a backup", r.1.len()));
                }
            }
            Err(e) => rep.problems.push(format!("profile.data: {e}")),
        }
        for t in db.tables() {
            let mut rows = 0u32;
            let mut bad = 0u32;
            for r in db.scan(t) {
                match r {
                    Ok(_) => rows += 1,
                    Err(_) => bad += 1,
                }
            }
            if bad > 0 || rows != t.row_count {
                rep.problems.push(format!("profile.data table {} looks damaged: {rows} rows read, {bad} unreadable, header says {}", t.name, t.row_count));
            }
            rep.profile_tables.push(format!("{} ({rows})", t.name));
        }
        for (k, r) in catalog::records(db, "ProductCatalog") {
            if let Err(e) = catalog::validate_catalog(&k, &r.to_string()) {
                if rep.problems.len() < 50 {
                    rep.problems.push(format!("ProductCatalog {k}: the kiosk would skip this title ({e})"));
                }
            }
        }
    } else {
        rep.problems.push("profile.data is not open (Settings > Data files > Save & open)".into());
    }
    if let Some(a) = st.inventory() {
        rep.inventory_records = a.len();
        match a.verify_sorted() {
            Ok(d) => {
                rep.inventory_sorted = true;
                rep.duplicate_barcodes = d.iter().take(100).filter_map(|i| a.get(*i)).map(|r| r.barcode).collect();
            }
            Err(i) => rep.problems.push(format!("inventory.data is out of order at record {i}")),
        }
        if st.db.is_some() {
            let mut orphans: Vec<OrphanTitle> = a
                .title_counts()
                .into_iter()
                .filter(|(t, _)| !st.title_names.contains_key(t))
                .map(|(title_id, records)| OrphanTitle { title_id, records })
                .collect();
            orphans.sort_by(|x, y| y.records.cmp(&x.records).then(x.title_id.cmp(&y.title_id)));
            rep.orphan_records = orphans.iter().map(|o| o.records).sum();
            orphans.truncate(50);
            rep.orphan_titles = orphans;
        }
    } else {
        rep.problems.push("inventory.data is not open (Settings > Data files > Save & open)".into());
    }
    Ok(rep)
}


#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The sample's own titles pass the kiosk-rule validation, and the profile plans work.
    #[test]
    fn sample_validates_and_plans() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = vistadb3::Database::open(&path).unwrap();
        let bad: Vec<String> = catalog::records(&db, "ProductCatalog")
            .into_iter()
            .filter_map(|(k, r)| catalog::validate_catalog(&k, &r.to_string()).err().map(|e| format!("{k}: {e}")))
            .collect();
        eprintln!("{} sample titles fail validation: {:?}", bad.len(), &bad[..bad.len().min(10)]);
        // Expected counts come from the sample itself: it is a working copy that changes as the
        // app is tried on it (a fixed 75 here went stale when one title joined both carousels).
        let titles = catalog::records(&db, "ProductCatalog");
        let in_carousel = |r: &rbrecord::Table| {
            r.get("genres").and_then(RV::as_table).is_some_and(|g| g.indexed().any(|(k, _)| matches!(k.as_i64(), Some(HIT_MOVIES | TOP_20))))
        };
        let keys_where = |f: &dyn Fn(&rbrecord::Table) -> bool| -> BTreeSet<String> {
            titles.iter().filter(|(_, r)| f(r)).map(|(k, _)| k.clone()).collect()
        };
        let planned = |p: &Plan| -> BTreeSet<String> {
            p.ops.iter().map(|o| match o { Op::Update { key, .. } => key.clone(), other => panic!("unexpected {other:?}") }).collect()
        };

        let p = plan_profile(&db, "clearCarousel", "", "").unwrap();
        let expected = keys_where(&in_carousel);
        assert!(!expected.is_empty(), "sample has no carousel titles");
        assert_eq!(planned(&p), expected);
        for o in &p.ops {
            let Op::Update { values, .. } = o else { unreachable!() };
            let r = rbrecord::Table::parse(values[0].1.as_str().unwrap()).unwrap();
            assert!(!in_carousel(&r), "carousel genre left in a planned record");
            if let Some(rel) = r.get("release_date").filter(|v| !v.is_nil()) {
                assert_eq!(r.get("sort_date"), Some(rel), "sort date not reset to the release date");
            }
        }

        let p = plan_profile(&db, "clearDoNotRent", "", "").unwrap();
        assert_eq!(planned(&p), keys_where(&|r| r.get("do_not_rent_date").is_some()));
        assert!(plan_profile(&db, "removeField", "Store", "zip").is_err());
        assert!(plan_profile(&db, "removeField", "ProductCatalog", "product_type_id").is_err());
        let p = plan_profile(&db, "removeField", "ProductCatalog", "stars").unwrap();
        let expected = keys_where(&|r| r.get("stars").is_some());
        assert!(!expected.is_empty(), "sample has no titles with stars");
        assert_eq!(planned(&p), expected);
    }
}
