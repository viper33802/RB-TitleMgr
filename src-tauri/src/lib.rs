//! The standalone desktop app: a Tauri window over `titlemgr-core`. All logic lives in the core;
//! this crate only supplies the standalone [`Host`] (per-user app folders, native opener) and
//! forwards every UI call to [`titlemgr_core::dispatch`].

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use titlemgr_core::{Capabilities, Ctx, Host};

/// Folders under the per-user app config / data / cache directories; data files chosen in
/// Settings; writes guarded by the core's outside-change check.
struct DesktopHost {
    app: AppHandle,
}

impl Host for DesktopHost {
    fn config_dir(&self) -> Result<PathBuf, String> {
        self.app.path().app_config_dir().map_err(|e| e.to_string())
    }

    fn data_dir(&self) -> Result<PathBuf, String> {
        self.app.path().app_data_dir().map_err(|e| e.to_string())
    }

    fn cache_dir(&self) -> Result<PathBuf, String> {
        self.app.path().app_cache_dir().map_err(|e| e.to_string())
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::DESKTOP
    }

    fn open_path(&self, path: &Path) -> Result<(), String> {
        self.app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
    }
}

/// The one command the UI calls: `cmd` is a core command name, `args` its arguments.
#[tauri::command]
async fn titlemgr(cx: State<'_, Arc<Ctx>>, cmd: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    titlemgr_core::dispatch(cx.inner().clone(), &cmd, args).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // opens the data files remembered in settings
            let cx = Ctx::new(DesktopHost { app: app.handle().clone() });
            app.manage(Arc::new(cx));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![titlemgr])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
