import { ask, open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api, type Lookups, type PlanResult, type Prefill, type SearchHit, type TitleSpec } from "../api";

const MOVIE_TYPES = [1, 2, 19]; // DVD, Blu-ray, 4K UHD: the formats the movie id rules cover

const list = (s: string) =>
  s
    .split(",")
    .map((x) => x.trim())
    .filter(Boolean);

/** Manual entry of a new title (TMDB / IGDB lookup fills the same fields later). */
export default function NewTitleForm({
  lookups,
  initialTitle,
  initialTypeId,
  initialFamily: familyProp,
  autoSearch = false,
  submitLabel = "Create title",
  onCreated,
  onCancel,
}: {
  lookups: Lookups;
  initialTitle: string;
  initialTypeId: number | null;
  initialFamily?: number;
  autoSearch?: boolean;
  submitLabel?: string;
  onCreated: (r: PlanResult) => void;
  onCancel: () => void;
}) {
  const initialFamily = familyProp ?? lookups.types.find((t) => t.id === initialTypeId)?.family ?? 1;
  const [family, setFamily] = useState(initialFamily);
  const typeFits = (id: number | null) => id != null && lookups.types.find((t) => t.id === id)?.family === initialFamily && (initialFamily !== 1 || MOVIE_TYPES.includes(id));
  const [typeId, setTypeId] = useState<number | null>(typeFits(initialTypeId) ? initialTypeId! : initialFamily === 1 ? 1 : 18);
  const [title, setTitle] = useState(initialTitle);
  const [releaseDate, setReleaseDate] = useState("");
  const [ratingId, setRatingId] = useState<number | null>(null);
  const [genres, setGenres] = useState<number[]>([]);
  const [runningTime, setRunningTime] = useState("");
  const [starring, setStarring] = useState("");
  const [directors, setDirectors] = useState("");
  const [studio, setStudio] = useState("");
  const [gross, setGross] = useState("0");
  const [description, setDescription] = useState("");
  const [cc, setCc] = useState(false);
  const [players, setPlayers] = useState("");
  const [poster, setPoster] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [query, setQuery] = useState(initialTitle);
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [looking, setLooking] = useState("");
  const [notes, setNotes] = useState<string[]>([]);
  const [lookupMsg, setLookupMsg] = useState("");

  const types = useMemo(
    () => lookups.types.filter((t) => t.family === family && (family !== 1 || MOVIE_TYPES.includes(t.id))),
    [lookups, family],
  );
  const ratings = useMemo(() => lookups.ratings.filter((r) => r.family === family), [lookups, family]);
  const familyGenres = useMemo(() => lookups.genres.filter((g) => g.family === family), [lookups, family]);
  // typeId may hold an id that is not in this family's list (a default or an IGDB platform this
  // profile.data has no product type for); then the select shows "choose..." and Create is off,
  // instead of showing the first option while saving the hidden id (#15).
  const typeOk = typeId != null && types.some((t) => t.id === typeId);
  const type = typeOk ? lookups.types.find((t) => t.id === typeId) : undefined;
  const rating = lookups.ratings.find((r) => r.id === ratingId);

  const switchFamily = (f: number) => {
    setFamily(f);
    setTypeId(f === 1 ? 1 : 18);
    setRatingId(null);
    setGenres([]);
    setHits(null);
    if (query.trim()) lookup(query, f);
  };

  const source = family === 1 ? "TMDB" : "IGDB";
  const lookup = async (q = query, f = family) => {
    if (!q.trim()) return;
    setLooking(`Searching ${f === 1 ? "TMDB" : "IGDB"} for "${q.trim()}"...`);
    setLookupMsg("");
    setHits(null);
    try {
      const h = f === 1 ? await api.tmdbSearch(q.trim()) : await api.igdbSearch(q.trim());
      setHits(h);
      if (!h.length) setLookupMsg(`Nothing found on ${f === 1 ? "TMDB" : "IGDB"}. Try other words, or fill in the form by hand.`);
    } catch (e) {
      setLookupMsg(String(e));
    } finally {
      setLooking("");
    }
  };

  useEffect(() => {
    if (autoSearch) lookup(initialTitle, initialFamily);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const apply = (p: Prefill) => {
    setTitle(p.title);
    if (p.productTypeId != null) setTypeId(p.productTypeId);
    setReleaseDate(p.releaseDate);
    setRunningTime(p.runningTime);
    setStarring(p.starring.join(", "));
    setDirectors(p.directors.join(", "));
    setRatingId(p.ratingId);
    setDescription(p.description.replace(/\r\n/g, "\n"));
    setGenres(p.genres);
    setStudio(p.studio);
    setGross(p.boxOfficeGross ? String(Math.round(p.boxOfficeGross * 1000) / 1000) : "0");
    setNotes(p.notes);
    setPoster(null);
    setPreview(null);
    if (p.posterPath) {
      api.posterPreview(p.posterPath).then((d) => {
        setPreview(d);
        setPoster(p.posterPath);
      }).catch((e) => setNotes((n) => [...n, String(e)]));
    }
  };

  const pick = async (h: SearchHit) => {
    setLooking(`Loading ${h.title}...`);
    setLookupMsg("");
    try {
      if (family === 1) apply(await api.tmdbMovie(h.id));
      else {
        // 0 = no product type: the prefill then leaves the platform unchosen
        apply(await api.igdbGame(h.id, h.productTypeId ?? 0));
        if (h.productTypeId == null) {
          setTypeId(null);
          setNotes((n) => [`IGDB lists this game for ${h.platform}, which isn't one of the formats in your profile.data. Choose the platform of your disc.`, ...n]);
        }
      }
      setHits(null);
    } catch (e) {
      setLookupMsg(String(e));
    } finally {
      setLooking("");
    }
  };

  const pickPoster = async () => {
    const p = await open({ title: "Poster image", filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] });
    if (typeof p !== "string") return;
    try {
      setPreview(await api.posterPreview(p));
      setPoster(p);
    } catch (e) {
      setMsg(String(e));
    }
  };

  const runtimeOk = !runningTime.trim() || /^\d{1,2}:\d{2}$/.test(runningTime.trim());
  const create = async () => {
    if (!typeOk || typeId == null) return setMsg(`choose a ${family === 1 ? "format" : "platform"}`);
    if (ratingId == null) return setMsg("choose a rating");
    if (!runtimeOk) return setMsg("runtime must be H:MM, e.g. 1:42");
    const spec: TitleSpec = {
      productTypeId: typeId,
      title: title.trim(),
      runningTime: runningTime.trim(),
      starring: list(starring),
      directors: list(directors),
      ratingId,
      description,
      genres,
      releaseDate,
      studio,
      boxOfficeGross: Number(gross) || 0,
      closedCaptioned: cc,
      numberOfPlayersText: players,
      family,
    };
    setBusy(true);
    setMsg("");
    try {
      // #7: same name and year already in profile.data (a movie in another format should get a format added instead)
      const dups = await api.titleDuplicates(typeId, spec.title, releaseDate);
      if (dups.length) {
        const what = dups.slice(0, 5).map((d) => `${d.productId} ${d.label}`).join("\n");
        const hint = family === 1 ? "\n\nTo add a format to an existing movie, open that title in Add discs and click its format button (e.g. 'Blu-ray +') instead." : "";
        if (!(await ask(`These titles already exist:\n${what}${hint}\n\nCreate another title anyway?`, { title: "Possible duplicate", kind: "warning", okLabel: "Create anyway", cancelLabel: "Cancel" }))) return;
      }
      onCreated(await api.createTitle(spec, poster));
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const movie = family === 1;
  return (
    <div className="new-title">
      <div className="toolbar flat">
        <strong>New title</strong>
        <label>
          <input type="radio" checked={movie} onChange={() => switchFamily(1)} /> Movie
        </label>
        <label>
          <input type="radio" checked={!movie} onChange={() => switchFamily(2)} /> Game
        </label>
      </div>
      <div className="row">
        <span>{source}</span>
        <input value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && lookup()} placeholder="title to search for" />
        <button onClick={() => lookup()} disabled={!!looking || !query.trim()}>
          Search
        </button>
      </div>
      {looking && <p className="muted note">{looking}</p>}
      {lookupMsg && <p className="warn note">{lookupMsg}</p>}
      {hits && hits.length > 0 && (
        <>
          <p className="muted note">Click the right match to fill in the form, or <a href="#" className="link" onClick={(e) => (e.preventDefault(), setHits(null))}>fill it in by hand</a>.</p>
          <ul className="hits big">
            {hits.map((h) => (
              <li key={`${h.id}-${h.platform}`} onClick={() => pick(h)}>
                <span>{h.title}</span>
                <span className="muted">
                  {h.year}
                  {h.platform ? ` · ${h.platform}` : ""}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
      {!(hits && hits.length > 0) && !looking && (
      <>
      {notes.map((n) => (
        <p key={n} className="warn note">
          {n}
        </p>
      ))}
      <label className="row">
        <span>Title</span>
        <input value={title} onChange={(e) => setTitle(e.target.value)} placeholder={movie ? "without format, e.g. Dune" : "without platform"} />
      </label>
      <label className="row">
        <span>{movie ? "Format" : "Platform"}</span>
        <select value={typeOk ? typeId! : ""} onChange={(e) => setTypeId(e.target.value ? Number(e.target.value) : null)}>
          {!typeOk && <option value="">choose...</option>}
          {types.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
      </label>
      {type?.warning && <p className="warn note">{type.warning}</p>}
      <label className="row">
        <span>Released</span>
        <input type="date" value={releaseDate} onChange={(e) => setReleaseDate(e.target.value)} />
      </label>
      <label className="row">
        <span>Rating</span>
        <select value={ratingId ?? ""} onChange={(e) => setRatingId(e.target.value ? Number(e.target.value) : null)}>
          <option value="">choose...</option>
          {ratings.map((r) => (
            <option key={r.id} value={r.id}>
              {r.name}
            </option>
          ))}
        </select>
      </label>
      {rating?.warning && <p className="warn note">{rating.warning}</p>}
      <div className="row top">
        <span>Genres</span>
        <div className="genre-grid">
          {familyGenres.map((g) => (
            <label key={g.id} className={g.id === 1020 || g.id === 1093 ? "muted" : ""} title={g.id === 1020 || g.id === 1093 ? "Puts the title in the kiosk carousel (easier from Titles > Carousel)" : ""}>
              <input
                type="checkbox"
                checked={genres.includes(g.id)}
                onChange={(e) => setGenres(e.target.checked ? [...genres, g.id] : genres.filter((x) => x !== g.id))}
              />
              {g.name}
            </label>
          ))}
        </div>
      </div>
      {movie && (
        <>
          <label className="row">
            <span>Runtime</span>
            <input value={runningTime} onChange={(e) => setRunningTime(e.target.value)} placeholder="H:MM" className={runtimeOk ? "" : "bad"} />
          </label>
          <label className="row">
            <span>Starring</span>
            <input value={starring} onChange={(e) => setStarring(e.target.value)} placeholder="names, separated by commas (up to 3)" />
          </label>
          <label className="row">
            <span>Directors</span>
            <input value={directors} onChange={(e) => setDirectors(e.target.value)} placeholder="names, separated by commas" />
          </label>
          <label className="row">
            <span>Studio</span>
            <input value={studio} onChange={(e) => setStudio(e.target.value)} />
          </label>
          <label className="row">
            <span>Box office</span>
            <input value={gross} onChange={(e) => setGross(e.target.value)} placeholder="in millions of dollars" />
            <label className="inline">
              <input type="checkbox" checked={cc} onChange={(e) => setCc(e.target.checked)} /> CC
            </label>
          </label>
        </>
      )}
      {!movie && (
        <label className="row">
          <span>Players</span>
          <input value={players} onChange={(e) => setPlayers(e.target.value)} placeholder="e.g. 1-4 Players" />
        </label>
      )}
      <label className="row top">
        <span>Description</span>
        <textarea rows={4} value={description} onChange={(e) => setDescription(e.target.value)} />
      </label>
      <div className="row">
        <span>Poster</span>
        <button onClick={pickPoster}>Choose image...</button>
        {preview && <img className="poster-thumb" src={preview} alt="" />}
      </div>
      <div className="toolbar flat">
        <button className="primary" onClick={create} disabled={busy || !typeOk || !title.trim() || !releaseDate || ratingId == null}>
          {busy ? "Creating..." : submitLabel}
        </button>
        <button onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
      {msg && <p className="error note">{msg}</p>}
      </>
      )}
    </div>
  );
}
