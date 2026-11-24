# Roadmap / backlog

## Done
- VistaDB 3.5 reader (`crates/vistadb3`), verified against the original DLL on the sample profile.data.
- Inventory archive reader/writer (`crates/plc-archive`).
- Record text parser/serializer (`crates/rbrecord`).
- Read-only viewer: Titles, Inventory, Tables, Settings (verified on Linux and macOS). Tabs keep their state for the whole session; Inventory search filters the grid by barcode prefix, title ID or title name, with title names shown; title barcodes are clickable (Titles panel -> Labels, and reprint chips on the Labels tab).
- Labels: native renderer (`crates/labels`) matching the V6.2 script (see `tools/label-parity`), Labels tab with the generated SLS12 sheet picker (replaces the 20 radio buttons), persistent sheet, next-free barcode, editable layout / format colours / product-type map, PDF export to the export folder.

## Decided: edit copies on a second device
The app runs on a separate device against copies of the kiosk files (see `docs/workflow.md`), so there is no live-file contention. Writes go to the selected files with an automatic per-session backup. (Findings kept for reference: `Archive.Open` holds `inventory.data` with `FileShare.Read`, `MemoryArchive.Open` loads it into RAM; VistaDB's open mode comes from the kiosk connection string.)

## Next (ordered for the primary workflow in docs/workflow.md)
1. **VistaDB writer** - inserts/updates for ProductCatalog, ProductGroup, TitleRollupXREF and Cache (image blobs -> extent pages); open questions in `docs/vistadb3-format.md`; every write validated by re-opening with the original DLL.
2. **inventory.data writes in the app** - new barcode records via `plc-archive` insert; per-session backup.
3. **Add discs view** - the search -> resolve title (existing / add format / TMDB / IGDB) -> barcode -> sheet position loop, implementing the rules in `docs/workflow.md`.
4. **TMDB / IGDB clients** - search + detail fetch, poster resize to 262x370 JPEG.
5. **Title editing** incl. the legacy carousel features (add/remove a group to "Hit Movies" 1020 / "Top 20 Movies" 1093, see `docs/workflow.md`).
6. **Tools > DB maintenance** (below).

## UI decisions
- SLS12 labels are donuts: the 15 mm die-cut centre dot is waste, so the title code is printed on it for tracking.
- Label position is chosen on a generated SLS12 sheet graphic (4x5 round labels, real sheetlabels.com geometry); occupied positions show their barcode and format colour.
- **Keep the raw DB browsers in the final app** for long-term troubleshooting: the generic table browser (every profile.data table, record fields flattened, raw record text) and the full inventory.data grid. Eventually move them under a **Tools** section rather than top-level tabs.
- **Tools > DB maintenance** (planned):
  - inventory.data: clear rental counts (TotalRentalCount -> 0), clear barcode statuses (status -> Known), optionally scoped to a title / barcode range / status.
  - profile.data: backfill missing TitleRollupXREF rows for movie titles that belong to a ProductGroup (116 in the sample, mostly legacy-app additions).
  - profile.data: clear the carousel (genres 1020 / 1093, restore sort_date = release_date).
  - profile.data: clear title `do_not_rent_date`, and other unwanted record values (generic "remove/blank field X across table Y" with preview of affected rows).
  - Every maintenance action: dry-run count first, runs on working copies, backup before swap.
- Candidate Tools additions: flag duplicate barcodes in inventory.data (Redbox's sample has 23), file header/info view, integrity checks (archive sort order, VistaDB re-open check).
