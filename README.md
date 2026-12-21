# RB TitleManager

A desktop app for keeping a Redbox kiosk's title catalog and disc barcodes up to date. It runs on Windows, macOS and Linux.

It replaces the PowerShell Studio **Redbox TitleManager**, which also needed external DLLs, Python libraries and a Python label script. Everything is now one self-contained program.

![Add discs](docs/screenshots/add-discs-search.png)

## What it does

You take copies of the kiosk's two data files and a stack of discs to a second computer. There you:

1. Find each disc's title, or create it from TMDB (movies) or IGDB (games).
2. Give the disc a barcode, either reusing one or taking a new one.
3. Place a label for it on a 20-up round-label sheet (SLS12), then print the sheet.

Finish writes the new barcodes, and you copy both files back to the kiosk together.

| File | Format | What the app changes |
|---|---|---|
| `profile.data` | VistaDB 3.5 database | titles (ProductCatalog), title groups (ProductGroup), posters (Cache), carousel flags |
| `inventory.data` | ProductLookupCatalog archive | barcode -> title, status, rental count |

The app reads and writes both formats natively: a Rust VistaDB 3.5 reader/writer, byte-identical to the original engine, and an inventory archive writer. Neither the original DLLs nor .NET is needed.

## Screens

### Add discs (the main loop)
One disc at a time. The label sheet and the session log are always visible on the right.

**1. Find.** Type the title on the disc. Each row is one title, with the formats it has (DVD / Blu-ray / 4K UHD, or the game platform). Use ↑ ↓ and Enter, or click.

**2. Not listed?** *Look up on TMDB / IGDB* replaces the list and runs the search straight away. Picking a match fills in the new-title form: title, date, rating, genres, runtime, cast, studio, box office, description and poster. *Create title and continue* goes on to step 3.

| Matches | Pre-filled form |
|---|---|
| ![TMDB matches](docs/screenshots/add-discs-lookup.png) | ![New title form](docs/screenshots/add-discs-new-title.png) |

**3. The disc.** Pick the disc's format. A dashed `+` button means the title has no entry in that format yet; clicking it adds one to the title group after a confirm. The best barcode is filled in:
- An existing barcode with status *Known* and the fewest rentals is preferred.
- Otherwise the next free new barcode is used.

*Add to sheet #N*, or Enter, places the label and returns to an empty search box. The last format used stays selected for the next disc.

![Disc step](docs/screenshots/add-discs-disc.png)

**Finish** writes all pending barcodes to `inventory.data` in one pass. The file is checked, then swapped in. New titles and formats are written to `profile.data` right away, each in one crash-safe step.

### Titles
One row per title, with its formats. The side panel has:
- a tab per format, with its barcodes and *Make label*;
- *Edit*, which applies to every format of the title by default;
- carousel Add / Remove.

![Titles](docs/screenshots/titles.png)

### Titles > Carousel
The movies the kiosk home screen cycles through while idle, in the kiosk's order:
- Hit Movies first, then Top 20; within each, newest sort date, then box office.
- The kiosk shows the first 11 that are in stock. The rest are standby.
- Titles the kiosk would skip are greyed out, with the reason (no poster, marked for sale, do-not-rent date passed).
- Below the list are the New Releases titles the kiosk tops up from.
- If fewer than 9 qualify, the kiosk hides the carousel.

Each row has ▲ ▼ arrows (move one place within Hit Movies or Top 20), *Move to front* and *Remove*, and *Add a movie...* adds one. Stock levels are only known on the kiosk, so the list shows what *can* be shown.

![Carousel](docs/screenshots/carousel.png)

### Labels
Make or reprint single labels and manage the sheet: export to PDF, clear, and pick a position by clicking it. The preview shows the label exactly as printed. *Adjust layout...* holds the printer alignment and the format colours.

![Labels](docs/screenshots/labels.png)

### Tools
- **Maintenance.** Each action has a **Count** step, which only says what *would* change. **Apply** asks first, then writes (see Data safety for backups). Hover the ⓘ next to an action for what it does and when to use it.
  - inventory.data: sort into barcode order; clear stale thinning statuses; reset rental counts (scoped by title, barcode prefix or status).
  - profile.data: clear the carousel, clear do-not-rent dates, remove a field.
  - Integrity check (read-only).
- **Tables / Inventory.** Raw browsers for every profile.data table and for the full inventory.data, for troubleshooting.

![Tools > Maintenance](docs/screenshots/tools-maintenance.png)

### Settings
- **Appearance:** light, dark, or match the system; text size 100-150% (also Ctrl/Cmd with + − 0). The header button switches light / dark.
- **Data files:** the copies of `profile.data` and `inventory.data`, and the label export folder.
- **Backups:** automatic, deduplicated snapshots before the first change of each session and at Finish (keep 50 and/or 2 GB), with restore and *Open folder*. See [docs/backups.md](docs/backups.md).
- **Movie and game lookups:** TMDB bearer token, and IGDB (Twitch) client ID and secret.

![Settings](docs/screenshots/settings.png)

### Dark mode
| | |
|---|---|
| ![Dark search](docs/screenshots/add-discs-search-dark.png) | ![Dark titles](docs/screenshots/titles-dark.png) |

## Using it with a kiosk

1. Copy `profile.data` and `inventory.data` from the kiosk to the computer running the app.
2. **Settings > Data files:** select the copies, then *Save & open*.
3. **Add discs:** work through the stack, then **Finish**.
4. **Labels / Export PDF:** print on SLS12 sheets.
5. Copy **both** files back to the kiosk together.

Things to know (details in [docs/kiosk-data-usage.md](docs/kiosk-data-usage.md)):
- With the community data DLL the kiosk re-reads `profile.data` every 120 s. Copy it under a temporary name, then rename.
- A leftover `RapidStatus.active` on the kiosk overrides `inventory.data`. Removing it is a manual step on the kiosk; the app has no kiosk access.
- PS5, Xbox Series X|S and 3D Blu-ray show as DVD on the kiosk. The app warns before creating them.
- The kiosk skips a whole title over one bad date. The app validates every date it writes.

## Data safety
- **Backups:** a snapshot of both files is taken before the first change of each session and at Finish. Snapshots are deduplicated at the byte level, so each one costs only what changed.
- **Crash safety:** profile.data changes go through a page journal, so an interrupted write is rolled back when the file is next opened. inventory.data is rewritten to a temporary file, verified, then swapped in.
- **External-change guard:** the app refuses to write if a file was changed by something else after it was opened.
- **Sessions:** pending barcodes survive a restart. The session log records every change.

## Building

Prerequisites: [Rust](https://rustup.rs) 1.85+ (edition 2024), Node.js 20.19+ or 22.12+, and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/) for your OS (WebView2 on Windows, Xcode tools on macOS, WebKitGTK on Linux).

```
npm install
npm run tauri dev       # run in development
npm run tauri build     # installers in target/release/bundle/
```

A local build only makes installers for the OS it runs on. Tester builds come from Gitea Actions: every push to `main` is tested, and a `v*` tag publishes Windows, macOS and Linux installers to a Gitea release. See [docs/ci.md](docs/ci.md).

### Tests
```
cargo test --workspace
VISTADB_SAMPLE=/path/to/profile.data PLC_SAMPLE=/path/to/inventory.data cargo test --workspace --release
```
Sample-based tests need copies of real data files. These are not in the repo.

### In a browser
```
npm run build
cargo run -p titlemgr-http --release --example serve -- --profile <copy> --inventory <copy>
```
then open http://127.0.0.1:8080/titlemgr/. See [docs/web-host.md](docs/web-host.md).

### Testing the metadata lookups offline
The TMDB / IGDB base URLs can be pointed at a local mock:
`RBTM_TMDB_URL`, `RBTM_TMDB_IMG`, `RBTM_IGDB_URL`, `RBTM_IGDB_IMG`, `RBTM_TWITCH_URL`.

## Repo layout
| Path | What |
|---|---|
| `src/` | React + TypeScript UI (`views/` one file per tab); `platform.ts` is the only file that talks to Tauri |
| `src-tauri/` | the desktop app: a thin Tauri wrapper over `titlemgr-core` |
| `crates/titlemgr-core` | all the app logic: catalog rules, Add discs session and Finish, backups, maintenance, TMDB / IGDB clients |
| `crates/titlemgr-http` | HTTP API and test host, for running TitleManager in a browser (e.g. the RB-Recomp kiosk web UI) |
| `crates/titlemgr-web` | the front-end build embedded in a crate, served by web hosts |
| `crates/vistadb3` | VistaDB 3.5 reader / writer with page journal |
| `crates/plc-archive` | inventory.data reader / writer |
| `crates/rbrecord` | Redbox record text (`{ key = value , ... }`) parser / serializer |
| `crates/labels` | SLS12 label sheet renderer (DataMatrix, PDF) |
| `crates/snapstore` | deduplicated snapshot store for backups |
| `tools/` | dev-only tools (VistaDB oracle, label parity); see `tools/README.md` |
| `docs/` | design notes, data formats, kiosk research, roadmap |

The `crates/` libraries are published to the self-hosted Gitea Cargo registry (`MIT OR Apache-2.0`) for reuse in other Redbox projects; see [docs/crates-registry.md](docs/crates-registry.md).

`input/` (the legacy app and the original DLLs, for reference) is kept locally and is never committed.

## Docs
- [docs/workflow.md](docs/workflow.md): the disc workflow and the rules for new titles, barcodes and the carousel
- [docs/kiosk-data-usage.md](docs/kiosk-data-usage.md): which fields the kiosk uses, and how
- [docs/backups.md](docs/backups.md): backups and crash safety
- [docs/vistadb3-format.md](docs/vistadb3-format.md): VistaDB 3.5 file format notes
- [docs/label-layout.md](docs/label-layout.md): label sheet geometry
- [docs/web-host.md](docs/web-host.md): running TitleManager in a browser, inside another program (the `Host` trait, mounting, the test host)
- [docs/FRAMEWORK.md](docs/FRAMEWORK.md): why Tauri + Rust + React
- [docs/roadmap.md](docs/roadmap.md): status and open items
