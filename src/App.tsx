import { AllCommunityModule, ModuleRegistry } from "ag-grid-community";
import { useCallback, useEffect, useState } from "react";
import { api, type SessionView, type Status, type TitleRow } from "./api";
import AddDiscs from "./views/AddDiscs";
import Inventory from "./views/Inventory";
import Labels from "./views/Labels";
import SettingsView from "./views/Settings";
import Tables from "./views/Tables";
import Titles from "./views/Titles";
import "./App.css";

ModuleRegistry.registerModules([AllCommunityModule]);

const TABS = ["Add discs", "Titles", "Labels", "Inventory", "Tables", "Settings"] as const;
type Tab = (typeof TABS)[number];

export type LabelRequest = { title: TitleRow; barcode?: string; seq: number };

export default function App() {
  const [tab, setTab] = useState<Tab>("Add discs");
  const [status, setStatus] = useState<Status | null>(null);
  const [titles, setTitles] = useState<TitleRow[]>([]);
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

  // titles are shared by Titles and Labels; reload when the data files change
  useEffect(() => {
    setTitles([]);
    setTitlesError("");
    if (status?.profileOpen) api.titles().then(setTitles).catch((e) => setTitlesError(String(e)));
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
            ? "no pending changes"
            : session.newBarcodes + session.reusedBarcodes > 0
              ? `${session.newBarcodes + session.reusedBarcodes} barcode change(s) pending - Finish in Add discs`
              : "session open, no barcode changes pending"}
        </span>
      </header>
      <main>
        <section className="view" style={show("Add discs")}>
          <AddDiscs
            profileOpen={profileOpen}
            inventoryOpen={inventoryOpen}
            titles={titles}
            onDataChanged={refresh}
            onSheetChanged={() => setSheetVersion((v) => v + 1)}
            onSession={setSession}
          />
        </section>
        <section className="view" style={show("Titles")}>
          <Titles
            enabled={profileOpen}
            inventoryOpen={inventoryOpen}
            rows={titles}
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
        <section className="view" style={show("Inventory")}>
          <Inventory enabled={inventoryOpen} total={status?.inventoryRecords ?? 0} />
        </section>
        <section className="view" style={show("Tables")}>
          <Tables enabled={profileOpen} tables={status?.tables ?? []} />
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
