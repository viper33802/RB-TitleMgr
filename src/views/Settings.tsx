import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type Settings, type Status } from "../api";

const EMPTY: Settings = { profilePath: "", inventoryPath: "", exportFolder: "", tmdbToken: "", igdbClientId: "", igdbClientSecret: "" };

export default function SettingsView({ onSaved }: { onSaved: (s: Status) => void }) {
  const [s, setS] = useState<Settings>(EMPTY);
  const [msg, setMsg] = useState("");

  useEffect(() => {
    api.getSettings().then(setS).catch((e) => setMsg(String(e)));
  }, []);

  const pickFile = async (key: keyof Settings, title: string) => {
    const p = await open({ title, multiple: false, directory: false, filters: [{ name: "Redbox data", extensions: ["data", "*"] }] });
    if (typeof p === "string") setS({ ...s, [key]: p });
  };
  const pickFolder = async () => {
    const p = await open({ title: "Label export folder", directory: true });
    if (typeof p === "string") setS({ ...s, exportFolder: p });
  };
  const save = async () => {
    try {
      const st = await api.saveSettings(s);
      onSaved(st);
      setMsg(st.errors.length ? st.errors.join("; ") : "Saved and opened.");
    } catch (e) {
      setMsg(String(e));
    }
  };

  const field = (key: keyof Settings, label: string, browse?: () => void, secret = false) => (
    <div className="field" key={key}>
      <label>{label}</label>
      <input type={secret ? "password" : "text"} value={s[key]} onChange={(e) => setS({ ...s, [key]: e.target.value })} />
      {browse && <button onClick={browse}>Browse...</button>}
    </div>
  );

  return (
    <div className="pane settings">
      <h3>Data files</h3>
      <p className="muted">The app opens these files read-only for now. Editing will work on .working copies, like the legacy app.</p>
      {field("profilePath", "profile.data", () => pickFile("profilePath", "Select profile.data"))}
      {field("inventoryPath", "inventory.data", () => pickFile("inventoryPath", "Select inventory.data"))}
      {field("exportFolder", "Label export folder", pickFolder)}
      <h3>Metadata services</h3>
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
