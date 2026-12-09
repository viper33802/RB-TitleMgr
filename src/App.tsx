import { AllCommunityModule, ModuleRegistry } from "ag-grid-community";
import { useCallback, useEffect, useState } from "react";
import { api, type GroupRow, type SessionView, type Status, type TitleRow } from "./api";
import AddDiscs from "./views/AddDiscs";
import Labels from "./views/Labels";
import SettingsView from "./views/Settings";
import Tools from "./views/Tools";
import Titles from "./views/Titles";
import { ThemeToggle } from "./appearance";
import { ConfirmHost } from "./components/ConfirmDialog";
import "./App.css";

ModuleRegistry.registerModules([AllCommunityModule]);

const TABS = ["Add discs", "Titles", "Labels", "Tools", "Settings"] as const;
type Tab = (typeof TABS)[number];

export type LabelRequest = { title: TitleRow; barcode?: string; seq: number };

export default function App() {
  const [tab, setTab] = useState<Tab>("Add discs");
  const [status, setStatus] = useState<Status | null>(null);
  const [titles, setTitles] = useState<TitleRow[]>([]);
  const [groups, setGroups] = useState<GroupRow[]>([]);
  const [titlesError, setTitlesError] = useState("");
  const [labelRequest, setLabelRequest] = useState<LabelRequest | null>(null);
  const [session, setSession] = useState<SessionView | null>(null);
  const [sheetVersion, setSheetVersion] = useState(0);

  const refresh = useCallback(() => api.status().then(setStatus).catch(console.error), []);
  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (status && !status.profileOpen && !status.inventoryOpen) setTab("Settings");
  }, [status]);

  // catalog rows (Labels) and title groups (Add discs, Titles); reload when the data changes.
  // Old rows stay on screen until the new ones arrive so views don't flash empty.
  useEffect(() => {
    setTitlesError("");
    if (!status?.profileOpen) {
      setTitles([]);
      setGroups([]);
      return;
    }
    api.titles().then(setTitles).catch((e) => setTitlesError(String(e)));
    api.titleGroups().then(setGroups).catch((e) => setTitlesError(String(e)));
  }, [status]);

  const profileOpen = !!status?.profileOpen;
  const inventoryOpen = !!status?.inventoryOpen;
  // every view stays mounted for the whole session so its state survives tab switches
  const show = (t: Tab) => ({ display: tab === t ? "flex" : "none" });

  return (
    <div className="app">
      <header>
        <span className="brand">RB TitleManager</span>
        <nav>
          {TABS.map((t) => (
            <button key={t} className={t === tab ? "active" : ""} onClick={() => setTab(t)}>
              {t}
            </button>
          ))}
        </nav>
        <span className="readonly">
          {!session?.active
            ? "all changes saved"
            : session.newBarcodes + session.reusedBarcodes > 0
              ? `${session.newBarcodes + session.reusedBarcodes} barcode(s) not saved yet - click Finish in Add discs`
              : "all changes saved"}
        </span>
        <ThemeToggle />
      </header>
      {!!status?.inventoryOutOfOrder && (
        <div className="banner error-banner app-banner">
          inventory.data is out of order: {status.inventoryOutOfOrder.toLocaleString()} record(s) out of place (e.g. barcode{" "}
          {status.inventoryUnsortedSample[0] ?? "?"}). Barcode lookups are unreliable and adding discs is blocked until it is sorted.{" "}
          <button onClick={() => setTab("Tools")}>Tools → Maintenance → Sort inventory.data</button>
        </div>
      )}
      <ConfirmHost />
      <main>
        <section className="view" style={show("Add discs")}>
          <AddDiscs
            profileOpen={profileOpen}
            inventoryOpen={inventoryOpen}
            groups={groups}
            onDataChanged={refresh}
            onSheetChanged={() => setSheetVersion((v) => v + 1)}
            onSession={setSession}
          />
        </section>
        <section className="view" style={show("Titles")}>
          <Titles
            enabled={profileOpen}
            inventoryOpen={inventoryOpen}
            groups={groups}
            error={titlesError}
            onDataChanged={refresh}
            onMakeLabel={(title, barcode) => {
              setLabelRequest((r) => ({ title, barcode, seq: (r?.seq ?? 0) + 1 }));
              setTab("Labels");
            }}
          />
        </section>
        <section className="view" style={show("Labels")}>
          <Labels profileOpen={profileOpen} inventoryOpen={inventoryOpen} titles={titles} request={labelRequest} sheetVersion={sheetVersion} />
        </section>
        <section className="view" style={show("Tools")}>
          <Tools
            profileOpen={profileOpen}
            inventoryOpen={inventoryOpen}
            tables={status?.tables ?? []}
            inventoryRecords={status?.inventoryRecords ?? 0}
            onDataChanged={refresh}
          />
        </section>
        <section className="view" style={show("Settings")}>
          <SettingsView onSaved={setStatus} />
        </section>
      </main>
      <footer>
        {status ? (
          <>
            <span>profile.data: {status.profileOpen ? `${status.tables.length} tables` : "not open"}</span>
            <span>
              inventory.data:{" "}
              {status.inventoryOpen
                ? `${status.inventoryRecords.toLocaleString()} records (${status.inventoryOrigin} ${status.inventoryCreated})`
                : "not open"}
            </span>
            {status.errors.map((e) => (
              <span key={e} className="error">
                {e}
              </span>
            ))}
          </>
        ) : (
          <span>loading...</span>
        )}
      </footer>
    </div>
  );
}
