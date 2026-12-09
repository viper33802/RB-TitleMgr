import { ask } from "../components/ConfirmDialog";
import type { ColDef, ICellRendererParams, RowClickedEvent } from "ag-grid-community";
import { AgGridReact } from "ag-grid-react";
import { useGridTheme } from "../appearance";
import { useEffect, useMemo, useState } from "react";
import { api, type GroupRow, type InvRow, type RemovePreview, type TitleDetail, type TitleRow } from "../api";
import FormatChips from "../components/FormatChips";
import HelpTip from "../components/HelpTip";
import TitleEditForm from "../components/TitleEditForm";
import Carousel from "./Carousel";

const FAMILIES = ["All", "Movies", "Games"] as const;

type MakeLabel = (t: TitleRow, barcode?: string) => void;

export default function Titles({
  enabled,
  inventoryOpen,
  groups,
  error,
  onMakeLabel,
  onDataChanged,
}: {
  enabled: boolean;
  inventoryOpen: boolean;
  groups: GroupRow[];
  error: string;
  onMakeLabel: MakeLabel;
  onDataChanged: () => void;
}) {
  const gridTheme = useGridTheme();
  const [mode, setMode] = useState<"titles" | "carousel">("titles");
  const [quick, setQuick] = useState("");
  const [family, setFamily] = useState<(typeof FAMILIES)[number]>("All");
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const selected = useMemo(() => groups.find((g) => g.key === selectedKey) ?? null, [groups, selectedKey]);

  const cols = useMemo<ColDef<GroupRow>[]>(
    () => [
      { field: "name", headerName: "Title", flex: 2, minWidth: 240, sort: "asc" },
      {
        headerName: "Formats",
        width: 220,
        valueGetter: (p) => p.data?.formats.map((f) => f.typeName).join(" "),
        cellRenderer: (p: ICellRendererParams<GroupRow>) => (p.data ? <FormatChips formats={p.data.formats} /> : null),
      },
      { field: "rating", headerName: "Rating", width: 95 },
      { field: "releaseDate", headerName: "Release", width: 125 },
      { field: "studio", headerName: "Studio", flex: 1, minWidth: 110 },
      { field: "genres", headerName: "Genres", flex: 1, minWidth: 150 },
      { field: "runningTime", headerName: "Time", width: 85 },
      { headerName: "Carousel", width: 105, valueGetter: (p) => (p.data?.carousel ? "yes" : "") },
      { headerName: "IDs", width: 150, valueGetter: (p) => p.data?.formats.map((f) => f.productId).join(", "), hide: false },
    ],
    [],
  );

  const shown = useMemo(() => {
    if (family === "All") return groups;
    return groups.filter((r) => (family === "Movies" ? r.family !== 2 : r.family === 2));
  }, [groups, family]);

  if (!enabled) return <p className="hint">Open the kiosk files first: Settings → Data files, then Save & open.</p>;

  return (
    <div className="titles-view">
      <div className="subnav">
        <button className={mode === "titles" ? "active" : ""} onClick={() => setMode("titles")}>
          Titles
        </button>
        <button className={mode === "carousel" ? "active" : ""} onClick={() => setMode("carousel")}>
          Carousel
        </button>
      </div>
      <div className="split" style={{ display: mode === "titles" ? "flex" : "none" }}>
        <div className="pane grow">
          <div className="toolbar">
            <input placeholder="Search titles..." value={quick} onChange={(e) => setQuick(e.target.value)} />
            {FAMILIES.map((f) => (
              <label key={f}>
                <input type="radio" checked={family === f} onChange={() => setFamily(f)} /> {f}
              </label>
            ))}
            <span className="muted">
              {shown.length.toLocaleString()} titles, {shown.reduce((n, g) => n + g.formats.length, 0).toLocaleString()} catalog entries
            </span>
            {error && <span className="error">{error}</span>}
          </div>
          <div className="grid">
            <AgGridReact<GroupRow>
              theme={gridTheme}
              rowData={shown}
              columnDefs={cols}
              defaultColDef={{ sortable: true, filter: true, resizable: true }}
              quickFilterText={quick}
              rowHeight={34}
              rowSelection={{ mode: "singleRow", checkboxes: false, enableClickSelection: true }}
              getRowId={(p) => p.data.key}
              onRowClicked={(e: RowClickedEvent<GroupRow>) => setSelectedKey(e.data?.key ?? null)}
            />
          </div>
        </div>
        {selected && (
          <GroupPanel group={selected} inventoryOpen={inventoryOpen} onClose={() => setSelectedKey(null)} onMakeLabel={onMakeLabel} onDataChanged={onDataChanged} />
        )}
      </div>
      {mode === "carousel" && <Carousel groups={groups} onDataChanged={onDataChanged} />}
    </div>
  );
}

function GroupPanel({
  group,
  inventoryOpen,
  onClose,
  onMakeLabel,
  onDataChanged,
}: {
  group: GroupRow;
  inventoryOpen: boolean;
  onClose: () => void;
  onMakeLabel: MakeLabel;
  onDataChanged: () => void;
}) {
  const [formatId, setFormatId] = useState(group.productId);
  const [img, setImg] = useState<string | null>(null);
  const [inv, setInv] = useState<InvRow[] | null>(null);
  const [detail, setDetail] = useState<TitleDetail | null>(null);
  const [showRaw, setShowRaw] = useState(false);
  const [editing, setEditing] = useState(false);
  const [msg, setMsg] = useState("");
  // #17: remove this format or the whole title
  const [removing, setRemoving] = useState(false);
  const [preview, setPreview] = useState<{ whole: boolean; p: RemovePreview } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setFormatId(group.productId);
    setEditing(false);
    setRemoving(false);
    setPreview(null);
    setMsg("");
  }, [group.key]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    setImg(null);
    if (group.imageFile) api.cacheImage(group.imageFile).then(setImg).catch(console.error);
  }, [group.imageFile]);
  useEffect(() => {
    setInv(null);
    setDetail(null);
    api.titleDetail(String(formatId)).then(setDetail).catch(console.error);
    if (inventoryOpen) api.inventoryByTitle(formatId).then(setInv).catch(console.error);
  }, [formatId, inventoryOpen, group]);

  const fmt = group.formats.find((f) => f.productId === formatId) ?? group.formats[0];
  const asTitleRow = { productId: fmt.productId, longName: detail?.fields.find(([k]) => k === "long_name")?.[1] ?? group.name, productType: fmt.typeName } as TitleRow;

  const carousel = async (add: boolean) => {
    const text = add
      ? "Add this title (every format) to the kiosk carousel? It goes to the front of the carousel."
      : "Take this title (every format) out of the kiosk carousel?";
    if (!(await ask(text, { title: "Carousel", okLabel: add ? "Add" : "Remove", cancelLabel: "Cancel" }))) return;
    try {
      await api.titleCarousel(group.productId, add);
      setMsg(add ? "Added to the carousel." : "Removed from the carousel.");
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    }
  };

  const loadPreview = async (whole: boolean) => {
    setMsg("");
    try {
      setPreview({ whole, p: await api.removePreview(formatId, whole) });
    } catch (e) {
      setMsg(String(e));
      setPreview(null);
    }
  };
  const remove = async () => {
    if (!preview) return;
    setBusy(true);
    try {
      const r = await api.removeTitle(formatId, preview.whole);
      setRemoving(false);
      setPreview(null);
      setMsg(`Done: ${r.summary}.`);
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <aside className="pane detail">
      <div className="toolbar">
        <strong>{group.name}</strong>
        <button onClick={() => setEditing(!editing)}>{editing ? "Close edit" : "Edit"}</button>
        <button
          onClick={() => {
            const open = !removing;
            setRemoving(open);
            setPreview(null);
            if (open && group.formats.length === 1) loadPreview(false);
          }}
        >
          {removing ? "Cancel remove" : "Remove..."}
        </button>
        <button onClick={onClose}>✕</button>
      </div>
      <div className="detail-body">
        {removing && (
          <div className="banner error-banner">
            {group.formats.length > 1 && (
              <p>
                Remove{" "}
                <button className={preview && !preview.whole ? "on" : ""} onClick={() => loadPreview(false)}>
                  only {fmt.typeName} {fmt.productId}
                </button>{" "}
                <button className={preview?.whole ? "on" : ""} onClick={() => loadPreview(true)}>
                  the whole title ({group.formats.length} formats)
                </button>
                <HelpTip text="Removes the title(s) from profile.data. inventory.data is not changed: the discs' barcodes stay, but those discs no longer rent, and the removed title numbers are never given to a new title. With Backups on (Settings), both files were backed up before your first change since starting the app." />
              </p>
            )}
            {preview && (
              <>
                <p>
                  Removes {preview.p.titles.map(([id, n]) => `${id} ${n}`).join(", ")}
                  {preview.p.groupDeleted && ` and title group ${preview.p.groupDeleted[0]}`}
                  {preview.p.posters.length > 0 && `, plus ${preview.p.posters.length} poster(s) no other title uses`}.
                </p>
                {preview.p.barcodes > 0 && (
                  <p className="warn">
                    {preview.p.barcodes.toLocaleString()} barcode(s) in inventory.data point to {preview.p.titles.length > 1 ? "these titles" : "this title"}; those discs will no longer rent.
                  </p>
                )}
                {preview.p.pending > 0 ? (
                  <p className="error">{preview.p.pending} disc(s) of this title got a barcode in Add discs that isn't saved yet. Remove those labels in Add discs, or click Finish there first.</p>
                ) : (
                  <button className="primary" onClick={remove} disabled={busy}>
                    {busy ? "Removing..." : "Remove"}
                  </button>
                )}
              </>
            )}
          </div>
        )}
        {editing ? (
          <TitleEditForm
            productId={formatId}
            onCancel={() => setEditing(false)}
            onSaved={() => {
              setEditing(false);
              setMsg("Saved.");
              onDataChanged();
            }}
          />
        ) : (
          <>
            <div className="group-head">
              {img ? <img className="poster small" src={img} alt="" /> : <div className="poster small empty">no image</div>}
              <div>
                <p className="muted">
                  {group.rating} · {group.releaseDate} · {group.runningTime} · {group.studio}
                </p>
                <p className="muted">{group.genres}</p>
                <p>
                  {group.family === 1 && (
                    <>
                      {group.carousel ? "In the carousel " : "Not in the carousel "}
                      <button onClick={() => carousel(!group.carousel)}>{group.carousel ? "Remove" : "Add"}</button>
                    </>
                  )}
                </p>
                {group.carouselMismatch && <p className="warn">This title is marked for the carousel on another format, but not on the {fmtName(group)}, which is the one the kiosk checks, so it won't show. Remove it from the carousel and add it again to fix this.</p>}
                {group.carousel && group.carouselBlockers.length > 0 && <p className="warn">Not shown on the carousel: {group.carouselBlockers.join(", ")}.</p>}
                {msg && <p className="muted">{msg}</p>}
              </div>
            </div>
            <div className="format-tabs">
              {group.formats.map((f) => (
                <button key={f.productId} className={f.productId === formatId ? "on" : ""} onClick={() => setFormatId(f.productId)}>
                  {f.typeName} <span className="muted">{f.productId}</span>
                </button>
              ))}
            </div>
            {inv && (
              <div className="barcodes">
                <p>
                  <strong>{inv.length.toLocaleString()}</strong> {fmt.typeName} barcode{inv.length === 1 ? "" : "s"} <button onClick={() => onMakeLabel(asTitleRow)}>Make label</button>
                </p>
                {inv.length > 0 && (
                  <details>
                    <summary className="muted">Reprint a label for one of them</summary>
                    <div className="chips">
                      {inv.slice(0, 60).map((r) => (
                        <button key={r.index} className="chip" title={`${r.status}, ${r.rentals} rentals`} onClick={() => onMakeLabel(asTitleRow, r.barcode)}>
                          {r.barcode}
                        </button>
                      ))}
                      {inv.length > 60 && <span className="muted">+{(inv.length - 60).toLocaleString()} more (Tools &gt; Inventory)</span>}
                    </div>
                  </details>
                )}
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
          </>
        )}
      </div>
    </aside>
  );
}

function fmtName(g: GroupRow) {
  return g.formats.find((f) => f.productId === g.productId)?.typeName ?? "main format";
}
