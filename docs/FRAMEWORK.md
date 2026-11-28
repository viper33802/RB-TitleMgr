# Framework decision - 2026-11-23

**Tauri 2 - Rust backend, React + TypeScript frontend, AG Grid Community.**

> Correction note: commit `8644d32` recorded a .NET 10 / Avalonia stack before the
> framework had been decided. That was premature; this document supersedes it.

## What the legacy app does
`input/RB_TitleMgr.Export.ps1` (PS Studio export, ~6k lines, UTF-16LE):
- WinForms UI: 1 Form, TabControl (4 tabs), 6 DataGridViews (~49 columns), ~40 RadioButtons, ~34 Buttons, Open/Save/Folder dialogs.
- Opens and updates two **external** Redbox data files chosen in settings (they are not part of the app):
  - `profile.data` - VistaDB 3.5 database. Tables: ProductCatalog, ProductGroup, ProductType, Genres, ProductFamily, ProductRating, Cache. `Value` columns hold Redbox's `{ key = value , ... }` record text. Full CRUD.
  - `inventory.data` - Redbox ProductLookupCatalog archive: header + fixed 18-byte records (Barcode, TitleId, Code, TotalRentalCount) sorted by barcode; binary search, find, write.
- Working-copy / backup / replace-live workflow for those files (replaced by automatic snapshots + journaled writes, see `docs/backups.md`).
- Metadata lookups: TMDB (bearer token), IGDB (Twitch OAuth client credentials).
- Settings JSON: data paths, export folder, TMDB/IGDB credentials.
- Labels: shells out to `SLS12_TitleBarcodes.V6_2.py` (pylibdmtx 8x18 DataMatrix, Pillow, fpdf, PyPDF2) -> 4x5 label-sheet PDF, color-coded by format.

## Options reviewed
| Stack | Verdict |
|---|---|
| **Tauri 2 (Rust + TS)** | **Chosen.** Small native binaries; web UI gives the best data grids; Rust suits page-level binary formats and memory-mapping a ~0.5 GB archive. |
| Go + Wails | Close second; thinner PDF/DataMatrix ecosystem, smaller framework community. |
| Electron + TS | 150 MB+ bundles, high memory; no advantage over Tauri for this app. |
| Python + PySide6 | Reuses label script, but per-OS packaging pain, large bundles, native libdmtx bundling. |
| .NET 10 + Avalonia | Legacy DLLs run unchanged (verified), but not preferred; would ship a commercial DLL. |
| Flutter / Compose MP | Weaker grid story; nothing favours them. |

## Stack
| Layer | Pick |
|---|---|
| Shell | Tauri 2 |
| Backend | Rust (workspace crates) |
| Frontend | React + TypeScript (Vite) |
| Grid | AG Grid Community (MIT) via `ag-grid-react` |
| profile.data | `crates/vistadb3` - native Rust reader/writer, reverse-engineered |
| inventory.data | `crates/plc-archive` - native Rust reader/writer (memory-mapped) |
| HTTP | `reqwest` + `serde_json` |
| Labels | Rust DataMatrix + PDF crates (8x18 rectangular output to be verified against pylibdmtx) |
| CI / packaging | Gitea Actions (`.gitea/workflows/`) on git.lunatick.dedyn.io: Linux runner (CI, Linux bundles, Windows installer cross-built with cargo-xwin) and macOS runner; Tauri bundler. See `docs/ci.md` |

## VistaDB 3 reverse-engineering
No public spec or reader exists. Observations from the sample `profile.data`:
- Not encrypted or compressed; record `Value` text is plain ASCII; schema catalog strings are UTF-16LE.
- Record/blob data aligned to 1 KB pages; Cache table holds ~10.7k raw JPEG blobs.
- `VistaDB.NET20.dll` (3.5.1.84) is name-obfuscated but decompilable IL.

**Test oracle (dev-only, never shipped):** the original DLL runs on .NET 8 under Linux and opens/edits the sample files (verified 2026-11-23: read all tables; INSERT/UPDATE/DELETE + commit on a copy; requires registering `CodePagesEncodingProvider` for cp1252). The Rust implementation is validated by differential tests against it.

Plan: read-only first (all tables, round-trip against oracle dumps), then writes (in-place page edits with index maintenance, or full-file rebuild), each validated by re-opening with the oracle.

## Open items
- DataMatrix 8x18 output parity with pylibdmtx.
- VistaDB write strategy (in-place vs rebuild) after format mapping.
- macOS signing/notarization.
- Repo stays private while `input/` holds the proprietary DLLs.
