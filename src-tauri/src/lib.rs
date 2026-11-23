mod data;
mod settings;

use std::sync::Mutex;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(data::AppState::default()))
        .setup(|app| {
            // open the data files remembered in settings
            let s = settings::load(app.handle());
            let state = app.state::<data::Shared>();
            data::open_from_settings(&mut state.lock().unwrap(), &s);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            data::get_settings,
            data::save_settings,
            data::status,
            data::table_rows,
            data::titles,
            data::title_detail,
            data::cache_image,
            data::inventory_page,
            data::inventory_find,
            data::inventory_by_title,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
