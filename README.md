# RB-TitleMgr

Cross-platform (Windows / macOS / Linux) rewrite of the PowerShell Studio **Redbox TitleManager** app.

Stack: **Tauri 2 - Rust backend, React + TypeScript frontend, AG Grid Community.** See [docs/FRAMEWORK.md](docs/FRAMEWORK.md).

The app opens and updates two external Redbox data files selected in settings - `profile.data` (VistaDB 3.5) and `inventory.data` (ProductLookupCatalog archive). They are not part of the app; sample copies are kept locally for testing and are git-ignored.

## Repo layout
- `input/` - legacy app for reference (PS Studio export, Python label script, original DLLs).
- `docs/` - design decisions and format notes.
- `.opencode/` - OpenCode RE agent/command definitions.
