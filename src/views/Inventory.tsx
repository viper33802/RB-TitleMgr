import type { ColDef, GridApi, IDatasource } from "ag-grid-community";
import { AgGridReact } from "ag-grid-react";
import { useGridTheme } from "../appearance";
import { useMemo, useRef, useState } from "react";
import { api, type InvRow } from "../api";

const PAGE = 500;
const LIMIT = 20000;
type Mode = "barcode" | "titleId" | "title";
const MODES: { id: Mode; label: string; placeholder: string }[] = [
  { id: "barcode", label: "Barcode", placeholder: "barcode or leading digits" },
  { id: "title", label: "Title name", placeholder: "part of a title name" },
  { id: "titleId", label: "Title ID", placeholder: "product id" },
];

export default function Inventory({ enabled, total }: { enabled: boolean; total: number }) {
  const gridTheme = useGridTheme();
  const gridApi = useRef<GridApi<InvRow> | null>(null);
  const [mode, setMode] = useState<Mode>("barcode");
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ rows: InvRow[]; total: number; titles: number; label: string } | null>(null);
  const [error, setError] = useState("");

  const cols = useMemo<ColDef<InvRow>[]>(
    () => [
      { field: "index", headerName: "#", width: 110, valueFormatter: (p) => (p.value == null ? "" : Number(p.value).toLocaleString()) },
      { field: "barcode", headerName: "Barcode", width: 175 },
      { field: "titleId", headerName: "Title ID", width: 100 },
      { field: "title", headerName: "Title", flex: 1, minWidth: 200 },
      { field: "status", headerName: "Status", width: 130 },
      { field: "rentals", headerName: "Rentals", width: 95 },
    ],
    [],
  );

  const datasource = useMemo<IDatasource>(
    () => ({
      getRows: (p) => {
        api
          .inventoryPage(p.startRow, p.endRow - p.startRow)
          .then((rows) => p.successCallback(rows, total))
          .catch(() => p.failCallback());
      },
    }),
    [total],
  );

  const search = async () => {
    const q = query.trim();
    if (!q) return;
    setBusy(true);
    setError("");
    try {
      const r = await api.inventorySearch(mode, q, LIMIT);
      const label = MODES.find((m) => m.id === mode)!.label.toLowerCase();
      setResult({ ...r, label: `${label} "${q}"` });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const showAll = (jumpTo?: number) => {
    setResult(null);
    if (jumpTo != null)
      setTimeout(() => {
        const g = gridApi.current;
        if (!g) return;
        g.ensureIndexVisible(jumpTo, "middle");
        setTimeout(() => g.getDisplayedRowAtIndex(jumpTo)?.setSelected(true, true), 300);
      }, 250);
  };

  if (!enabled) return <p className="hint">Open the kiosk files first: Settings → Data files, then Save &amp; open.</p>;

  const mdef = MODES.find((m) => m.id === mode)!;
  return (
    <div className="pane grow">
      <div className="toolbar">
        <select value={mode} onChange={(e) => setMode(e.target.value as Mode)}>
          {MODES.map((m) => (
            <option key={m.id} value={m.id}>
              {m.label}
            </option>
          ))}
        </select>
        <input className="wide" placeholder={mdef.placeholder} value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search()} />
        <button className="primary" onClick={search} disabled={busy || !query.trim()}>
          {busy ? "Searching..." : "Search"}
        </button>
        {result && <button onClick={() => showAll()}>Show all records</button>}
        <span className="muted">
          {result
            ? `${result.total.toLocaleString()} record${result.total === 1 ? "" : "s"} for ${result.label}` +
              (result.label.startsWith("title name") ? ` across ${result.titles} title${result.titles === 1 ? "" : "s"}` : "") +
              (result.total > result.rows.length ? ` (showing first ${result.rows.length.toLocaleString()})` : "") +
              " - double-click a row to see it in the full archive"
            : `all ${total.toLocaleString()} records`}
        </span>
        {error && <span className="error">{error}</span>}
      </div>
      <div className="grid">
        {result ? (
          <AgGridReact<InvRow>
            theme={gridTheme}
            key={`result-${result.label}`}
            rowData={result.rows}
            columnDefs={cols}
            defaultColDef={{ sortable: true, filter: true, resizable: true }}
            overlayNoRowsTemplate="No matching records"
            onRowDoubleClicked={(e) => e.data && showAll(e.data.index)}
          />
        ) : (
          <AgGridReact<InvRow>
            theme={gridTheme}
            key="all"
            columnDefs={cols}
            rowModelType="infinite"
            datasource={datasource}
            cacheBlockSize={PAGE}
            maxBlocksInCache={40}
            rowSelection={{ mode: "singleRow", checkboxes: false, enableClickSelection: true }}
            onGridReady={(e) => (gridApi.current = e.api)}
          />
        )}
      </div>
    </div>
  );
}
