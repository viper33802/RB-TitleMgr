import type { ColDef, RowClickedEvent } from "ag-grid-community";
import { AgGridReact } from "ag-grid-react";
import { useEffect, useMemo, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, type InvRow, type TitleDetail, type TitleEdit, type TitleRow } from "../api";
import TitleEditForm from "../components/TitleEditForm";

const FAMILIES = ["All", "Movies", "Games"] as const;

type MakeLabel = (t: TitleRow, barcode?: string) => void;

export default function Titles({
  enabled,
  inventoryOpen,
  rows,
  error,
  onMakeLabel,
  onDataChanged,
}: {
  enabled: boolean;
  inventoryOpen: boolean;
  rows: TitleRow[];
  error: string;
  onMakeLabel: MakeLabel;
  onDataChanged: () => void;
}) {
  const [quick, setQuick] = useState("");
  const [family, setFamily] = useState<(typeof FAMILIES)[number]>("All");
  const [selected, setSelected] = useState<TitleRow | null>(null);

  const cols = useMemo<ColDef<TitleRow>[]>(
    () => [
      { field: "productId", headerName: "ID", width: 90, filter: "agNumberColumnFilter", sort: "asc" },
      { field: "longName", headerName: "Title", flex: 2, minWidth: 220 },
      { field: "productType", headerName: "Type", width: 130 },
      { field: "rating", headerName: "Rating", width: 90 },
      { field: "releaseDate", headerName: "Release", width: 120 },
      { field: "studio", headerName: "Studio", flex: 1, minWidth: 120 },
      { field: "genres", headerName: "Genres", flex: 1, minWidth: 160 },
      { field: "runningTime", headerName: "Time", width: 80 },
      { field: "sortName", headerName: "Sort name", hide: true },
      { field: "productFamily", headerName: "Family", hide: true },
    ],
    [],
  );

  const shown = useMemo(() => {
    if (family === "All") return rows;
    return rows.filter((r) => (family === "Movies" ? r.productFamily !== "Games" : r.productFamily === "Games"));
  }, [rows, family]);

  if (!enabled) return <p className="hint">Open profile.data in Settings.</p>;

  return (
    <div className="split">
      <div className="pane grow">
        <div className="toolbar">
          <input placeholder="Search titles..." value={quick} onChange={(e) => setQuick(e.target.value)} />
          {FAMILIES.map((f) => (
            <label key={f}>
              <input type="radio" checked={family === f} onChange={() => setFamily(f)} /> {f}
            </label>
          ))}
          <span className="muted">{shown.length.toLocaleString()} titles</span>
          {error && <span className="error">{error}</span>}
        </div>
        <div className="grid">
          <AgGridReact<TitleRow>
            rowData={shown}
            columnDefs={cols}
            defaultColDef={{ sortable: true, filter: true, resizable: true }}
            quickFilterText={quick}
            rowSelection={{ mode: "singleRow", checkboxes: false, enableClickSelection: true }}
            getRowId={(p) => String(p.data.productId)}
            onRowClicked={(e: RowClickedEvent<TitleRow>) => setSelected(e.data ?? null)}
          />
        </div>
      </div>
      {selected && (
        <TitlePanel title={selected} inventoryOpen={inventoryOpen} onClose={() => setSelected(null)} onMakeLabel={onMakeLabel} onDataChanged={onDataChanged} />
      )}
    </div>
  );
}

function TitlePanel({
  title,
  inventoryOpen,
  onClose,
  onMakeLabel,
  onDataChanged,
}: {
  title: TitleRow;
  inventoryOpen: boolean;
  onClose: () => void;
  onMakeLabel: MakeLabel;
  onDataChanged: () => void;
}) {
  const [detail, setDetail] = useState<TitleDetail | null>(null);
  const [img, setImg] = useState<string | null>(null);
  const [inv, setInv] = useState<InvRow[] | null>(null);
  const [showRaw, setShowRaw] = useState(false);
  const [edit, setEdit] = useState<TitleEdit | null>(null);
  const [editing, setEditing] = useState(false);
  const [version, setVersion] = useState(0);
  const [msg, setMsg] = useState("");

  useEffect(() => {
    setDetail(null);
    setImg(null);
    setInv(null);
    setMsg("");
    api.titleDetail(String(title.productId)).then(setDetail).catch(console.error);
    api.titleEditGet(title.productId).then((e) => {
      setEdit(e);
      if (e.imageFile) api.cacheImage(e.imageFile).then(setImg).catch(console.error);
    }).catch(console.error);
    if (inventoryOpen) api.inventoryByTitle(title.productId).then(setInv).catch(console.error);
  }, [title, inventoryOpen, version]);
  useEffect(() => setEditing(false), [title]);

  const carousel = async (add: boolean) => {
    const what = edit?.groupId != null ? "every format of this title" : "this title";
    const text = add
      ? `Add ${what} to the kiosk carousel? This sets genre Hit Movies (1020) and the sort date to today.`
      : `Remove ${what} from the carousel? This removes genres 1020 / 1093 and restores the sort date to the release date.`;
    if (!(await ask(text, { title: "Carousel", okLabel: add ? "Add" : "Remove", cancelLabel: "Cancel" }))) return;
    try {
      setEdit(await api.titleCarousel(title.productId, add));
      setMsg(add ? "Added to the carousel." : "Removed from the carousel.");
      setVersion((v) => v + 1);
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    }
  };

  return (
    <aside className="pane detail">
      <div className="toolbar">
        <strong>{title.longName}</strong>
        <button onClick={() => onMakeLabel(title)}>Make label</button>
        <button onClick={() => setEditing(!editing)}>{editing ? "Close edit" : "Edit"}</button>
        <button onClick={onClose}>✕</button>
      </div>
      <div className="detail-body">
        {editing && (
          <TitleEditForm
          productId={title.productId}
          onCancel={() => setEditing(false)}
          onSaved={(e) => {
            setEdit(e);
            setEditing(false);
            setMsg("Saved.");
            setVersion((v) => v + 1);
            onDataChanged();
          }}
        />
      )}
        {!editing && edit && (
          <div className="toolbar flat">
            <span>{edit.inCarousel ? "In the carousel" : "Not in the carousel"}</span>
            <button onClick={() => carousel(!edit.inCarousel)}>{edit.inCarousel ? "Remove from carousel" : "Add to carousel"}</button>
            <span className="muted">{msg}</span>
          </div>
        )}
        {!editing && (img ? <img className="poster" src={img} alt="" /> : <div className="poster empty">no image</div>)}
        <p className="muted">
          {title.productId} · {title.productType} · {title.rating} · {title.releaseDate}
        </p>
        {inv && (
          <div className="barcodes">
            <p>
              <strong>{inv.length}</strong> barcode{inv.length === 1 ? "" : "s"} in inventory
              {inv.length > 0 && <span className="muted"> - click one to make a label</span>}
            </p>
            <div className="chips">
              {inv.slice(0, 200).map((r) => (
                <button key={r.index} className="chip" title={`${r.status}, ${r.rentals} rentals`} onClick={() => onMakeLabel(title, r.barcode)}>
                  {r.barcode}
                </button>
              ))}
              {inv.length > 200 && <span className="muted">+{inv.length - 200} more (Inventory tab)</span>}
            </div>
          </div>
        )}
        {detail && (
          <>
            <table className="kv">
              <tbody>
                {detail.fields.map(([k, v]) => (
                  <tr key={k}>
                    <th>{k}</th>
                    <td>{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <label>
              <input type="checkbox" checked={showRaw} onChange={(e) => setShowRaw(e.target.checked)} /> raw record
            </label>
            {showRaw && <pre className="raw">{detail.raw}</pre>}
          </>
        )}
      </div>
    </aside>
  );
}
