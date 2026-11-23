# Framework decision - 2026-11-23

## What the legacy app is
`input/RB_TitleMgr.Export.ps1` (PS Studio export, ~6k lines, UTF-16LE):
- WinForms UI: 1 Form, TabControl (4 tabs), 6 DataGridViews (~49 columns), ~40 RadioButtons, ~34 Buttons, Open/Save/Folder dialogs.
- `profile.data` - **VistaDB 3.5** database via `VistaDB.NET20.dll`. Tables: ProductCatalog (11,695), ProductGroup (9,522), ProductType (18), Genres (40), ProductFamily (3), ProductRating (19). `Value` columns hold Redbox's `{ key = value , ... }` record text. Full CRUD (SELECT/INSERT/UPDATE/DELETE + Cache table insert).
- `inventory.data` - Redbox ProductLookupCatalog archive via `Redbox.ProductLookupCatalog.dll` (`Archive`, `MemoryArchive`, `Inventory`{Barcode, TitleId, Code, TotalRentalCount}). 25,790,285 fixed-size 18-byte records, sorted by barcode; app does binary search, Find, Write.
- Metadata lookups: TMDB (bearer token) and IGDB (Twitch OAuth client-credentials) REST APIs.
- Settings JSON: data paths, label script path, export folder, TMDB/IGDB creds.
- Working/backup copy workflow for the live data files.
- Labels: shells out to `SLS12_TitleBarcodes.V6_2.py` (pylibdmtx 8x18 DataMatrix, Pillow, fpdf, PyPDF2) -> 4x5 label sheet PDF, color-coded by format.

## Deciding constraint: VistaDB 3
VistaDB 3 is a proprietary, undocumented, .NET-only embedded database. Any non-.NET stack (Tauri, Electron, Flutter, Python/Qt) would require reverse-engineering its storage format before the app could read a single title. So the stack must be able to host the existing managed DLLs.

### Verified 2026-11-23 (.NET 8 SDK, Ubuntu 24.04 x64, real sample files)
| Test | Result |
|---|---|
| Load `VistaDB.NET20.dll` (v3.5.1.84, .NET 2.0) | OK |
| Open `profile.data` read-only, count all 6 tables | OK (after registering `CodePagesEncodingProvider` - needs cp1252) |
| INSERT / UPDATE / DELETE in a transaction + commit on a copy | OK |
| Load `Redbox.ProductLookupCatalog.dll` (.NET 4) | OK |
| `MemoryArchive.Open(inventory.data)`, index, `Archive.Find` | OK, 25,790,285 records |

Required at startup:
```csharp
System.Text.Encoding.RegisterProvider(System.Text.CodePagesEncodingProvider.Instance);
```
The data file must be writable (not read-only attribute) or VistaDB opens fail with Error 108.

## Choice
| Layer | Pick | Why |
|---|---|---|
| Runtime | **.NET 10 LTS** | Hosts both legacy DLLs unchanged; LTS to Nov 2028 (.NET 8 support ends Nov 2026). |
| UI | **Avalonia UI 11** (MIT) | Mature desktop UI on Win/macOS/Linux; DataGrid, TabControl, native file dialogs map 1:1 from the WinForms layout. MAUI has no Linux; WinForms/WPF are Windows-only. |
| Pattern | MVVM via CommunityToolkit.Mvvm | Separates DB/API services from views; testable. |
| profile.data | VistaDB.NET20.dll (referenced as lib) | Proven above. Parameterized queries replace string-built SQL. |
| inventory.data | ProductLookupCatalog.dll now -> native C# reader/writer later | 18-byte fixed records + header; small surface (Open/Find/FindIndex/indexer/Write). Removes a Redbox binary dependency. |
| HTTP/JSON | HttpClient + System.Text.Json | Built in. |
| Labels | ZXing.Net (DataMatrix, forced rectangular 8x18) + PDFsharp 6 (MIT) | Removes Python + 4 pip packages; one self-contained binary. |
| Settings | JSON in per-user app-data dir | Same keys as legacy config. |
| Packaging | `dotnet publish -r <rid> --self-contained -p:PublishSingleFile=true`; macOS `.app` bundle script; GitHub Actions matrix build | No runtime install on target machines. |

## Open items
- Confirm DataMatrix 8x18 output from ZXing.Net is byte-identical/scan-compatible with pylibdmtx output.
- VistaDB 3 is a commercial component: repo is private; keep it that way while the DLL is checked in.
- macOS signing/notarization (unsigned builds need right-click > Open / `xattr -d com.apple.quarantine`).
- Decide whether to keep DLL-based inventory access or ship the native reader for v1.
