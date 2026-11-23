# Roadmap / backlog

## Done
- VistaDB 3.5 reader (`crates/vistadb3`), verified against the original DLL on the sample profile.data.
- Inventory archive reader/writer (`crates/plc-archive`).
- Record text parser/serializer (`crates/rbrecord`).
- Read-only viewer: Titles, Inventory, Tables, Settings (verified on Linux and macOS).

## Next
1. VistaDB writer - open questions in `docs/vistadb3-format.md`; every write validated by re-opening with the original DLL; edits go to `.working` copies (legacy workflow: working copy -> backup -> replace live).
2. Labels - DataMatrix 8x18 parity with pylibdmtx, PDF sheet from `docs/label-layout.md`, all layout values as user settings.
3. Editing in the UI (titles, product groups, inventory barcodes), then TMDB / IGDB lookups.

## UI decisions
- **Keep the raw DB browsers in the final app** for long-term troubleshooting: the generic table browser (every profile.data table, record fields flattened, raw record text) and the full inventory.data grid. Eventually move them under a **Tools** section rather than top-level tabs.
- Candidate Tools additions: flag duplicate barcodes in inventory.data (Redbox's sample has 23), file header/info view, integrity checks (archive sort order, VistaDB re-open check).
