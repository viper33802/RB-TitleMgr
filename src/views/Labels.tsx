import { useEffect, useMemo, useState } from "react";
import { api, type InvFind, type InvRow, type Label, type LabelSettings, type Settings, type TitleRow } from "../api";
import type { LabelRequest } from "../App";
import HelpTip from "../components/HelpTip";
import LabelPreview from "../components/LabelPreview";
import LayoutEditor from "../components/LayoutEditor";
import SheetPicker from "../components/SheetPicker";

export default function Labels({
  profileOpen,
  inventoryOpen,
  titles,
  request,
  sheetVersion,
}: {
  profileOpen: boolean;
  inventoryOpen: boolean;
  titles: TitleRow[];
  request: LabelRequest | null;
  sheetVersion: number;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [draft, setDraft] = useState<LabelSettings | null>(null); // layout being edited
  const [search, setSearch] = useState("");
  const [title, setTitle] = useState<TitleRow | null>(null);
  const [titleBarcodes, setTitleBarcodes] = useState<InvRow[] | null>(null);
  const [barcode, setBarcode] = useState("");
  const [inv, setInv] = useState<InvFind | null>(null);
  const [formatId, setFormatId] = useState<number | null>(null);
  const [sheet, setSheet] = useState<Label[]>([]);
  const [target, setTarget] = useState<number | null>(null);
  const [modules, setModules] = useState<boolean[][] | null>(null);
  const [code, setCode] = useState("");
  const [msg, setMsg] = useState("");
  const [showLayout, setShowLayout] = useState(false);

  useEffect(() => {
    api.getSettings().then((s) => {
      setSettings(s);
      setDraft(s.labels);
    });
  }, []);
  // the Add discs view edits the same sheet
  useEffect(() => {
    api.sheetGet().then(setSheet);
  }, [sheetVersion]);
  // "Make label" from the Titles tab (optionally with one of the title's barcodes)
  useEffect(() => {
    if (!request) return;
    setTitle(request.title);
    setBarcode(request.barcode ?? "");
  }, [request]);
  // existing barcodes of the selected title
  useEffect(() => {
    setTitleBarcodes(null);
    if (title && inventoryOpen) api.inventoryByTitle(title.productId).then(setTitleBarcodes).catch(console.error);
  }, [title, inventoryOpen]);

  const ls = draft ?? settings?.labels;
  const positions = ls ? ls.layout.columns * ls.layout.rows : 20;
  const used = useMemo(() => new Set(sheet.map((l) => l.position)), [sheet]);
  const firstFree = useMemo(() => {
    for (let p = 1; p <= positions; p++) if (!used.has(p)) return p;
    return null;
  }, [used, positions]);
  useEffect(() => {
    if (target == null) setTarget(firstFree);
  }, [firstFree, target]);

  // default format from product type
  useEffect(() => {
    if (title && ls) setFormatId(ls.typeFormats[title.productType] ?? null);
    if (title) api.titleCode(title.longName).then(setCode);
  }, [title, ls?.typeFormats]); // eslint-disable-line react-hooks/exhaustive-deps

  // barcode preview + inventory check
  useEffect(() => {
    const b = barcode.trim();
    setInv(null);
    // preview uses a placeholder code until a valid barcode is entered
    api.labelModules(/^\d{1,10}$/.test(b) ? b : "200000000").then(setModules);
    if (!/^\d{1,10}$/.test(b)) return;
    if (inventoryOpen) api.inventoryFind(b).then(setInv).catch(console.error);
  }, [barcode, inventoryOpen]);

  const matches = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    return titles.filter((t) => t.longName.toLowerCase().includes(q) || String(t.productId) === q).slice(0, 40);
  }, [search, titles]);

  const targetLabel = sheet.find((l) => l.position === target);
  const format = ls?.formats.find((f) => f.id === (targetLabel?.formatId ?? formatId));

  // A label already on the sheet previews its own title code and DataMatrix, not the form's (#4)
  const [placed, setPlaced] = useState<{ key: string; code: string; modules: boolean[][] | null } | null>(null);
  const placedKey = targetLabel ? `${targetLabel.barcode}|${targetLabel.title}` : "";
  useEffect(() => {
    if (!targetLabel) return;
    let live = true;
    Promise.all([api.titleCode(targetLabel.title), api.labelModules(targetLabel.barcode)])
      .then(([code, modules]) => live && setPlaced({ key: placedKey, code, modules }))
      .catch(console.error);
    return () => {
      live = false;
    };
  }, [placedKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const placedPreview = targetLabel && placed?.key === placedKey ? placed : null;

  const nextFree = async () => {
    try {
      setBarcode(await api.nextFreeBarcode(ls?.barcodeStart || "200000000"));
    } catch (e) {
      setMsg(String(e));
    }
  };

  const add = async () => {
    if (!title || target == null || formatId == null) return;
    try {
      const s = await api.sheetAdd({ position: target, barcode: barcode.trim(), formatId, title: title.longName });
      setSheet(s);
      setMsg(`Added ${barcode} at position ${target}.`);
      setBarcode("");
      const taken = new Set(s.map((l) => l.position));
      let next: number | null = null;
      for (let p = 1; p <= positions; p++) if (!taken.has(p)) { next = p; break; }
      setTarget(next);
    } catch (e) {
      setMsg(String(e));
    }
  };

  const exportPdf = async () => {
    try {
      const p = await api.sheetExport(true);
      setMsg(`Exported ${p}`);
    } catch (e) {
      setMsg(String(e));
    }
  };

  const saveLayout = async () => {
    if (!draft) return;
    const s = { ...(await api.getSettings()), labels: draft }; // keep paths edited elsewhere
    await api.saveSettings(s);
    setSettings(s);
    setMsg("Label settings saved.");
  };

  const barcodeOk = /^\d{1,10}$/.test(barcode.trim());
  const invNote = (() => {
    if (!barcodeOk) return barcode ? "1-10 digits" : "";
    if (!inventoryOpen) return "inventory.data is not open (Settings)";
    if (!inv) return "";
    if (!inv.found) return "new barcode (not in inventory.data)";
    return inv.found.titleId === title?.productId
      ? `this title's barcode (${inv.found.status})`
      : `IN USE by title ${inv.found.titleId} (${inv.found.status}); to give this disc to another title, use Add discs`;
  })();
  const inUseElsewhere = !!inv?.found && inv.found.titleId !== title?.productId;
  const productTypes = useMemo(() => Array.from(new Set(titles.map((t) => t.productType).filter(Boolean))), [titles]);

  if (!ls) return <p className="hint">loading...</p>;

  return (
    <div className="labels">
      <div className="pane labels-form">
        <div className="toolbar"><strong>New label</strong><HelpTip text="Puts a label on the sheet, e.g. to reprint a lost label. It does not save any barcode into inventory.data: to give a disc a barcode, use Add discs." /></div>
        <div className="form-body">
          <label className="row">
            <span>Title</span>
            <div className="combo">
              <input
                placeholder={profileOpen ? "Search title or ID..." : "open the kiosk files in Settings first"}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                disabled={!profileOpen}
              />
              {matches.length > 0 && (
                <ul className="combo-list">
                  {matches.map((t) => (
                    <li
                      key={t.productId}
                      onClick={() => {
                        if (t.productId !== title?.productId) setBarcode("");
                        setTitle(t);
                        setSearch("");
                      }}
                    >
                      <span>{t.longName}</span> <span className="muted">{t.productId} · {t.productType}</span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </label>
          {title && (
            <p className="selected-title">
              <strong>{title.longName}</strong>
              <br />
              <span className="muted">
                {title.productId} · {title.productType} · title code {code}
              </span>
            </p>
          )}
          <label className="row">
            <span>Barcode</span>
            <input value={barcode} onChange={(e) => setBarcode(e.target.value.replace(/\D/g, ""))} placeholder="digits" />
            <button onClick={nextFree} disabled={!inventoryOpen}>
              Next free
            </button>
          </label>
          <p className={inUseElsewhere ? "error note" : "muted note"}>{invNote}</p>
          {title && titleBarcodes && (
            <div className="note">
              <span className="muted">
                {titleBarcodes.length ? `Existing barcodes for this title (${titleBarcodes.length}) - click to reprint:` : "No barcodes for this title in inventory.data yet."}
              </span>
              <div className="chips">
                {titleBarcodes.slice(0, 60).map((r) => (
                  <button key={r.index} className={"chip" + (r.barcode === barcode ? " on" : "")} title={`${r.status}, ${r.rentals} rentals`} onClick={() => setBarcode(r.barcode)}>
                    {r.barcode}
                  </button>
                ))}
                {titleBarcodes.length > 60 && <span className="muted">+{titleBarcodes.length - 60} more</span>}
              </div>
            </div>
          )}
          <label className="row">
            <span>Format</span>
            <select value={formatId ?? ""} onChange={(e) => setFormatId(e.target.value ? Number(e.target.value) : null)}>
              <option value="">choose...</option>
              {ls.formats.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.name}
                </option>
              ))}
            </select>
          </label>
          <label className="row">
            <span>Position</span>
            <span>{target ?? "sheet full"}</span>
            <span className="muted">click the sheet to change</span>
          </label>
          <div className="toolbar flat">
            <button
              className="primary"
              onClick={add}
              disabled={!title || !barcodeOk || formatId == null || target == null || used.has(target) || inUseElsewhere}
              title={inUseElsewhere ? "Barcode belongs to another title" : ""}
            >
              Add to sheet
            </button>
          </div>
          <LabelPreview
            layout={ls.layout}
            position={target ?? 1}
            format={format}
            barcode={targetLabel?.barcode ?? (barcodeOk ? barcode : "200000000")}
            titleCode={targetLabel ? (placedPreview?.code ?? "") : code || "TITLECODE"}
            modules={targetLabel ? (placedPreview?.modules ?? null) : modules}
          />
        </div>
      </div>

      <div className="pane labels-sheet">
        <div className="toolbar">
          <strong>Sheet</strong>
          <span className="muted">{sheet.length}/{positions} used</span>
          <button onClick={exportPdf} disabled={!sheet.length}>
            Export PDF
          </button>
          <button
            onClick={async () => {
              setSheet(await api.sheetClear());
              setTarget(1);
            }}
            disabled={!sheet.length}
          >
            Clear sheet
          </button>
        </div>
        <SheetPicker sheet={sheet} formats={ls.formats} target={target} onPick={setTarget} />
        {targetLabel && (
          <div className="toolbar flat">
            <span>
              #{targetLabel.position}: <strong>{targetLabel.barcode}</strong> {targetLabel.title}
            </span>
            <button onClick={async () => setSheet(await api.sheetRemove(targetLabel.position))}>Remove</button>
            <span className="muted">click an empty position to add there</span>
          </div>
        )}
        <p className="muted note">{msg}</p>
      </div>

      <div className="pane labels-layout">
        <div className="toolbar">
          <strong>Label settings</strong>
          <button onClick={() => setShowLayout(!showLayout)}>{showLayout ? "Hide" : "Adjust layout..."}</button>
          {showLayout && (
            <>
              <button className="primary" onClick={saveLayout}>Save</button>
              <button onClick={async () => setDraft(await api.labelDefaults())} title="Back to the original layout (the old label script's)">Reset to defaults</button>
              <button onClick={() => setDraft(settings?.labels ?? null)} title="Undo the changes since the last Save">Revert</button>
            </>
          )}
        </div>
        {showLayout && draft && <LayoutEditor value={draft} onChange={setDraft} productTypes={productTypes} />}
      </div>
    </div>
  );
}
