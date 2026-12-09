# Roadmap / backlog

## Done
- VistaDB 3.5 reader (`crates/vistadb3`), verified against the original DLL on the sample profile.data.
- Inventory archive reader/writer (`crates/plc-archive`).
- Record text parser/serializer (`crates/rbrecord`).
- Read-only viewer: Titles, Inventory, Tables, Settings (verified on Linux and macOS). Tabs keep their state for the whole session; Inventory search filters the grid by barcode prefix, title ID or title name, with title names shown; title barcodes are clickable (Titles panel -> Labels, and reprint chips on the Labels tab).
- Labels: native renderer (`crates/labels`) matching the V6.2 script (see `tools/label-parity`), Labels tab with the generated SLS12 sheet picker (replaces the 20 radio buttons), persistent sheet, next-free barcode, editable layout / format colours / product-type map, PDF export to the export folder.

## Decided: edit copies on a second device
The app runs on a separate device against copies of the kiosk files (see `docs/workflow.md`), so there is no live-file contention. Writes go to the selected files; backups and crash safety are described in `docs/backups.md`. (Findings kept for reference: `Archive.Open` holds `inventory.data` with `FileShare.Read`, `MemoryArchive.Open` loads it into RAM; VistaDB's open mode comes from the kiosk connection string.)

## Research
- How the kiosk (`Redbox.Rental.Services.dll` 1.88.0.80, community build) uses each field of profile.data and inventory.data: `docs/kiosk-data-usage.md`. Finding to act on: product types 20 (PS5), 21 (Xbox Series X/S) and 22 (3D Blu-ray) load as DVD on the kiosk (Model `TitleType` enum stops at 19), so the app must warn before creating them. NC-17 (27) has no kiosk rating label. No app-side `RapidStatus.active` check (the app has no kiosk access); removing a stale one is a manual kiosk step. Writes must validate dates (`yyyyMMdd` / `yyyyMMddHHmmss`) because the kiosk skips a whole title on one bad value. Poster changes need a new image name. With the community Data DLL the kiosk re-reads profile.data every 120 s, so copy-back can be a temp-name copy plus rename. A stale `RapidStatus.active` on the kiosk overrides inventory.data.

## Next (ordered for the primary workflow in docs/workflow.md)
1. ~~VistaDB writer~~ - **done**: inserts + updates byte-identical to the engine (`crates/vistadb3`, `tests/writer_oracle.rs`).
   ~~Backups~~ - **done**: deduplicated snapshots (`crates/snapstore`), page journal for crash safety (`vistadb3::apply_journaled` / `recover`), Settings > Backups. See `docs/backups.md`.
   ~~profile.data writes in the app~~ - **done**: new movie / new game / add format to group (`crates/titlemgr-core/src/catalog.rs`), journaled and verified (`profile_write.rs`); kiosk checks (date format, runtime, type and rating warnings). Results read correctly with the original VistaDB engine.
2. ~~inventory.data writes in the app~~ - **done**: pending barcodes in `session.json`, written at Finish with `plc_archive::rewrite` (checked, atomic rename); see `docs/backups.md`.
3. ~~Add discs view~~ - **done**: the search -> resolve title (existing / add format / new title) -> barcode -> sheet position loop, with Finish. New titles are entered by hand until step 4.
4. ~~TMDB / IGDB clients~~ - **done**: search + details pre-fill the new-title form (`crates/titlemgr-core/src/metadata.rs`), legacy requests and field rules; posters downloaded and converted on Create. Needs the keys in Settings and internet; mapping is unit-tested against recorded response shapes (not yet run against the live APIs).
5. ~~Title editing~~ - **done**: Titles panel > Edit (editable fields only, every other field kept; group name; poster; do-not-rent date) and Add to / Remove from carousel (whole group, legacy rules).
6. ~~Tools > DB maintenance~~ - **done**: Tools tab (Maintenance, Tables, Inventory). Each action counts first, then applies with a backup: clear stale thinning statuses, reset rental counts (scoped), clear carousel, clear do-not-rent dates, remove a field (protected tables and required fields refused), integrity check (re-encode, full table reads, kiosk parse rules, archive order, duplicate barcodes).

7. ~~Workflow pass~~ - **done**: Titles grid is one row per title group with its formats (DVD / Blu-ray / 4K chips) and a group panel (format tabs, barcodes, Make label, Edit applies to every format by default); Titles > Carousel shows the kiosk's carousel order with Move to front / Remove / Add; Add discs redesigned as find -> look up -> disc steps (`docs/workflow.md`); TMDB / IGDB requests are async (the blocking client hung the app).
8. ~~Appearance + README~~ - **done**: light / dark / match-system theme (header toggle), text size 100-150 % (default 115 %, Ctrl/Cmd + − 0), larger base font; Tools Count now says what *would* change; full README with screenshots (`docs/screenshots/`).

## Open
- Run the TMDB / IGDB lookups against the live APIs with real keys (the build environment has no access to them; the request flow is tested against a local mock via `RBTM_TMDB_URL` / `RBTM_TMDB_IMG` / `RBTM_IGDB_URL` / `RBTM_IGDB_IMG` / `RBTM_TWITCH_URL`).
- First real session on copies of the kiosk files, then on the kiosk.
- **New game platforms / ModTool** (#8, #9). Plan:
  - `catalog::GAME_PLATFORMS` is the single list of game platforms: ProductType name and id, IGDB platform ids, whether the stock kiosk shows it, default label format. Adding a platform is one row there.
  - profile.data's ProductType table decides what the Platform dropdown offers. PS5 (20) and Xbox Series X/S (21) are already in Redbox's file and can be picked today; the form warns that the stock kiosk loads them as DVD.
  - ModTool: adds missing ProductType rows to profile.data and teaches `Redbox.Rental.Services.dll` / the Model `TitleType` enum the new ids. After that, set `kiosk_shows` (and `KIOSK_TYPES`) for those platforms so the warnings go away. Open question: how TitleManager detects a modded kiosk DLL instead of a code change.
  - VR is a requirement, not a platform: VR games ship on the console's discs (PS VR -> PS4, PS VR2 -> PS5; PC-only VR has no discs). Redbox already models accessory requirements as `sub_platform_id` (SubPlatform table: "PS4 Move Required", "Kinect Compatible", ...). Plan: ModTool or a Maintenance action adds "PlayStation VR Required" / "PlayStation VR2 Required" rows; TitleManager gets a "Requires" picker fed from the SubPlatform table, pre-set from IGDB when the game is on PS VR / PS VR2. Unverified: whether the kiosk shows a badge for a SubPlatform id it didn't ship with (check in the Rental DLL decompile).

## UI decisions
- SLS12 labels are donuts: the 15 mm die-cut centre dot is waste, so the title code is printed on it for tracking.
- Label position is chosen on a generated SLS12 sheet graphic (4x5 round labels, real sheetlabels.com geometry); occupied positions show their barcode and format colour.
- **Backups** (Settings > Backups): on by default, can be turned off; keep 50 and/or 2 GB; one full compressed copy of the oldest backup; folder in the app data folder with an Open folder link.
- **Raw DB browsers are kept** for long-term troubleshooting, now under **Tools**: the generic table browser (every profile.data table, record fields flattened, raw record text) and the full inventory.data grid.
- **Tools > DB maintenance** (implemented):
  - inventory.data (decided; the stock Redbox software never writes this file, so its statuses and counts are a frozen Redbox snapshot. The RB-Recomp kiosk does write it: see `docs/web-host.md`):
    - **Clear stale thinning statuses**: Thinned (3), Rebalancing (7) and Redeployment (8) -> Known across the whole file. These are Redbox thin orders that would get reused barcodes pulled. Written like every inventory.data change: new file, checked, swapped in.
    - **Damaged, WrongTitle, Fraud (and PR1/PR2, believed to be promotion statuses; unused by the kiosk code and absent from the sample) are never cleared globally**: they protect against vending a bad original disc. They are cleared only when a barcode is reused (see `docs/workflow.md`).
    - **Reset rental counts**: available, optionally scoped (title / barcode prefix / status), not a default. Counts are the only wear indicator for original Redbox discs.
  - profile.data: clear the carousel (genres 1020 / 1093, restore sort_date = release_date).
  - profile.data: clear title `do_not_rent_date`, and other unwanted record values (generic "remove/blank field X across table Y" with preview of affected rows).
  - Every maintenance action: dry-run count first, then the write (journaled for profile.data; new file + swap for inventory.data). Backups: one snapshot before the first change of each app session (and after Finish), not before every action. inventory.data actions refuse while Add discs has pending barcodes.
- Candidate Tools additions: flag duplicate barcodes in inventory.data (Redbox's sample has 23), file header/info view, integrity checks (archive sort order, VistaDB re-open check).
