mod backups_cmd;
pub mod catalog;
mod data;
mod profile_write;
mod session;
mod labels_cmd;
mod maintenance;
mod metadata;
mod settings;

use std::sync::RwLock;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(RwLock::new(data::AppState::default()))
        .manage(backups_cmd::Backups::default())
        .manage(session::Sessions::default())
        .manage(session::StartupSession::default())
        .manage(metadata::IgdbToken::default())
        .setup(|app| {
            // open the data files remembered in settings
            let s = settings::load(app.handle());
            let state = app.state::<data::Shared>();
            data::open_from_settings(&mut state.write().unwrap(), &s);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            data::get_settings,
            data::save_settings,
            data::status,
            data::appearance_save,
            data::table_rows,
            data::titles,
            data::title_detail,
            data::cache_image,
            data::inventory_page,
            data::inventory_find,
            data::inventory_by_title,
            data::inventory_search,
            labels_cmd::label_defaults,
            labels_cmd::sheet_get,
            labels_cmd::sheet_add,
            labels_cmd::sheet_remove,
            labels_cmd::sheet_clear,
            labels_cmd::sheet_export,
            labels_cmd::label_modules,
            labels_cmd::title_code,
            labels_cmd::next_free_barcode,
            session::title_duplicates,
            session::remove_preview,
            session::remove_title,
            backups_cmd::backups_status,
            backups_cmd::backups_save_settings,
            backups_cmd::backup_now,
            backups_cmd::backup_restore,
            backups_cmd::backup_delete,
            backups_cmd::backup_verify,
            backups_cmd::backup_open_folder,
            session::catalog_lookups,
            session::title_group,
            session::create_title,
            session::add_format,
            session::poster_preview,
            session::title_edit_get,
            session::title_update,
            session::title_carousel,
            session::title_groups,
            session::carousel_view,
            session::carousel_front,
            session::barcode_options,
            session::barcode_check,
            session::session_get,
            session::disc_add,
            session::disc_remove,
            session::session_finish,
            session::session_discard,
            session::session_conflicts,
            session::session_accept_conflict,
            maintenance::maint_inventory,
            maintenance::maint_profile,
            maintenance::maint_check,
            metadata::tmdb_search,
            metadata::tmdb_movie,
            metadata::igdb_search,
            metadata::igdb_game,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
