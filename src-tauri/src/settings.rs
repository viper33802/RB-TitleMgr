//! Persistent app settings (JSON in the per-user app config dir). Keys mirror the legacy
//! TitleManager config where they still apply.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// profile.data (VistaDB 3.5) - legacy `DBfile`
    pub profile_path: String,
    /// inventory.data (ProductLookupCatalog) - legacy `InvDataPath`
    pub inventory_path: String,
    /// label PDF output folder - legacy `BarcodeExportPath`
    pub export_folder: String,
    pub tmdb_token: String,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(path(app)?, json).map_err(|e| e.to_string())
}
