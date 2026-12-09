//! Persistent app settings (JSON; where it lives is up to the [`crate::Host`]). Keys mirror the legacy
//! TitleManager config where they still apply.

use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};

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
        let movies = [("DVD", 1), ("DigitalCode", 1), ("Blu-ray", 2), ("3D Blu-Ray", 2), ("4K UHD", 3)];
        let games = crate::catalog::GAME_PLATFORMS.iter().map(|p| (p.name, p.label_format));
        LabelSettings {
            layout: labels::Layout::default(),
            formats: labels::default_formats(),
            type_formats: movies.into_iter().chain(games).map(|(k, v)| (k.to_string(), v)).collect(),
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

pub fn load_file(path: &Path) -> Settings {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_file(path: &Path, s: &Settings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
