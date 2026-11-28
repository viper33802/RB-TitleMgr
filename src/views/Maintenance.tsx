import { ask } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, type CheckReport, type InvScope, type MaintResult } from "../api";

const STATUSES = ["", "Known", "WrongTitle", "Damaged", "Thinned", "PR1", "PR2", "Fraud", "Rebalancing", "Redeployment"];
const PROTECTED = ["Store", "Market", "Banner", "Vendor", "Version"];

type Run = (dryRun: boolean) => Promise<MaintResult>;

/** One maintenance action: count first, then apply (with confirmation). */
function Action({ title, help, run, children, onApplied }: { title: string; help: string; run: Run; children?: React.ReactNode; onApplied: () => void }) {
  const [res, setRes] = useState<MaintResult | null>(null);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  const [ok, setOk] = useState(false);
  const go = async (dry: boolean) => {
    if (!dry && res && !(await ask(`Change ${res.count.toLocaleString()} ${res.noun}: ${res.change}?\n\nA backup is taken first.`, { title, kind: "warning", okLabel: "Apply", cancelLabel: "Cancel" }))) return;
    setBusy(dry ? "Counting..." : "Applying...");
    setMsg("");
    try {
      const r = await run(dry);
      setRes(dry ? r : null);
      setMsg(dry ? "" : r.message);
      setOk(!dry);
      if (!dry) onApplied();
    } catch (e) {
      setMsg(String(e));
      setOk(false);
    } finally {
      setBusy("");
    }
  };
  return (
    <div className="maint">
      <div className="toolbar flat">
        <strong>{title}</strong>
        <button onClick={() => go(true)} disabled={!!busy}>
          Count
        </button>
        <button className="primary" onClick={() => go(false)} disabled={!!busy || !res || res.count === 0}>
          Apply
        </button>
        <span className="muted">{busy}</span>
      </div>
      <p className="muted">{help}</p>
      {children}
      {res && (
        <p className={res.count ? "warn" : "muted"}>
          {res.message}
          {res.sample.length > 0 && <span className="muted"> (e.g. {res.sample.join(", ")})</span>}
        </p>
      )}
      {msg && <p className={ok ? "ok" : "error"}>{msg}</p>}
    </div>
  );
}

export default function Maintenance({ tables, onDataChanged }: { tables: string[]; onDataChanged: () => void }) {
  const [scope, setScope] = useState<InvScope>({ titleId: null, barcodePrefix: "", status: "" });
  const [table, setTable] = useState("ProductCatalog");
  const [field, setField] = useState("");
  const [check, setCheck] = useState<CheckReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkErr, setCheckErr] = useState("");

  const runCheck = async () => {
    setChecking(true);
    setCheckErr("");
    try {
      setCheck(await api.maintCheck());
    } catch (e) {
      setCheckErr(String(e));
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="pane maintenance">
      <div className="form-body">
        <h3>inventory.data</h3>
        <Action
          title="Sort inventory.data"
          help="Puts every record back in barcode order. The kiosk and Finish both look barcodes up by binary search, so records out of place make barcodes unfindable and make Finish refuse to write. Use it when the integrity check says OUT OF ORDER or Finish says the file was already out of order. Records are only moved, never changed; pending Add discs changes are kept."
          run={(d) => api.maintInventory("sortInventory", scope, d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Clear stale thinning statuses"
          help="Thinned, Rebalancing and Redeployment are Redbox's thin orders; the kiosk's thin job could pull reused barcodes that still carry them. Sets them to Known across the file. Damaged, WrongTitle, Fraud, PR1 and PR2 are kept (they are cleared only when a barcode is reused)."
          run={(d) => api.maintInventory("clearThinning", scope, d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Reset rental counts"
          help="Sets rental counts to 0 within the scope. Counts only decide which copy of a title is vended first, and they are the only wear indicator for original Redbox discs, so narrow the scope where you can."
          run={(d) => api.maintInventory("resetRentals", scope, d)}
          onApplied={onDataChanged}
        >
          <div className="row">
            <span>Title ID</span>
            <input value={scope.titleId ?? ""} onChange={(e) => setScope({ ...scope, titleId: e.target.value ? Number(e.target.value.replace(/\D/g, "")) : null })} placeholder="any" />
            <span>Barcode starts</span>
            <input value={scope.barcodePrefix} onChange={(e) => setScope({ ...scope, barcodePrefix: e.target.value.replace(/\D/g, "") })} placeholder="any" />
            <span>Status</span>
            <select value={scope.status} onChange={(e) => setScope({ ...scope, status: e.target.value })}>
              {STATUSES.map((s) => (
                <option key={s} value={s}>
                  {s || "any"}
                </option>
              ))}
            </select>
          </div>
        </Action>

        <h3>profile.data</h3>
        <Action
          title="Clear the carousel"
          help="Removes genres Hit Movies (1020) and Top 20 Movies (1093) from every title and restores the sort date to the release date."
          run={(d) => api.maintProfile("clearCarousel", "", "", d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Clear do-not-rent dates"
          help="Removes do_not_rent_date from every title. The kiosk does not rent a title on or after that date."
          run={(d) => api.maintProfile("clearDoNotRent", "", "", d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Remove a field"
          help="Removes one field from every record of a table. Store, Market, Banner, Vendor and Version (kiosk identity, tax and pricing) and fields the kiosk needs (ids, names, product lists) are refused."
          run={(d) => api.maintProfile("removeField", table, field, d)}
          onApplied={onDataChanged}
        >
          <div className="row">
            <span>Table</span>
            <select value={table} onChange={(e) => setTable(e.target.value)}>
              {tables.filter((t) => !PROTECTED.includes(t)).map((t) => (
                <option key={t}>{t}</option>
              ))}
            </select>
            <span>Field</span>
            <input value={field} onChange={(e) => setField(e.target.value.trim())} placeholder="e.g. sellthru_price" />
          </div>
        </Action>

        <h3>Checks</h3>
        <div className="maint">
          <div className="toolbar flat">
            <strong>Integrity check</strong>
            <button onClick={runCheck} disabled={checking}>
              {checking ? "Checking..." : "Run"}
            </button>
          </div>
          <p className="muted">Read-only: every profile.data page re-encodes identically, every table reads completely, every title passes the kiosk's parse rules, inventory.data is in order.</p>
          {checkErr && <p className="error">{checkErr}</p>}
          {check && (
            <>
              <p className={check.problems.length ? "error" : "ok"}>
                {check.problems.length ? `${check.problems.length} problem(s)` : "No problems found."} profile.data: {check.profileNodes.toLocaleString()} pages checked; inventory.data:{" "}
                {check.inventoryRecords.toLocaleString()} records, {check.inventorySorted ? "in order" : "OUT OF ORDER"}.
              </p>
              {check.problems.map((p) => (
                <p key={p} className="error">
                  {p}
                </p>
              ))}
              {check.duplicateBarcodes.length > 0 && (
                <p className="muted">
                  {check.duplicateBarcodes.length} duplicate barcode(s) from Redbox's export (harmless): {check.duplicateBarcodes.slice(0, 30).join(", ")}
                </p>
              )}
              {check.orphanRecords > 0 && (
                <p className="muted">
                  {check.orphanRecords.toLocaleString()} barcode(s) point to {check.orphanTitles.length >= 50 ? "50+" : check.orphanTitles.length} title id(s) that profile.data has no
                  entry for (left over from removed titles). The kiosk can't rent them, and new titles never reuse these ids. Title id (barcodes):{" "}
                  {check.orphanTitles.map((o) => `${o.titleId} (${o.records.toLocaleString()})`).join(", ")}
                </p>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
