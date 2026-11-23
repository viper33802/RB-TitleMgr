import { AllCommunityModule, ModuleRegistry } from "ag-grid-community";
import { useCallback, useEffect, useState } from "react";
import { api, type Status, type TitleRow } from "./api";
import Inventory from "./views/Inventory";
import Labels from "./views/Labels";
import SettingsView from "./views/Settings";
import Tables from "./views/Tables";
import Titles from "./views/Titles";
import "./App.css";

ModuleRegistry.registerModules([AllCommunityModule]);

const TABS = ["Titles", "Labels", "Inventory", "Tables", "Settings"] as const;
type Tab = (typeof TABS)[number];

export default function App() {
  const [tab, setTab] = useState<Tab>("Titles");
  const [status, setStatus] = useState<Status | null>(null);
  const [inventoryJump, setInventoryJump] = useState<number | null>(null);
  const [labelTitle, setLabelTitle] = useState<TitleRow | null>(null);

  const refresh = useCallback(() => api.status().then(setStatus).catch(console.error), []);
  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (status && !status.profileOpen && !status.inventoryOpen) setTab("Settings");
  }, [status]);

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
        <span className="readonly">data files read-only</span>
      </header>
      <main>
        {tab === "Titles" && (
          <Titles
            enabled={!!status?.profileOpen}
            inventoryOpen={!!status?.inventoryOpen}
            onMakeLabel={(t) => {
              setLabelTitle(t);
              setTab("Labels");
            }}
          />
        )}
        {tab === "Labels" && <Labels profileOpen={!!status?.profileOpen} inventoryOpen={!!status?.inventoryOpen} initialTitle={labelTitle} />}
        {tab === "Inventory" && (
          <Inventory enabled={!!status?.inventoryOpen} total={status?.inventoryRecords ?? 0} jump={inventoryJump} onJumped={() => setInventoryJump(null)} />
        )}
        {tab === "Tables" && <Tables enabled={!!status?.profileOpen} tables={status?.tables ?? []} />}
        {tab === "Settings" && <SettingsView onSaved={setStatus} />}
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
