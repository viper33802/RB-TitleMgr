import { ask } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  type BarcodeCheck,
  type BarcodeOptions,
  type FinishReport,
  type Label,
  type Lookups,
  type SessionView,
  type Settings,
  type TitleGroup,
  type TitleRow,
} from "../api";
import NewTitleForm from "../components/NewTitleForm";
import SheetPicker from "../components/SheetPicker";

const MOVIE_FORMATS = [1, 2, 19]; // formats that can be added to a movie group

/**
 * The primary workflow (docs/workflow.md): for each disc, find or create the title in this
 * disc's format, pick a barcode, pick a sheet position, add. Finish writes inventory.data.
 */
export default function AddDiscs({
  profileOpen,
  inventoryOpen,
  titles,
  onDataChanged,
  onSheetChanged,
  onSession,
}: {
  profileOpen: boolean;
  inventoryOpen: boolean;
  titles: TitleRow[];
  onDataChanged: () => void;
  onSheetChanged: () => void;
  onSession: (s: SessionView) => void;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [lookups, setLookups] = useState<Lookups | null>(null);
  const [sheet, setSheet] = useState<Label[]>([]);
  const [session, setSession] = useState<SessionView | null>(null);
  const [search, setSearch] = useState("");
  const [title, setTitle] = useState<TitleRow | null>(null);
  const [group, setGroup] = useState<TitleGroup | null>(null);
  const [discType, setDiscType] = useState<number | null>(null);
  const [options, setOptions] = useState<BarcodeOptions | null>(null);
  const [barcode, setBarcode] = useState("");
  const [check, setCheck] = useState<BarcodeCheck | null>(null);
  const [target, setTarget] = useState<number | null>(1);
  const [formatId, setFormatId] = useState<number | null>(null);
  const [newTitle, setNewTitle] = useState(false);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  const [report, setReport] = useState<FinishReport | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const updateSession = (s: SessionView) => {
    setSession(s);
    onSession(s);
  };

  useEffect(() => {
    api.getSettings().then(setSettings);
    api.sheetGet().then(setSheet);
    api.sessionGet().then(updateSession).catch(console.error);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (profileOpen) api.catalogLookups().then(setLookups).catch(console.error);
  }, [profileOpen]);

  const positions = settings ? settings.labels.layout.columns * settings.labels.layout.rows : 20;
  const firstFree = (s: Label[]) => {
    const used = new Set(s.map((l) => l.position));
    for (let p = 1; p <= positions; p++) if (!used.has(p)) return p;
    return null;
  };
  useEffect(() => setTarget(firstFree(sheet)), [sheet, positions]); // eslint-disable-line react-hooks/exhaustive-deps

  const typeName = (id: number | null) => lookups?.types.find((t) => t.id === id)?.name ?? "";
  const typeOf = (id: number | null) => lookups?.types.find((t) => t.id === id);

  const matches = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    return titles.filter((t) => t.longName.toLowerCase().includes(q) || String(t.productId) === q).slice(0, 50);
  }, [search, titles]);

  // the catalog entry for this disc's format (if the group has one)
  const member = useMemo(() => group?.members.find((m) => m.productTypeId === discType) ?? null, [group, discType]);
  const family = typeOf(title?.productTypeId ?? null)?.family ?? null;

  const selectTitle = async (t: TitleRow, keepType = false) => {
    setTitle(t);
    setSearch("");
    setNewTitle(false);
    setMsg("");
    if (!keepType) setDiscType(t.productTypeId);
    try {
      setGroup(await api.titleGroup(t.productId));
    } catch (e) {
      setMsg(String(e));
    }
  };

  // barcode options + default label format once the disc's catalog entry is known
  useEffect(() => {
    setOptions(null);
    setBarcode("");
    if (!member || !inventoryOpen) return;
    api
      .barcodeOptions(member.productId)
      .then((o) => {
        setOptions(o);
        setBarcode(o.options.find((x) => x.suitable)?.barcode ?? o.nextFree ?? "");
      })
      .catch((e) => setMsg(String(e)));
    if (settings) setFormatId(settings.labels.typeFormats[typeName(member.productTypeId)] ?? null);
  }, [member, inventoryOpen, settings, sheet]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setCheck(null);
    if (!member || !barcode) return;
    api.barcodeCheck(barcode, member.productId).then(setCheck).catch(console.error);
  }, [barcode, member]);

  const addFormat = async () => {
    if (!title || discType == null) return;
    setBusy("Adding format...");
    try {
      const r = await api.addFormat(title.productId, discType);
      setGroup(await api.titleGroup(r.productId));
      setMsg(`Added ${r.longName} (${r.productId}) to the group.`);
      updateSession(await api.sessionGet());
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy("");
    }
  };

  const created = async (r: { productId: number; longName: string; summary: string }) => {
    setNewTitle(false);
    const g = await api.titleGroup(r.productId);
    const m = g.members.find((x) => x.productId === r.productId);
    setGroup(g);
    setDiscType(m?.productTypeId ?? null);
    setTitle({ productId: r.productId, longName: r.longName, productTypeId: m?.productTypeId ?? 0 } as TitleRow);
    setMsg(`Created ${r.longName} (${r.summary}).`);
    updateSession(await api.sessionGet());
    onDataChanged();
  };

  const add = async () => {
    if (!member || target == null || formatId == null) return;
    if (check?.state === "other" && !(await ask(`${barcode} ${check.message}.\n\nUse it for ${member.longName}?`, { title: "Reassign barcode", kind: "warning", okLabel: "Reassign", cancelLabel: "Cancel" })))
      return;
    setBusy("Adding...");
    try {
      const r = await api.discAdd(member.productId, barcode, target, formatId);
      setSheet(r.sheet);
      updateSession(r.session);
      onSheetChanged();
      setMsg(`#${target}: ${r.message}`);
      // ready for the next disc: keep the disc format, clear the title
      setTitle(null);
      setGroup(null);
      setOptions(null);
      setBarcode("");
      searchRef.current?.focus();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy("");
    }
  };

  const remove = async (position: number) => {
    try {
      const r = await api.discRemove(position);
      setSheet(r.sheet);
      updateSession(r.session);
      onSheetChanged();
      setMsg(r.message);
    } catch (e) {
      setMsg(String(e));
    }
  };

  const finish = async () => {
    const s = session;
    const n = s ? s.edits.length : 0;
    const text = n
      ? `Write ${s!.newBarcodes} new and ${s!.reusedBarcodes} reused barcodes to inventory.data?\n\nThe file is rewritten in one pass, checked, and swapped in. A backup is taken first.`
      : "No barcode changes are pending. Close the session?";
    if (!(await ask(text, { title: "Finish", okLabel: "Finish", cancelLabel: "Cancel" }))) return;
    setBusy("Finishing...");
    try {
      const r = await api.sessionFinish();
      setReport(r);
      updateSession(await api.sessionGet());
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy("");
    }
  };

  const discard = async () => {
    if (!(await ask("Drop the pending inventory.data changes? Labels on the sheet and titles already added to profile.data stay.", { title: "Discard", kind: "warning", okLabel: "Discard", cancelLabel: "Cancel" })))
      return;
    updateSession(await api.sessionDiscard());
  };

  const exportPdf = async () => {
    try {
      setMsg(`Exported ${await api.sheetExport(true)}`);
    } catch (e) {
      setMsg(String(e));
    }
  };

  if (!profileOpen || !inventoryOpen) return <p className="hint">Open profile.data and inventory.data in Settings first.</p>;
  if (!settings || !lookups) return <p className="hint">loading...</p>;

  const discTypes = lookups.types.filter((t) => t.family === family);
  const canAddFormat = !!title && !member && family === 1 && discType != null && MOVIE_FORMATS.includes(discType) && !!group?.groupId;
  const targetLabel = sheet.find((l) => l.position === target);
  const pending = new Map((session?.edits ?? []).map((e) => [e.position, e]));
  const barcodeOk = /^\d{1,10}$/.test(barcode) && check != null && check.state !== "invalid";

  return (
    <div className="discs">
      <div className="pane disc-form">
        <div className="toolbar">
          <strong>Disc</strong>
          <span className="muted">{busy}</span>
        </div>
        <div className="form-body">
          {/* 1. title */}
          <label className="row">
            <span>Title</span>
            <div className="combo">
              <input ref={searchRef} placeholder="Search title or ID..." value={search} onChange={(e) => setSearch(e.target.value)} />
              {search.trim() && (
                <ul className="combo-list">
                  {matches.map((t) => (
                    <li key={t.productId} onClick={() => selectTitle(t)}>
                      <span>{t.longName}</span> <span className="muted">{t.productId} · {t.productType}</span>
                    </li>
                  ))}
                  <li className="new" onClick={() => { setNewTitle(true); setTitle(null); setGroup(null); }}>
                    <span>+ New title "{search.trim()}"</span>
                  </li>
                </ul>
              )}
            </div>
          </label>
          {!newTitle && !title && (
            <p className="muted note">
              Search the disc's title. Not in profile.data? <a href="#" className="link" onClick={(e) => (e.preventDefault(), setNewTitle(true))}>Add a new title</a>
            </p>
          )}
          {newTitle && (
            <NewTitleForm
              lookups={lookups}
              initialTitle={search.trim()}
              initialTypeId={discType}
              onCreated={(r) => { setSearch(""); created(r); }}
              onCancel={() => setNewTitle(false)}
            />
          )}

          {title && group && (
            <>
              <p className="selected-title">
                <strong>{group.groupName || title.longName}</strong>
                <br />
                <span className="muted">
                  {group.groupId ? `group ${group.groupId}: ` : ""}
                  {group.members.map((m) => `${typeName(m.productTypeId)} ${m.productId}`).join(", ")}
                </span>
              </p>
              {/* 2. this disc's format */}
              <label className="row">
                <span>Disc</span>
                <select value={discType ?? ""} onChange={(e) => setDiscType(Number(e.target.value))}>
                  {discTypes.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                      {group.members.some((m) => m.productTypeId === t.id) ? " ✓" : ""}
                    </option>
                  ))}
                </select>
              </label>
              {member ? (
                <p className="ok note">
                  {member.longName} ({member.productId})
                </p>
              ) : canAddFormat ? (
                <div className="note">
                  <span className="muted">This group has no {typeName(discType)}. </span>
                  <button onClick={addFormat} disabled={!!busy}>
                    Add {typeName(discType)} to the group
                  </button>
                </div>
              ) : (
                <p className="muted note">
                  No {typeName(discType)} entry for this title.{" "}
                  <a href="#" className="link" onClick={(e) => (e.preventDefault(), setNewTitle(true))}>
                    Add it as a new title
                  </a>
                </p>
              )}
              {typeOf(discType)?.warning && <p className="warn note">{typeOf(discType)?.warning}</p>}
            </>
          )}

          {/* 3. barcode */}
          {member && (
            <>
              <label className="row">
                <span>Barcode</span>
                <input value={barcode} onChange={(e) => setBarcode(e.target.value.replace(/\D/g, ""))} />
                {options?.nextFree && (
                  <button onClick={() => setBarcode(options.nextFree!)} title="Next free barcode">
                    New
                  </button>
                )}
              </label>
              <p className={"note " + (check?.state === "invalid" ? "error" : check?.state === "other" ? "warn" : "muted")}>{check?.message ?? ""}</p>
              {options && options.options.length > 0 && (
                <div className="note">
                  <span className="muted">This title's barcodes (best first):</span>
                  <div className="chips">
                    {options.options.slice(0, 40).map((o) => (
                      <button
                        key={o.barcode}
                        className={"chip" + (o.barcode === barcode ? " on" : "") + (o.suitable ? "" : " dim")}
                        title={`${o.status}, ${o.rentals} rentals${o.note ? `, ${o.note}` : ""}`}
                        disabled={!!o.note}
                        onClick={() => setBarcode(o.barcode)}
                      >
                        {o.barcode}
                        {!o.suitable && !o.note ? ` · ${o.status}` : ""}
                      </button>
                    ))}
                    {options.options.length > 40 && <span className="muted">+{options.options.length - 40} more</span>}
                  </div>
                </div>
              )}
              <label className="row">
                <span>Label</span>
                <select value={formatId ?? ""} onChange={(e) => setFormatId(e.target.value ? Number(e.target.value) : null)}>
                  <option value="">choose...</option>
                  {settings.labels.formats.map((f) => (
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
                <button className="primary" onClick={add} disabled={!!busy || !barcodeOk || target == null || formatId == null || !!targetLabel}>
                  Add to sheet
                </button>
              </div>
            </>
          )}
          {msg && <p className="muted note">{msg}</p>}
        </div>
      </div>

      <div className="pane disc-sheet">
        <div className="toolbar">
          <strong>Sheet</strong>
          <span className="muted">
            {sheet.length}/{positions} used
          </span>
          <button onClick={exportPdf} disabled={!sheet.length}>
            Export PDF
          </button>
        </div>
        <SheetPicker sheet={sheet} formats={settings.labels.formats} target={target} onPick={setTarget} />
        {targetLabel && (
          <div className="toolbar flat">
            <span>
              #{targetLabel.position}: <strong>{targetLabel.barcode}</strong> {targetLabel.title}
              {pending.get(targetLabel.position) ? ` (${pending.get(targetLabel.position)!.kind})` : ""}
            </span>
            <button onClick={() => remove(targetLabel.position)}>Remove</button>
          </div>
        )}
      </div>

      <div className="pane disc-session">
        <div className="toolbar">
          <strong>Session</strong>
          <button className="primary" onClick={finish} disabled={!!busy || !session?.active}>
            Finish
          </button>
        </div>
        <div className="form-body">
          {session?.active && session.fromEarlierRun && session.edits.length > 0 && (
            <div className="banner">
              Unfinished session from {session.started}: {session.edits.length} barcode change(s) not written yet. Finish writes them;{" "}
              <a href="#" className="link" onClick={(e) => (e.preventDefault(), discard())}>
                discard
              </a>{" "}
              drops them.
            </div>
          )}
          {session?.filesChanged && <div className="banner">The selected data files differ from the ones this session started with.</div>}
          {report && (
            <div className="banner ok">
              Finished: {report.newBarcodes} new, {report.reusedBarcodes} reused barcode(s) written; inventory.data has{" "}
              {report.inventoryRecords.toLocaleString()} records.
              {report.backup ? ` Backup taken ${report.backup}.` : ""}
              {report.warnings.map((w) => (
                <div key={w} className="error">
                  {w}
                </div>
              ))}
              <div>Copy both files back to the kiosk together.</div>
            </div>
          )}
          {session?.active ? (
            <>
              <p className="muted">
                Started {session.started} · {session.newBarcodes} new, {session.reusedBarcodes} reused barcode(s) pending
              </p>
              <ul className="log">
                {[...session.log].reverse().map((l, i) => (
                  <li key={i}>
                    <span className="muted">{l.time.slice(11, 16)}</span> {l.text}
                  </li>
                ))}
              </ul>
            </>
          ) : (
            !report && <p className="muted">No changes yet. The session starts with the first change.</p>
          )}
        </div>
      </div>
    </div>
  );
}
