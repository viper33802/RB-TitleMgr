//! Persistent app settings (JSON in the per-user app config dir). Keys mirror the legacy
//! TitleManager config where they still apply.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// Label printing settings. Defaults reproduce SLS12_TitleBarcodes.V6_2.py.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LabelSettings {
    pub layout: labels::Layout,
    pub formats: Vec<labels::MediaFormat>,
    /// ProductType name -> media format id. Legacy app mapped only some types (and spelled
    /// "WiiU"); unmapped types silently reused the previous format.
    pub type_formats: BTreeMap<String, u32>,
    /// Start of the search for the next free barcode (legacy: 200000000).
    pub barcode_start: String,
}

impl Default for LabelSettings {
    fn default() -> Self {
        let map = [
            ("DVD", 1),
            ("DigitalCode", 1),
            ("Blu-ray", 2),
            ("3D Blu-Ray", 2),
            ("4K UHD", 3),
            ("Wii", 4),
            ("Wii U", 4),
            ("DS", 4),
            ("Nintendo Switch", 4),
            ("Xbox 360", 5),
            ("Xbox One", 5),
            ("Xbox Series X/S", 5),
            ("PS2", 6),
            ("PS3", 6),
            ("PS4", 6),
            ("PS5", 6),
            ("PSP", 6),
            ("PC", 1),
        ];
        LabelSettings {
            layout: labels::Layout::default(),
            formats: labels::default_formats(),
            type_formats: map.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            barcode_start: "200000000".into(),
        }
    }
}

/// Automatic snapshots of the data-file pair (see docs/backups.md).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSettings {
    pub enabled: bool,
    /// Snapshots to keep, baseline included (0 = no count limit).
    pub keep: u32,
    /// Size limit for the backups folder in GB (0 = no size limit).
    pub max_gb: f64,
}

impl Default for BackupSettings {
    fn default() -> Self {
        BackupSettings { enabled: true, keep: 50, max_gb: 2.0 }
    }
}

/// Look of the app: colour theme and text size (the whole window is scaled).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// "system", "light" or "dark".
    pub theme: String,
    /// Window zoom, 1.0 = 100 %.
    pub text_scale: f64,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { theme: "system".into(), text_scale: 1.15 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub labels: LabelSettings,
    pub backups: BackupSettings,
    pub appearance: Appearance,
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

pub fn config_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(name))
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    config_file(app, "settings.json")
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
