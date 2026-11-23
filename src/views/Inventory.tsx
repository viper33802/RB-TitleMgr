import type { ColDef, GridApi, IDatasource } from "ag-grid-community";
import { AgGridReact } from "ag-grid-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type InvRow } from "../api";

const PAGE = 500;

export default function Inventory({
  enabled,
  total,
  jump,
  onJumped,
}: {
  enabled: boolean;
  total: number;
  jump: number | null;
  onJumped: () => void;
}) {
  const gridApi = useRef<GridApi<InvRow> | null>(null);
  const [barcode, setBarcode] = useState("");
  const [titleId, setTitleId] = useState("");
  const [message, setMessage] = useState("");
  const [titleHits, setTitleHits] = useState<InvRow[] | null>(null);

  const cols = useMemo<ColDef<InvRow>[]>(
    () => [
      { field: "index", headerName: "#", width: 110, valueFormatter: (p) => (p.value == null ? "" : Number(p.value).toLocaleString()) },
      { field: "barcode", headerName: "Barcode", width: 180 },
      { field: "titleId", headerName: "Title ID", width: 110 },
      { field: "status", headerName: "Status", width: 140 },
      { field: "rentals", headerName: "Rentals", width: 100 },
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

  const goTo = (index: number) => {
    const g = gridApi.current;
    if (!g) return;
    g.ensureIndexVisible(index, "middle");
    setTimeout(() => g.getDisplayedRowAtIndex(index)?.setSelected(true, true), 300);
  };

  useEffect(() => {
    if (jump != null) {
      goTo(jump);
      onJumped();
    }
  }, [jump, onJumped]);

  const find = async () => {
    if (!barcode.trim()) return;
    const r = await api.inventoryFind(barcode);
    setMessage(r.found ? `Found at #${r.position.toLocaleString()}: title ${r.found.titleId}, ${r.found.status}` : `Not found; would insert at #${r.position.toLocaleString()}`);
    setTitleHits(null);
    goTo(r.position);
  };

  const byTitle = async () => {
    const id = parseInt(titleId, 10);
    if (Number.isNaN(id)) return;
    const hits = await api.inventoryByTitle(id);
    setTitleHits(hits);
    setMessage(`${hits.length} barcode(s) for title ${id}`);
  };

  if (!enabled) return <p className="hint">Open inventory.data in Settings.</p>;

  return (
    <div className="pane grow">
      <div className="toolbar">
        <input placeholder="Barcode" value={barcode} onChange={(e) => setBarcode(e.target.value)} onKeyDown={(e) => e.key === "Enter" && find()} />
        <button onClick={find}>Find</button>
        <input placeholder="Title ID" value={titleId} onChange={(e) => setTitleId(e.target.value)} onKeyDown={(e) => e.key === "Enter" && byTitle()} />
        <button onClick={byTitle}>Barcodes for title</button>
        {titleHits && <button onClick={() => setTitleHits(null)}>Show all</button>}
        <span className="muted">{message}</span>
      </div>
      <div className="grid">
        {titleHits ? (
          <AgGridReact<InvRow> rowData={titleHits} columnDefs={cols} onRowDoubleClicked={(e) => e.data && (setTitleHits(null), setTimeout(() => goTo(e.data!.index), 200))} />
        ) : (
          <AgGridReact<InvRow>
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
