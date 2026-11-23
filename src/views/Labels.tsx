import { useEffect, useMemo, useState } from "react";
import { api, type InvFind, type Label, type LabelSettings, type Settings, type TitleRow } from "../api";
import LabelPreview from "../components/LabelPreview";
import LayoutEditor from "../components/LayoutEditor";
import SheetPicker from "../components/SheetPicker";

export default function Labels({
  profileOpen,
  inventoryOpen,
  initialTitle,
}: {
  profileOpen: boolean;
  inventoryOpen: boolean;
  initialTitle: TitleRow | null;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [draft, setDraft] = useState<LabelSettings | null>(null); // layout being edited
  const [titles, setTitles] = useState<TitleRow[]>([]);
  const [search, setSearch] = useState("");
  const [title, setTitle] = useState<TitleRow | null>(initialTitle);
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
    api.sheetGet().then(setSheet);
  }, []);
  useEffect(() => {
    if (profileOpen) api.titles().then(setTitles).catch(console.error);
  }, [profileOpen]);
  useEffect(() => {
    if (initialTitle) setTitle(initialTitle);
  }, [initialTitle]);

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
    if (!inventoryOpen) return "inventory.data not open";
    if (!inv) return "";
    if (!inv.found) return "not in inventory.data (new barcode)";
    return inv.found.titleId === title?.productId
      ? `already in inventory for this title (${inv.found.status})`
      : `IN USE by title ${inv.found.titleId} (${inv.found.status})`;
  })();
  const inUseElsewhere = !!inv?.found && inv.found.titleId !== title?.productId;
  const productTypes = useMemo(() => Array.from(new Set(titles.map((t) => t.productType).filter(Boolean))), [titles]);

  if (!ls) return <p className="hint">loading...</p>;

  return (
    <div className="labels">
      <div className="pane labels-form">
        <div className="toolbar"><strong>New label</strong></div>
        <div className="form-body">
          <label className="row">
            <span>Title</span>
            <div className="combo">
              <input
                placeholder={profileOpen ? "Search title or ID..." : "open profile.data in Settings"}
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
            titleCode={targetLabel ? "" : code || "TITLECODE"}
            modules={modules}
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
              <button onClick={async () => setDraft(await api.labelDefaults())}>Reset to script defaults</button>
              <button onClick={() => setDraft(settings?.labels ?? null)}>Revert</button>
            </>
          )}
        </div>
        {showLayout && draft && <LayoutEditor value={draft} onChange={setDraft} productTypes={productTypes} />}
      </div>
    </div>
  );
}
