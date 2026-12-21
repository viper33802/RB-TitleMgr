//! profile.data rules for new titles and formats (docs/workflow.md) and the checks the kiosk
//! needs (docs/kiosk-data-usage.md). Everything here is read-only planning: functions return a
//! [`Plan`] of inserts/updates that `profile_write` applies in one journaled transaction.

use std::collections::{BTreeSet, HashMap, HashSet};


use rbrecord::{Table as Rec, Value as RV};
use serde::{Deserialize, Serialize};
use vistadb3::{Database, Value};

pub const DVD: i64 = 1;
pub const BLURAY: i64 = 2;
pub const UHD: i64 = 19;
pub const MOVIES: i64 = 1;
pub const GAMES: i64 = 2;
/// Types the kiosk's `TitleType` enum defines (Redbox.Rental.Model); others load as DVD.
const KIOSK_TYPES: [i64; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 17, 18, 19, 0];

/// A game platform: the one place to add a platform or change what the kiosk supports (#8).
/// Adding one: add a row here and make sure profile.data has a ProductType with this name
/// (the ModTool, #9, adds missing ones). When a modded kiosk DLL learns to show it, set
/// `kiosk_shows` (and add the id to `KIOSK_TYPES` if the TitleType enum gained it).
pub struct Platform {
    /// ProductType name in profile.data; IGDB matches and label formats go by this name.
    pub name: &'static str,
    /// product_type_id in Redbox's profile.data (= kiosk TitleType).
    pub type_id: i64,
    /// IGDB platform ids sold on this platform's discs. VR headsets map to the console whose
    /// discs their games ship on (PS VR -> PS4, PS VR2 -> PS5); PC-only VR (SteamVR, WMR,
    /// Oculus) has no discs and is left out.
    pub igdb: &'static [i64],
    /// The stock kiosk shows games for it (a GameEnable* config flag exists).
    pub kiosk_shows: bool,
    /// Default label media format id (Labels settings can override per type name).
    pub label_format: u32,
}

pub const GAME_PLATFORMS: [Platform; 13] = [
    Platform { name: "Xbox 360", type_id: 3, igdb: &[12], kiosk_shows: true, label_format: 5 },
    Platform { name: "PS2", type_id: 4, igdb: &[8], kiosk_shows: false, label_format: 6 },
    Platform { name: "PS3", type_id: 5, igdb: &[9], kiosk_shows: true, label_format: 6 },
    Platform { name: "PSP", type_id: 6, igdb: &[38], kiosk_shows: false, label_format: 6 },
    Platform { name: "Wii", type_id: 7, igdb: &[5], kiosk_shows: true, label_format: 4 },
    Platform { name: "DS", type_id: 8, igdb: &[159, 137, 37], kiosk_shows: false, label_format: 4 },
    Platform { name: "PC", type_id: 9, igdb: &[3, 6, 14], kiosk_shows: false, label_format: 1 },
    Platform { name: "Wii U", type_id: 10, igdb: &[41], kiosk_shows: true, label_format: 4 },
    Platform { name: "PS4", type_id: 11, igdb: &[48, 165], kiosk_shows: true, label_format: 6 },
    Platform { name: "Xbox One", type_id: 12, igdb: &[49], kiosk_shows: true, label_format: 5 },
    Platform { name: "Nintendo Switch", type_id: 18, igdb: &[130, 508], kiosk_shows: true, label_format: 4 },
    // In Redbox-era profile.data, but the stock kiosk loads them as DVD (TitleType stops at 19)
    Platform { name: "PS5", type_id: 20, igdb: &[167, 390], kiosk_shows: false, label_format: 6 },
    Platform { name: "Xbox Series X/S", type_id: 21, igdb: &[169], kiosk_shows: false, label_format: 5 },
];

fn kiosk_shows_game(type_id: i64) -> bool {
    GAME_PLATFORMS.iter().any(|p| p.type_id == type_id && p.kiosk_shows)
}
/// Rating ids with a kiosk label (Redbox.Rental.Model `Ratings`).
const KIOSK_RATINGS: [i64; 19] = [5, 6, 7, 8, 10, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26];
/// ESRB Adults Only (#24). Redbox's own profile.data has no ProductRating row for it, but the
/// kiosk's `Ratings` enum labels id 20 "AO". The rating lists offer it anyway, and the first
/// title saved with it adds this row (in the same write).
const AO_RATING_ID: i64 = 20;
const AO_RATING: &str = r#"{ rating_id = "20" , product_family_id = 2 , name = "AO" , rating_description = "Adults Only 18+" }"#;
/// Field order of Redbox's own ProductCatalog records.
const DATE_FIELDS: [&str; 5] = ["release_date", "sort_date", "national_street_date", "merchandise_date", "sellthru_date"];

pub type Res<T> = Result<T, String>;

// ------------------------------------------------------------------ table access

pub fn records(db: &Database, table: &str) -> Vec<(String, Rec)> {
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

/// The ProductRating row for `id`, plus the insert that adds it when it is the built-in AO row
/// that profile.data does not have yet.
fn rating_record(db: &Database, id: i64) -> Res<(Rec, Option<Op>)> {
    if let Some(r) = record(db, "ProductRating", &id.to_string())? {
        return Ok((r, None));
    }
    if id != AO_RATING_ID {
        return Err(format!("unknown rating {id}"));
    }
    let r = Rec::parse(AO_RATING).map_err(|e| e.to_string())?;
    let op = kv("ProductRating", id.to_string(), &r, true);
    Ok((r, Some(op)))
}

pub fn record(db: &Database, table: &str, key: &str) -> Res<Option<Rec>> {
    let t = db.table(table).ok_or_else(|| format!("profile.data has no {table} table"))?;
    let Some(row) = db.find_by_key(t, key).map_err(|e| e.to_string())? else { return Ok(None) };
    let text = row.values.get(1).and_then(Value::as_str).unwrap_or_default();
    Rec::parse(text).map(Some).map_err(|e| format!("{table} {key}: {e}"))
}

fn key_set(db: &Database, table: &str) -> HashSet<i64> {
    let Some(t) = db.table(table) else { return HashSet::new() };
    db.scan(t).filter_map(|r| r.ok()).filter_map(|r| r.values.first().and_then(Value::as_str)?.trim().parse().ok()).collect()
}

fn int(r: &Rec, k: &str) -> Option<i64> {
    r.get(k).and_then(RV::as_i64)
}

fn text(r: &Rec, k: &str) -> String {
    r.get(k).map(RV::display).unwrap_or_default()
}

// ------------------------------------------------------------------ lookups

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: i64,
    pub name: String,
    pub family: i64,
    /// Shown before creating something the kiosk will not display as intended.
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Lookups {
    pub types: Vec<Choice>,
    pub ratings: Vec<Choice>,
    pub genres: Vec<Choice>,
}

pub fn lookups(db: &Database) -> Lookups {
    let mut types: Vec<Choice> = records(db, "ProductType")
        .into_iter()
        .filter_map(|(_, r)| {
            let id = int(&r, "product_type_id")?;
            let family = int(&r, "product_family_id")?;
            Some(Choice { id, name: text(&r, "product_type_name"), family, warning: type_warning(id, family) })
        })
        .collect();
    types.sort_by_key(|c| (c.family, c.id));
    let mut ratings: Vec<Choice> = records(db, "ProductRating")
        .into_iter()
        .filter_map(|(k, r)| {
            let id = int(&r, "rating_id").or_else(|| k.parse().ok())?;
            let warning = (!KIOSK_RATINGS.contains(&id)).then(|| "The kiosk has no label for this rating.".to_string());
            Some(Choice { id, name: text(&r, "name"), family: int(&r, "product_family_id").unwrap_or(0), warning })
        })
        .collect();
    if !ratings.iter().any(|c| c.id == AO_RATING_ID) {
        ratings.push(Choice { id: AO_RATING_ID, name: "AO".into(), family: GAMES, warning: None });
    }
    ratings.sort_by_key(|c| (c.family, c.id));
    let family_genres: HashMap<i64, HashSet<i64>> = records(db, "ProductFamily")
        .into_iter()
        .filter_map(|(_, r)| {
            let f = int(&r, "product_family_id")?;
            let g = r.get("genres").and_then(RV::as_table)?.indexed().filter(|(_, v)| v.as_bool() == Some(true)).filter_map(|(k, _)| k.as_i64()).collect();
            Some((f, g))
        })
        .collect();
    let mut genres = Vec::new();
    for (_, r) in records(db, "Genres") {
        let Some(id) = int(&r, "genre_id") else { continue };
        for (fam, set) in &family_genres {
            if set.contains(&id) {
                genres.push(Choice { id, name: text(&r, "genre_name"), family: *fam, warning: None });
            }
        }
    }
    genres.sort_by(|a, b| (a.family, &a.name).cmp(&(b.family, &b.name)));
    Lookups { types, ratings, genres }
}

/// Why the kiosk would not show a title of this type as intended (docs/kiosk-data-usage.md §4, §7).
pub fn type_warning(type_id: i64, family: i64) -> Option<String> {
    if !KIOSK_TYPES.contains(&type_id) {
        return Some("The kiosk software does not know this format and will show these titles as DVD movies.".into());
    }
    if family == GAMES && !kiosk_shows_game(type_id) {
        return Some("The kiosk never shows games for this platform.".into());
    }
    if type_id == 17 {
        return Some("Digital codes are never rentable on the kiosk.".into());
    }
    None
}

fn type_family(db: &Database, type_id: i64) -> Res<(String, i64)> {
    let r = record(db, "ProductType", &type_id.to_string())?.ok_or_else(|| format!("unknown product type {type_id}"))?;
    Ok((text(&r, "product_type_name"), int(&r, "product_family_id").unwrap_or(0)))
}

// ------------------------------------------------------------------ ids

/// Catalog id prefix for movie formats in 6-digit (2XXXXX) groups.
pub fn movie_prefix(type_id: i64) -> Option<i64> {
    match type_id {
        DVD => Some(3),
        BLURAY => Some(4),
        UHD => Some(9),
        _ => None,
    }
}

/// First free 2XXXXX group whose last 5 digits are unused by any 3/4/9XXXXX id.
/// `catalog` is every id that is taken: ProductCatalog keys plus title ids inventory.data uses
/// (see [`taken_ids`]).
pub fn new_movie_group_id(groups: &HashSet<i64>, catalog: &HashSet<i64>) -> Res<i64> {
    (200_000..300_000)
        .find(|g| {
            let n = g % 100_000;
            !groups.contains(g) && [3, 4, 9].iter().all(|p| !catalog.contains(&(p * 100_000 + n)))
        })
        .ok_or_else(|| "no free movie group id left in 200000-299999".into())
}

/// Catalog id for a movie format in `group_id` (legacy rules). `catalog` is the ProductCatalog
/// keys; `in_use` the title ids inventory.data has records for (never handed out, #14).
pub fn format_product_id(group_id: i64, type_id: i64, groups: &HashSet<i64>, catalog: &HashSet<i64>, in_use: &HashSet<i64>) -> Res<i64> {
    let prefix = movie_prefix(type_id).ok_or("only DVD, Blu-ray and 4K UHD can be added to a movie group")?;
    if (200_000..300_000).contains(&group_id) {
        let id = prefix * 100_000 + group_id % 100_000;
        if catalog.contains(&id) {
            return Err(format!("catalog id {id} for this format already exists"));
        }
        if in_use.contains(&id) {
            return Err(format!(
                "catalog id {id} for this format has no catalog entry but inventory.data still has discs for it \
                 (left over from a removed title); those discs would rent as this format. \
                 Check Tools -> Maintenance -> Integrity check (orphaned barcodes)"
            ));
        }
        return Ok(id);
    }
    // legacy short group keys: first free id 1000-29999 in both tables (and not in inventory.data)
    (1000..30_000).find(|k| !groups.contains(k) && !catalog.contains(k) && !in_use.contains(k)).ok_or_else(|| "no free legacy id left in 1000-29999".into())
}

/// ProductCatalog keys plus every title id inventory.data has records for. A title deleted by
/// the legacy app (or by hand) can leave barcodes behind; giving its id to a new title would make
/// all of those discs rent as the new title (#14).
pub fn taken_ids(catalog: &HashSet<i64>, in_use: &HashSet<i64>) -> HashSet<i64> {
    catalog.union(in_use).copied().collect()
}

pub fn new_game_id(catalog: &HashSet<i64>) -> Res<i64> {
    (500_000..600_000).find(|k| !catalog.contains(k)).ok_or_else(|| "no free game id left in 500000-599999".into())
}

// ------------------------------------------------------------------ names, dates

pub fn strip_article(s: &str) -> &str {
    for a in ["The ", "A ", "An "] {
        if s.len() > a.len() && s[..a.len()].eq_ignore_ascii_case(a) {
            return &s[a.len()..];
        }
    }
    s
}

pub fn format_suffix(type_id: i64) -> &'static str {
    match type_id {
        BLURAY => " (Blu-ray)",
        UHD => " (4K UHD)",
        _ => "",
    }
}

/// Removes a known format suffix (to get a group's base title from a member).
fn base_title(s: &str) -> &str {
    for suf in [" (Blu-ray)", " (4K UHD)", " (DVD)", " (Bluray)", " (4K)"] {
        if let Some(b) = s.strip_suffix(suf) {
            return b;
        }
    }
    s
}

/// "2024-05-10" / "20240510" / "20240510000000" -> "20240510000000".
pub fn kiosk_date(s: &str) -> Res<String> {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let d = match d.len() {
        8 => format!("{d}000000"),
        14 => d,
        _ => return Err(format!("date {s:?} must be YYYY-MM-DD")),
    };
    check_date(&d)?;
    Ok(d)
}

/// The kiosk parses dates with `ParseExact("yyyyMMdd" | "yyyyMMddHHmmss")`; anything else makes
/// it skip the whole record.
fn check_date(d: &str) -> Res<()> {
    let ok = (d.len() == 8 || d.len() == 14) && d.bytes().all(|b| b.is_ascii_digit()) && {
        let n = |a: usize, b: usize| d[a..b].parse::<u32>().unwrap_or(99);
        let (y, m, day) = (n(0, 4), n(4, 6), n(6, 8));
        let days = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
            2 => 28,
            _ => 0,
        };
        (1..=9999).contains(&y)
            && (1..=days).contains(&day)
            && (d.len() == 8 || (n(8, 10) < 24 && n(10, 12) < 60 && n(12, 14) < 60))
    };
    if ok { Ok(()) } else { Err(format!("{d:?} is not a valid yyyyMMdd / yyyyMMddHHmmss date")) }
}

// ------------------------------------------------------------------ validation

/// Checks a ProductCatalog record the way the kiosk loader reads it
/// (Redbox.Rental.Data.ProfileData.LoadTitles): one bad value skips the whole title.
pub fn validate_catalog(key: &str, text_value: &str) -> Res<()> {
    let r = Rec::parse(text_value).map_err(|e| format!("record does not parse: {e}"))?;
    let id = int(&r, "product_id").ok_or("product_id is missing or not a number")?;
    if id.to_string() != key {
        return Err(format!("product_id {id} does not match key {key}"));
    }
    for f in ["product_type_id", "rating_id", "coming_soon_days"] {
        if r.get(f).is_some_and(|v| !v.is_nil() && v.as_i64().is_none()) {
            return Err(format!("{f} must be a whole number"));
        }
    }
    for f in ["box_office_gross", "sellthru_price"] {
        if r.get(f).is_some_and(|v| !v.is_nil() && v.as_f64().is_none()) {
            return Err(format!("{f} must be a number"));
        }
    }
    for f in ["sell_thru", "sell_thru_new", "closed_captioned"] {
        if r.get(f).is_some_and(|v| !v.is_nil() && v.as_bool().is_none()) {
            return Err(format!("{f} must be true or false"));
        }
    }
    for f in DATE_FIELDS.iter().copied().chain(["do_not_rent_date", "redbox_plus_eligible_date"]) {
        if let Some(v) = r.get(f).filter(|v| !v.is_nil()) {
            let s = v.as_str().ok_or_else(|| format!("{f} must be a date string"))?;
            if !s.is_empty() {
                check_date(&s).map_err(|e| format!("{f}: {e}"))?;
            }
        }
    }
    if text(&r, "sort_name").is_empty() {
        return Err("sort_name must not be empty".into());
    }
    Ok(())
}

// ------------------------------------------------------------------ plans

#[derive(Debug, Clone)]
pub enum Op {
    Insert { table: &'static str, key: String, values: Vec<(&'static str, Value)> },
    Update { table: &'static str, key: String, values: Vec<(&'static str, Value)> },
    Delete { table: &'static str, key: String },
}

impl Op {
    pub fn describe(&self) -> String {
        match self {
            Op::Insert { table, key, .. } => format!("insert {table} {key}"),
            Op::Update { table, key, .. } => format!("update {table} {key}"),
            Op::Delete { table, key } => format!("delete {table} {key}"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanResult {
    pub product_id: i64,
    pub group_id: Option<i64>,
    pub long_name: String,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub ops: Vec<Op>,
    pub result: PlanResult,
}

fn kv(table: &'static str, key: String, rec: &Rec, insert: bool) -> Op {
    let values = vec![("Value", Value::Text(rec.to_string()))];
    if insert {
        let mut v = vec![("Key", Value::Text(key.clone()))];
        v.extend(values);
        Op::Insert { table, key, values: v }
    } else {
        Op::Update { table, key, values }
    }
}

/// Type-1 (title rollup) group containing `product_id`.
pub fn rollup_group(db: &Database, product_id: i64) -> Option<(i64, Rec)> {
    records(db, "ProductGroup").into_iter().find_map(|(k, r)| {
        let is_rollup = int(&r, "product_group_type_id") == Some(1);
        let has = r.get("product_id_list").and_then(RV::as_table).is_some_and(|t| t.list().any(|v| v.as_i64() == Some(product_id)));
        (is_rollup && has).then(|| (k.parse().ok().or_else(|| int(&r, "product_group_id")).unwrap_or(0), r))
    })
}

fn group_members(r: &Rec) -> Vec<i64> {
    r.get("product_id_list").and_then(RV::as_table).map(|t| t.list().filter_map(RV::as_i64).collect()).unwrap_or_default()
}

/// What a new title needs (the manual form now; TMDB/IGDB fill the same structure later).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TitleSpec {
    pub product_type_id: i64,
    /// Title without format suffix; games get " <platform>" appended.
    pub title: String,
    pub running_time: String,
    pub starring: Vec<String>,
    pub directors: Vec<String>,
    pub rating_id: i64,
    pub description: String,
    pub genres: Vec<i64>,
    /// YYYY-MM-DD
    pub release_date: String,
    pub studio: String,
    pub box_office_gross: f64,
    pub closed_captioned: bool,
    pub number_of_players_text: String,
    /// Family the form was filled in for (1 movies, 2 games). When given, a product type of
    /// another family is refused instead of silently creating the wrong kind of title (#15).
    pub family: Option<i64>,
}

fn str_list(items: &[String]) -> RV {
    let v: Vec<RV> = items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).map(RV::str).collect();
    RV::Table(Rec::from_list(v))
}

fn num(f: f64) -> RV {
    RV::num((f * 1000.0).round() / 1000.0)
}

/// A ProductCatalog record in Redbox's field order.
#[allow(clippy::too_many_arguments)]
fn catalog_record(id: i64, type_id: i64, long_name: &str, sort_name: &str, image_file: &str, s: &TitleSpec, date: &str, game: bool) -> Rec {
    let mut r = Rec::new();
    r.set("product_id", RV::int(id));
    r.set("stars", RV::int(1));
    r.set("running_time", RV::str(if game { "" } else { s.running_time.trim() }));
    r.set("starring", if game { str_list(&["N/A".into()]) } else { str_list(&s.starring) });
    r.set("product_type_id", RV::int(type_id));
    r.set("rating_id", RV::int(s.rating_id));
    r.set("long_name", RV::str(long_name));
    r.set("sort_name", RV::str(sort_name));
    r.set("image_file", RV::str(image_file));
    r.set("description", RV::str(&s.description.replace("\r\n", "\n").replace('\n', "\r\n")));
    let mut g = Rec::new();
    for id in s.genres.iter().collect::<BTreeSet<_>>() {
        g.push_indexed(RV::int(*id), RV::Bool(true));
    }
    r.set("genres", RV::Table(g));
    r.set("release_date", RV::str(date));
    r.set("sell_thru", RV::Bool(true));
    r.set("sell_thru_new", RV::Bool(false));
    r.set("box_office_gross", num(if game { 0.0 } else { s.box_office_gross }));
    r.set("directors", if game { str_list(&["NA".into()]) } else { str_list(&s.directors) });
    r.set("coming_soon_days", RV::int(0));
    r.set("sort_date", RV::str(date));
    r.set("national_street_date", RV::str(date));
    r.set("closed_captioned", RV::Bool(s.closed_captioned));
    r.set("merchandise_date", RV::str(date));
    r.set("number_of_players_text", RV::str(s.number_of_players_text.trim()));
    r.set("sellthru_date", RV::str(date));
    r.set("studio", RV::str(if game { "" } else { s.studio.trim() }));
    r.set("sellthru_price", RV::int(0));
    r
}

pub struct Poster {
    pub name: String,
    pub jpeg: Vec<u8>,
}

fn cache_op(db: &Database, p: &Poster) -> Option<Op> {
    let exists = db.table("Cache").and_then(|t| db.find_by_key(t, &p.name).ok().flatten()).is_some();
    (!exists).then(|| Op::Insert {
        table: "Cache",
        key: p.name.clone(),
        values: vec![
            ("Name", Value::Text(p.name.clone())),
            ("Data", Value::Bytes(p.jpeg.clone())),
            ("Type", Value::Int(0)),
            ("Size", Value::Int(p.jpeg.len() as i64)),
        ],
    })
}

/// New movie (group + catalog entry for one format + TitleRollupXREF) or new game (catalog only).
///
/// `in_use`: title ids that inventory.data has records for. They are never handed out (#14).
pub fn plan_new_title(db: &Database, s: &TitleSpec, poster: Option<&Poster>, in_use: &HashSet<i64>) -> Res<Plan> {
    let title = s.title.trim();
    if title.is_empty() {
        return Err("enter a title".into());
    }
    let (type_name, family) = type_family(db, s.product_type_id)?;
    if let Some(f) = s.family.filter(|f| *f != family) {
        let want = if f == GAMES { "game platform" } else { "movie format" };
        return Err(format!("{type_name} (product type {}) is not a {want}; choose one from the list", s.product_type_id));
    }
    let date = kiosk_date(&s.release_date)?;
    let rt = s.running_time.trim();
    if !rt.is_empty() && !(rt.split_once(':').is_some_and(|(h, m)| (1..=2).contains(&h.len()) && m.len() == 2 && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()))) {
        return Err(format!("runtime {rt:?} must be H:MM, e.g. 1:42"));
    }
    let (rating, rating_op) = rating_record(db, s.rating_id)?;
    if int(&rating, "product_family_id").is_some_and(|f| f != family) {
        return Err("the rating does not belong to this product family".into());
    }
    let catalog = key_set(db, "ProductCatalog");
    let image = poster.map(|p| p.name.clone()).unwrap_or_default();
    let mut ops: Vec<Op> = rating_op.into_iter().collect();
    if let Some(p) = poster {
        ops.extend(cache_op(db, p));
    }
    let result = match family {
        MOVIES => {
            if movie_prefix(s.product_type_id).is_none() {
                return Err(format!("new movies can be DVD, Blu-ray or 4K UHD, not {type_name}"));
            }
            let groups = key_set(db, "ProductGroup");
            let group_id = new_movie_group_id(&groups, &taken_ids(&catalog, in_use))?;
            let id = format_product_id(group_id, s.product_type_id, &groups, &catalog, in_use)?;
            let suffix = format_suffix(s.product_type_id);
            let long_name = format!("{title}{suffix}");
            let rec = catalog_record(id, s.product_type_id, &long_name, &format!("{}{suffix}", strip_article(title)), &image, s, &date, false);
            ops.push(kv("ProductCatalog", id.to_string(), &rec, true));
            let mut g = Rec::new();
            g.set("product_group_id", RV::int(group_id));
            g.set("product_group_name", RV::str(title));
            g.set("product_group_type_id", RV::int(1));
            g.set("product_id_list", RV::Table(Rec::from_list([RV::int(id)])));
            ops.push(kv("ProductGroup", group_id.to_string(), &g, true));
            ops.push(xref_op(id, group_id));
            PlanResult { product_id: id, group_id: Some(group_id), long_name, summary: format!("new movie {id} in new group {group_id}") }
        }
        GAMES => {
            let id = new_game_id(&taken_ids(&catalog, in_use))?;
            let long_name = format!("{title} {type_name}");
            let rec = catalog_record(id, s.product_type_id, &long_name, &long_name, &image, s, &date, true);
            ops.push(kv("ProductCatalog", id.to_string(), &rec, true));
            PlanResult { product_id: id, group_id: None, long_name, summary: format!("new game {id}") }
        }
        f => return Err(format!("product family {f} is not supported")),
    };
    check_catalog_ops(&ops)?;
    Ok(Plan { ops, result })
}

fn xref_op(product_id: i64, group_id: i64) -> Op {
    let mut x = Rec::new();
    x.set("product_id", RV::int(product_id));
    x.set("product_group_id", RV::int(group_id));
    kv("TitleRollupXREF", product_id.to_string(), &x, true)
}

/// Adds a movie format to the rollup group of `member_id`: a copy of a member's catalog record
/// (the DVD if there is one) with the new id, type and name, plus the group update and XREF.
/// `in_use`: title ids that inventory.data has records for (see [`plan_new_title`]).
pub fn plan_add_format(db: &Database, member_id: i64, type_id: i64, in_use: &HashSet<i64>) -> Res<Plan> {
    let (type_name, family) = type_family(db, type_id)?;
    if family != MOVIES || movie_prefix(type_id).is_none() {
        return Err(format!("only DVD, Blu-ray and 4K UHD can be added to a group, not {type_name}"));
    }
    let (group_id, mut group) = rollup_group(db, member_id).ok_or_else(|| format!("title {member_id} is not in a title group"))?;
    let members = group_members(&group);
    let mut sources = Vec::new();
    for m in &members {
        if let Some(r) = record(db, "ProductCatalog", &m.to_string())? {
            if int(&r, "product_type_id") == Some(type_id) {
                return Err(format!("the group already has {type_name}: title {m}"));
            }
            sources.push(r);
        }
    }
    let src = sources
        .iter()
        .find(|r| int(r, "product_type_id") == Some(DVD))
        .or_else(|| sources.first())
        .ok_or("the group has no catalog entries to copy from")?;
    let catalog = key_set(db, "ProductCatalog");
    let groups = key_set(db, "ProductGroup");
    let id = format_product_id(group_id, type_id, &groups, &catalog, in_use)?;
    let base_name = {
        let g = rbrecord::decode_str(&text_raw(&group, "product_group_name"));
        if g.trim().is_empty() { base_title(&rbrecord::decode_str(&text_raw(src, "long_name"))).to_string() } else { g }
    };
    let suffix = format_suffix(type_id);
    let long_name = format!("{base_name}{suffix}");
    let mut rec = src.clone();
    rec.set("product_id", RV::int(id));
    rec.set("product_type_id", RV::int(type_id));
    rec.set("long_name", RV::str(&long_name));
    rec.set("sort_name", RV::str(&format!("{}{suffix}", strip_article(&base_name))));
    rec.remove("disc_number");
    let mut ops = vec![kv("ProductCatalog", id.to_string(), &rec, true)];
    let mut list = group.get("product_id_list").and_then(RV::as_table).cloned().unwrap_or_default();
    list.push(RV::int(id));
    group.set("product_id_list", RV::Table(list));
    ops.push(kv("ProductGroup", group_id.to_string(), &group, false));
    ops.push(xref_op(id, group_id));
    check_catalog_ops(&ops)?;
    Ok(Plan { ops, result: PlanResult { product_id: id, group_id: Some(group_id), long_name, summary: format!("added {type_name} {id} to group {group_id}") } })
}

/// Raw (still escaped) string field.
fn text_raw(r: &Rec, k: &str) -> String {
    match r.get(k) {
        Some(RV::Str(s)) => s.clone(),
        Some(v) => v.display(),
        None => String::new(),
    }
}

fn check_catalog_ops(ops: &[Op]) -> Res<()> {
    for op in ops {
        let (Op::Insert { table: "ProductCatalog", key, values } | Op::Update { table: "ProductCatalog", key, values }) = op else { continue };
        let v = values.iter().find(|(c, _)| *c == "Value").and_then(|(_, v)| v.as_str()).ok_or("catalog op without a record")?;
        validate_catalog(key, v)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ removing (#17)

/// What `plan_remove` will take out of profile.data.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    /// (product id, long name) of every catalog entry removed
    pub titles: Vec<(i64, String)>,
    /// rollup group deleted (because it is removed or would be left empty)
    pub group_deleted: Option<(i64, String)>,
    /// rollup group kept, with the removed formats taken off its list
    pub group_updated: Option<(i64, String)>,
    /// Cache posters no remaining title uses
    pub posters: Vec<String>,
}

/// Remove one catalog entry (`whole_group` false) or the whole rollup group of `product_id`
/// (every format + the group row). Also removes TitleRollupXREF rows and posters nothing else
/// uses. A group left empty is deleted. inventory.data is not touched: barcodes for removed ids
/// stay (they no longer rent) and new titles never reuse those ids (#14). Updates come before
/// deletes (the writer refuses updates after a delete emptied a B-tree node).
pub fn plan_remove(db: &Database, product_id: i64, whole_group: bool) -> Res<(Plan, Removal)> {
    if product_id == 1139 {
        return Err("1139 Replacement Case is built into the kiosk and cannot be removed".into());
    }
    record(db, "ProductCatalog", &product_id.to_string())?.ok_or_else(|| format!("title {product_id} is not in profile.data"))?;
    let rollup = rollup_group(db, product_id);
    let targets: Vec<i64> = match (&rollup, whole_group) {
        (Some((_, g)), true) => group_members(g),
        _ => vec![product_id],
    };
    // multi-disc and other non-rollup groups are left alone: refuse rather than half-remove
    for (k, g) in records(db, "ProductGroup") {
        if int(&g, "product_group_type_id") != Some(1) && group_members(&g).iter().any(|m| targets.contains(m)) {
            return Err(format!("the title is in group {k} (type {}), which is not a format group; removing it is not supported", int(&g, "product_group_type_id").unwrap_or(0)));
        }
    }
    let mut rm = Removal::default();
    let mut updates = Vec::new();
    let mut deletes = Vec::new();
    let mut images = BTreeSet::new();
    for id in &targets {
        let Some(r) = record(db, "ProductCatalog", &id.to_string())? else { continue };
        rm.titles.push((*id, decoded(&r, "long_name")));
        let img = decoded(&r, "image_file");
        if !img.is_empty() {
            images.insert(img);
        }
        deletes.push(Op::Delete { table: "ProductCatalog", key: id.to_string() });
        if record(db, "TitleRollupXREF", &id.to_string()).ok().flatten().is_some() {
            deletes.push(Op::Delete { table: "TitleRollupXREF", key: id.to_string() });
        }
    }
    if let Some((gid, mut g)) = rollup {
        let name = rbrecord::decode_str(&text_raw(&g, "product_group_name"));
        let left: Vec<i64> = group_members(&g).into_iter().filter(|m| !targets.contains(m)).collect();
        if left.is_empty() {
            deletes.push(Op::Delete { table: "ProductGroup", key: gid.to_string() });
            rm.group_deleted = Some((gid, name));
        } else {
            g.set("product_id_list", RV::Table(Rec::from_list(left.into_iter().map(RV::int))));
            updates.push(kv("ProductGroup", gid.to_string(), &g, false));
            rm.group_updated = Some((gid, name));
        }
    }
    // posters still used by a title that stays are kept
    if !images.is_empty() {
        for (k, r) in records(db, "ProductCatalog") {
            if k.trim().parse::<i64>().is_ok_and(|id| targets.contains(&id)) {
                continue;
            }
            images.remove(&decoded(&r, "image_file"));
        }
        for img in images {
            if db.table("Cache").and_then(|t| db.find_by_key(t, &img).ok().flatten()).is_some() {
                deletes.push(Op::Delete { table: "Cache", key: img.clone() });
                rm.posters.push(img);
            }
        }
    }
    let names = rm.titles.iter().map(|(id, n)| format!("{id} {n}")).collect::<Vec<_>>().join(", ");
    let summary = match &rm.group_deleted {
        Some((gid, _)) => format!("removed {names} and group {gid}"),
        None => format!("removed {names}"),
    };
    updates.extend(deletes);
    Ok((Plan { ops: updates, result: PlanResult { product_id, group_id: rm.group_deleted.as_ref().or(rm.group_updated.as_ref()).map(|g| g.0), long_name: String::new(), summary } }, rm))
}

// ------------------------------------------------------------------ editing

pub const HIT_MOVIES: i64 = 1020;
pub const TOP_20: i64 = 1093;

/// "20240510000000" -> "2024-05-10" (empty if not a date).
fn form_date(s: &str) -> String {
    if s.len() >= 8 && s[..8].bytes().all(|b| b.is_ascii_digit()) { format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..8]) } else { String::new() }
}

fn decoded(r: &Rec, k: &str) -> String {
    match r.get(k) {
        Some(RV::Str(s)) => rbrecord::decode_str(s),
        Some(v) if !v.is_nil() => v.display(),
        _ => String::new(),
    }
}

fn str_items(r: &Rec, k: &str) -> Vec<String> {
    r.get(k).and_then(RV::as_table).map(|t| t.list().filter_map(|v| match v {
        RV::Str(s) => Some(rbrecord::decode_str(s)),
        _ => None,
    }).collect()).unwrap_or_default()
}

fn genre_ids(r: &Rec) -> Vec<i64> {
    r.get("genres").and_then(RV::as_table).map(|t| t.indexed().filter(|(_, v)| v.as_bool() == Some(true)).filter_map(|(k, _)| k.as_i64()).collect()).unwrap_or_default()
}

fn genres_value(ids: &[i64]) -> RV {
    let mut g = Rec::new();
    for id in ids.iter().collect::<BTreeSet<_>>() {
        g.push_indexed(RV::int(*id), RV::Bool(true));
    }
    RV::Table(g)
}

/// Editable view of a title (dates as YYYY-MM-DD).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TitleEdit {
    pub product_id: i64,
    pub product_type_id: i64,
    pub long_name: String,
    pub sort_name: String,
    pub running_time: String,
    pub starring: Vec<String>,
    pub directors: Vec<String>,
    pub rating_id: i64,
    pub description: String,
    pub genres: Vec<i64>,
    pub release_date: String,
    pub sort_date: String,
    pub national_street_date: String,
    /// Empty = not set (the kiosk treats a past date as "do not rent").
    pub do_not_rent_date: String,
    pub studio: String,
    pub box_office_gross: f64,
    pub sell_thru: bool,
    pub sell_thru_new: bool,
    pub closed_captioned: bool,
    pub image_file: String,
    /// Rollup group (movies); the kiosk shows the group name on the browse tile.
    pub group_id: Option<i64>,
    pub group_name: String,
    /// Any title of the group has genre 1020 or 1093.
    pub in_carousel: bool,
}

pub fn edit_data(db: &Database, product_id: i64) -> Res<TitleEdit> {
    let r = record(db, "ProductCatalog", &product_id.to_string())?.ok_or_else(|| format!("title {product_id} not found"))?;
    let group = rollup_group(db, product_id);
    let members = group.as_ref().map(|(_, g)| group_members(g)).unwrap_or_else(|| vec![product_id]);
    let mut in_carousel = false;
    for m in &members {
        if let Some(mr) = record(db, "ProductCatalog", &m.to_string())? {
            in_carousel |= genre_ids(&mr).iter().any(|g| *g == HIT_MOVIES || *g == TOP_20);
        }
    }
    Ok(TitleEdit {
        product_id,
        product_type_id: int(&r, "product_type_id").unwrap_or(0),
        long_name: decoded(&r, "long_name"),
        sort_name: decoded(&r, "sort_name"),
        running_time: decoded(&r, "running_time"),
        starring: str_items(&r, "starring"),
        directors: str_items(&r, "directors"),
        rating_id: int(&r, "rating_id").unwrap_or(0),
        description: decoded(&r, "description").replace("\r\n", "\n"),
        genres: genre_ids(&r),
        release_date: form_date(&decoded(&r, "release_date")),
        sort_date: form_date(&decoded(&r, "sort_date")),
        national_street_date: form_date(&decoded(&r, "national_street_date")),
        do_not_rent_date: form_date(&decoded(&r, "do_not_rent_date")),
        studio: decoded(&r, "studio"),
        box_office_gross: r.get("box_office_gross").and_then(RV::as_f64).unwrap_or(0.0),
        sell_thru: r.get("sell_thru").and_then(RV::as_bool).unwrap_or(false),
        sell_thru_new: r.get("sell_thru_new").and_then(RV::as_bool).unwrap_or(false),
        closed_captioned: r.get("closed_captioned").and_then(RV::as_bool).unwrap_or(false),
        image_file: decoded(&r, "image_file"),
        group_id: group.as_ref().map(|(id, _)| *id),
        group_name: group.as_ref().map(|(_, g)| decoded(g, "product_group_name")).unwrap_or_default(),
        in_carousel,
    })
}

fn set_date(r: &mut Rec, k: &str, v: &str, required: bool) -> Res<()> {
    if v.trim().is_empty() {
        if required {
            return Err(format!("{k} is required"));
        }
        r.remove(k);
        return Ok(());
    }
    r.set(k, RV::str(&kiosk_date(v)?));
    Ok(())
}

fn runtime_ok(rt: &str) -> bool {
    rt.is_empty() || rt.split_once(':').is_some_and(|(h, m)| (1..=2).contains(&h.len()) && m.len() == 2 && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()))
}

/// Shared fields of an edit applied to one catalog record (names are set by the caller).
fn apply_shared(r: &mut Rec, e: &TitleEdit, family: i64, image: Option<&str>) -> Res<()> {
    if let Some(img) = image {
        r.set("image_file", RV::str(img));
    }
    r.set("running_time", RV::str(e.running_time.trim()));
    if family == MOVIES {
        r.set("starring", str_list(&e.starring));
        r.set("directors", str_list(&e.directors));
        r.set("studio", RV::str(e.studio.trim()));
        r.set("box_office_gross", num(e.box_office_gross));
    }
    r.set("rating_id", RV::int(e.rating_id));
    r.set("description", RV::str(&e.description.replace("\r\n", "\n").replace('\n', "\r\n")));
    r.set("genres", genres_value(&e.genres));
    set_date(r, "release_date", &e.release_date, true)?;
    set_date(r, "sort_date", if e.sort_date.trim().is_empty() { &e.release_date } else { &e.sort_date }, true)?;
    set_date(r, "national_street_date", &e.national_street_date, false)?;
    set_date(r, "do_not_rent_date", &e.do_not_rent_date, false)?;
    r.set("sell_thru", RV::Bool(e.sell_thru));
    r.set("sell_thru_new", RV::Bool(e.sell_thru_new));
    r.set("closed_captioned", RV::Bool(e.closed_captioned));
    Ok(())
}

/// Saves the editable fields; every other field of the record is kept as it is. With
/// `all_formats`, the shared fields (everything except the names) go to every title of the
/// group, and each format's name becomes the base title + its format suffix.
pub fn plan_edit_title(db: &Database, e: &TitleEdit, poster: Option<&Poster>, all_formats: bool) -> Res<Plan> {
    let id = e.product_id;
    let r = record(db, "ProductCatalog", &id.to_string())?.ok_or_else(|| format!("title {id} not found"))?;
    let family = type_family(db, int(&r, "product_type_id").unwrap_or(0)).map(|t| t.1).unwrap_or(MOVIES);
    if e.long_name.trim().is_empty() || e.sort_name.trim().is_empty() {
        return Err("title and sort name are required".into());
    }
    let rt = e.running_time.trim();
    if family == MOVIES && !runtime_ok(rt) {
        return Err(format!("runtime {rt:?} must be H:MM, e.g. 1:42"));
    }
    let (_, rating_op) = rating_record(db, e.rating_id)?;
    let mut ops: Vec<Op> = rating_op.into_iter().collect();
    if let Some(p) = poster {
        ops.extend(cache_op(db, p));
    }
    let image = poster.map(|p| p.name.as_str());
    let group = rollup_group(db, id);
    let members: Vec<i64> = match (&group, all_formats) {
        (Some((_, g)), true) => group_members(g),
        _ => vec![id],
    };
    let base_long = base_title(e.long_name.trim()).to_string();
    let base_sort = base_title(e.sort_name.trim()).to_string();
    for m in &members {
        let Some(mut mr) = record(db, "ProductCatalog", &m.to_string())? else { continue };
        apply_shared(&mut mr, e, family, image)?;
        if *m == id {
            mr.set("long_name", RV::str(e.long_name.trim()));
            mr.set("sort_name", RV::str(e.sort_name.trim()));
        } else {
            let suffix = format_suffix(int(&mr, "product_type_id").unwrap_or(0));
            mr.set("long_name", RV::str(&format!("{base_long}{suffix}")));
            mr.set("sort_name", RV::str(&format!("{base_sort}{suffix}")));
        }
        ops.push(kv("ProductCatalog", m.to_string(), &mr, false));
    }
    if let Some((gid, mut g)) = group {
        let name = e.group_name.trim();
        if !name.is_empty() && name != decoded(&g, "product_group_name") {
            g.set("product_group_name", RV::str(name));
            ops.push(kv("ProductGroup", gid.to_string(), &g, false));
        }
    }
    check_catalog_ops(&ops)?;
    let what = if members.len() > 1 { format!("edited title {id} and {} other format(s)", members.len() - 1) } else { format!("edited title {id}") };
    Ok(Plan { ops, result: PlanResult { product_id: id, group_id: None, long_name: e.long_name.trim().to_string(), summary: what } })
}

/// Moves a title's group to the front of the carousel order (sort_date = today on every format).
pub fn plan_carousel_front(db: &Database, product_id: i64, today: &str) -> Res<Plan> {
    let members = match rollup_group(db, product_id) {
        Some((_, g)) => group_members(&g),
        None => vec![product_id],
    };
    let mut ops = Vec::new();
    for m in &members {
        let Some(mut r) = record(db, "ProductCatalog", &m.to_string())? else { continue };
        r.set("sort_date", RV::str(&kiosk_date(today)?));
        ops.push(kv("ProductCatalog", m.to_string(), &r, false));
    }
    check_catalog_ops(&ops)?;
    Ok(Plan { ops, result: PlanResult { product_id, group_id: None, long_name: String::new(), summary: format!("title {product_id} moved to the front of the carousel") } })
}

/// Kiosk carousel order: is `a` shown before `b`? (newest sort date, then box office, then
/// sort name, all descending; the same order as `carousel_view`).
fn carousel_before(a: (&str, f64, &str), b: (&str, f64, &str)) -> bool {
    use std::cmp::Ordering::*;
    match a.0.cmp(b.0) {
        Greater => true,
        Less => false,
        Equal => match a.1.partial_cmp(&b.1).unwrap_or(Equal) {
            Greater => true,
            Less => false,
            Equal => a.2.to_lowercase() > b.2.to_lowercase(),
        },
    }
}

/// New sort keys (yyyyMMddHHmmss) that move the row at `index` of one carousel list (rows as
/// (sort key, box office, name), in kiosk order) one place up or down. Rows below the swapped
/// pair keep their keys; the upper one of the pair, and rows above it only where needed, get
/// the key of the row below them plus a second. Returns (index, new key) for each changed row.
fn carousel_step_keys(rows: &[(String, f64, String)], index: usize, up: bool) -> Res<Vec<(usize, String)>> {
    if index >= rows.len() {
        return Err("title is not in this carousel list".into());
    }
    let top = match (up, index) {
        (true, 0) => return Err("already first in its list".into()),
        (true, i) => i - 1,
        (false, i) if i + 1 >= rows.len() => return Err("already last in its list".into()),
        (false, i) => i,
    };
    // the wanted order (indexes into rows), with its keys
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.swap(top, top + 1);
    let mut keys: Vec<String> = order.iter().map(|&i| rows[i].0.clone()).collect();
    let plus_second = |k: &str| -> Res<String> {
        let t = chrono::NaiveDateTime::parse_from_str(k, "%Y%m%d%H%M%S").map_err(|e| format!("sort date {k:?}: {e}"))?;
        Ok((t + chrono::Duration::seconds(1)).format("%Y%m%d%H%M%S").to_string())
    };
    let mut changed = Vec::new();
    for j in (0..=top).rev() {
        let (a, b) = (&rows[order[j]], &rows[order[j + 1]]);
        if j < top && carousel_before((&keys[j], a.1, &a.2), (&keys[j + 1], b.1, &b.2)) {
            break; // the rest above is unchanged and already in order
        }
        keys[j] = plus_second(&keys[j + 1])?;
        changed.push((order[j], keys[j].clone()));
    }
    Ok(changed)
}

/// Moves a title's group one place up or down within its carousel list (Hit Movies or Top 20)
/// by rewriting sort dates (see `carousel_step_keys`) on every format of the groups it changes.
pub fn plan_carousel_move(db: &Database, product_id: i64, up: bool) -> Res<Plan> {
    let view = carousel_view(db);
    let row = view.flagged.iter().find(|r| r.product_id == product_id || r.formats.iter().any(|f| f.product_id == product_id)).ok_or("title is not in the carousel")?;
    let hit = row.genre_ids.contains(&HIT_MOVIES);
    let list: Vec<&GroupRow> = view.flagged.iter().filter(|r| r.genre_ids.contains(&HIT_MOVIES) == hit).collect();
    let index = list.iter().position(|r| r.key == row.key).ok_or("title is not in the carousel")?;
    let rows: Vec<(String, f64, String)> = list.iter().map(|r| (r.sort_key.clone(), r.box_office_gross, r.name.clone())).collect();
    let name = if hit { "Hit Movies" } else { "Top 20" };
    let changed = carousel_step_keys(&rows, index, up).map_err(|e| format!("{}: {e} ({name})", row.name))?;
    let mut ops = Vec::new();
    for (i, key) in changed {
        let members = match rollup_group(db, list[i].product_id) {
            Some((_, g)) => group_members(&g),
            None => vec![list[i].product_id],
        };
        for m in &members {
            let Some(mut r) = record(db, "ProductCatalog", &m.to_string())? else { continue };
            r.set("sort_date", RV::str(&kiosk_date(&key)?));
            ops.push(kv("ProductCatalog", m.to_string(), &r, false));
        }
    }
    check_catalog_ops(&ops)?;
    let dir = if up { "up" } else { "down" };
    Ok(Plan { ops, result: PlanResult { product_id, group_id: None, long_name: String::new(), summary: format!("title {product_id} moved {dir} in the carousel") } })
}

// ------------------------------------------------------------------ title list (one row per title)

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRef {
    pub product_id: i64,
    pub product_type_id: i64,
    pub type_name: String,
}

/// One row per title as the kiosk shows it: a movie rollup group (all its formats), or a
/// title that is in no group (games, a few movies).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRow {
    /// "g<group id>" or "t<product id>"
    pub key: String,
    pub group_id: Option<i64>,
    /// The kiosk's primary title of the group (DVD for movies, Xbox 360 for games, else first).
    pub product_id: i64,
    pub name: String,
    pub family: i64,
    pub formats: Vec<FormatRef>,
    pub rating: String,
    pub release_date: String,
    pub studio: String,
    pub genres: String,
    pub genre_ids: Vec<i64>,
    pub running_time: String,
    pub image_file: String,
    pub sort_date: String,
    /// Raw yyyyMMddHHmmss sort date: the kiosk orders by the full timestamp.
    #[serde(skip)]
    pub sort_key: String,
    pub box_office_gross: f64,
    /// Primary title has genre 1020 / 1093 (what the kiosk checks).
    pub carousel: bool,
    /// The carousel genre is on some format but not on the primary (the kiosk ignores it).
    pub carousel_mismatch: bool,
    /// Kiosk-visible problems: no poster, new for sale, do-not-rent date passed.
    pub carousel_blockers: Vec<String>,
}

struct TitleInfo {
    rec: Rec,
    type_id: i64,
}

pub fn group_rows(db: &Database) -> Vec<GroupRow> {
    let lk = lookups(db);
    let type_name: HashMap<i64, (String, i64)> = lk.types.iter().map(|t| (t.id, (t.name.clone(), t.family))).collect();
    let rating: HashMap<i64, String> = lk.ratings.iter().map(|r| (r.id, r.name.clone())).collect();
    let genre_name: HashMap<i64, String> = records(db, "Genres").into_iter().filter_map(|(_, r)| Some((int(&r, "genre_id")?, decoded(&r, "genre_name")))).collect();
    let titles: HashMap<i64, TitleInfo> = records(db, "ProductCatalog")
        .into_iter()
        .filter_map(|(k, r)| {
            let id = k.parse().ok()?;
            let type_id = int(&r, "product_type_id").unwrap_or(0);
            Some((id, TitleInfo { rec: r, type_id }))
        })
        .collect();
    let mut grouped: HashSet<i64> = HashSet::new();
    let mut rows = Vec::new();
    let today = chrono::Local::now().format("%Y%m%d%H%M%S").to_string();
    let make = |key: String, group_id: Option<i64>, name: Option<String>, ids: &[i64]| -> Option<GroupRow> {
        let members: Vec<(i64, &TitleInfo)> = ids.iter().filter_map(|i| titles.get(i).map(|t| (*i, t))).collect();
        let (pid, primary) = *members
            .iter()
            .find(|(_, t)| t.type_id == DVD)
            .or_else(|| members.iter().find(|(_, t)| t.type_id == 3))
            .or_else(|| members.first())?;
        let r = &primary.rec;
        let has_flag = |t: &TitleInfo| genre_ids(&t.rec).iter().any(|g| *g == HIT_MOVIES || *g == TOP_20);
        let carousel = has_flag(primary);
        let mut blockers = Vec::new();
        if decoded(r, "image_file").is_empty() {
            blockers.push("no poster".to_string());
        }
        if r.get("sell_thru_new").and_then(RV::as_bool) == Some(true) {
            blockers.push("marked new for sale".to_string());
        }
        let dnr = decoded(r, "do_not_rent_date");
        if !dnr.is_empty() && dnr.as_str() <= today.as_str() {
            blockers.push("do-not-rent date has passed".to_string());
        }
        let mut formats: Vec<FormatRef> = members
            .iter()
            .map(|(i, t)| FormatRef { product_id: *i, product_type_id: t.type_id, type_name: type_name.get(&t.type_id).map(|x| x.0.clone()).unwrap_or_default() })
            .collect();
        formats.sort_by_key(|f| match f.product_type_id {
            DVD => 0,
            BLURAY => 1,
            UHD => 2,
            x => 10 + x,
        });
        let gnames: Vec<String> = genre_ids(r).iter().map(|g| genre_name.get(g).cloned().unwrap_or_else(|| g.to_string())).collect();
        Some(GroupRow {
            key,
            group_id,
            product_id: pid,
            name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| decoded(r, "long_name")),
            family: type_name.get(&primary.type_id).map(|x| x.1).unwrap_or(MOVIES),
            formats,
            rating: int(r, "rating_id").and_then(|i| rating.get(&i).cloned()).unwrap_or_default(),
            release_date: form_date(&decoded(r, "release_date")),
            studio: decoded(r, "studio"),
            genres: gnames.join(", "),
            genre_ids: genre_ids(r),
            running_time: decoded(r, "running_time"),
            image_file: decoded(r, "image_file"),
            sort_date: form_date(&decoded(r, "sort_date")),
            sort_key: format!("{:0<14}", decoded(r, "sort_date")),
            box_office_gross: r.get("box_office_gross").and_then(RV::as_f64).unwrap_or(0.0),
            carousel,
            carousel_mismatch: !carousel && members.iter().any(|(_, t)| has_flag(t)),
            carousel_blockers: blockers,
        })
    };
    for (k, g) in records(db, "ProductGroup") {
        if int(&g, "product_group_type_id") != Some(1) {
            continue;
        }
        let gid: i64 = k.parse().unwrap_or(0);
        let ids = group_members(&g);
        if let Some(row) = make(format!("g{gid}"), Some(gid), Some(decoded(&g, "product_group_name")), &ids) {
            grouped.extend(ids);
            rows.push(row);
        }
    }
    for (id, _) in titles.iter() {
        if !grouped.contains(id) {
            rows.extend(make(format!("t{id}"), None, None, &[*id]));
        }
    }
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    rows
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarouselView {
    /// Titles flagged for the carousel (genre 1020 first, then 1093), in the order the kiosk
    /// would show them if they are in stock.
    pub flagged: Vec<GroupRow>,
    /// Action & Adventure titles the kiosk uses to fill the remaining places, in order.
    pub fill: Vec<GroupRow>,
    pub max_items: usize,
    pub min_items: usize,
}

/// The kiosk's carousel selection (KioskProductView.GetCarouselProducts), minus the stock check
/// the app cannot make: movies only, ordered by sort date, box office, sort name (descending);
/// first genre 1020, then 1093, then 1000 to fill up to 11; hidden below 9 titles in stock.
pub fn carousel_view(db: &Database) -> CarouselView {
    let mut movies: Vec<GroupRow> = group_rows(db).into_iter().filter(|r| r.family == MOVIES && r.product_id != 1139).collect();
    let digital_only = |r: &GroupRow| r.formats.iter().all(|f| f.product_type_id == 17);
    movies.retain(|r| !digital_only(r));
    movies.sort_by(|a, b| {
        b.sort_key.cmp(&a.sort_key).then(b.box_office_gross.partial_cmp(&a.box_office_gross).unwrap_or(std::cmp::Ordering::Equal)).then(b.name.to_lowercase().cmp(&a.name.to_lowercase()))
    });
    let mut flagged = Vec::new();
    let mut seen = HashSet::new();
    for g in [HIT_MOVIES, TOP_20] {
        for r in &movies {
            if !seen.contains(&r.key) && r.genre_ids.contains(&g) {
                seen.insert(r.key.clone());
                flagged.push(r.clone());
            }
        }
    }
    let fill = movies.iter().filter(|r| !seen.contains(&r.key) && r.carousel_blockers.is_empty() && r.genre_ids.contains(&1000)).take(11).cloned().collect();
    CarouselView { flagged, fill, max_items: 11, min_items: 9 }
}

/// Legacy carousel feature for a title's whole group: add = genre 1020 + sort_date today on
/// every title of the group; remove = drop 1020 / 1093 and restore sort_date = release_date.
pub fn plan_carousel(db: &Database, product_id: i64, add: bool, today: &str) -> Res<Plan> {
    let (group_id, members) = match rollup_group(db, product_id) {
        Some((gid, g)) => (Some(gid), group_members(&g)),
        None => (None, vec![product_id]),
    };
    let mut ops = Vec::new();
    for m in &members {
        let Some(mut r) = record(db, "ProductCatalog", &m.to_string())? else { continue };
        let mut genres: Vec<i64> = genre_ids(&r).into_iter().filter(|g| *g != HIT_MOVIES && *g != TOP_20).collect();
        if add {
            genres.push(HIT_MOVIES);
            r.set("sort_date", RV::str(&kiosk_date(today)?));
        } else {
            let rel = decoded(&r, "release_date");
            if !rel.is_empty() {
                r.set("sort_date", RV::str(&rel));
            }
        }
        r.set("genres", genres_value(&genres));
        ops.push(kv("ProductCatalog", m.to_string(), &r, false));
    }
    check_catalog_ops(&ops)?;
    let what = if add { "added to" } else { "removed from" };
    let target = group_id.map(|g| format!("group {g}")).unwrap_or_else(|| format!("title {product_id}"));
    Ok(Plan { ops, result: PlanResult { product_id, group_id, long_name: String::new(), summary: format!("{target} {what} the carousel") } })
}

// ------------------------------------------------------------------ duplicates, labels

/// Year (first 4 digits) of a stored kiosk date, or "".
fn year_of(r: &Rec) -> String {
    let d = decoded(r, "release_date");
    if d.len() >= 4 && d[..4].bytes().all(|b| b.is_ascii_digit()) { d[..4].to_string() } else { String::new() }
}

/// "The Enforcer (1976)" for messages; `None` if profile.data has no catalog entry for `id`.
pub fn title_label(db: &Database, id: i64) -> Option<String> {
    let r = record(db, "ProductCatalog", &id.to_string()).ok()??;
    let name = decoded(&r, "long_name");
    let y = year_of(&r);
    Some(if y.is_empty() { name } else { format!("{name} ({y})") })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Duplicate {
    pub product_id: i64,
    pub label: String,
}

/// Existing titles that look like the one about to be created (#7): same family, same year and
/// the same name. Movies compare the name without its format suffix, so the same movie in another
/// group is reported too (it should get a format added instead); games compare the full name,
/// which includes the platform.
pub fn find_duplicates(db: &Database, product_type_id: i64, title: &str, release_date: &str) -> Res<Vec<Duplicate>> {
    let title = title.trim();
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let (type_name, family) = type_family(db, product_type_id)?;
    let year: String = release_date.chars().filter(|c| c.is_ascii_digit()).take(4).collect();
    let want = if family == GAMES { format!("{title} {type_name}") } else { title.to_string() };
    let mut families: HashMap<i64, i64> = HashMap::new();
    let mut out: Vec<Duplicate> = records(db, "ProductCatalog")
        .into_iter()
        .filter_map(|(k, r)| {
            let id: i64 = k.trim().parse().ok()?;
            let t = int(&r, "product_type_id")?;
            let f = *families.entry(t).or_insert_with(|| type_family(db, t).map(|x| x.1).unwrap_or(0));
            if f != family {
                return None;
            }
            let name = decoded(&r, "long_name");
            let cmp = if family == GAMES { name.as_str() } else { base_title(&name) };
            let y = year_of(&r);
            (cmp.eq_ignore_ascii_case(&want) && (year.len() < 4 || y.is_empty() || y == year))
                .then(|| Duplicate { product_id: id, label: if y.is_empty() { name.clone() } else { format!("{name} ({y})") } })
        })
        .collect();
    out.sort_by_key(|d| d.product_id);
    Ok(out)
}

// ------------------------------------------------------------------ posters

/// Poster file -> 262x370 JPEG named by its SHA-1 (uppercase hex + ".jpg", the legacy naming).
/// A changed poster therefore always gets a new name, which the kiosk needs: it never overwrites
/// an image file it has already extracted.
pub fn poster_from_bytes(bytes: &[u8]) -> Res<Poster> {
    use sha1::{Digest, Sha1};
    let img = image::load_from_memory(bytes).map_err(|e| format!("not a readable image: {e}"))?;
    let img = img.resize_exact(262, 370, image::imageops::FilterType::Lanczos3).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&img).map_err(|e| e.to_string())?;
    let name = format!("{}.jpg", Sha1::digest(&jpeg).iter().map(|b| format!("{b:02X}")).collect::<String>());
    Ok(Poster { name, jpeg })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        let groups: HashSet<i64> = [200000, 200001].into();
        let catalog: HashSet<i64> = [300002, 400003].into();
        let none = HashSet::new();
        assert_eq!(new_movie_group_id(&groups, &catalog).unwrap(), 200004);
        assert_eq!(format_product_id(212345, BLURAY, &groups, &catalog, &none).unwrap(), 412345);
        assert!(format_product_id(200002, DVD, &groups, &catalog, &none).is_err());
        let legacy: HashSet<i64> = [1000, 1001].into();
        assert_eq!(format_product_id(1500, UHD, &legacy, &[1002].into(), &none).unwrap(), 1003);
        assert_eq!(new_game_id(&[500000].into()).unwrap(), 500001);
        assert!(format_product_id(212345, 3, &groups, &catalog, &none).is_err());
        // #14: ids that inventory.data still points to are never handed out
        let inv: HashSet<i64> = [300004, 1003, 500001].into();
        assert_eq!(new_movie_group_id(&groups, &taken_ids(&catalog, &inv)).unwrap(), 200005);
        let e = format_product_id(200004, DVD, &groups, &catalog, &inv).unwrap_err();
        assert!(e.contains("inventory.data still has discs"), "{e}");
        assert_eq!(format_product_id(1500, UHD, &legacy, &[1002].into(), &inv).unwrap(), 1004);
        assert_eq!(new_game_id(&taken_ids(&[500000].into(), &inv)).unwrap(), 500002);
    }

    #[test]
    fn names_and_dates() {
        assert_eq!(strip_article("The Matrix"), "Matrix");
        assert_eq!(strip_article("Anaconda"), "Anaconda");
        assert_eq!(strip_article("A"), "A");
        assert_eq!(kiosk_date("2024-02-29").unwrap(), "20240229000000");
        assert!(kiosk_date("2023-02-29").is_err());
        assert!(kiosk_date("2024-13-01").is_err());
        assert!(check_date("20240510250000").is_err());
        assert!(check_date("20240510").is_ok());
        assert_eq!(base_title("Dune (Blu-ray)"), "Dune");
    }

    #[test]
    fn validation_matches_kiosk_rules() {
        let ok = r#"{ product_id = 5 , sort_name = "x" , release_date = "20240510000000" , rating_id = 7 }"#;
        assert!(validate_catalog("5", ok).is_ok());
        assert!(validate_catalog("6", ok).is_err());
        assert!(validate_catalog("5", &ok.replace("20240510000000", "2024-05-10")).is_err());
        assert!(validate_catalog("5", &ok.replace("rating_id = 7", r#"rating_id = "PG""#)).is_err());
        assert!(validate_catalog("5", &ok.replace(r#"sort_name = "x""#, r#"sort_name = """#)).is_err());
    }

    #[test]
    fn type_warnings() {
        assert!(type_warning(1, MOVIES).is_none());
        assert!(type_warning(20, GAMES).unwrap().contains("DVD"));
        assert!(type_warning(22, MOVIES).unwrap().contains("DVD"));
        assert!(type_warning(4, GAMES).unwrap().contains("never shows"));
        assert!(type_warning(18, GAMES).is_none());
    }

    #[test]
    fn poster_is_262x370_jpeg_named_by_hash() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(500, 750, image::Rgb([200, 30, 30]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = poster_from_bytes(&png).unwrap();
        let back = image::load_from_memory(&p.jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (262, 370));
        assert!(p.name.ends_with(".jpg") && p.name.len() == 44 && p.name[..40].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
    }

    #[test]
    fn group_rows_and_carousel_on_sample() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = Database::open(&path).unwrap();
        let rows = group_rows(&db);
        let n_titles: usize = rows.iter().map(|r| r.formats.len()).sum();
        eprintln!("{} rows for {} catalog entries", rows.len(), n_titles);
        assert!(n_titles >= 11695);
        let ds = rows.iter().find(|r| r.group_id == Some(2175)).unwrap();
        assert_eq!((ds.product_id, ds.name.as_str()), (1000, "Doctor Strange"));
        let c = carousel_view(&db);
        eprintln!("carousel: {} flagged; first: {:?}", c.flagged.len(), c.flagged.iter().take(3).map(|r| (&r.name, &r.sort_date)).collect::<Vec<_>>());
        assert!(!c.flagged.is_empty() && c.flagged.len() <= 75);
        assert!(c.flagged.windows(2).take(5).all(|w| w[0].sort_date >= w[1].sort_date) || c.flagged.len() < 2);
    }

    /// Applies carousel_step_keys and returns the names in the new kiosk order.
    fn step(rows: &[(&str, f64, &str)], index: usize, up: bool) -> (Vec<String>, usize) {
        let mut rows: Vec<(String, f64, String)> = rows.iter().map(|(k, g, n)| (k.to_string(), *g, n.to_string())).collect();
        let changed = carousel_step_keys(&rows, index, up).unwrap();
        for (i, k) in &changed {
            rows[*i].0 = k.clone();
        }
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| if carousel_before((&a.0, a.1, &a.2), (&b.0, b.1, &b.2)) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater });
        (sorted.into_iter().map(|r| r.2).collect(), changed.len())
    }

    #[test]
    fn carousel_step_moves_one_place() {
        let rows = [("20261201000000", 0.0, "A"), ("20261115000000", 0.0, "B"), ("20261101000000", 0.0, "C"), ("20261001000000", 0.0, "D")];
        assert_eq!(step(&rows, 2, true), (vec!["A".into(), "C".into(), "B".into(), "D".into()], 1));
        assert_eq!(step(&rows, 1, false), (vec!["A".into(), "C".into(), "B".into(), "D".into()], 1));
        assert_eq!(step(&rows, 1, true), (vec!["B".into(), "A".into(), "C".into(), "D".into()], 1));
        assert_eq!(step(&rows, 3, true).0, ["A", "B", "D", "C"]);
        assert!(carousel_step_keys(&rows.iter().map(|(k, g, n)| (k.to_string(), *g, n.to_string())).collect::<Vec<_>>(), 0, true).is_err());
        assert!(carousel_step_keys(&rows.iter().map(|(k, g, n)| (k.to_string(), *g, n.to_string())).collect::<Vec<_>>(), 3, false).is_err());
    }

    #[test]
    fn carousel_step_handles_ties() {
        // same sort date throughout (ordered by box office): moving C up must not pass A
        let rows = [("20261101000000", 30.0, "A"), ("20261101000000", 20.0, "B"), ("20261101000000", 10.0, "C")];
        let (order, changed) = step(&rows, 2, true);
        assert_eq!(order, ["A", "C", "B"]);
        assert_eq!(changed, 2, "A is bumped a second above C");
        // keys one second apart: bumping C ties with A, so A moves up too
        let rows = [("20261101000002", 0.0, "A"), ("20261101000001", 0.0, "B"), ("20261101000000", 0.0, "C")];
        assert_eq!(step(&rows, 2, true).0, ["A", "C", "B"]);
        // day rollover
        let rows = [("20261231235959", 0.0, "A"), ("20261231235959", 0.0, "B")];
        assert_eq!(step(&rows, 0, false).0, ["B", "A"]);
    }

    #[test]
    fn carousel_move_on_sample() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = Database::open(&path).unwrap();
        let c = carousel_view(&db);
        let hit: Vec<&GroupRow> = c.flagged.iter().filter(|r| r.genre_ids.contains(&HIT_MOVIES)).collect();
        if hit.len() < 2 {
            return;
        }
        let p = plan_carousel_move(&db, hit[1].product_id, true).unwrap();
        assert!(!p.ops.is_empty());
        assert!(plan_carousel_move(&db, hit[0].product_id, true).unwrap_err().contains("already first"));
    }

    #[test]
    fn edit_and_carousel_on_sample() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = Database::open(&path).unwrap();
        let mut e = edit_data(&db, 1000).unwrap();
        assert_eq!(e.long_name, "Doctor Strange");
        assert!(e.group_id.is_some());
        e.do_not_rent_date = "2030-01-01".into();
        e.group_name = "Doctor Strange (2016)".into();
        let p = plan_edit_title(&db, &e, None, false).unwrap();
        assert_eq!(p.ops.len(), 2);
        let Op::Update { values, .. } = &p.ops[0] else { panic!() };
        let v = values[0].1.as_str().unwrap();
        assert!(v.contains(r#"do_not_rent_date = "20300101000000""#) && v.contains("closed_captioned"), "{v}");
        let c = plan_carousel(&db, 1000, true, "2026-11-24").unwrap();
        let Op::Update { values, .. } = &c.ops[0] else { panic!() };
        let v = values[0].1.as_str().unwrap();
        assert!(v.contains("[1020] = true") && v.contains(r#"sort_date = "20261124000000""#), "{v}");
        let c = plan_carousel(&db, 1000, false, "2026-11-24").unwrap();
        let Op::Update { values, .. } = &c.ops[0] else { panic!() };
        assert!(!values[0].1.as_str().unwrap().contains("[1020]"));
    }

    /// Plans against the sample profile.data (VISTADB_SAMPLE).
    #[test]
    fn plans_on_sample() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = Database::open(&path).unwrap();
        // Doctor Strange 1000 is in a rollup group; add 4K
        let (gid, _) = rollup_group(&db, 1000).unwrap();
        let p = plan_add_format(&db, 1000, UHD, &HashSet::new()).unwrap();
        assert_eq!(p.result.group_id, Some(gid));
        assert!(p.result.long_name.ends_with(" (4K UHD)"), "{}", p.result.long_name);
        assert_eq!(p.ops.len(), 3);
        let spec = TitleSpec {
            product_type_id: BLURAY,
            title: "The Test Movie".into(),
            running_time: "1:42".into(),
            starring: vec!["A".into(), "B \"Q\"".into()],
            rating_id: 7,
            description: "Line 1\nLine 2".into(),
            genres: vec![1004, 1000],
            release_date: "2024-05-10".into(),
            studio: "Studio".into(),
            box_office_gross: 12.3456,
            ..Default::default()
        };
        let p = plan_new_title(&db, &spec, None, &HashSet::new()).unwrap();
        assert_eq!(p.result.long_name, "The Test Movie (Blu-ray)");
        let id = p.result.product_id;
        assert!((400_000..500_000).contains(&id));
        let Op::Insert { values, .. } = &p.ops[0] else { panic!() };
        let v = values[1].1.as_str().unwrap();
        assert!(v.starts_with(&format!("{{ product_id = {id} , stars = 1 , running_time = \"1:42\" , starring = {{ \"A\" , \"B \\\"Q\\\"\" }}")), "{v}");
        assert!(v.contains(r#"sort_name = "Test Movie (Blu-ray)""#) && v.contains(r#"genres = { [1000] = true , [1004] = true }"#) && v.contains("box_office_gross = 12.346"), "{v}");
        let game = TitleSpec { product_type_id: 18, title: "Game".into(), rating_id: 15, release_date: "2020-01-01".into(), ..Default::default() };
        let p = plan_new_title(&db, &game, None, &HashSet::new()).unwrap();
        assert_eq!(p.result.long_name, "Game Nintendo Switch");
        // #17: remove one format / the whole group, applied to a copy and read back
        let (gid, members) = records(&db, "ProductGroup")
            .into_iter()
            .filter(|(_, g)| int(g, "product_group_type_id") == Some(1))
            .map(|(k, g)| (k.parse::<i64>().unwrap(), group_members(&g)))
            .find(|(_, m)| m.len() >= 2 && m.iter().all(|id| record(&db, "ProductCatalog", &id.to_string()).unwrap().is_some()))
            .unwrap();
        let first = members[0];
        let (one, rm1) = plan_remove(&db, first, false).unwrap();
        assert_eq!(rm1.titles.len(), 1);
        assert_eq!(rm1.group_updated.as_ref().map(|g| g.0), Some(gid));
        assert!(matches!(one.ops[0], Op::Update { table: "ProductGroup", .. }), "updates first");
        let (all, rm2) = plan_remove(&db, first, true).unwrap();
        assert_eq!(rm2.titles.len(), members.len());
        assert_eq!(rm2.group_deleted.as_ref().map(|g| g.0), Some(gid));
        assert!(plan_remove(&db, 1139, false).is_err());
        let tmp = std::env::temp_dir().join(format!("rbtm-remove-{}.data", std::process::id()));
        for plan in [&one, &all] {
            std::fs::copy(&path, &tmp).unwrap();
            let changes = {
                let db2 = Database::open(&tmp).unwrap();
                let mut tx = db2.begin_write();
                for op in &plan.ops {
                    match op {
                        Op::Update { table, key, values } => tx.update(table, key, values).unwrap(),
                        Op::Delete { table, key } => tx.delete(table, key).unwrap(),
                        Op::Insert { .. } => unreachable!(),
                    }
                }
                tx.finish()
            };
            vistadb3::apply(&tmp, &changes).unwrap();
            let db2 = Database::open(&tmp).unwrap();
            assert!(record(&db2, "ProductCatalog", &first.to_string()).unwrap().is_none());
            let left = rollup_group(&db2, members[1]);
            if std::ptr::eq(plan, &one) {
                assert_eq!(group_members(&left.unwrap().1), members[1..].to_vec());
            } else {
                assert!(left.is_none() && record(&db2, "ProductGroup", &gid.to_string()).unwrap().is_none());
            }
            assert!(db2.verify_reencode().unwrap().1.is_empty());
        }
        let _ = std::fs::remove_file(&tmp);
        // #8: GAME_PLATFORMS ids and names match Redbox's ProductType table
        for p in &GAME_PLATFORMS {
            assert_eq!(type_family(&db, p.type_id).unwrap(), (p.name.to_string(), GAMES), "{}", p.name);
        }
        assert_eq!(p.ops.len(), 1);
        // #24: Redbox's profile.data has no AO row; the lists offer it and the first AO title adds it
        assert!(record(&db, "ProductRating", "20").unwrap().is_none());
        assert!(lookups(&db).ratings.iter().any(|c| (c.id, c.name.as_str(), c.family) == (20, "AO", GAMES)));
        let ao = TitleSpec { rating_id: 20, ..game.clone() };
        let p = plan_new_title(&db, &ao, None, &HashSet::new()).unwrap();
        let Op::Insert { table: "ProductRating", key, values } = &p.ops[0] else { panic!("{:?}", p.ops) };
        assert_eq!((key.as_str(), values[1].1.as_str()), ("20", Some(AO_RATING)));
        assert!(matches!(p.ops[1], Op::Insert { table: "ProductCatalog", .. }) && p.ops.len() == 2);
        let tmp = std::env::temp_dir().join(format!("rbtm-ao-{}.data", std::process::id()));
        std::fs::copy(&path, &tmp).unwrap();
        let changes = {
            let db2 = Database::open(&tmp).unwrap();
            let mut tx = db2.begin_write();
            for op in &p.ops {
                let Op::Insert { table, values, .. } = op else { unreachable!() };
                tx.insert(table, values).unwrap();
            }
            tx.finish()
        };
        vistadb3::apply(&tmp, &changes).unwrap();
        let db2 = Database::open(&tmp).unwrap();
        let row = record(&db2, "ProductRating", "20").unwrap().unwrap();
        assert_eq!((text(&row, "name"), int(&row, "product_family_id")), ("AO".to_string(), Some(GAMES)));
        assert_eq!(lookups(&db2).ratings.iter().filter(|c| c.id == 20).count(), 1);
        let again = plan_new_title(&db2, &ao, None, &HashSet::new()).unwrap();
        assert!(!again.ops.iter().any(|o| matches!(o, Op::Insert { table: "ProductRating", .. })));
        assert!(db2.verify_reencode().unwrap().1.is_empty());
        let _ = std::fs::remove_file(&tmp);
        assert!(plan_new_title(&db, &TitleSpec { rating_id: 20, ..spec.clone() }, None, &HashSet::new()).unwrap_err().contains("product family"));
        assert!(plan_new_title(&db, &TitleSpec { rating_id: 9, ..game.clone() }, None, &HashSet::new()).unwrap_err().contains("unknown rating 9"));
        // #15: a game type sent for a movie (or the other way round) is refused when family is given
        let wrong = TitleSpec { family: Some(MOVIES), ..game.clone() };
        assert!(plan_new_title(&db, &wrong, None, &HashSet::new()).unwrap_err().contains("not a movie format"));
        let wrong = TitleSpec { family: Some(GAMES), ..spec.clone() };
        assert!(plan_new_title(&db, &wrong, None, &HashSet::new()).unwrap_err().contains("not a game platform"));
        // #7: duplicates by name + year; Doctor Strange (1000) is in the sample
        let label = title_label(&db, 1000).unwrap();
        let (name, year) = label.rsplit_once(" (").unwrap();
        let year = year.trim_end_matches(')');
        let d = find_duplicates(&db, DVD, base_title(name), &format!("{year}-01-01")).unwrap();
        assert!(d.iter().any(|d| d.product_id == 1000), "{label}: {d:?}");
        assert!(find_duplicates(&db, DVD, base_title(name), "1901-01-01").unwrap().is_empty());
        assert!(title_label(&db, 999_999_999).is_none());
    }
}
