//! The HTTP API against a host with no data files: commands, errors, poster upload, the front end.

use std::{path::PathBuf, sync::Arc};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use titlemgr_core::{Capabilities, Ctx, Host};
use tower::ServiceExt;

struct TestHost(PathBuf);

impl Host for TestHost {
    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(self.0.join("config"))
    }
    fn data_dir(&self) -> Result<PathBuf, String> {
        Ok(self.0.join("data"))
    }
    fn cache_dir(&self) -> Result<PathBuf, String> {
        Ok(self.0.join("cache"))
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::WEB
    }
}

fn app(name: &str) -> (Router, PathBuf) {
    let dir = std::env::temp_dir().join(format!("titlemgr-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cx = Arc::new(Ctx::new(TestHost(dir.clone())));
    (titlemgr_http::mount("/titlemgr", cx), dir)
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Vec<u8>, Option<String>) {
    let r = app.clone().oneshot(req).await.unwrap();
    let status = r.status();
    let loc = r.headers().get("location").map(|v| v.to_str().unwrap().to_string());
    (status, r.into_body().collect().await.unwrap().to_bytes().to_vec(), loc)
}

async fn call(app: &Router, cmd: &str, args: Value) -> (StatusCode, Value) {
    let req = Request::post(format!("/titlemgr/v1/{cmd}")).header("content-type", "application/json").body(Body::from(args.to_string())).unwrap();
    let (s, body, _) = send(app, req).await;
    (s, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn commands_and_errors() {
    let (app, dir) = app("commands");
    let (s, v) = call(&app, "capabilities", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!({"nativePickers": false, "opener": false, "dataFiles": false, "exportFolder": false}));

    let (s, v) = call(&app, "status", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["profileOpen"], json!(false));

    // camelCase arguments, as the UI sends them
    let (s, v) = call(&app, "title_code", json!({"title": "The Enforcer"})).await;
    assert_eq!((s, v.is_string()), (StatusCode::OK, true));

    // errors are a JSON string with the user-facing message
    let (s, v) = call(&app, "titles", json!({})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v.as_str().unwrap().contains("profile.data is not open"));
    let (s, v) = call(&app, "no_such_command", json!({})).await;
    assert_eq!((s, v), (StatusCode::BAD_REQUEST, json!("unknown command no_such_command")));
    let (s, v) = call(&app, "inventory_page", json!({"start": "x"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v.as_str().unwrap().starts_with("inventory_page: bad arguments"));

    // no export folder here: the sheet is downloaded, and an empty sheet says so
    let (s, body, _) = send(&app, Request::get("/titlemgr/v1/sheet.pdf").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!("the sheet is empty"));
    let (s, v) = call(&app, "sheet_export", json!({"open": false})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v.as_str().unwrap().contains("downloaded"));

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn poster_upload_and_paths() {
    let (app, dir) = app("poster");
    // a 40x60 PNG, as a browser file input would upload it (data URL)
    let img = png_base64(40, 60);
    let (s, v) = call(&app, "poster_preview", json!({"poster": {"data": format!("data:image/png;base64,{img}")}})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v.as_str().unwrap().starts_with("data:image/jpeg;base64,"));

    // without native pickers, a path must be one of the app's downloaded posters
    let outside = dir.join("outside.png");
    std::fs::write(&outside, base64_decode(&img)).unwrap();
    let (s, v) = call(&app, "poster_preview", json!({"poster": {"path": outside}})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v.as_str().unwrap().contains("only downloaded posters"), "{v}");
    let posters = dir.join("cache/posters");
    std::fs::create_dir_all(&posters).unwrap();
    std::fs::write(posters.join("tmdb-1.png"), base64_decode(&img)).unwrap();
    let (s, _) = call(&app, "poster_preview", json!({"poster": {"path": posters.join("tmdb-1.png")}})).await;
    assert_eq!(s, StatusCode::OK);

    let _ = std::fs::remove_dir_all(dir);
}

fn png_base64(w: u32, h: u32) -> String {
    use base64::Engine;
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(w, h, image::Rgb([200, 40, 40])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

fn base64_decode(s: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

#[tokio::test]
async fn front_end_mount() {
    let (app, dir) = app("web");
    // the bare mount point redirects to a URL ending in '/', so relative asset paths resolve
    let (s, _, loc) = send(&app, Request::get("/titlemgr").body(Body::empty()).unwrap()).await;
    assert_eq!((s, loc.as_deref()), (StatusCode::PERMANENT_REDIRECT, Some("/titlemgr/")));
    let (s, body, _) = send(&app, Request::get("/titlemgr/").body(Body::empty()).unwrap()).await;
    if titlemgr_web::is_built() {
        assert_eq!(s, StatusCode::OK);
        let html = String::from_utf8(body).unwrap();
        assert!(!html.contains("src=\"/assets/"), "asset paths must be relative");
    } else {
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    let _ = std::fs::remove_dir_all(dir);
}
