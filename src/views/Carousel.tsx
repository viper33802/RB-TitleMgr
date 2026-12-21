import { ask } from "../components/ConfirmDialog";
import { Fragment, useEffect, useMemo, useState } from "react";
import { api, type CarouselView, type GroupRow } from "../api";
import FormatChips from "../components/FormatChips";
import HelpTip from "../components/HelpTip";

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
      await load(); // at once: the title groups reload (and refresh this again) takes a while
      setMsg(done);
      onDataChanged();
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const front = (g: GroupRow) => run(() => api.carouselFront(g.productId), `${g.name} moved to the front.`);
  const move = (g: GroupRow, up: boolean) => run(() => api.carouselMove(g.productId, up), `${g.name} moved ${up ? "up" : "down"}.`);
  const remove = async (g: GroupRow) => {
    if (!(await ask(`Take ${g.name} (every format) out of the kiosk carousel?`, { title: "Carousel", okLabel: "Remove", cancelLabel: "Cancel" })))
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

  // the kiosk takes the first 11 that qualify; stock is only known on the kiosk
  let slot = 0;
  // arrows move a title within its list (Hit Movies or Top 20), never across
  const hit = (g: GroupRow) => g.genreIds.includes(1020);
  const ranked = view.flagged.map((g, i, all) => {
    const ok = g.carouselBlockers.length === 0;
    const canUp = i > 0 && hit(all[i - 1]) === hit(g);
    const canDown = i + 1 < all.length && hit(all[i + 1]) === hit(g);
    return { g, ok, slot: ok ? ++slot : null, canUp, canDown };
  });
  const eligible = slot;

  return (
    <div className="carousel-view">
      <div className="pane">
        <div className="toolbar">
          <strong>Carousel</strong>
          <HelpTip
            text={`Order: Hit Movies first, then Top 20; within each, newest sort date, then box office. The kiosk shows only titles it has discs for: their barcodes must be saved (Finish in Add discs), both files copied to the kiosk, and the discs scanned in. If fewer than ${view.minItems} qualify, it hides the carousel. Changes here are saved to profile.data right away; Add and Move to front set the sort date to now. The ▲ ▼ arrows move a title one place within its list (Hit Movies or Top 20) by setting its sort date just above the title below it (titles above may shift by a second to keep their order).`}
          />
          <span className="muted">
            {view.flagged.length} in the carousel, {eligible} can show. The kiosk shows the first {view.maxItems} it has discs for, in this order.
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
          {msg && <p className="muted note">{msg}</p>}
          {eligible < view.minItems && <p className="warn note">Only {eligible} carousel titles can show, fewer than {view.minItems}. The kiosk tops up from New Releases (below) or hides the carousel.</p>}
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
              {ranked.map(({ g, ok, slot, canUp, canDown }) => (
                <Fragment key={g.key}>
                {slot === view.maxItems + 1 && (
                  <tr className="divider">
                    <td colSpan={8}>Standby: shown only when titles above have no discs in the kiosk</td>
                  </tr>
                )}
                <tr className={!ok ? "dim" : slot! > view.maxItems ? "overflow" : ""}>
                  <td>{slot ?? "–"}</td>
                  <td>
                    <Thumb file={g.imageFile} />
                  </td>
                  <td>
                    <strong>{g.name}</strong>
                    {!ok && <div className="warn">not shown: {g.carouselBlockers.join(", ")}</div>}
                    {g.carouselMismatch && <div className="warn">marked for the carousel on another format only, so the kiosk skips it (remove and add it again to fix)</div>}
                  </td>
                  <td>
                    <FormatChips formats={g.formats} />
                  </td>
                  <td>{g.genreIds.includes(1020) ? "Hit Movies" : "Top 20"}</td>
                  <td>{g.sortDate}</td>
                  <td>{g.boxOfficeGross ? `$${g.boxOfficeGross.toFixed(1)}M` : ""}</td>
                  <td className="actions">
                    <button
                      onClick={() => move(g, true)}
                      disabled={busy || !canUp}
                      title={canUp ? "Move up one place" : `First in ${hit(g) ? "Hit Movies" : "Top 20"}`}
                      aria-label="Move up"
                    >
                      ▲
                    </button>
                    <button
                      onClick={() => move(g, false)}
                      disabled={busy || !canDown}
                      title={canDown ? "Move down one place" : `Last in ${hit(g) ? "Hit Movies" : "Top 20"}`}
                      aria-label="Move down"
                    >
                      ▼
                    </button>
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
              <h4>Used to fill empty places (New Releases)</h4>
              <p className="muted note">Used only when the kiosk has discs for fewer than {view.maxItems} of the titles above, in this order.</p>
              <table className="carousel-table">
                <tbody>
                  {view.fill.map((g) => (
                    <tr key={g.key}>
                      <td>
                        <Thumb file={g.imageFile} />
                      </td>
                      <td>{g.name}</td>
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
