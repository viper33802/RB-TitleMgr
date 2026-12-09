# Running TitleManager in a browser (web hosts)

TitleManager runs two ways from one codebase (#21):

- **Standalone desktop app** (`src-tauri`): a Tauri window. You choose copies of the kiosk files
  in Settings.
- **Inside another program's web UI**, for example the RB-Recomp kiosk's LAN web page at
  `/titlemgr/`. The same screens run in a browser and talk to the host over HTTP. The host owns
  the data files.

## Layout

| Crate | What |
|---|---|
| `crates/titlemgr-core` | All the logic (catalog rules, Add discs session and Finish, TMDB / IGDB lookups, maintenance, label sheet, backups, settings). No Tauri. Everything the screens call is one command table: `dispatch(name, args)`. |
| `crates/titlemgr-http` | An axum router: `POST v1/{command}` runs `dispatch`; `GET v1/sheet.pdf` downloads the label sheet. With the `web` feature it also serves the front end. |
| `crates/titlemgr-web` | The Vite build (`dist/`) embedded in a crate, so a host needs no Node.js. |
| `src-tauri` | The desktop app: a `Host` for the desktop and one Tauri command that forwards to `dispatch`. |

The front end (`src/`) is one build for both. `src/platform.ts` is the only file that imports
Tauri: it calls `invoke` in the desktop app and `fetch` in a browser.

A new command is added once, in the `commands!` table in `crates/titlemgr-core/src/lib.rs`, and
in `src/api.ts`. Both the desktop app and the HTTP API pick it up from there.

## What a host provides: the `Host` trait

| Hook | Desktop app | Kiosk (RB-Recomp `KioskHost`) |
|---|---|---|
| `config_dir`, `data_dir`, `cache_dir`, `backup_dir` | per-user app folders | kiosk data folders (one writer per backup store) |
| `load_settings` / `save_settings` | `settings.json`; data-file paths chosen in Settings | fills in the live data-file paths itself, whatever is saved |
| `write_gate(files)` | nothing (`Ok`) | kiosk file lock + idle grant, held for the whole write (incl. the backup just before it) |
| `after_write(files)` | nothing | reload the kiosk's catalog, reopen inventory.data |
| `detect_outside_changes()` | `true`: refuse to write a file that changed since it was opened | `false` if the kiosk writes the files itself; call `Ctx::reopen()` after the kiosk's own writes |
| `capabilities()` | `Capabilities::DESKTOP` | `Capabilities::WEB` |
| `open_path` | system opener | not available |

`Capabilities` tells the UI what to show:

- `nativePickers`: Browse buttons for data files and the export folder.
- `opener`: Settings > Backups > Open folder.
- `dataFiles`: the user picks the data files. Without it, Settings shows the host's paths read-only.
- `exportFolder`: label PDFs are saved to a folder. Without it, *Export PDF* downloads the PDF.

Posters: a picked or uploaded image is sent as bytes (`poster: { data }`), the same in both builds.
A downloaded TMDB / IGDB poster is sent as a path (`poster: { path }`). Without native pickers,
a path is accepted only inside the host's `cache_dir/posters`.

## Mounting it

```rust
let cx = Arc::new(titlemgr_core::Ctx::new(MyHost { .. }));
let app = axum::Router::new()
    .merge(titlemgr_http::mount("/titlemgr", cx))
    /* the host's own routes */;
```

Open `/titlemgr/` (with the slash): the build's asset paths are relative. `/titlemgr` redirects
there. Use `mount` rather than `Router::nest` alone: `nest` does not route `/titlemgr/` itself.
The page finds the API at `v1/` next to itself. A host page can set `window.TITLEMGR_API_BASE`
to point it elsewhere.

There is **no access control** in `titlemgr-http`. The host decides who reaches `/titlemgr/`
(reviewing that is deferred, #21).

Errors come back as `400` with the message as a JSON string, the same text the desktop app shows.
Poster uploads travel base64 inside the JSON, so request bodies may be up to 32 MB
(`titlemgr_http::MAX_BODY`).

## Trying it locally (test host)

```bash
npm run build
cargo run -p titlemgr-http --release --example serve -- \
  --profile /path/to/copy/profile.data --inventory /path/to/copy/inventory.data
```

Then open http://127.0.0.1:8080/titlemgr/. The example is a plain axum binary with web
capabilities. It writes the files you give it, so use copies. Settings, the session and backups
go to `work/titlemgr-serve/` (or `--dir`).

## Releases

The three crates share the app's version (`src-tauri/Cargo.toml`, `tauri.conf.json`,
`package.json`). A `v*` tag publishes them to the Gitea Cargo registry (`release.yml`, job
`crates`, which needs the `CARGO_REGISTRY_TOKEN` secret), next to the installers. RB-Recomp pins
that version, so its CI needs no Node.js. See [crates-registry.md](crates-registry.md).

## inventory.data with an RB-Recomp kiosk

The stock Redbox software never writes inventory.data, but the RB-Recomp kiosk does (barcode
corrections, new disc mappings). Inside the kiosk the write gate keeps the two from writing at
the same time. With the **standalone** app, copying an edited inventory.data back over the live
file would drop what the kiosk wrote since the copy was taken. That needs a merge or a refusal on
the RB-Recomp side; it is not decided here.
