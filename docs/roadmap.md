# Roadmap / backlog

## Done
- VistaDB 3.5 reader (`crates/vistadb3`), verified against the original DLL on the sample profile.data.
- Inventory archive reader/writer (`crates/plc-archive`).
- Record text parser/serializer (`crates/rbrecord`).
- Read-only viewer: Titles, Inventory, Tables, Settings (verified on Linux and macOS). Tabs keep their state for the whole session; Inventory search filters the grid by barcode prefix, title ID or title name, with title names shown; title barcodes are clickable (Titles panel -> Labels, and reprint chips on the Labels tab).
- Labels: native renderer (`crates/labels`) matching the V6.2 script (see `tools/label-parity`), Labels tab with the generated SLS12 sheet picker (replaces the 20 radio buttons), persistent sheet, next-free barcode, editable layout / format colours / product-type map, PDF export to the export folder.

## Open question: working copies vs editing live files
Decide before any write feature ships. What is known from the decompiled DLLs:
- `inventory.data` via `Archive.Open` - `FileStream(FileAccess.Read)` with .NET's default `FileShare.Read`: while the kiosk holds it, other processes can read but **writes fail** (Windows sharing violation, also enforced over SMB).
- `inventory.data` via `MemoryArchive.Open` - whole file copied into RAM, handle closed: no lock, but the kiosk **won't see changes until it reloads**.
- `profile.data` - VistaDB open mode comes from the kiosk's connection string (ExclusiveReadWrite / ExclusiveReadOnly / NonexclusiveReadWrite / NonexclusiveReadOnly / SharedReadOnly); VistaDB also caches pages, so an outside writer can leave a reader with stale or inconsistent pages.
How to settle it:
1. Static: search the decompiled kiosk software (RE-Project) for which loader opens inventory.data, the VistaDB connection string/open mode for profile.data, whether the kiosk ever writes either file, and when it reloads them.
2. Dynamic (definitive): on the running kiosk, Sysinternals `handle.exe profile.data` / `handle.exe inventory.data`, or Process Monitor filtered on the two paths, shows which process holds each file and its access + share mode.
Default until proven safe: keep the legacy flow - edit `.working` copies, validate (VistaDB re-open check), back up, then swap in while the kiosk app is stopped.

## Next
1. VistaDB writer - open questions in `docs/vistadb3-format.md`; every write validated by re-opening with the original DLL; edits go to `.working` copies (legacy workflow: working copy -> backup -> replace live).
2. Labels follow-ups: optionally add the label's barcode to inventory.data on export (legacy app did this before printing; needs the .working-copy workflow).
3. Editing in the UI (titles, product groups, inventory barcodes), then TMDB / IGDB lookups.

## UI decisions
- SLS12 labels are donuts: the 15 mm die-cut centre dot is waste, so the title code is printed on it for tracking.
- Label position is chosen on a generated SLS12 sheet graphic (4x5 round labels, real sheetlabels.com geometry); occupied positions show their barcode and format colour.
- **Keep the raw DB browsers in the final app** for long-term troubleshooting: the generic table browser (every profile.data table, record fields flattened, raw record text) and the full inventory.data grid. Eventually move them under a **Tools** section rather than top-level tabs.
- **Tools > DB maintenance** (planned):
  - inventory.data: clear rental counts (TotalRentalCount -> 0), clear barcode statuses (status -> Known), optionally scoped to a title / barcode range / status.
  - profile.data: clear title `do_not_rent_date`, and other unwanted record values (generic "remove/blank field X across table Y" with preview of affected rows).
  - Every maintenance action: dry-run count first, runs on working copies, backup before swap.
- Candidate Tools additions: flag duplicate barcodes in inventory.data (Redbox's sample has 23), file header/info view, integrity checks (archive sort order, VistaDB re-open check).
