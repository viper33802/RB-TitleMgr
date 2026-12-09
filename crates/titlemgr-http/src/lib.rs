//! RB TitleManager over HTTP, for hosts that show it in a browser (the RB-Recomp kiosk web UI).
//!
//! * `POST v1/{command}` with the command's arguments as a JSON object (camelCase keys, the same
//!   the desktop app sends) runs [`titlemgr_core::dispatch`]. `200` carries the result as JSON;
//!   `400` carries the error message as a JSON string.
//! * `GET v1/sheet.pdf`: the current label sheet as a PDF (hosts have no export folder).
//! * With the `web` feature, [`router`] also serves the embedded front end.
//!
//! Mount it with [`mount`] (e.g. `mount("/titlemgr", cx)`, merged into the host's router) and
//! open `/titlemgr/`: the page's URL must end in `/`, because its asset paths are relative.
//! There is no access control here: the host decides who reaches the prefix.

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use titlemgr_core::Ctx;

/// Largest request body: poster uploads arrive base64 inside the JSON arguments.
pub const MAX_BODY: usize = 32 * 1024 * 1024;

/// The API alone (`v1/...`), without the front end.
pub fn api(cx: Arc<Ctx>) -> Router {
    Router::new()
        .route("/v1/sheet.pdf", get(sheet_pdf))
        .route("/v1/{command}", post(command))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(cx)
}

/// [`router`] under `prefix` (e.g. `/titlemgr`), ready to merge into the host's router.
/// `Router::nest` alone does not route `prefix/` (with the slash, the front end's address) into
/// the nested router, so that one path is added here.
#[cfg(feature = "web")]
pub fn mount(prefix: &str, cx: Arc<Ctx>) -> Router {
    let prefix = prefix.trim_end_matches('/');
    Router::new().nest(prefix, router(cx)).route(&format!("{prefix}/"), get(web::index))
}

/// The API plus the embedded front end (feature `web`); anything not under `v1/` is a front-end
/// file.
#[cfg(feature = "web")]
pub fn router(cx: Arc<Ctx>) -> Router {
    api(cx).fallback(web::file)
}

async fn command(State(cx): State<Arc<Ctx>>, Path(command): Path<String>, body: axum::body::Bytes) -> Response {
    let args = if body.is_empty() {
        serde_json::Value::Null
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return error(StatusCode::BAD_REQUEST, format!("{command}: arguments are not JSON ({e})")),
        }
    };
    match titlemgr_core::dispatch(cx, &command, args).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

async fn sheet_pdf(State(cx): State<Arc<Ctx>>) -> Response {
    let r = titlemgr_core::run_blocking(move || cx.sheet_pdf()).await;
    match r {
        Ok(pdf) => (
            [
                (header::CONTENT_TYPE, "application/pdf".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", titlemgr_core::sheet::export_name())),
            ],
            pdf,
        )
            .into_response(),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

fn error(code: StatusCode, msg: String) -> Response {
    (code, Json(serde_json::Value::String(msg))).into_response()
}

#[cfg(feature = "web")]
mod web {
    use axum::{
        extract::OriginalUri,
        http::{header, StatusCode, Uri},
        response::{IntoResponse, Redirect, Response},
    };

    /// `index.html`, at the mount point with its trailing slash.
    pub(crate) async fn index() -> Response {
        serve("")
    }

    /// A front-end file. The page must be opened at a URL ending in `/` (its asset paths are
    /// relative), so the bare mount point redirects there.
    pub(crate) async fn file(OriginalUri(orig): OriginalUri, uri: Uri) -> Response {
        let path = uri.path();
        if (path.is_empty() || path == "/") && !orig.path().ends_with('/') {
            let q = orig.query().map(|q| format!("?{q}")).unwrap_or_default();
            return Redirect::permanent(&format!("{}/{q}", orig.path())).into_response();
        }
        serve(path)
    }

    fn serve(path: &str) -> Response {
        match titlemgr_web::get(path) {
            Some(f) => {
                // hashed asset names never change; index.html must be re-read after an update
                let cache = if f.path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
                ([(header::CONTENT_TYPE, f.mime), (header::CACHE_CONTROL, cache)], f.bytes).into_response()
            }
            None if !titlemgr_web::is_built() => {
                (StatusCode::NOT_FOUND, "The TitleManager front end was not built into this server (npm run build, then rebuild).").into_response()
            }
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}
