import { ask } from "./ConfirmDialog";
import { useEffect, useState } from "react";
import { api, fmtBytes, type BackupSettings, type BackupStatus, type Status } from "../api";
import { useCapabilities } from "../platform";

const KIND: Record<string, string> = {
  before: "Before changes",
  after: "After finish",
  manual: "Manual",
  "pre-restore": "Before restore",
};

export default function BackupsPanel({ onRestored }: { onRestored: (s: Status) => void }) {
  const [st, setSt] = useState<BackupStatus | null>(null);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  const [showList, setShowList] = useState(false);
  const caps = useCapabilities();

  const refresh = () => api.backupsStatus().then(setSt).catch((e) => setMsg(String(e)));
  useEffect(() => {
    refresh();
  }, []);

  const run = async (label: string, f: () => Promise<unknown>) => {
    setBusy(label);
    setMsg("");
    try {
      await f();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy("");
      refresh();
    }
  };

  const save = (b: BackupSettings) => {
    if (st) setSt({ ...st, settings: b });
    api.backupsSaveSettings(b).then(setSt).catch((e) => setMsg(String(e)));
  };

  if (!st) return <p className="muted">{msg || "Loading..."}</p>;
  const b = st.settings;
  const count = st.snapshots.length;

  const restore = async (id: string, created: string) => {
    const ok = await ask(
      `Replace the current data files with the backup from ${created}?\n\nThe current files are backed up first, so this can be undone.`,
      { title: "Restore backup", kind: "warning", okLabel: "Restore", cancelLabel: "Cancel" },
    );
    if (!ok) return;
    await run("Restoring...", async () => {
      await api.backupRestore(id);
      onRestored(await api.status());
      setMsg(`Restored the backup from ${created}.`);
    });
  };

  const remove = async (id: string, created: string) => {
    if (!(await ask(`Delete the backup from ${created}?`, { title: "Delete backup", kind: "warning", okLabel: "Delete", cancelLabel: "Cancel" }))) return;
    await run("Deleting...", () => api.backupDelete(id));
  };

  const verify = () =>
    run("Verifying...", async () => {
      const r = await api.backupVerify();
      setMsg(
        r.badBlocks === 0 && r.badSnapshots.length === 0 && r.fullCopyOk !== false
          ? `All ${r.snapshots} backups verified.`
          : `Problems found: ${r.badSnapshots.length} damaged backup(s)${r.fullCopyOk === false ? ", baseline copy damaged" : ""}.`,
      );
    });

  return (
    <div className="backups">
      <label className="check">
        <input type="checkbox" checked={b.enabled} onChange={(e) => save({ ...b, enabled: e.target.checked })} />
        Back up both data files automatically (before the first change of each session, and after Finish)
      </label>
      {b.enabled ? (
        <div className="field retention">
          <label>Keep</label>
          <input type="number" min={0} value={b.keep} onChange={(e) => save({ ...b, keep: Math.max(0, +e.target.value) })} />
          <span>backups, up to</span>
          <input type="number" min={0} step={0.5} value={b.maxGb} onChange={(e) => save({ ...b, maxGb: Math.max(0, +e.target.value) })} />
          <span>GB</span>
        </div>
      ) : (
        <p className="muted">No new backups will be made. Changes stay crash-safe, and existing backups can still be restored.</p>
      )}
      <div className="toolbar flat">
        <span className="muted">
          {count === 0 ? "No backups yet" : `${count} backup${count === 1 ? "" : "s"} · ${fmtBytes(st.sizeBytes)}`}
        </span>
        {caps.opener && (
          <a href="#" className="link" onClick={(e) => (e.preventDefault(), api.backupOpenFolder().catch((x) => setMsg(String(x))))}>
            Open folder
          </a>
        )}
        <button disabled={!!busy} onClick={() => run("Backing up...", () => api.backupNow().then(() => setMsg("Backup made.")))}>
          Back up now
        </button>
        {count > 0 && (
          <>
            <button disabled={!!busy} onClick={verify}>
              Verify
            </button>
            <button onClick={() => setShowList(!showList)}>{showList ? "Hide backups" : "Show backups"}</button>
          </>
        )}
        <span className="muted">{busy || msg}</span>
      </div>
      {showList && count > 0 && (
        <table className="kv backups-list">
          <thead>
            <tr>
              <th>Date</th>
              <th>Type</th>
              <th>Added</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {st.snapshots.map((s) => (
              <tr key={s.id} title={s.note + (s.meta.inventoryMachine ? `\nKiosk: ${s.meta.inventoryMachine}` : "")}>
                <td>{s.created}</td>
                <td>
                  {KIND[s.kind] ?? s.kind}
                  {s.id === st.baselineId && <span className="tag" title="The first, full backup. It is never deleted automatically.">baseline</span>}
                </td>
                <td>{fmtBytes(s.addedBytes)}</td>
                <td className="actions">
                  <button disabled={!!busy} onClick={() => restore(s.id, s.created)}>
                    Restore
                  </button>
                  <button disabled={!!busy} onClick={() => remove(s.id, s.created)}>
                    Delete
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
