import { ask } from "@tauri-apps/plugin-dialog";
import { Fragment, useEffect, useMemo, useState } from "react";
import { api, type CarouselView, type GroupRow } from "../api";
import FormatChips from "../components/FormatChips";

/** Lazily loaded poster thumbnail (images are cached by the backend). */
function Thumb({ file }: { file: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    setSrc(null);
    if (file) api.cacheImage(file).then(setSrc).catch(() => setSrc(null));
  }, [file]);
  return src ? <img className="thumb" src={src} alt="" /> : <div className="thumb empty" />;
}

/**
 * What the kiosk home screen cycles through while idle (docs/kiosk-data-usage.md):
 * movies with genre Hit Movies (1020), then Top 20 (1093), newest sort date first, up to 11
 * that are rentable, in stock and have a poster; topped up from New Releases (1000).
 * The carousel is hidden when fewer than 9 qualify.
 */
export default function Carousel({ groups, onDataChanged }: { groups: GroupRow[]; onDataChanged: () => void }) {
  const [view, setView] = useState<CarouselView | null>(null);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const [addQuery, setAddQuery] = useState("");

  const load = () => api.carouselView().then(setView).catch((e) => setMsg(String(e)));
  useEffect(() => {
    load();
  }, [groups]); // eslint-disable-line react-hooks/exhaustive-deps

  const run = async (f: () => Promise<unknown>, done: string) => {
    setBusy(true);
    setMsg("");
    try {
      await f();
      setMsg(done);
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const front = (g: GroupRow) => run(() => api.carouselFront(g.productId), `${g.name} moved to the front.`);
  const remove = async (g: GroupRow) => {
    if (!(await ask(`Remove ${g.name} from the carousel?\n\nRemoves genres Hit Movies / Top 20 from every format and restores the sort date to the release date.`, { title: "Carousel", okLabel: "Remove", cancelLabel: "Cancel" })))
      return;
    run(() => api.titleCarousel(g.productId, false), `${g.name} removed.`);
  };
  const add = (g: GroupRow) => {
    setAddQuery("");
    run(() => api.titleCarousel(g.productId, true), `${g.name} added at the front.`);
  };

  const addHits = useMemo(() => {
    const q = addQuery.trim().toLowerCase();
    if (q.length < 2) return [];
    return groups.filter((g) => g.family === 1 && !g.carousel && g.name.toLowerCase().includes(q)).slice(0, 30);
  }, [addQuery, groups]);

  if (!view) return <p className="hint">{msg || "loading..."}</p>;

  // #3: a title can only be in stock on the kiosk if inventory.data maps a barcode to it
  // (pending barcodes count only after Finish, and the discs still have to be scanned in)
  const stockBlocker = (g: GroupRow): string | null => {
    const c = view.barcodes[g.key];
    if (!c || c.written > 0) return null;
    return c.pending > 0
      ? `no barcodes written yet (${c.pending} pending: Finish in Add discs, copy inventory.data to the kiosk and scan the discs in)`
      : "no barcodes in inventory.data, so the kiosk can't have discs for it";
  };
  // the kiosk takes the first 11 that qualify; whether discs are in the machine is only known on the kiosk
  let slot = 0;
  const ranked = view.flagged.map((g) => {
    const blockers = [...g.carouselBlockers, ...(stockBlocker(g) ? [stockBlocker(g)!] : [])];
    const ok = blockers.length === 0;
    return { g, ok, blockers, slot: ok ? ++slot : null };
  });
  const eligible = slot;

  return (
    <div className="carousel-view">
      <div className="pane">
        <div className="toolbar">
          <strong>Carousel</strong>
          <span className="muted">
            {view.flagged.length} flagged, {eligible} can show. The kiosk shows the first {view.maxItems} that are in stock, in this order.
          </span>
          <div className="combo add-combo">
            <input placeholder="Add a movie..." value={addQuery} onChange={(e) => setAddQuery(e.target.value)} disabled={busy} />
            {addHits.length > 0 && (
              <ul className="combo-list">
                {addHits.map((g) => (
                  <li key={g.key} onClick={() => add(g)}>
                    <span>{g.name}</span>
                    <span className="muted">{g.releaseDate.slice(0, 4)}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
        <div className="form-body">
          <p className="muted note">
            Order: Hit Movies first, then Top 20; within each, newest sort date, then box office. Only titles in stock in the kiosk count: they need barcodes written to inventory.data (Finish in Add
            discs) and discs scanned into the machine. This app can check the first, not the second. If fewer than {view.minItems} qualify the kiosk hides the carousel. Carousel changes are saved to
            profile.data right away; Add and Move to front set the sort date to now.
          </p>
          {msg && <p className="muted note">{msg}</p>}
          {eligible < view.minItems && <p className="warn note">Only {eligible} flagged titles can show, fewer than {view.minItems}. The kiosk tops up from New Releases (below) or hides the carousel.</p>}
          <table className="carousel-table">
            <thead>
              <tr>
                <th>#</th>
                <th></th>
                <th>Title</th>
                <th>Formats</th>
                <th>List</th>
                <th>Sort date</th>
                <th>Box office</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {ranked.map(({ g, ok, blockers, slot }) => (
                <Fragment key={g.key}>
                {slot === view.maxItems + 1 && (
                  <tr className="divider">
                    <td colSpan={8}>Standby: shown only when titles above are out of stock</td>
                  </tr>
                )}
                <tr className={!ok ? "dim" : slot! > view.maxItems ? "overflow" : ""}>
                  <td>{slot ?? "–"}</td>
                  <td>
                    <Thumb file={g.imageFile} />
                  </td>
                  <td>
                    <strong>{g.name}</strong>
                    {!ok && <div className="warn">not shown: {blockers.join("; ")}</div>}
                    {g.carouselMismatch && <div className="warn">carousel genre set on another format only; the kiosk ignores it</div>}
                  </td>
                  <td>
                    <FormatChips formats={g.formats} />
                  </td>
                  <td>{g.genreIds.includes(1020) ? "Hit Movies" : "Top 20"}</td>
                  <td>{g.sortDate}</td>
                  <td>{g.boxOfficeGross ? `$${g.boxOfficeGross.toFixed(1)}M` : ""}</td>
                  <td className="actions">
                    <button onClick={() => front(g)} disabled={busy}>
                      Move to front
                    </button>
                    <button onClick={() => remove(g)} disabled={busy}>
                      Remove
                    </button>
                  </td>
                </tr>
                </Fragment>
              ))}
            </tbody>
          </table>
          {view.fill.length > 0 && (
            <>
              <h4>Fill from New Releases</h4>
              <p className="muted note">Used only when fewer than {view.maxItems} flagged titles are in stock, in this order.</p>
              <table className="carousel-table">
                <tbody>
                  {view.fill.map((g) => (
                    <tr key={g.key}>
                      <td>
                        <Thumb file={g.imageFile} />
                      </td>
                      <td>
                        {g.name}
                        {stockBlocker(g) && <div className="warn">not shown: {stockBlocker(g)}</div>}
                      </td>
                      <td>
                        <FormatChips formats={g.formats} />
                      </td>
                      <td>{g.sortDate}</td>
                      <td className="actions">
                        <button onClick={() => add(g)} disabled={busy}>
                          Add to carousel
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
