//! Label sheet commands: the current (persisted) sheet, export to PDF, barcode helpers.

use labels::Label;

use std::collections::HashSet;

use crate::{session, settings::LabelSettings, Ctx};

type CmdResult<T> = Result<T, String>;

fn sheet_path(cx: &Ctx) -> CmdResult<std::path::PathBuf> {
    cx.config_file("sheet.json")
}

pub(crate) fn load_sheet(cx: &Ctx) -> Vec<Label> {
    sheet_path(cx)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_sheet(cx: &Ctx, sheet: &[Label]) -> CmdResult<()> {
    let json = serde_json::to_string_pretty(sheet).map_err(|e| e.to_string())?;
    std::fs::write(sheet_path(cx)?, json).map_err(|e| e.to_string())
}

pub fn label_defaults(_cx: &Ctx) -> CmdResult<LabelSettings> {
    Ok(LabelSettings::default())
}

pub fn sheet_get(cx: &Ctx) -> CmdResult<Vec<Label>> {
    Ok(load_sheet(cx))
}

pub fn sheet_add(cx: &Ctx, label: Label) -> CmdResult<Vec<Label>> {
    let s = cx.settings().labels;
    labels::validate_barcode(&label.barcode).map_err(|e| e.to_string())?;
    s.layout.origin(label.position).map_err(|e| e.to_string())?;
    if !s.formats.iter().any(|f| f.id == label.format_id) {
        return Err(format!("unknown format {}", label.format_id));
    }
    let mut sheet = load_sheet(cx);
    if sheet.iter().any(|l| l.position == label.position) {
        return Err(format!("position {} is already used", label.position));
    }
    sheet.push(label);
    sheet.sort_by_key(|l| l.position);
    save_sheet(cx, &sheet)?;
    Ok(sheet)
}

pub fn sheet_remove(cx: &Ctx, position: u32) -> CmdResult<Vec<Label>> {
    let mut sheet = load_sheet(cx);
    sheet.retain(|l| l.position != position);
    save_sheet(cx, &sheet)?;
    Ok(sheet)
}

pub fn sheet_clear(cx: &Ctx) -> CmdResult<Vec<Label>> {
    save_sheet(cx, &[])?;
    Ok(Vec::new())
}

/// File name for an exported sheet: `Barcodes_<timestamp>.pdf`.
pub fn export_name() -> String {
    format!("Barcodes_{}.pdf", chrono::Local::now().format("%Y%m%d-%H%M%S"))
}

/// The current sheet as a PDF.
pub(crate) fn render(cx: &Ctx) -> CmdResult<Vec<u8>> {
    let s = cx.settings();
    let sheet = load_sheet(cx);
    if sheet.is_empty() {
        return Err("the sheet is empty".into());
    }
    labels::render_sheet(&sheet, &s.labels.layout, &s.labels.formats).map_err(|e| e.to_string())
}

/// Render the current sheet into the export folder and optionally open it. Hosts without an
/// export folder serve [`Ctx::sheet_pdf`] for download instead.
pub fn sheet_export(cx: &Ctx, open: bool) -> CmdResult<String> {
    let s = cx.settings();
    if !cx.host.capabilities().export_folder {
        return Err("label PDFs are downloaded here, not saved to a folder".into());
    }
    if load_sheet(cx).is_empty() {
        return Err("the sheet is empty".into());
    }
    if s.export_folder.trim().is_empty() {
        return Err("set a label export folder in Settings".into());
    }
    let pdf = render(cx)?;
    std::fs::create_dir_all(&s.export_folder).map_err(|e| e.to_string())?;
    let path = std::path::Path::new(&s.export_folder).join(export_name());
    std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().to_string();
    if open {
        cx.host.open_path(&path)?;
    }
    Ok(p)
}

/// 8x18 module matrix for on-screen previews (same encoder as the PDF).
pub fn label_modules(_cx: &Ctx, barcode: String) -> CmdResult<Option<Vec<Vec<bool>>>> {
    Ok(labels::dm::encode_8x18(&barcode))
}

pub fn title_code(_cx: &Ctx, title: String) -> CmdResult<String> {
    Ok(labels::title_code(&title))
}

/// Next barcode >= start not present in inventory.data, skipping barcodes already on the sheet
/// and barcodes pending in the open Add discs session (#7; Add discs' own "next free" already did).
pub fn next_free_barcode(cx: &Ctx, start: String) -> CmdResult<String> {
    let st = cx.state.read().map_err(|e| e.to_string())?;
    let inv = st.inventory().ok_or("inventory.data is not open (Settings > Data files > Save & open)")?;
    if let Some(e) = st.unsorted_error() {
        return Err(e);
    }
    let taken: HashSet<String> = session::pending(cx)?.into_keys().chain(load_sheet(cx).into_iter().map(|l| l.barcode)).collect();
    session::next_free(inv, &start, &taken)
}
