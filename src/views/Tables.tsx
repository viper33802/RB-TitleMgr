import type { ColDef } from "ag-grid-community";
import { AgGridReact } from "ag-grid-react";
import { useGridTheme } from "../appearance";
import { useEffect, useMemo, useState } from "react";
import { api, type TableRows } from "../api";

export default function Tables({ enabled, tables }: { enabled: boolean; tables: { name: string; rows: number }[] }) {
  const gridTheme = useGridTheme();
  const [name, setName] = useState("ProductType");
  const [data, setData] = useState<TableRows | null>(null);
  const [error, setError] = useState("");
  const [quick, setQuick] = useState("");

  useEffect(() => {
    if (!enabled || !name) return;
    setData(null);
    setError("");
    api.tableRows(name).then(setData).catch((e) => setError(String(e)));
  }, [enabled, name]);

  const cols = useMemo<ColDef[]>(
    () =>
      (data?.columns ?? [])
        .filter((c) => !(c === "Value" && data!.columns.some((x) => x.startsWith("Value."))))
        .map((c) => ({ field: c, headerName: c.replace(/^Value\./, ""), minWidth: 90, flex: c.startsWith("Value.") ? 1 : undefined })),
    [data],
  );

  if (!enabled) return <p className="hint">Open the kiosk files first: Settings → Data files, then Save &amp; open.</p>;

  return (
    <div className="pane grow">
      <div className="toolbar">
        <select value={name} onChange={(e) => setName(e.target.value)}>
          {tables.map((t) => (
            <option key={t.name} value={t.name}>
              {t.name} ({t.rows.toLocaleString()})
            </option>
          ))}
        </select>
        <input placeholder="Filter..." value={quick} onChange={(e) => setQuick(e.target.value)} />
        {!data && !error && <span className="muted">loading...</span>}
        {error && <span className="error">{error}</span>}
      </div>
      <div className="grid">
        {data && (
          <AgGridReact
            theme={gridTheme}
            rowData={data.rows}
            columnDefs={cols}
            defaultColDef={{ sortable: true, filter: true, resizable: true }}
            quickFilterText={quick}
            // stable field names with dots: treat as flat keys, not nested paths
            suppressFieldDotNotation
          />
        )}
      </div>
    </div>
  );
}
