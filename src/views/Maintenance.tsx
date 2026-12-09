import { ask } from "../components/ConfirmDialog";
import { useState } from "react";
import { api, type CheckReport, type InvScope, type MaintResult } from "../api";
import HelpTip from "../components/HelpTip";

/** Tooltip text: what it does, when to run it, what it writes (#11). */
const help = (what: string, when: string, writes: string) => `What: ${what}\n\nWhen: ${when}\n\nWrites: ${writes}`;
// ensure_session_backup: one snapshot of both files before the first change of each app session
const BACKUP = "Both files are backed up before the first change of each app session (if Backups are on); restore from Settings > Backups.";

const STATUSES = ["", "Known", "WrongTitle", "Damaged", "Thinned", "PR1", "PR2", "Fraud", "Rebalancing", "Redeployment"];
const PROTECTED = ["Store", "Market", "Banner", "Vendor", "Version"];

type Run = (dryRun: boolean) => Promise<MaintResult>;

/** One maintenance action: count first, then apply (with confirmation). */
function Action({ title, summary, tip, run, children, onApplied }: { title: string; summary: string; tip: string; run: Run; children?: React.ReactNode; onApplied: () => void }) {
  const [res, setRes] = useState<MaintResult | null>(null);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  const [ok, setOk] = useState(false);
  const go = async (dry: boolean) => {
    if (!dry && res && !(await ask(`Change ${res.count.toLocaleString()} ${res.noun}: ${res.change}?\n\nIf this is the first change since the app started, both files are backed up first (Settings > Backups).`, { title, kind: "warning", okLabel: "Apply", cancelLabel: "Cancel" }))) return;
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
        <HelpTip text={tip} />
        <button onClick={() => go(true)} disabled={!!busy}>
          Count
        </button>
        <button className="primary" onClick={() => go(false)} disabled={!!busy || !res || res.count === 0}>
          Apply
        </button>
        <span className="muted">{busy}</span>
      </div>
      <p className="muted">{summary}</p>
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
        <p className="muted">
          Count shows what would change; Apply makes the change.
          <HelpTip text="Every action: Count is read-only and shows how many records would change, with examples. Apply asks to confirm, then writes. Before the first change of each app session both files are backed up (if Backups are on in Settings); restore from Settings > Backups. Hover the (i) next to an action for what it does and when to use it." />
        </p>
        <h3>inventory.data</h3>
        <Action
          title="Sort inventory.data"
          summary="Puts every record back in barcode order."
          tip={help(
            "Moves out-of-place records back into barcode order. The kiosk and Finish look barcodes up by binary search, so a record out of place hides barcodes and makes Finish refuse to write. Records are only moved, never changed.",
            "When the red 'out of order' banner shows, the integrity check says OUT OF ORDER, or Finish says the file was already out of order. Not needed otherwise.",
            `inventory.data (new file, checked, then swapped in). Pending Add discs changes are kept. ${BACKUP}`,
          )}
          run={(d) => api.maintInventory("sortInventory", scope, d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Clear stale thinning statuses"
          summary="Sets Thinned, Rebalancing and Redeployment to Known."
          tip={help(
            "Thinned, Rebalancing and Redeployment are Redbox's old thin orders; the kiosk's thin job could pull discs that still carry them. Sets them to Known across the file. Damaged, WrongTitle, Fraud, PR1 and PR2 are kept (they are cleared only when a barcode is reused).",
            "Once, on the inventory.data that came from Redbox, before putting discs back in the kiosk. Running it again is harmless (nothing left to change). Not available while Add discs has barcodes waiting to be written: finish or discard them first.",
            `inventory.data (new file, checked, then swapped in). ${BACKUP}`,
          )}
          run={(d) => api.maintInventory("clearThinning", scope, d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Reset rental counts"
          summary="Sets rental counts to 0 within the scope below."
          tip={help(
            "Sets rental counts to 0 for the barcodes in the scope (title, barcode prefix, status; empty = all). Counts only decide which copy of a title the kiosk vends first, and they are the only wear indicator for original Redbox discs.",
            "Rarely: e.g. after replacing a worn disc but keeping its barcode. Narrow the scope to that title or barcode; resetting everything loses the wear history. Not available while Add discs has barcodes waiting to be written: finish or discard them first.",
            `inventory.data (new file, checked, then swapped in). ${BACKUP}`,
          )}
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
          summary="Takes every title out of the carousel."
          tip={help(
            "Removes genres Hit Movies (1020) and Top 20 Movies (1093) from every title and restores each sort date to its release date.",
            "To start the carousel from scratch before choosing titles in Titles > Carousel. To take out a single title, use Remove there instead.",
            `profile.data. ${BACKUP}`,
          )}
          run={(d) => api.maintProfile("clearCarousel", "", "", d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Clear do-not-rent dates"
          summary="Makes titles Redbox retired rentable again."
          tip={help(
            "Removes do_not_rent_date from every title. The kiosk does not rent a title on or after that date.",
            "When titles you still stock show as not rentable on the kiosk because Redbox had retired them.",
            `profile.data. ${BACKUP}`,
          )}
          run={(d) => api.maintProfile("clearDoNotRent", "", "", d)}
          onApplied={onDataChanged}
        />
        <Action
          title="Remove a field"
          summary="Advanced: removes one field from every record of a table."
          tip={help(
            "Removes one field from every record of the chosen table. Store, Market, Banner, Vendor and Version (kiosk identity, tax and pricing) and fields the kiosk needs (ids, names, product lists) are refused.",
            "Only for troubleshooting a field the kiosk mishandles (e.g. a stale value Redbox left in every title). Count first and check the sample.",
            `profile.data. ${BACKUP}`,
          )}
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
            <HelpTip
              text={help(
                "Checks that every profile.data page re-encodes identically, every table reads completely, every title passes the kiosk's parse rules, and inventory.data is in barcode order. Also lists duplicate and orphaned barcodes.",
                "Before copying the files to the kiosk, after a crash or power loss, or whenever something looks wrong.",
                "Nothing (read-only).",
              )}
            />
            <button onClick={runCheck} disabled={checking}>
              {checking ? "Checking..." : "Run"}
            </button>
          </div>
          <p className="muted">Read-only check of both files.</p>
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
