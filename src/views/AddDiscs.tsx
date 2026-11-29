import { ask } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  type BarcodeCheck,
  type BarcodeOptions,
  type Conflict,
  type FinishReport,
  type GroupRow,
  type Label,
  type Lookups,
  type SessionView,
  type Settings,
  type TitleGroup,
} from "../api";
import NewTitleForm from "../components/NewTitleForm";
import HelpTip from "../components/HelpTip";
import SheetPicker from "../components/SheetPicker";
import FormatChips from "../components/FormatChips";

const MOVIE_FORMATS = [1, 2, 19]; // formats that can be added to a movie group

type Step = "find" | "lookup" | "disc";

/**
 * The primary workflow (docs/workflow.md), one disc at a time:
 *   find the title (or look it up on TMDB / IGDB and create it) -> pick the disc's format ->
 *   confirm the barcode -> Add to sheet. Finish writes inventory.data.
 */
export default function AddDiscs({
  profileOpen,
  inventoryOpen,
  groups,
  onDataChanged,
  onSheetChanged,
  onSession,
}: {
  profileOpen: boolean;
  inventoryOpen: boolean;
  groups: GroupRow[];
  onDataChanged: () => void;
  onSheetChanged: () => void;
  onSession: (s: SessionView) => void;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [lookups, setLookups] = useState<Lookups | null>(null);
  const [sheet, setSheet] = useState<Label[]>([]);
  const [session, setSession] = useState<SessionView | null>(null);
  const [step, setStep] = useState<Step>("find");
  const [search, setSearch] = useState("");
  const [cursor, setCursor] = useState(0);
  const [lookupFamily, setLookupFamily] = useState(1);
  const [group, setGroup] = useState<TitleGroup | null>(null);
  const [row, setRow] = useState<GroupRow | null>(null);
  const [discType, setDiscType] = useState<number | null>(null);
  const [lastType, setLastType] = useState<number | null>(null);
  const [options, setOptions] = useState<BarcodeOptions | null>(null);
  const [barcode, setBarcode] = useState("");
  const [check, setCheck] = useState<BarcodeCheck | null>(null);
  const [target, setTarget] = useState<number | null>(1);
  const [formatId, setFormatId] = useState<number | null>(null);
  const [poster, setPoster] = useState<string | null>(null);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  const [report, setReport] = useState<FinishReport | null>(null);
  // Finish errors get their own banner in the Session panel: the shared msg line is in the other
  // pane and is cleared by the next search, so a failed Finish looked like it did nothing (#2).
  const [finishErr, setFinishErr] = useState("");
  const [conflicts, setConflicts] = useState<Conflict[]>([]);
  const searchRef = useRef<HTMLInputElement>(null);
  const barcodeRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);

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

  // grouped search: base title words in any order, or any format's product id
  const matches = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    const words = q.split(/\s+/);
    const byId = /^\d+$/.test(q) ? Number(q) : null;
    const hits = groups.filter((g) => (byId != null && g.formats.some((f) => f.productId === byId)) || words.every((w) => g.name.toLowerCase().includes(w)));
    // exact and prefix matches first, then newest
    const rank = (g: GroupRow) => {
      const n = g.name.toLowerCase();
      return n === q ? 0 : n.startsWith(q) ? 1 : 2;
    };
    return hits.sort((a, b) => rank(a) - rank(b) || b.releaseDate.localeCompare(a.releaseDate)).slice(0, 200);
  }, [search, groups]);
  useEffect(() => setCursor(0), [search]);
  useEffect(() => {
    listRef.current?.querySelector(".cur")?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  const member = useMemo(() => group?.members.find((m) => m.productTypeId === discType) ?? null, [group, discType]);
  const family = row?.family ?? typeOf(group?.members[0]?.productTypeId ?? null)?.family ?? 1;

  const backToFind = () => {
    setStep("find");
    setGroup(null);
    setRow(null);
    setOptions(null);
    setBarcode("");
    setPoster(null);
    setTimeout(() => searchRef.current?.focus(), 0);
  };

  const openGroup = async (productId: number, preferType: number | null) => {
    try {
      const g = await api.titleGroup(productId);
      setGroup(g);
      const types = g.members.map((m) => m.productTypeId);
      setDiscType(preferType != null && types.includes(preferType) ? preferType : lastType != null && types.includes(lastType) ? lastType : (g.members.find((m) => m.productId === productId)?.productTypeId ?? types[0] ?? null));
      setStep("disc");
    } catch (e) {
      setMsg(String(e));
    }
  };

  const choose = (g: GroupRow) => {
    setRow(g);
    setMsg("");
    openGroup(g.productId, null);
  };

  const startLookup = (f: number) => {
    setLookupFamily(f);
    setMsg("");
    setStep("lookup");
  };

  // a title created here has no list row until the groups reload
  useEffect(() => {
    if (step !== "disc" || row || !group) return;
    const ids = new Set(group.members.map((m) => m.productId));
    const r = groups.find((g) => g.formats.some((f) => ids.has(f.productId)));
    if (r) setRow(r);
  }, [groups, group, step, row]);

  // poster of the chosen title
  useEffect(() => {
    setPoster(null);
    if (row?.imageFile) api.cacheImage(row.imageFile).then(setPoster).catch(() => {});
  }, [row]);

  // barcode suggestion + default label format once the disc's catalog entry is known
  useEffect(() => {
    setOptions(null);
    setBarcode("");
    if (!member || !inventoryOpen) return;
    api
      .barcodeOptions(member.productId)
      .then((o) => {
        setOptions(o);
        setBarcode(o.options.find((x) => x.suitable)?.barcode ?? o.nextFree ?? "");
        setTimeout(() => barcodeRef.current?.select(), 0);
      })
      .catch((e) => setMsg(String(e)));
    if (settings) setFormatId(settings.labels.typeFormats[typeName(member.productTypeId)] ?? null);
  }, [member, inventoryOpen, settings, sheet]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setCheck(null);
    if (!member || !barcode) return;
    api.barcodeCheck(barcode, member.productId).then(setCheck).catch(console.error);
  }, [barcode, member]);

  const addFormat = async (typeId: number) => {
    if (!group) return;
    const name = group.groupName || group.members[0]?.longName;
    if (!(await ask(`${name} has no ${typeName(typeId)} version yet.\n\nAdd a ${typeName(typeId)} version? The app copies the title's details for it and saves it in profile.data.`, { title: "Add format", okLabel: `Add ${typeName(typeId)}`, cancelLabel: "Cancel" })))
      return;
    setBusy("Adding format...");
    try {
      const r = await api.addFormat(group.members[0].productId, typeId);
      setGroup(await api.titleGroup(r.productId));
      setDiscType(typeId);
      setMsg(`Added ${r.longName} (${r.productId}).`);
      updateSession(await api.sessionGet());
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy("");
    }
  };

  const created = async (r: { productId: number; longName: string; summary: string }) => {
    setMsg(`Created ${r.longName} (${r.summary}).`);
    setRow(null);
    await openGroup(r.productId, null);
    updateSession(await api.sessionGet());
    onDataChanged();
  };

  const targetLabel = sheet.find((l) => l.position === target);
  const barcodeOk = /^\d{1,10}$/.test(barcode) && check != null && check.state !== "invalid";
  const canAdd = !!member && !busy && barcodeOk && target != null && formatId != null && !targetLabel;

  const add = async () => {
    if (!member || !canAdd) return;
    if (check?.state === "other" && !(await ask(`${barcode} ${check.message}.\n\nUse it for ${member.longName}?`, { title: "Reassign barcode", kind: "warning", okLabel: "Reassign", cancelLabel: "Cancel" })))
      return;
    setBusy("Adding...");
    try {
      const r = await api.discAdd(member.productId, barcode, target!, formatId!);
      setSheet(r.sheet);
      updateSession(r.session);
      onSheetChanged();
      setMsg(`#${target}: ${r.message}`);
      setLastType(member.productTypeId);
      setSearch("");
      backToFind();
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
      ? `Save ${s!.newBarcodes + s!.reusedBarcodes} barcode(s) into inventory.data (${s!.newBarcodes} new, ${s!.reusedBarcodes} reused)?\n\nAfterwards, copy both files back to the kiosk. With Backups on (Settings), both files are backed up after saving.`
      : "No barcodes are waiting to be saved. End this session?";
    if (!(await ask(text, { title: "Finish", okLabel: "Finish", cancelLabel: "Cancel" }))) return;
    setBusy("Finishing...");
    setFinishErr("");
    setConflicts([]);
    setReport(null);
    try {
      const r = await api.sessionFinish();
      setReport(r);
      updateSession(await api.sessionGet());
      onDataChanged();
    } catch (e) {
      setFinishErr(String(e));
      api.sessionConflicts().then(setConflicts).catch(() => setConflicts([]));
    } finally {
      setBusy("");
    }
  };

  const resolveConflict = async (c: Conflict, how: "remove" | "accept") => {
    if (how === "accept" && !(await ask(`Give ${c.barcode} to ${c.title} anyway?\n\ninventory.data now has ${c.found} for it. Finish will replace that with this label's title.`, { title: "Reassign barcode", kind: "warning", okLabel: "Reassign", cancelLabel: "Cancel" })))
      return;
    try {
      if (how === "remove") {
        const r = await api.discRemove(c.position);
        setSheet(r.sheet);
        updateSession(r.session);
        onSheetChanged();
      } else {
        updateSession(await api.sessionAcceptConflict(c.barcode));
      }
      const left = await api.sessionConflicts();
      setConflicts(left);
      if (!left.length) setFinishErr("");
    } catch (e) {
      setFinishErr(String(e));
    }
  };

  const discard = async () => {
    if (!(await ask("Drop the barcodes that are waiting to be saved? They won't be written to inventory.data. Labels on the sheet and titles you added stay.", { title: "Discard", kind: "warning", okLabel: "Discard", cancelLabel: "Cancel" })))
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

  if (!profileOpen || !inventoryOpen) return <p className="hint">Open the two kiosk files first: Settings → Data files, then Save & open.</p>;
  if (!settings || !lookups) return <p className="hint">loading...</p>;

  const pending = new Map((session?.edits ?? []).map((e) => [e.position, e]));
  const q = search.trim();

  const onSearchKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") (e.preventDefault(), setCursor((c) => Math.min(c + 1, matches.length - 1)));
    else if (e.key === "ArrowUp") (e.preventDefault(), setCursor((c) => Math.max(c - 1, 0)));
    else if (e.key === "Enter" && matches[cursor]) choose(matches[cursor]);
    else if (e.key === "Escape") setSearch("");
  };

  // format buttons: movies show DVD / Blu-ray / 4K; games show the platforms the title has
  const formatButtons = lookups.types.filter((t) => t.family === family && (family === 1 ? MOVIE_FORMATS.includes(t.id) || group?.members.some((m) => m.productTypeId === t.id) : group?.members.some((m) => m.productTypeId === t.id)));
  const title = group ? group.groupName || group.members.find((m) => m.productTypeId === discType)?.longName || group.members[0]?.longName : "";

  return (
    <div className="discs">
      <div className="pane disc-main">
        {step === "find" && (
          <>
            <div className="toolbar find-bar">
              <input
                ref={searchRef}
                className="big-search"
                autoFocus
                placeholder="Disc title or product ID..."
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={onSearchKey}
              />
              <span className="muted">{busy}</span>
            </div>
            {msg && <p className="muted note pad">{msg}</p>}
            {!q ? (
              <p className="hint">Type the title on the disc. ↑ ↓ to move, Enter to choose.</p>
            ) : (
              <ul className="results" ref={listRef}>
                {matches.map((g, i) => (
                  <li key={g.key} className={i === cursor ? "cur" : ""} onMouseEnter={() => setCursor(i)} onClick={() => choose(g)}>
                    <span className="r-name">{g.name}</span>
                    <span className="muted r-year">{g.releaseDate.slice(0, 4)}</span>
                    <span className="muted r-rating">{g.rating}</span>
                    <FormatChips formats={g.formats} />
                  </li>
                ))}
                {matches.length === 0 && <li className="none muted">No title matches "{q}". If it's new, look it up below.</li>}
              </ul>
            )}
            {q && (
              <div className="toolbar flat lookup-bar">
                <span className="muted">Not listed?</span>
                <button onClick={() => startLookup(1)}>Look up movie "{q}" on TMDB</button>
                <button onClick={() => startLookup(2)}>Look up game on IGDB</button>
              </div>
            )}
          </>
        )}

        {step === "lookup" && (
          <>
            <div className="toolbar">
              <button onClick={backToFind}>← Back to search</button>
              <strong>New title</strong>
            </div>
            <div className="form-body">
              <NewTitleForm
                lookups={lookups}
                initialTitle={q}
                initialTypeId={lastType}
                initialFamily={lookupFamily}
                autoSearch
                submitLabel="Create title and continue"
                onCreated={created}
                onCancel={backToFind}
              />
            </div>
          </>
        )}

        {step === "disc" && group && (
          <>
            <div className="toolbar">
              <button onClick={backToFind}>← Change title</button>
              <span className="muted">{busy}</span>
            </div>
            <div className="form-body disc-step">
              <div className="chosen">
                {poster ? <img className="poster-thumb" src={poster} alt="" /> : null}
                <div>
                  <h3>{title}</h3>
                  {row && (
                    <p className="muted">
                      {row.releaseDate.slice(0, 4)} · {row.rating} · {row.studio}
                    </p>
                  )}
                </div>
              </div>

              <div className="step-label">This disc is</div>
              <div className="format-buttons">
                {formatButtons.map((t) => {
                  const has = group.members.some((m) => m.productTypeId === t.id);
                  return (
                    <button
                      key={t.id}
                      className={(t.id === discType ? "on " : "") + (has ? "" : "missing")}
                      disabled={!!busy}
                      title={has ? "" : `No ${t.name} version yet - click to add one`}
                      onClick={() => (has ? setDiscType(t.id) : family === 1 && group.groupId ? addFormat(t.id) : startLookup(family))}
                    >
                      {t.name}
                      {has ? "" : " +"}
                    </button>
                  );
                })}
                {family === 2 && (
                  <button className="missing" onClick={() => startLookup(2)}>
                    Other platform +
                  </button>
                )}
              </div>
              {family === 1 && !group.groupId && <p className="muted note">This title isn't in a title group, so another format is added as a separate title.</p>}
              {typeOf(discType)?.warning && <p className="warn note">{typeOf(discType)?.warning}</p>}

              {member && (
                <>
                  <div className="step-label">Barcode</div>
                  <div className="barcode-row">
                    <input
                      ref={barcodeRef}
                      className="big-barcode"
                      value={barcode}
                      onChange={(e) => setBarcode(e.target.value.replace(/\D/g, ""))}
                      onKeyDown={(e) => e.key === "Enter" && add()}
                    />
                    {options?.nextFree && barcode !== options.nextFree && <button onClick={() => setBarcode(options.nextFree!)}>New barcode</button>}
                  </div>
                  {!options && <p className="muted note">Looking up this title's barcodes...</p>}
                  <p className={"note " + (check?.state === "invalid" ? "error" : check?.state === "other" ? "warn" : "muted")}>{check?.message ?? ""}</p>
                  {options && options.options.length > 0 && (
                    <details className="note">
                      <summary className="muted">Reuse one of this title's {options.options.length} barcode(s)</summary>
                      <div className="chips">
                        {options.options.slice(0, 60).map((o) => (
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
                      </div>
                    </details>
                  )}
                  <div className="add-row">
                    <button className="primary big" onClick={add} disabled={!canAdd}>
                      {target == null ? "Sheet full" : targetLabel ? `#${target} is taken` : `Add to sheet #${target}`}
                    </button>
                    <select value={formatId ?? ""} onChange={(e) => setFormatId(e.target.value ? Number(e.target.value) : null)} title="Label colour">
                      <option value="">label colour...</option>
                      {settings.labels.formats.map((f) => (
                        <option key={f.id} value={f.id}>
                          {f.name}
                        </option>
                      ))}
                    </select>
                    <span className="muted">Enter adds · click the sheet for another position</span>
                  </div>
                </>
              )}
              {msg && <p className="muted note">{msg}</p>}
            </div>
          </>
        )}
      </div>

      <div className="disc-side">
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
              {pending.get(targetLabel.position) ? ` (${pending.get(targetLabel.position)!.kind === "new" ? "new barcode" : "reused barcode"}, saved when you click Finish)` : ""}
            </span>
            <button onClick={() => remove(targetLabel.position)}>Remove</button>
          </div>
        )}
      </div>

      <div className="pane disc-session">
        <div className="toolbar">
          <strong>Session</strong>
          <HelpTip text="Everything you change is listed here. New titles and formats are saved at once; the barcodes you give discs wait here until you click Finish, which saves them into inventory.data. If you close the app first, they are kept for next time." />
          <button className="primary" onClick={finish} disabled={!!busy || !session?.active}>
            Finish
          </button>
          <span className="muted">{busy === "Finishing..." ? busy : ""}</span>
        </div>
        <div className="form-body">
          {finishErr && (
            <div className="banner error-banner">
              <strong>Nothing was saved.</strong> {finishErr}
              <div className="muted">Your barcodes are still waiting. Fix the problem, then click Finish again.</div>
              {conflicts.length > 0 && (
                <ul className="conflicts">
                  {conflicts.map((c) => (
                    <li key={c.barcode}>
                      <strong>#{c.position} {c.barcode}</strong> for {c.title}: when you added this label, inventory.data had {c.expected}; now it has {c.found}.{" "}
                      <button onClick={() => resolveConflict(c, "remove")}>Remove label</button>{" "}
                      <button onClick={() => resolveConflict(c, "accept")} title="Keep this label: Finish replaces what inventory.data has now with this label's title">
                        Reassign anyway
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          {session?.active && session.fromEarlierRun && session.edits.length > 0 && (
            <div className="banner">
              {session.edits.length} barcode(s) from {session.started} were never saved. Click Finish to save them, or{" "}
              <a href="#" className="link" onClick={(e) => (e.preventDefault(), discard())}>
                discard
              </a>{" "}
              them.
            </div>
          )}
          {session?.filesChanged && <div className="banner">The data files open now are not the ones these barcodes were given with. Select those files again in Settings, or discard the waiting barcodes.</div>}
          {report && (
            <div className="banner ok">
              Saved {report.newBarcodes + report.reusedBarcodes} barcode(s) ({report.newBarcodes} new, {report.reusedBarcodes} reused). inventory.data now has{" "}
              {report.inventoryRecords.toLocaleString()} records.
              {report.backup ? ` Backup saved ${report.backup}.` : ""}
              {report.warnings.map((w) => (
                <div key={w} className="error">
                  {w}
                </div>
              ))}
              <div>Now copy both files (profile.data and inventory.data) back to the kiosk together.</div>
            </div>
          )}
          {session?.active ? (
            <>
              <p className="muted">
                Started {session.started} · {session.newBarcodes + session.reusedBarcodes} barcode(s) waiting to be saved ({session.newBarcodes} new, {session.reusedBarcodes} reused)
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
            !report && <p className="muted">No changes yet.</p>
          )}
        </div>
      </div>
      </div>
    </div>
  );
}
