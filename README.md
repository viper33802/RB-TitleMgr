# RB-TitleMgr

Cross-platform (Windows / macOS / Linux) rewrite of the PowerShell Studio **Redbox TitleManager** app.

Status: **framework selected, no app code yet.** See [docs/FRAMEWORK.md](docs/FRAMEWORK.md).

## Stack
- .NET 10 (LTS) / C#
- Avalonia UI 11 (+ Avalonia.Controls.DataGrid)
- VistaDB 3.5.1.84 (`VistaDB.NET20.dll`) for `profile.data` - verified working on .NET/Linux
- `Redbox.ProductLookupCatalog.dll` for `inventory.data` - verified working on .NET/Linux (slated for native C# reimplementation)
- Label generation (replaces `SLS12_TitleBarcodes.V6_2.py`): ZXing.Net DataMatrix + PDFsharp 6
- Self-contained single-file publish per RID: `win-x64`, `osx-arm64`, `osx-x64`, `linux-x64`

## Repo layout
- `input/` - legacy app (PS Studio export, Python label script, DLLs). Sample `*.data` files are kept locally only (git-ignored).
- `docs/` - design decisions.
- `.opencode/` - OpenCode RE agent/command definitions.
