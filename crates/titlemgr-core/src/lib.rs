//! RB TitleManager's logic without a UI framework: everything the screens call, as plain
//! functions over a [`Ctx`], plus one command table ([`dispatch`]) that the desktop app (Tauri)
//! and web hosts (`titlemgr-http`) both call. What differs between hosts (folders, data-file
//! paths, write locking, what the UI can offer) is behind the [`Host`] trait.

pub mod backups;
pub mod catalog;
pub mod data;
pub mod maintenance;
pub mod metadata;
mod profile_write;
pub mod session;
pub mod settings;
pub mod sheet;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use serde::Serialize;
use serde_json::Value as J;

pub use settings::Settings;

type Res<T> = Result<T, String>;

/// A data file the app writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFile {
    Profile,
    Inventory,
}

/// Held for the duration of a write; dropping it releases the host's lock.
pub type WriteGuard = Box<dyn std::any::Any + Send>;

/// What the host lets the UI offer. The UI hides controls for what is missing.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Native file / folder dialogs (data files, export folder, poster file).
    pub native_pickers: bool,
    /// Opening a folder or file on this machine (backups Open folder, exported PDF).
    pub opener: bool,
    /// The user chooses the data files in Settings (otherwise the host sets them).
    pub data_files: bool,
    /// Label PDFs are written to an export folder (otherwise the browser downloads them).
    pub export_folder: bool,
}

impl Capabilities {
    /// Everything: the standalone desktop app.
    pub const DESKTOP: Capabilities = Capabilities { native_pickers: true, opener: true, data_files: true, export_folder: true };
    /// Nothing local: a browser talking to a host that owns the files (the kiosk web UI).
    pub const WEB: Capabilities = Capabilities { native_pickers: false, opener: false, data_files: false, export_folder: false };
}

/// Everything that differs between the standalone app and a host that embeds TitleManager.
pub trait Host: Send + Sync + 'static {
    /// settings.json and sheet.json.
    fn config_dir(&self) -> Res<PathBuf>;
    /// session.json and finished sessions.
    fn data_dir(&self) -> Res<PathBuf>;
    /// Downloaded posters.
    fn cache_dir(&self) -> Res<PathBuf>;
    /// The snapstore folder for backups of the data-file pair.
    fn backup_dir(&self) -> Res<PathBuf> {
        Ok(self.data_dir()?.join("backups"))
    }

    /// The settings, data-file paths included. A host that owns the data files fills the paths
    /// in here, whatever is saved.
    fn load_settings(&self) -> Settings {
        let p = self.config_dir().map(|d| d.join("settings.json"));
        p.ok().map(|p| settings::load_file(&p)).unwrap_or_default()
    }
    fn save_settings(&self, s: &Settings) -> Res<()> {
        settings::save_file(&ensure_dir(self.config_dir()?)?.join("settings.json"), s)
    }

    fn capabilities(&self) -> Capabilities;

    /// Open a folder or file with the system's default app (only if `capabilities().opener`).
    fn open_path(&self, _path: &Path) -> Res<()> {
        Err("opening files is not available here".into())
    }

    /// Called before the app writes a data file (and before the backup taken just before the
    /// write). The returned guard is held until the write is done. A host that shares the files
    /// with another writer locks them here.
    fn write_gate(&self, _files: &[DataFile]) -> Res<WriteGuard> {
        Ok(Box::new(()))
    }
    /// Called after a write ran (also when it failed and was rolled back), with the guard
    /// already released.
    fn after_write(&self, _files: &[DataFile]) {}
    /// Refuse to write a file that changed since the app opened it (size + modification time).
    /// A host whose own process also writes the files turns this off and calls [`Ctx::reopen`]
    /// after its own writes instead.
    fn detect_outside_changes(&self) -> bool {
        true
    }
}

pub(crate) fn ensure_dir(d: PathBuf) -> Res<PathBuf> {
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// The app's state: open data files, backups, the Add discs session, lookup tokens.
pub struct Ctx {
    pub host: Box<dyn Host>,
    pub(crate) state: data::Shared,
    pub(crate) backups: backups::Backups,
    pub(crate) sessions: session::Sessions,
    pub(crate) startup: session::StartupSession,
    pub(crate) igdb: metadata::IgdbToken,
}

impl Ctx {
    /// Opens the data files named in the host's settings.
    pub fn new(host: impl Host) -> Ctx {
        let cx = Ctx {
            host: Box::new(host),
            state: RwLock::new(data::AppState::default()),
            backups: Default::default(),
            sessions: Default::default(),
            startup: Default::default(),
            igdb: Default::default(),
        };
        cx.reopen();
        cx
    }

    /// Re-opens the data files from the host's settings (e.g. after the host wrote them).
    pub fn reopen(&self) {
        let s = self.settings();
        if let Ok(mut st) = self.state.write() {
            data::open_from_settings(&mut st, &s);
        }
    }

    pub fn settings(&self) -> Settings {
        self.host.load_settings()
    }

    pub(crate) fn config_file(&self, name: &str) -> Res<PathBuf> {
        Ok(ensure_dir(self.host.config_dir()?)?.join(name))
    }

    pub(crate) fn data_dir(&self) -> Res<PathBuf> {
        ensure_dir(self.host.data_dir()?)
    }

    pub(crate) fn cache_dir(&self) -> Res<PathBuf> {
        ensure_dir(self.host.cache_dir()?)
    }

    pub(crate) fn backup_dir(&self) -> Res<PathBuf> {
        ensure_dir(self.host.backup_dir()?)
    }

    pub(crate) fn detect_outside_changes(&self) -> bool {
        self.host.detect_outside_changes()
    }

    /// Runs a write under the host's write gate, then tells the host it ran.
    pub(crate) fn gated<T>(&self, files: &[DataFile], f: impl FnOnce() -> Res<T>) -> Res<T> {
        let guard = self.host.write_gate(files)?;
        let r = f();
        drop(guard);
        self.host.after_write(files);
        r
    }

    /// The current label sheet as a PDF (for hosts without an export folder).
    pub fn sheet_pdf(&self) -> Res<Vec<u8>> {
        sheet::render(self)
    }
}

/// Runs file work on a blocking thread (for hosts calling core functions from async code).
pub async fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

fn capabilities(cx: &Ctx) -> Res<Capabilities> {
    Ok(cx.host.capabilities())
}

fn to_json<T: Serialize>(v: T) -> Res<J> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// Defines [`dispatch`] and [`COMMANDS`]: `name => function(args...)`. `sync` functions run on a
/// blocking thread (they read and write files); `async` ones (network lookups) are awaited.
/// Arguments come as a JSON object with camelCase keys (what the UI sends).
macro_rules! commands {
    ( $( $kind:ident $name:ident => $f:path { $($arg:ident : $ty:ty),* $(,)? } )* ) => {
        /// Every command name [`dispatch`] knows.
        pub const COMMANDS: &[&str] = &[$(stringify!($name)),*];

        /// Runs the command `name` with `args` (a JSON object, or null for none) and returns its
        /// result as JSON. Errors are messages for the user.
        pub async fn dispatch(cx: Arc<Ctx>, name: &str, args: J) -> Res<J> {
            let args = if args.is_null() { J::Object(Default::default()) } else { args };
            match name {
                $( stringify!($name) => commands!(@call $kind cx, name, args, $f, $($arg: $ty),*), )*
                _ => Err(format!("unknown command {name}")),
            }
        }
    };
    (@args $name:ident, $args:ident, $($arg:ident : $ty:ty),*) => {{
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        #[allow(dead_code)]
        struct A { $($arg: $ty),* }
        let A { $($arg),* } = serde_json::from_value($args).map_err(|e| format!("{}: bad arguments: {e}", $name))?;
        ($($arg,)*)
    }};
    (@call sync $cx:ident, $name:ident, $args:ident, $f:path, $($arg:ident : $ty:ty),*) => {{
        #[allow(unused_parens, clippy::unused_unit)]
        let ($($arg,)*) = commands!(@args $name, $args, $($arg: $ty),*);
        let out = tokio::task::spawn_blocking(move || $f(&$cx, $($arg),*)).await.map_err(|e| e.to_string())??;
        to_json(out)
    }};
    (@call async $cx:ident, $name:ident, $args:ident, $f:path, $($arg:ident : $ty:ty),*) => {{
        #[allow(unused_parens, clippy::unused_unit)]
        let ($($arg,)*) = commands!(@args $name, $args, $($arg: $ty),*);
        to_json($f(&$cx, $($arg),*).await?)
    }};
}

commands! {
    sync capabilities => capabilities {}
    sync get_settings => data::get_settings {}
    sync save_settings => data::save_settings { settings: Settings }
    sync status => data::status {}
    sync appearance_save => data::appearance_save { appearance: settings::Appearance }
    sync table_rows => data::table_rows { name: String }
    sync titles => data::titles {}
    sync title_detail => data::title_detail { product_id: String }
    sync cache_image => data::cache_image { name: String }
    sync inventory_page => data::inventory_page { start: u64, count: u64 }
    sync inventory_find => data::inventory_find { barcode: String }
    sync inventory_by_title => data::inventory_by_title { title_id: u32 }
    sync inventory_search => data::inventory_search { mode: String, query: String, limit: usize }
    sync label_defaults => sheet::label_defaults {}
    sync sheet_get => sheet::sheet_get {}
    sync sheet_add => sheet::sheet_add { label: labels::Label }
    sync sheet_remove => sheet::sheet_remove { position: u32 }
    sync sheet_clear => sheet::sheet_clear {}
    sync sheet_export => sheet::sheet_export { open: bool }
    sync label_modules => sheet::label_modules { barcode: String }
    sync title_code => sheet::title_code { title: String }
    sync next_free_barcode => sheet::next_free_barcode { start: String }
    sync title_duplicates => session::title_duplicates { product_type_id: i64, title: String, release_date: String }
    sync remove_preview => session::remove_preview { product_id: i64, whole_group: bool }
    sync remove_title => session::remove_title { product_id: i64, whole_group: bool }
    sync backups_status => backups::backups_status {}
    sync backups_save_settings => backups::backups_save_settings { backups: settings::BackupSettings }
    sync backup_now => backups::backup_now {}
    sync backup_restore => backups::backup_restore { id: String }
    sync backup_delete => backups::backup_delete { id: String }
    sync backup_verify => backups::backup_verify {}
    sync backup_open_folder => backups::backup_open_folder {}
    sync catalog_lookups => session::catalog_lookups {}
    sync title_group => session::title_group { product_id: i64 }
    sync create_title => session::create_title { spec: catalog::TitleSpec, poster: Option<session::PosterSource> }
    sync add_format => session::add_format { member_id: i64, product_type_id: i64 }
    sync poster_preview => session::poster_preview { poster: session::PosterSource }
    sync title_edit_get => session::title_edit_get { product_id: i64 }
    sync title_update => session::title_update { edit: catalog::TitleEdit, poster: Option<session::PosterSource>, all_formats: bool }
    sync title_carousel => session::title_carousel { product_id: i64, add: bool }
    sync title_groups => session::title_groups {}
    sync carousel_view => session::carousel_view {}
    sync carousel_front => session::carousel_front { product_id: i64 }
    sync carousel_move => session::carousel_move { product_id: i64, up: bool }
    sync barcode_options => session::barcode_options { product_id: u32 }
    sync barcode_check => session::barcode_check { barcode: String, product_id: u32 }
    sync session_get => session::session_get {}
    sync disc_add => session::disc_add { product_id: u32, barcode: String, position: u32, format_id: u32 }
    sync disc_remove => session::disc_remove { position: u32 }
    sync session_finish => session::session_finish {}
    sync session_discard => session::session_discard {}
    sync session_conflicts => session::session_conflicts {}
    sync session_accept_conflict => session::session_accept_conflict { barcode: String }
    sync maint_inventory => maintenance::maint_inventory { action: String, scope: maintenance::InvScope, dry_run: bool }
    sync maint_profile => maintenance::maint_profile { action: String, table: String, field: String, dry_run: bool }
    sync maint_check => maintenance::maint_check {}
    async tmdb_search => metadata::tmdb_search { query: String }
    async tmdb_movie => metadata::tmdb_movie { id: i64 }
    async igdb_search => metadata::igdb_search { query: String }
    async igdb_game => metadata::igdb_game { id: i64, product_type_id: i64 }
}
