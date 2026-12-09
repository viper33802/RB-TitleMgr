import { useEffect, useState } from "react";
import { api, type Settings, type Status } from "../api";
import { pickPath, useCapabilities } from "../platform";
import { AppearanceSettings } from "../appearance";
import HelpTip from "../components/HelpTip";
import BackupsPanel from "../components/BackupsPanel";

const EMPTY = { profilePath: "", inventoryPath: "", exportFolder: "", tmdbToken: "", igdbClientId: "", igdbClientSecret: "" } as Settings;

export default function SettingsView({ onSaved }: { onSaved: (s: Status) => void }) {
  const [s, setS] = useState<Settings>(EMPTY);
  const [msg, setMsg] = useState("");
  const caps = useCapabilities();

  useEffect(() => {
    api.getSettings().then(setS).catch((e) => setMsg(String(e)));
  }, []);

  const pickFile = async (key: "profilePath" | "inventoryPath", title: string) => {
    const p = await pickPath({ title, filters: [{ name: "Redbox data", extensions: ["data", "*"] }] });
    if (p) setS({ ...s, [key]: p });
  };
  const pickFolder = async () => {
    const p = await pickPath({ title: "Label export folder", directory: true });
    if (p) setS({ ...s, exportFolder: p });
  };
  const save = async () => {
    try {
      const cur = await api.getSettings(); // label settings are edited on the Labels tab
      const st = await api.saveSettings({ ...s, labels: cur.labels, backups: cur.backups, appearance: cur.appearance });
      onSaved(st);
      setMsg(st.errors.length ? st.errors.join("; ") : "Saved and opened.");
    } catch (e) {
      setMsg(String(e));
    }
  };

  type TextKey = Exclude<keyof Settings, "labels" | "backups" | "appearance">;
  const field = (key: TextKey, label: string, browse?: () => void, secret = false) => (
    <div className="field" key={key}>
      <label>{label}</label>
      <input type={secret ? "password" : "text"} value={s[key]} onChange={(e) => setS({ ...s, [key]: e.target.value })} />
      {browse && caps.nativePickers && <button onClick={browse}>Browse...</button>}
    </div>
  );

  return (
    <div className="pane settings">
      <h3>Appearance</h3>
      <AppearanceSettings />
      <h3>Data files</h3>
      {caps.dataFiles ? (
        <>
          <p className="muted">Select copies of the kiosk files. Changes are written to these files; copy both back to the kiosk together when done.</p>
          {field("profilePath", "profile.data", () => pickFile("profilePath", "Select profile.data"))}
          {field("inventoryPath", "inventory.data", () => pickFile("inventoryPath", "Select inventory.data"))}
        </>
      ) : (
        <>
          <p className="muted">
            The machine TitleManager runs on chooses these files, and changes are written to them directly.{" "}
            <HelpTip text="Here TitleManager works on the files of the machine serving this page (for example the kiosk), not on copies. You can't pick other files from the browser." />
          </p>
          <div className="field">
            <label>profile.data</label>
            <span className="muted">{s.profilePath || "not set"}</span>
          </div>
          <div className="field">
            <label>inventory.data</label>
            <span className="muted">{s.inventoryPath || "not set"}</span>
          </div>
        </>
      )}
      {caps.exportFolder && field("exportFolder", "Label export folder", pickFolder)}
      <h3>Backups</h3>
      <BackupsPanel onRestored={onSaved} />
      <h3>
        Movie and game lookups{" "}
        <HelpTip text="Free access keys for looking up new titles: TMDB (movies, themoviedb.org) and IGDB (games, via dev.twitch.tv). Only needed to fill in new titles from the internet. Keep them private." />
      </h3>
      {field("tmdbToken", "TMDB bearer token", undefined, true)}
      {field("igdbClientId", "IGDB client ID")}
      {field("igdbClientSecret", "IGDB client secret", undefined, true)}
      <div className="toolbar">
        <button className="primary" onClick={save}>
          Save &amp; open
        </button>
        <span className="muted">{msg}</span>
      </div>
    </div>
  );
}
