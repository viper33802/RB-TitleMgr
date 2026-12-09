//! A test host: TitleManager in a browser, served by a plain axum binary the way a kiosk host
//! would mount it (under `/titlemgr/`, web capabilities, data files set by the host).
//!
//! ```text
//! npm run build
//! cargo run -p titlemgr-http --example serve -- --profile <copy of profile.data> \
//!     --inventory <copy of inventory.data> [--dir <folder for settings/session/backups>] [--port 8080]
//! ```
//! then open http://127.0.0.1:8080/titlemgr/. Use copies: the app writes these files.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use titlemgr_core::{Capabilities, Ctx, Host, Settings};

struct TestHost {
    dir: PathBuf,
    profile: String,
    inventory: String,
}

impl Host for TestHost {
    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(self.dir.join("config"))
    }
    fn data_dir(&self) -> Result<PathBuf, String> {
        Ok(self.dir.join("data"))
    }
    fn cache_dir(&self) -> Result<PathBuf, String> {
        Ok(self.dir.join("cache"))
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::WEB
    }
    /// Saved settings, with the data files this host was started with.
    fn load_settings(&self) -> Settings {
        let mut s = titlemgr_core::settings::load_file(&self.dir.join("config/settings.json"));
        s.profile_path = self.profile.clone();
        s.inventory_path = self.inventory.clone();
        s.export_folder.clear();
        s
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn absolute(p: &str) -> String {
    Path::new(p).canonicalize().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(arg(&args, "--dir").unwrap_or_else(|| "work/titlemgr-serve".into()));
    std::fs::create_dir_all(&dir).expect("state folder");
    let host = TestHost {
        dir: dir.canonicalize().unwrap(),
        profile: arg(&args, "--profile").map(|p| absolute(&p)).unwrap_or_default(),
        inventory: arg(&args, "--inventory").map(|p| absolute(&p)).unwrap_or_default(),
    };
    let port: u16 = arg(&args, "--port").and_then(|p| p.parse().ok()).unwrap_or(8080);
    let cx = Arc::new(Ctx::new(host));
    if !titlemgr_web::is_built() {
        eprintln!("note: no front end embedded (run `npm run build`, then rebuild); only the API is served");
    }
    let app = titlemgr_http::mount("/titlemgr", cx);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
    println!("TitleManager test host: http://127.0.0.1:{port}/titlemgr/ (state in {})", dir.display());
    axum::serve(listener, app).await.unwrap();
}
