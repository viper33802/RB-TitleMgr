//! Label sheet commands: the current (persisted) sheet, export to PDF, barcode helpers.

use labels::Label;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use std::collections::HashSet;

use crate::{
    data::Shared,
    session::{self, Sessions},
    settings::{self, LabelSettings},
};

type CmdResult<T> = Result<T, String>;

fn sheet_path(app: &AppHandle) -> CmdResult<std::path::PathBuf> {
    settings::config_file(app, "sheet.json")
}

pub(crate) fn load_sheet(app: &AppHandle) -> Vec<Label> {
    sheet_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_sheet(app: &AppHandle, sheet: &[Label]) -> CmdResult<()> {
    let json = serde_json::to_string_pretty(sheet).map_err(|e| e.to_string())?;
    std::fs::write(sheet_path(app)?, json).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn label_defaults() -> LabelSettings {
    LabelSettings::default()
}

#[tauri::command(async)]
pub fn sheet_get(app: AppHandle) -> Vec<Label> {
    load_sheet(&app)
}

#[tauri::command(async)]
pub fn sheet_add(app: AppHandle, label: Label) -> CmdResult<Vec<Label>> {
    let s = settings::load(&app).labels;
    labels::validate_barcode(&label.barcode).map_err(|e| e.to_string())?;
    s.layout.origin(label.position).map_err(|e| e.to_string())?;
    if !s.formats.iter().any(|f| f.id == label.format_id) {
        return Err(format!("unknown format {}", label.format_id));
    }
    let mut sheet = load_sheet(&app);
    if sheet.iter().any(|l| l.position == label.position) {
        return Err(format!("position {} is already used", label.position));
    }
    sheet.push(label);
    sheet.sort_by_key(|l| l.position);
    save_sheet(&app, &sheet)?;
    Ok(sheet)
}

#[tauri::command(async)]
pub fn sheet_remove(app: AppHandle, position: u32) -> CmdResult<Vec<Label>> {
    let mut sheet = load_sheet(&app);
    sheet.retain(|l| l.position != position);
    save_sheet(&app, &sheet)?;
    Ok(sheet)
}

#[tauri::command(async)]
pub fn sheet_clear(app: AppHandle) -> CmdResult<Vec<Label>> {
    save_sheet(&app, &[])?;
    Ok(Vec::new())
}

/// Render the current sheet into the export folder and optionally open it.
#[tauri::command(async)]
pub fn sheet_export(app: AppHandle, open: bool) -> CmdResult<String> {
    let s = settings::load(&app);
    let sheet = load_sheet(&app);
    if sheet.is_empty() {
        return Err("the sheet is empty".into());
    }
    if s.export_folder.trim().is_empty() {
        return Err("set a label export folder in Settings".into());
    }
    let pdf = labels::render_sheet(&sheet, &s.labels.layout, &s.labels.formats).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&s.export_folder).map_err(|e| e.to_string())?;
    let name = format!("Barcodes_{}.pdf", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let path = std::path::Path::new(&s.export_folder).join(name);
    std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().to_string();
    if open {
        app.opener().open_path(&p, None::<&str>).map_err(|e| e.to_string())?;
    }
    Ok(p)
}

/// 8x18 module matrix for on-screen previews (same encoder as the PDF).
#[tauri::command(async)]
pub fn label_modules(barcode: String) -> Option<Vec<Vec<bool>>> {
    labels::dm::encode_8x18(&barcode)
}

#[tauri::command(async)]
pub fn title_code(title: String) -> String {
    labels::title_code(&title)
}

/// Next barcode >= start not present in inventory.data, skipping barcodes already on the sheet
/// and barcodes pending in the open Add discs session (#7; Add discs' own "next free" already did).
#[tauri::command(async)]
pub fn next_free_barcode(app: AppHandle, state: State<Shared>, sessions: State<Sessions>, start: String) -> CmdResult<String> {
    let st = state.read().map_err(|e| e.to_string())?;
    let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    if let Some(e) = st.unsorted_error() {
        return Err(e);
    }
    let taken: HashSet<String> = session::pending(&app, &sessions)?.into_keys().chain(load_sheet(&app).into_iter().map(|l| l.barcode)).collect();
    session::next_free(inv, &start, &taken)
}
