# Roadmap / backlog

## Done
- VistaDB 3.5 reader (`crates/vistadb3`), verified against the original DLL on the sample profile.data.
- Inventory archive reader/writer (`crates/plc-archive`).
- Record text parser/serializer (`crates/rbrecord`).
- Read-only viewer: Titles, Inventory, Tables, Settings (verified on Linux and macOS).
- Labels: native renderer (`crates/labels`) matching the V6.2 script (see `tools/label-parity`), Labels tab with the generated SLS12 sheet picker (replaces the 20 radio buttons), persistent sheet, next-free barcode, editable layout / format colours / product-type map, PDF export to the export folder.

## Next
1. VistaDB writer - open questions in `docs/vistadb3-format.md`; every write validated by re-opening with the original DLL; edits go to `.working` copies (legacy workflow: working copy -> backup -> replace live).
2. Labels follow-ups: optionally add the label's barcode to inventory.data on export (legacy app did this before printing; needs the .working-copy workflow); confirm whether SLS12 labels have a hub hole (preview draws a dashed 15 mm hub - the script prints the title code at the centre).
3. Editing in the UI (titles, product groups, inventory barcodes), then TMDB / IGDB lookups.

## UI decisions
- Label position is chosen on a generated SLS12 sheet graphic (4x5 round labels, real sheetlabels.com geometry); occupied positions show their barcode and format colour.
- **Keep the raw DB browsers in the final app** for long-term troubleshooting: the generic table browser (every profile.data table, record fields flattened, raw record text) and the full inventory.data grid. Eventually move them under a **Tools** section rather than top-level tabs.
- Candidate Tools additions: flag duplicate barcodes in inventory.data (Redbox's sample has 23), file header/info view, integrity checks (archive sort order, VistaDB re-open check).
