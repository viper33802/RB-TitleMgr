//! TMDB (movies) and IGDB (games) lookups that pre-fill the new-title form, following the legacy
//! app's requests and field rules (docs/workflow.md). The user reviews the result before anything
//! is written. Mapping functions are pure and tested against recorded response shapes; the HTTP
//! calls need the keys in Settings and internet access.

use std::{sync::Mutex, time::Duration};

use serde::Serialize;
use serde_json::Value as J;
use tauri::{AppHandle, Manager, State};

use crate::{
    catalog::{self, Lookups},
    data::Shared,
    settings,
};

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

const TMDB: &str = "https://api.themoviedb.org/3";
const TMDB_POSTER: &str = "https://image.tmdb.org/t/p/w500";
const IGDB: &str = "https://api.igdb.com/v4";
const IGDB_COVER: &str = "https://images.igdb.com/igdb/image/upload/t_cover_big";

/// IGDB platform ids -> ProductType names in profile.data (legacy PlatformLookup, plus PS5 and
/// Xbox Series X|S, which the kiosk shows as DVD; the form warns about those).
/// PlayStation VR (165) maps to PS4: PS VR games ship on PS4 discs (#16).
const PLATFORMS: [(&str, &[i64]); 13] = [
    ("Wii U", &[41]),
    ("PS4", &[48, 165]),
    ("PS5", &[167]),
    ("Xbox One", &[49]),
    ("Xbox Series X/S", &[169]),
    ("Nintendo Switch", &[130, 508]),
    ("Xbox 360", &[12]),
    ("PS2", &[8]),
    ("PS3", &[9]),
    ("PSP", &[38]),
    ("Wii", &[5]),
    ("DS", &[159, 137, 37]),
    ("PC", &[3, 6, 14]),
];

/// IGDB genre -> Redbox game genre (legacy IGGenreLookup).
const GAME_GENRES: [(&str, &str); 14] = [
    ("Hack and slash/Beat 'em up", "Action-Games"),
    ("Arcade", "Action-Games"),
    ("Shooter", "Action-Games"),
    ("Adventure", "Action-Games"),
    ("Fighting", "Fighting"),
    ("Music", "Music & Party"),
    ("Quiz/Trivia", "Music & Party"),
    ("Sport", "Sports"),
    ("Racing", "Sports"),
    ("Point-and-click", "Family"),
    ("Puzzle", "Family"),
    ("Card & Board Game", "Family"),
    ("Pinball", "Family"),
    ("Platform", "Family"),
];

/// TMDB genres that have no same-named Redbox genre (the legacy app matched names exactly and
/// dropped these). Action / Adventure also get the umbrella "Action & Adventure", which the kiosk
/// uses for its Action button, quick sort and carousel fallback.
const MOVIE_GENRE_ALIASES: [(&str, &[&str]); 7] = [
    ("Action", &["Action & Adventure"]),
    ("Adventure", &["Action & Adventure"]),
    ("Science Fiction", &["Sci-Fi & Fantasy"]),
    ("Fantasy", &["Sci-Fi & Fantasy"]),
    ("Thriller", &["Suspense"]),
    ("Mystery", &["Suspense"]),
    ("Music", &["Musical"]),
];

/// ESRB rating (IGDB) -> ProductRating name in profile.data (legacy Convert-GameRating).
fn esrb_to_redbox(r: &str) -> Option<&'static str> {
    match r.trim().to_ascii_uppercase().replace(' ', "").as_str() {
        "EC" => Some("EC"),
        "E" => Some("E"),
        "E10" | "E10+" => Some("E 10+"),
        "T" => Some("T"),
        "M" | "M17+" => Some("M (17+)"),
        "RP" => Some("RP"),
        _ => None,
    }
}

/// Old IGDB `age_ratings.rating` enum (ESRB part).
fn esrb_enum(v: i64) -> Option<&'static str> {
    match v {
        6 => Some("RP"),
        7 => Some("EC"),
        8 => Some("E"),
        9 => Some("E10"),
        10 => Some("T"),
        11 => Some("M"),
        12 => Some("AO"),
        _ => None,
    }
}

// ------------------------------------------------------------------ results

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: i64,
    pub title: String,
    pub year: String,
    /// Games: the profile.data product type this row stands for.
    pub product_type_id: Option<i64>,
    pub platform: String,
}

/// Everything the form needs; the user reviews and edits it before creating the title.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefill {
    pub title: String,
    pub product_type_id: Option<i64>,
    /// YYYY-MM-DD
    pub release_date: String,
    pub running_time: String,
    pub starring: Vec<String>,
    pub directors: Vec<String>,
    pub rating_id: Option<i64>,
    pub rating_name: String,
    pub description: String,
    pub genres: Vec<i64>,
    pub studio: String,
    pub box_office_gross: f64,
    /// Downloaded original poster (the form previews it and Create converts it).
    pub poster_path: Option<String>,
    pub notes: Vec<String>,
}

fn s(v: &J, k: &str) -> String {
    v.get(k).and_then(J::as_str).unwrap_or_default().to_string()
}

fn year(date: &str) -> String {
    date.get(..4).unwrap_or_default().to_string()
}

fn rating_id(lk: &Lookups, family: i64, name: &str) -> Option<i64> {
    lk.ratings.iter().find(|r| r.family == family && r.name.eq_ignore_ascii_case(name.trim())).map(|r| r.id)
}

fn genre_id(lk: &Lookups, family: i64, name: &str) -> Option<i64> {
    lk.genres.iter().find(|g| g.family == family && g.name.eq_ignore_ascii_case(name)).map(|g| g.id)
}

/// First `n` unique names of people whose `known_for_department` is `dept`, in credit order.
fn people(list: Option<&J>, dept: &str, n: usize) -> Vec<String> {
    let mut v: Vec<&J> = list.and_then(J::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    v.sort_by_key(|p| p.get("order").and_then(J::as_i64).unwrap_or(i64::MAX));
    let mut out: Vec<String> = Vec::new();
    for p in v {
        if s(p, "known_for_department") == dept {
            let name = s(p, "name");
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
        if out.len() == n {
            break;
        }
    }
    out
}

pub fn map_tmdb_search(v: &J) -> Vec<SearchHit> {
    v.get("results")
        .and_then(J::as_array)
        .map(|a| {
            a.iter()
                .map(|m| SearchHit {
                    id: m.get("id").and_then(J::as_i64).unwrap_or(0),
                    title: s(m, "title"),
                    year: year(&s(m, "release_date")),
                    product_type_id: None,
                    platform: String::new(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// TMDB `movie/{id}?append_to_response=credits,release_dates` -> form values.
pub fn map_tmdb_movie(v: &J, lk: &Lookups) -> Prefill {
    let mut p = Prefill { title: s(v, "title"), release_date: s(v, "release_date"), ..Default::default() };
    if let Some(rt) = v.get("runtime").and_then(J::as_i64).filter(|m| *m > 0) {
        p.running_time = format!("{}:{:02}", rt / 60, rt % 60);
    }
    let credits = v.get("credits");
    p.starring = people(credits.and_then(|c| c.get("cast")), "Acting", 3);
    p.directors = people(credits.and_then(|c| c.get("crew")), "Directing", 3);
    // latest US release that carries a certification
    let mut cert = String::new();
    if let Some(us) = v.pointer("/release_dates/results").and_then(J::as_array).and_then(|a| a.iter().find(|r| s(r, "iso_3166_1") == "US")) {
        let mut rels: Vec<&J> = us.get("release_dates").and_then(J::as_array).map(|a| a.iter().filter(|r| !s(r, "certification").trim().is_empty()).collect()).unwrap_or_default();
        rels.sort_by_key(|r| std::cmp::Reverse(s(r, "release_date")));
        if let Some(r) = rels.first() {
            cert = s(r, "certification").trim().to_string();
        }
    }
    p.rating_name = if cert.is_empty() { "NR".into() } else { cert.clone() };
    p.rating_id = rating_id(lk, catalog::MOVIES, &p.rating_name);
    if p.rating_id.is_none() {
        p.notes.push(format!("US certification {:?} has no matching rating; choose one.", p.rating_name));
    }
    let overview = s(v, "overview");
    p.description = if cert.is_empty() { overview } else { format!("{overview}\r\n\r\nRated: {cert}") };
    let mut genres = Vec::new();
    for g in v.get("genres").and_then(J::as_array).into_iter().flatten() {
        let name = s(g, "name");
        let mut names = vec![name.as_str()];
        if let Some((_, extra)) = MOVIE_GENRE_ALIASES.iter().find(|(n, _)| *n == name) {
            names.extend(extra.iter());
        }
        for n in names {
            if let Some(id) = genre_id(lk, catalog::MOVIES, n) {
                if !genres.contains(&id) {
                    genres.push(id);
                }
            }
        }
    }
    p.genres = genres;
    p.studio = v.pointer("/production_companies/0/name").and_then(J::as_str).unwrap_or_default().to_string();
    p.box_office_gross = v.get("revenue").and_then(J::as_f64).unwrap_or(0.0) / 1_000_000.0;
    p
}

fn platform_name(id: i64) -> Option<&'static str> {
    PLATFORMS.iter().find(|(_, ids)| ids.contains(&id)).map(|(n, _)| *n)
}

fn type_id_by_name(lk: &Lookups, name: &str) -> Option<i64> {
    lk.types.iter().find(|t| t.family == catalog::GAMES && t.name.eq_ignore_ascii_case(name)).map(|t| t.id)
}

/// IGDB search -> one row per (game, platform the kiosk data knows). A game on none of those
/// platforms (e.g. Doom VFR on SteamVR / WMR) still gets one row, with no product type and its
/// IGDB platform names, so it can be picked and the platform chosen by hand (#16).
/// `platforms` may be plain ids or `{id, name}` objects (`fields platforms.name`).
pub fn map_igdb_search(v: &J, lk: &Lookups) -> Vec<SearchHit> {
    let mut out = Vec::new();
    for g in v.as_array().into_iter().flatten() {
        let first = g.get("first_release_date").and_then(J::as_i64).map(unix_date).unwrap_or_default();
        let platforms: Vec<(i64, String)> = g
            .get("platforms")
            .and_then(J::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_i64().map(|id| (id, String::new())).or_else(|| Some((p.get("id")?.as_i64()?, s(p, "name")))))
            .collect();
        let mut seen = Vec::new();
        for &(pid, _) in &platforms {
            let Some(pname) = platform_name(pid) else { continue };
            if seen.contains(&pname) {
                continue;
            }
            seen.push(pname);
            out.push(SearchHit {
                id: g.get("id").and_then(J::as_i64).unwrap_or(0),
                title: s(g, "name"),
                year: year(&first),
                product_type_id: type_id_by_name(lk, pname),
                platform: pname.to_string(),
            });
        }
        if seen.is_empty() {
            let names: Vec<&str> = platforms.iter().map(|(_, n)| n.as_str()).filter(|n| !n.is_empty()).collect();
            out.push(SearchHit {
                id: g.get("id").and_then(J::as_i64).unwrap_or(0),
                title: s(g, "name"),
                year: year(&first),
                product_type_id: None,
                platform: if names.is_empty() { "no kiosk platform".into() } else { format!("{} (not a kiosk platform)", names.join(", ")) },
            });
        }
    }
    out
}

fn unix_date(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// IGDB game (expanded fields, see `igdb_game_query`) for one platform -> form values.
pub fn map_igdb_game(g: &J, product_type_id: i64, lk: &Lookups) -> Prefill {
    let mut p = Prefill { title: s(g, "name"), product_type_id: Some(product_type_id), ..Default::default() };
    let pname = lk.types.iter().find(|t| t.id == product_type_id).map(|t| t.name.clone()).unwrap_or_default();
    let ids: Vec<i64> = PLATFORMS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&pname)).map(|(_, ids)| ids.to_vec()).unwrap_or_default();
    // release date: this platform in North America (2) or worldwide (8), else any, else first
    let rel: Vec<&J> = g.get("release_dates").and_then(J::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let region = |r: &J| r.get("release_region").or_else(|| r.get("region")).and_then(J::as_i64).unwrap_or(0);
    let on_platform = |r: &J| r.get("platform").and_then(J::as_i64).is_some_and(|x| ids.contains(&x));
    let date_of = |r: &J| r.get("date").and_then(J::as_i64);
    let date = rel
        .iter()
        .copied()
        .filter(|r| on_platform(r) && matches!(region(r), 2 | 8))
        .find_map(date_of)
        .or_else(|| rel.iter().copied().filter(|r| on_platform(r)).find_map(date_of))
        .or_else(|| g.get("first_release_date").and_then(J::as_i64));
    p.release_date = date.map(unix_date).unwrap_or_default();
    // ESRB rating: new API (organization 1 + rating_category.rating) or old (category 1 + rating enum)
    let mut esrb = None;
    for a in g.get("age_ratings").and_then(J::as_array).into_iter().flatten() {
        let org = a.get("organization").and_then(|o| o.as_i64().or_else(|| o.get("id").and_then(J::as_i64)));
        if org == Some(1) {
            esrb = a.pointer("/rating_category/rating").and_then(J::as_str).map(str::to_string);
        } else if org.is_none() && a.get("category").and_then(J::as_i64) == Some(1) {
            esrb = a.get("rating").and_then(J::as_i64).and_then(esrb_enum).map(str::to_string);
        }
        if esrb.is_some() {
            break;
        }
    }
    match esrb.as_deref().and_then(esrb_to_redbox) {
        Some(name) => {
            p.rating_name = name.to_string();
            p.rating_id = rating_id(lk, catalog::GAMES, name);
        }
        None => {
            p.rating_name = esrb.clone().unwrap_or_default();
            p.notes.push(match esrb {
                Some(r) => format!("ESRB rating {r} has no matching rating; choose one."),
                None => "No ESRB rating on IGDB; choose one.".into(),
            });
        }
    }
    let summary = s(g, "summary");
    p.description = if p.rating_name.is_empty() { summary } else { format!("{summary}\r\n\r\nRated: {}", p.rating_name) };
    let mut genres = Vec::new();
    for gname in g.get("genres").and_then(J::as_array).into_iter().flatten().map(|x| s(x, "name")) {
        if let Some((_, rb)) = GAME_GENRES.iter().find(|(n, _)| *n == gname) {
            if let Some(id) = genre_id(lk, catalog::GAMES, rb) {
                if !genres.contains(&id) {
                    genres.push(id);
                }
            }
        }
    }
    p.genres = genres;
    p
}

// ------------------------------------------------------------------ http
//
// Async on purpose: a blocking HTTP client inside Tauri's async runtime never returns (that
// was the "search hangs" bug). Base URLs can be overridden with RBTM_* environment variables
// so the flow can be tested against a local mock server.

fn base(var: &str, default: &str) -> String {
    std::env::var(var).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string())
}

fn client() -> Res<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .user_agent("RB-TitleMgr")
        .build()
        .map_err(err)
}

async fn check(r: reqwest::Response, what: &str) -> Res<reqwest::Response> {
    let st = r.status();
    if st.is_success() {
        return Ok(r);
    }
    let body = r.text().await.unwrap_or_default();
    Err(match st.as_u16() {
        401 | 403 => format!("{what}: the key in Settings was rejected ({st})"),
        _ => format!("{what}: HTTP {st} {}", body.chars().take(200).collect::<String>()),
    })
}

fn net_err(what: &str, e: reqwest::Error) -> String {
    if e.is_timeout() {
        format!("{what}: no answer within 25 s (check the internet connection)")
    } else if e.is_connect() {
        format!("{what}: cannot connect ({e})")
    } else {
        format!("{what}: {e}")
    }
}

async fn tmdb_get(app: &AppHandle, path: &str) -> Res<J> {
    let token = settings::load(app).tmdb_token;
    let token = token.trim();
    if token.is_empty() {
        return Err("set the TMDB bearer token in Settings".into());
    }
    let url = format!("{}{path}", base("RBTM_TMDB_URL", TMDB));
    let c = client()?;
    // TMDB accepts either a v4 "API Read Access Token" (bearer) or a v3 API key (query param)
    let req = if token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        c.get(&url).query(&[("api_key", token)])
    } else {
        c.get(&url).bearer_auth(token)
    };
    let r = req.send().await.map_err(|e| net_err("TMDB", e))?;
    check(r, "TMDB").await?.json().await.map_err(err)
}

/// Twitch app token for IGDB, cached for the app run.
#[derive(Default)]
pub struct IgdbToken(Mutex<Option<(String, String, std::time::Instant)>>);

async fn igdb_post(app: &AppHandle, tok: &IgdbToken, endpoint: &str, body: &str) -> Res<J> {
    let set = settings::load(app);
    let (id, secret) = (set.igdb_client_id.trim().to_string(), set.igdb_client_secret.trim().to_string());
    if id.is_empty() || secret.is_empty() {
        return Err("set the IGDB client ID and secret in Settings".into());
    }
    let c = client()?;
    let cached = tok.0.lock().map_err(err)?.as_ref().filter(|(cid, _, exp)| *cid == id && *exp > std::time::Instant::now()).map(|(_, t, _)| t.clone());
    let token = match cached {
        Some(t) => t,
        None => {
            let r = c
                .post(base("RBTM_TWITCH_URL", "https://id.twitch.tv/oauth2/token"))
                .query(&[("client_id", id.as_str()), ("client_secret", secret.as_str()), ("grant_type", "client_credentials")])
                .send()
                .await
                .map_err(|e| net_err("IGDB login", e))?;
            let v: J = check(r, "IGDB login").await?.json().await.map_err(err)?;
            let t = s(&v, "access_token");
            let secs = v.get("expires_in").and_then(J::as_u64).unwrap_or(3600).saturating_sub(300);
            *tok.0.lock().map_err(err)? = Some((id.clone(), t.clone(), std::time::Instant::now() + Duration::from_secs(secs)));
            t
        }
    };
    let r = c
        .post(format!("{}/{endpoint}", base("RBTM_IGDB_URL", IGDB)))
        .header("Client-ID", &id)
        .bearer_auth(&token)
        .header("Content-Type", "text/plain")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| net_err("IGDB", e))?;
    check(r, "IGDB").await?.json().await.map_err(err)
}

async fn download(app: &AppHandle, url: &str, name: &str) -> Res<String> {
    let dir = app.path().app_cache_dir().map_err(err)?.join("posters");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let r = client()?.get(url).send().await.map_err(|e| net_err("poster", e))?;
    let bytes = check(r, "poster").await?.bytes().await.map_err(err)?;
    let path = dir.join(name);
    std::fs::write(&path, &bytes).map_err(err)?;
    Ok(path.to_string_lossy().into_owned())
}

fn lookups(state: &Shared) -> Res<Lookups> {
    let st = state.read().map_err(err)?;
    Ok(catalog::lookups(st.db.as_ref().ok_or("profile.data is not open")?))
}

fn quote(q: &str) -> String {
    q.replace('\\', " ").replace('"', " ")
}

// ------------------------------------------------------------------ commands

#[tauri::command]
pub async fn tmdb_search(app: AppHandle, query: String) -> Res<Vec<SearchHit>> {
    let q = query.trim();
    if q.is_empty() {
        return Err("enter a title to search".into());
    }
    let url = format!("/search/movie?query={}&include_adult=false&language=en-US&page=1", urlencode(q));
    Ok(map_tmdb_search(&tmdb_get(&app, &url).await?))
}

#[tauri::command]
pub async fn tmdb_movie(app: AppHandle, state: State<'_, Shared>, id: i64) -> Res<Prefill> {
    let v = tmdb_get(&app, &format!("/movie/{id}?language=en-US&append_to_response=credits,release_dates")).await?;
    let mut p = map_tmdb_movie(&v, &lookups(&state)?);
    if let Some(path) = v.get("poster_path").and_then(J::as_str).filter(|x| !x.is_empty()) {
        match download(&app, &format!("{}{path}", base("RBTM_TMDB_IMG", TMDB_POSTER)), &format!("tmdb-{id}{}", ext(path))).await {
            Ok(f) => p.poster_path = Some(f),
            Err(e) => p.notes.push(format!("Poster download failed: {e}")),
        }
    } else {
        p.notes.push("TMDB has no poster for this title.".into());
    }
    Ok(p)
}

fn igdb_game_query(id: i64) -> String {
    format!(
        "fields name, summary, first_release_date, platforms, genres.name, cover.image_id, \
         release_dates.date, release_dates.platform, release_dates.region, release_dates.release_region, \
         age_ratings.organization, age_ratings.rating_category.rating, age_ratings.category, age_ratings.rating; \
         where id = {id};"
    )
}

#[tauri::command]
pub async fn igdb_search(app: AppHandle, state: State<'_, Shared>, tok: State<'_, IgdbToken>, query: String) -> Res<Vec<SearchHit>> {
    let q = query.trim();
    if q.is_empty() {
        return Err("enter a title to search".into());
    }
    let v = igdb_post(&app, &tok, "games", &format!("search \"{}\"; fields name, platforms.name, first_release_date; limit 500;", quote(q))).await?;
    Ok(map_igdb_search(&v, &lookups(&state)?))
}

#[tauri::command]
pub async fn igdb_game(app: AppHandle, state: State<'_, Shared>, tok: State<'_, IgdbToken>, id: i64, product_type_id: i64) -> Res<Prefill> {
    let v = igdb_post(&app, &tok, "games", &igdb_game_query(id)).await?;
    let g = v.as_array().and_then(|a| a.first()).ok_or("IGDB returned no game")?.clone();
    let mut p = map_igdb_game(&g, product_type_id, &lookups(&state)?);
    if let Some(img) = g.pointer("/cover/image_id").and_then(J::as_str) {
        match download(&app, &format!("{}/{img}.jpg", base("RBTM_IGDB_IMG", IGDB_COVER)), &format!("igdb-{img}.jpg")).await {
            Ok(f) => p.poster_path = Some(f),
            Err(e) => p.notes.push(format!("Cover download failed: {e}")),
        }
    } else {
        p.notes.push("IGDB has no cover for this game.".into());
    }
    Ok(p)
}

fn ext(path: &str) -> &str {
    path.rfind('.').map(|i| &path[i..]).unwrap_or(".jpg")
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Choice;

    fn lk() -> Lookups {
        let c = |id, name: &str, family| Choice { id, name: name.into(), family, warning: None };
        Lookups {
            types: vec![c(1, "DVD", 1), c(18, "Nintendo Switch", 2), c(11, "PS4", 2), c(20, "PS5", 2)],
            ratings: vec![c(7, "PG-13", 1), c(10, "NR", 1), c(16, "E 10+", 2), c(18, "M (17+)", 2)],
            genres: vec![
                c(1000, "Action & Adventure", 1),
                c(1103, "Action", 1),
                c(1013, "Sci-Fi & Fantasy", 1),
                c(1004, "Comedy", 1),
                c(1026, "Action-Games", 2),
                c(1094, "Family", 2),
            ],
        }
    }

    #[test]
    fn tmdb_movie_mapping() {
        let v: J = serde_json::json!({
            "title": "Dune: Part Two", "release_date": "2024-02-27", "runtime": 167, "overview": "Paul unites.",
            "revenue": 714_444_358_i64, "genres": [{"name": "Science Fiction"}, {"name": "Action"}, {"name": "Adventure"}],
            "production_companies": [{"name": "Legendary Pictures"}, {"name": "Other"}],
            "credits": {
                "cast": [
                    {"name": "Zendaya", "known_for_department": "Acting", "order": 1},
                    {"name": "Timothée Chalamet", "known_for_department": "Acting", "order": 0},
                    {"name": "Crew Person", "known_for_department": "Writing", "order": 2},
                    {"name": "Zendaya", "known_for_department": "Acting", "order": 3},
                    {"name": "Rebecca Ferguson", "known_for_department": "Acting", "order": 4},
                    {"name": "Javier Bardem", "known_for_department": "Acting", "order": 5}
                ],
                "crew": [{"name": "Denis Villeneuve", "known_for_department": "Directing"}, {"name": "Denis Villeneuve", "known_for_department": "Directing"}]
            },
            "release_dates": {"results": [
                {"iso_3166_1": "GB", "release_dates": [{"certification": "12A", "release_date": "2024-03-01T00:00:00.000Z"}]},
                {"iso_3166_1": "US", "release_dates": [
                    {"certification": "PG-13", "release_date": "2024-03-01T00:00:00.000Z"},
                    {"certification": "", "release_date": "2024-05-01T00:00:00.000Z"},
                    {"certification": "R", "release_date": "2023-01-01T00:00:00.000Z"}
                ]}
            ]}
        });
        let p = map_tmdb_movie(&v, &lk());
        assert_eq!(p.running_time, "2:47");
        assert_eq!(p.starring, ["Timothée Chalamet", "Zendaya", "Rebecca Ferguson"]);
        assert_eq!(p.directors, ["Denis Villeneuve"]);
        assert_eq!((p.rating_name.as_str(), p.rating_id), ("PG-13", Some(7)));
        assert_eq!(p.description, "Paul unites.\r\n\r\nRated: PG-13");
        assert_eq!(p.genres, [1013, 1103, 1000]);
        assert_eq!(p.studio, "Legendary Pictures");
        assert!((p.box_office_gross - 714.444358).abs() < 1e-9);
        assert_eq!(p.release_date, "2024-02-27");
        // no US certification -> NR
        let v2 = serde_json::json!({"title": "X", "overview": "o", "release_dates": {"results": []}});
        let p2 = map_tmdb_movie(&v2, &lk());
        assert_eq!((p2.rating_id, p2.description.as_str()), (Some(10), "o"));
    }

    #[test]
    fn igdb_mapping_new_and_old_rating_fields() {
        let search = serde_json::json!([
            {"id": 7, "name": "Game", "first_release_date": 1_700_000_000, "platforms": [130, 508, 48, 999, 167]}
        ]);
        let hits = map_igdb_search(&search, &lk());
        assert_eq!(hits.iter().map(|h| (h.platform.as_str(), h.product_type_id)).collect::<Vec<_>>(), [("Nintendo Switch", Some(18)), ("PS4", Some(11)), ("PS5", Some(20))]);
        assert_eq!(hits[0].year, "2023");
        // #16: PS VR -> PS4; a game on no kiosk platform still gets one row with its IGDB names
        let vfr = serde_json::json!([{"id": 9, "name": "Doom VFR", "platforms": [
            {"id": 161, "name": "Windows Mixed Reality"}, {"id": 165, "name": "PlayStation VR"}, {"id": 163, "name": "SteamVR"}]}]);
        let h = map_igdb_search(&vfr, &lk());
        assert_eq!(h.iter().map(|h| (h.platform.as_str(), h.product_type_id)).collect::<Vec<_>>(), [("PS4", Some(11))]);
        let steam = serde_json::json!([{"id": 9, "name": "X", "platforms": [{"id": 163, "name": "SteamVR"}]}]);
        let h = map_igdb_search(&steam, &lk());
        assert_eq!((h[0].platform.as_str(), h[0].product_type_id), ("SteamVR (not a kiosk platform)", None));
        let g = serde_json::json!({
            "name": "Game", "summary": "Fun.", "first_release_date": 1_600_000_000,
            "genres": [{"name": "Platform"}, {"name": "Shooter"}, {"name": "Strategy"}],
            "release_dates": [
                {"date": 1_650_000_000, "platform": 48, "region": 2},
                {"date": 1_640_000_000, "platform": 130, "region": 1},
                {"date": 1_660_000_000, "platform": 130, "release_region": 2}
            ],
            "age_ratings": [
                {"organization": 2, "rating_category": {"rating": "Three"}},
                {"organization": 1, "rating_category": {"rating": "E10"}}
            ]
        });
        let p = map_igdb_game(&g, 18, &lk());
        assert_eq!(p.release_date, "2022-08-08"); // Switch, North America
        assert_eq!((p.rating_name.as_str(), p.rating_id), ("E 10+", Some(16)));
        assert_eq!(p.genres, [1094, 1026]);
        assert_eq!(p.description, "Fun.\r\n\r\nRated: E 10+");
        let old = serde_json::json!({"name": "G", "age_ratings": [{"category": 2, "rating": 3}, {"category": 1, "rating": 11}]});
        let p = map_igdb_game(&old, 11, &lk());
        assert_eq!(p.rating_id, Some(18));
        assert_eq!(p.release_date, "");
    }

    #[test]
    fn url_encoding() {
        assert_eq!(urlencode("Dune: Part 2 & co"), "Dune%3A%20Part%202%20%26%20co");
    }
}
