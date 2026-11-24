import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api, type Lookups, type TitleEdit } from "../api";

const list = (s: string) =>
  s
    .split(",")
    .map((x) => x.trim())
    .filter(Boolean);

/** Edit a title's catalog record (every other field is kept as it is) and its group name. */
export default function TitleEditForm({
  productId,
  onSaved,
  onCancel,
}: {
  productId: number;
  onSaved: (e: TitleEdit) => void;
  onCancel: () => void;
}) {
  const [lookups, setLookups] = useState<Lookups | null>(null);
  const [e, setE] = useState<TitleEdit | null>(null);
  const [starring, setStarring] = useState("");
  const [directors, setDirectors] = useState("");
  const [poster, setPoster] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [allFormats, setAllFormats] = useState(true);
  const [msg, setMsg] = useState("");

  useEffect(() => {
    api.catalogLookups().then(setLookups).catch((x) => setMsg(String(x)));
    api
      .titleEditGet(productId)
      .then((d) => {
        setE(d);
        setStarring(d.starring.join(", "));
        setDirectors(d.directors.join(", "));
      })
      .catch((x) => setMsg(String(x)));
  }, [productId]);

  const family = useMemo(() => lookups?.types.find((t) => t.id === e?.productTypeId)?.family ?? 1, [lookups, e]);
  if (!e || !lookups) return <p className="muted">{msg || "loading..."}</p>;
  const set = (patch: Partial<TitleEdit>) => setE({ ...e, ...patch });
  const movie = family === 1;
  const ratings = lookups.ratings.filter((r) => r.family === family);
  const genres = lookups.genres.filter((g) => g.family === family);
  const runtimeOk = !e.runningTime.trim() || /^\d{1,2}:\d{2}$/.test(e.runningTime.trim());

  const pickPoster = async () => {
    const p = await open({ title: "Poster image", filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] });
    if (typeof p !== "string") return;
    try {
      setPreview(await api.posterPreview(p));
      setPoster(p);
    } catch (x) {
      setMsg(String(x));
    }
  };

  const save = async () => {
    setBusy(true);
    setMsg("");
    try {
      const saved = await api.titleUpdate({ ...e, starring: list(starring), directors: list(directors) }, poster, allFormats);
      onSaved(saved);
    } catch (x) {
      setMsg(String(x));
    } finally {
      setBusy(false);
    }
  };

  const date = (label: string, key: "releaseDate" | "sortDate" | "nationalStreetDate" | "doNotRentDate", hint = "") => (
    <label className="row">
      <span>{label}</span>
      <input type="date" value={e[key]} onChange={(x) => set({ [key]: x.target.value } as Partial<TitleEdit>)} />
      {key !== "releaseDate" && e[key] && (
        <button onClick={() => set({ [key]: "" } as Partial<TitleEdit>)} title={hint || "clear"}>
          Clear
        </button>
      )}
    </label>
  );

  return (
    <div className="new-title form-body">
      <label className="row">
        <span>Title</span>
        <input value={e.longName} onChange={(x) => set({ longName: x.target.value })} />
      </label>
      <label className="row">
        <span>Sort name</span>
        <input value={e.sortName} onChange={(x) => set({ sortName: x.target.value })} />
      </label>
      {e.groupId != null && (
        <label className="row">
          <span>Group</span>
          <input value={e.groupName} onChange={(x) => set({ groupName: x.target.value })} title="Shown on the kiosk's browse tile for all formats" />
        </label>
      )}
      <label className="row">
        <span>Rating</span>
        <select value={e.ratingId} onChange={(x) => set({ ratingId: Number(x.target.value) })}>
          {!ratings.some((r) => r.id === e.ratingId) && <option value={e.ratingId}>({e.ratingId})</option>}
          {ratings.map((r) => (
            <option key={r.id} value={r.id}>
              {r.name}
            </option>
          ))}
        </select>
      </label>
      {date("Released", "releaseDate")}
      {date("Sort date", "sortDate", "clear = release date")}
      {date("Street date", "nationalStreetDate", "the kiosk shows its year")}
      {date("Do not rent", "doNotRentDate", "on or after this date the kiosk will not rent the title")}
      <div className="row top">
        <span>Genres</span>
        <div className="genre-grid">
          {genres.map((g) => (
            <label key={g.id} className={g.id === 1020 || g.id === 1093 ? "muted" : ""} title={g.id === 1020 || g.id === 1093 ? "carousel genre" : ""}>
              <input
                type="checkbox"
                checked={e.genres.includes(g.id)}
                onChange={(x) => set({ genres: x.target.checked ? [...e.genres, g.id] : e.genres.filter((y) => y !== g.id) })}
              />
              {g.name}
            </label>
          ))}
        </div>
      </div>
      <label className="row">
        <span>Runtime</span>
        <input value={e.runningTime} onChange={(x) => set({ runningTime: x.target.value })} className={runtimeOk ? "" : "bad"} placeholder="H:MM" />
      </label>
      {movie && (
        <>
          <label className="row">
            <span>Starring</span>
            <input value={starring} onChange={(x) => setStarring(x.target.value)} />
          </label>
          <label className="row">
            <span>Directors</span>
            <input value={directors} onChange={(x) => setDirectors(x.target.value)} />
          </label>
          <label className="row">
            <span>Studio</span>
            <input value={e.studio} onChange={(x) => set({ studio: x.target.value })} />
          </label>
          <label className="row">
            <span>Box office</span>
            <input value={String(e.boxOfficeGross)} onChange={(x) => set({ boxOfficeGross: Number(x.target.value) || 0 })} />
          </label>
        </>
      )}
      <div className="row">
        <span>Flags</span>
        <label className="inline">
          <input type="checkbox" checked={e.sellThru} onChange={(x) => set({ sellThru: x.target.checked })} /> for sale
        </label>
        <label className="inline" title="Titles marked new for sale are kept out of the carousel">
          <input type="checkbox" checked={e.sellThruNew} onChange={(x) => set({ sellThruNew: x.target.checked })} /> new for sale
        </label>
        <label className="inline">
          <input type="checkbox" checked={e.closedCaptioned} onChange={(x) => set({ closedCaptioned: x.target.checked })} /> CC
        </label>
      </div>
      <label className="row top">
        <span>Description</span>
        <textarea rows={5} value={e.description} onChange={(x) => set({ description: x.target.value })} />
      </label>
      <div className="row">
        <span>Poster</span>
        <button onClick={pickPoster}>Replace image...</button>
        {preview && <img className="poster-thumb" src={preview} alt="" />}
      </div>
      {e.groupId != null && (
        <label className="inline">
          <input type="checkbox" checked={allFormats} onChange={(x) => setAllFormats(x.target.checked)} /> Apply to every format of this title (names keep their format suffix)
        </label>
      )}
      <div className="toolbar flat">
        <button className="primary" onClick={save} disabled={busy || !runtimeOk || !e.longName.trim() || !e.releaseDate}>
          {busy ? "Saving..." : "Save"}
        </button>
        <button onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
      {msg && <p className="error note">{msg}</p>}
    </div>
  );
}
