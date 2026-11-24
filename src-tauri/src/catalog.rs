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
/// Game types the kiosk can show (enable flags exist for these).
const KIOSK_GAME_TYPES: [i64; 7] = [3, 5, 7, 10, 11, 12, 18];
/// Rating ids with a kiosk label (Redbox.Rental.Model `Ratings`).
const KIOSK_RATINGS: [i64; 19] = [5, 6, 7, 8, 10, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26];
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
    if family == GAMES && !KIOSK_GAME_TYPES.contains(&type_id) {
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

/// First free 2XXXXX group whose last 5 digits are unused by any 3/4/9XXXXX catalog id.
pub fn new_movie_group_id(groups: &HashSet<i64>, catalog: &HashSet<i64>) -> Res<i64> {
    (200_000..300_000)
        .find(|g| {
            let n = g % 100_000;
            !groups.contains(g) && [3, 4, 9].iter().all(|p| !catalog.contains(&(p * 100_000 + n)))
        })
        .ok_or_else(|| "no free movie group id left in 200000-299999".into())
}

/// Catalog id for a movie format in `group_id` (legacy rules).
pub fn format_product_id(group_id: i64, type_id: i64, groups: &HashSet<i64>, catalog: &HashSet<i64>) -> Res<i64> {
    let prefix = movie_prefix(type_id).ok_or("only DVD, Blu-ray and 4K UHD can be added to a movie group")?;
    if (200_000..300_000).contains(&group_id) {
        let id = prefix * 100_000 + group_id % 100_000;
        if catalog.contains(&id) {
            return Err(format!("catalog id {id} for this format already exists"));
        }
        return Ok(id);
    }
    // legacy short group keys: first free id 1000-29999 in both tables
    (1000..30_000).find(|k| !groups.contains(k) && !catalog.contains(k)).ok_or_else(|| "no free legacy id left in 1000-29999".into())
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
}

impl Op {
    pub fn describe(&self) -> String {
        match self {
            Op::Insert { table, key, .. } => format!("insert {table} {key}"),
            Op::Update { table, key, .. } => format!("update {table} {key}"),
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
pub fn plan_new_title(db: &Database, s: &TitleSpec, poster: Option<&Poster>) -> Res<Plan> {
    let title = s.title.trim();
    if title.is_empty() {
        return Err("enter a title".into());
    }
    let (type_name, family) = type_family(db, s.product_type_id)?;
    let date = kiosk_date(&s.release_date)?;
    let rt = s.running_time.trim();
    if !rt.is_empty() && !(rt.split_once(':').is_some_and(|(h, m)| (1..=2).contains(&h.len()) && m.len() == 2 && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()))) {
        return Err(format!("runtime {rt:?} must be H:MM, e.g. 1:42"));
    }
    let rating = record(db, "ProductRating", &s.rating_id.to_string())?.ok_or_else(|| format!("unknown rating {}", s.rating_id))?;
    if int(&rating, "product_family_id").is_some_and(|f| f != family) {
        return Err("the rating does not belong to this product family".into());
    }
    let catalog = key_set(db, "ProductCatalog");
    let image = poster.map(|p| p.name.clone()).unwrap_or_default();
    let mut ops = Vec::new();
    if let Some(p) = poster {
        ops.extend(cache_op(db, p));
    }
    let result = match family {
        MOVIES => {
            if movie_prefix(s.product_type_id).is_none() {
                return Err(format!("new movies can be DVD, Blu-ray or 4K UHD, not {type_name}"));
            }
            let groups = key_set(db, "ProductGroup");
            let group_id = new_movie_group_id(&groups, &catalog)?;
            let id = format_product_id(group_id, s.product_type_id, &groups, &catalog)?;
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
            let id = new_game_id(&catalog)?;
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
pub fn plan_add_format(db: &Database, member_id: i64, type_id: i64) -> Res<Plan> {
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
    let id = format_product_id(group_id, type_id, &groups, &catalog)?;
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

/// Saves the editable fields; every other field of the record is kept as it is.
pub fn plan_edit_title(db: &Database, e: &TitleEdit, poster: Option<&Poster>) -> Res<Plan> {
    let id = e.product_id;
    let mut r = record(db, "ProductCatalog", &id.to_string())?.ok_or_else(|| format!("title {id} not found"))?;
    let family = type_family(db, int(&r, "product_type_id").unwrap_or(0)).map(|t| t.1).unwrap_or(MOVIES);
    if e.long_name.trim().is_empty() || e.sort_name.trim().is_empty() {
        return Err("title and sort name are required".into());
    }
    let rt = e.running_time.trim();
    if family == MOVIES && !rt.is_empty() && !(rt.split_once(':').is_some_and(|(h, m)| (1..=2).contains(&h.len()) && m.len() == 2 && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()))) {
        return Err(format!("runtime {rt:?} must be H:MM, e.g. 1:42"));
    }
    record(db, "ProductRating", &e.rating_id.to_string())?.ok_or_else(|| format!("unknown rating {}", e.rating_id))?;
    let mut ops = Vec::new();
    if let Some(p) = poster {
        ops.extend(cache_op(db, p));
        r.set("image_file", RV::str(&p.name));
    }
    r.set("long_name", RV::str(e.long_name.trim()));
    r.set("sort_name", RV::str(e.sort_name.trim()));
    r.set("running_time", RV::str(rt));
    if family == MOVIES {
        r.set("starring", str_list(&e.starring));
        r.set("directors", str_list(&e.directors));
        r.set("studio", RV::str(e.studio.trim()));
        r.set("box_office_gross", num(e.box_office_gross));
    }
    r.set("rating_id", RV::int(e.rating_id));
    r.set("description", RV::str(&e.description.replace("\r\n", "\n").replace('\n', "\r\n")));
    r.set("genres", genres_value(&e.genres));
    set_date(&mut r, "release_date", &e.release_date, true)?;
    set_date(&mut r, "sort_date", if e.sort_date.trim().is_empty() { &e.release_date } else { &e.sort_date }, true)?;
    set_date(&mut r, "national_street_date", &e.national_street_date, false)?;
    set_date(&mut r, "do_not_rent_date", &e.do_not_rent_date, false)?;
    r.set("sell_thru", RV::Bool(e.sell_thru));
    r.set("sell_thru_new", RV::Bool(e.sell_thru_new));
    r.set("closed_captioned", RV::Bool(e.closed_captioned));
    ops.push(kv("ProductCatalog", id.to_string(), &r, false));
    if let Some((gid, mut g)) = rollup_group(db, id) {
        let name = e.group_name.trim();
        if !name.is_empty() && name != decoded(&g, "product_group_name") {
            g.set("product_group_name", RV::str(name));
            ops.push(kv("ProductGroup", gid.to_string(), &g, false));
        }
    }
    check_catalog_ops(&ops)?;
    Ok(Plan { ops, result: PlanResult { product_id: id, group_id: None, long_name: e.long_name.trim().to_string(), summary: format!("edited title {id}") } })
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
        assert_eq!(new_movie_group_id(&groups, &catalog).unwrap(), 200004);
        assert_eq!(format_product_id(212345, BLURAY, &groups, &catalog).unwrap(), 412345);
        assert!(format_product_id(200002, DVD, &groups, &catalog).is_err());
        let legacy: HashSet<i64> = [1000, 1001].into();
        assert_eq!(format_product_id(1500, UHD, &legacy, &[1002].into()).unwrap(), 1003);
        assert_eq!(new_game_id(&[500000].into()).unwrap(), 500001);
        assert!(format_product_id(212345, 3, &groups, &catalog).is_err());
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
    fn edit_and_carousel_on_sample() {
        let Ok(path) = std::env::var("VISTADB_SAMPLE") else { return };
        let db = Database::open(&path).unwrap();
        let mut e = edit_data(&db, 1000).unwrap();
        assert_eq!(e.long_name, "Doctor Strange");
        assert!(e.group_id.is_some());
        e.do_not_rent_date = "2030-01-01".into();
        e.group_name = "Doctor Strange (2016)".into();
        let p = plan_edit_title(&db, &e, None).unwrap();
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
        let p = plan_add_format(&db, 1000, UHD).unwrap();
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
        let p = plan_new_title(&db, &spec, None).unwrap();
        assert_eq!(p.result.long_name, "The Test Movie (Blu-ray)");
        let id = p.result.product_id;
        assert!((400_000..500_000).contains(&id));
        let Op::Insert { values, .. } = &p.ops[0] else { panic!() };
        let v = values[1].1.as_str().unwrap();
        assert!(v.starts_with(&format!("{{ product_id = {id} , stars = 1 , running_time = \"1:42\" , starring = {{ \"A\" , \"B \\\"Q\\\"\" }}")), "{v}");
        assert!(v.contains(r#"sort_name = "Test Movie (Blu-ray)""#) && v.contains(r#"genres = { [1000] = true , [1004] = true }"#) && v.contains("box_office_gross = 12.346"), "{v}");
        let game = TitleSpec { product_type_id: 18, title: "Game".into(), rating_id: 15, release_date: "2020-01-01".into(), ..Default::default() };
        let p = plan_new_title(&db, &game, None).unwrap();
        assert_eq!(p.result.long_name, "Game Nintendo Switch");
        assert_eq!(p.ops.len(), 1);
    }
}
