import type { LabelSettings, Layout, TextPart } from "../api";

type NumKey = { [K in keyof Layout]: Layout[K] extends number ? K : never }[keyof Layout];

const SHEET_FIELDS: [NumKey, string][] = [
  ["sheetScaleMmPerIn", "Sheet scale (mm per inch)"],
  ["marginLeftIn", "Left margin (in)"],
  ["marginTopIn", "Top margin (in)"],
  ["labelWidthIn", "Label width (in)"],
  ["labelHeightIn", "Label height (in)"],
  ["spacingHIn", "Horizontal spacing (in)"],
  ["spacingVIn", "Vertical spacing (in)"],
  ["originOffsetXMm", "Label origin X (mm)"],
  ["originOffsetYMm", "Label origin Y (mm)"],
  ["nudgeXMm", "Whole-sheet nudge X (mm)"],
  ["nudgeYMm", "Whole-sheet nudge Y (mm)"],
  ["fontSizePt", "Font size (pt)"],
  ["textCellWMm", "Text cell width (mm)"],
  ["textCellHMm", "Text cell height (mm)"],
  ["textCellMarginMm", "Text cell margin (mm)"],
];

const PART_NAMES: Record<TextPart, string> = {
  barcodeHead: "Barcode digits 1-5",
  barcodeTail: "Barcode digits 6+",
  titleHead: "Title code, first half",
  titleTail: "Title code, second half",
};

const num = (v: string) => (v.trim() === "" || Number.isNaN(Number(v)) ? 0 : Number(v));

export default function LayoutEditor({
  value,
  onChange,
  productTypes,
}: {
  value: LabelSettings;
  onChange: (v: LabelSettings) => void;
  productTypes: string[];
}) {
  const L = value.layout;
  const setL = (patch: Partial<Layout>) => onChange({ ...value, layout: { ...L, ...patch } });
  const n = (v: number, set: (x: number) => void, step = 0.1) => (
    <input type="number" step={step} value={v} onChange={(e) => set(num(e.target.value))} />
  );
  const hex = (rgb: number[]) => "#" + rgb.map((c) => c.toString(16).padStart(2, "0")).join("");
  const types = Array.from(new Set([...productTypes, ...Object.keys(value.typeFormats)])).sort();

  return (
    <div className="layout-editor">
      <h4>Sheet</h4>
      <div className="grid2">
        {SHEET_FIELDS.map(([k, label]) => (
          <label key={k}>
            <span>{label}</span>
            {n(L[k], (x) => setL({ [k]: x } as Partial<Layout>), k.endsWith("In") ? 0.01 : 0.1)}
          </label>
        ))}
      </div>

      <h4>DataMatrix copies (mm from label origin)</h4>
      <table className="edit">
        <thead>
          <tr><th>#</th><th>X</th><th>Y</th><th>W</th><th>H</th><th>Rotated</th></tr>
        </thead>
        <tbody>
          {L.codes.map((c, i) => {
            const set = (patch: Partial<typeof c>) => setL({ codes: L.codes.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
            return (
              <tr key={i}>
                <td>{i + 1}</td>
                <td>{n(c.x, (x) => set({ x }))}</td>
                <td>{n(c.y, (y) => set({ y }))}</td>
                <td>{n(c.w, (w) => set({ w }))}</td>
                <td>{n(c.h, (h) => set({ h }))}</td>
                <td><input type="checkbox" checked={c.rotated} onChange={(e) => set({ rotated: e.target.checked })} /></td>
              </tr>
            );
          })}
        </tbody>
      </table>

      <h4>Security squares</h4>
      <table className="edit">
        <thead>
          <tr><th>#</th><th>X</th><th>Y</th><th>Size</th><th>Fill</th></tr>
        </thead>
        <tbody>
          {L.squares.map((s, i) => {
            const set = (patch: Partial<typeof s>) => setL({ squares: L.squares.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
            return (
              <tr key={i}>
                <td>{i + 1}</td>
                <td>{n(s.x, (x) => set({ x }))}</td>
                <td>{n(s.y, (y) => set({ y }))}</td>
                <td>{n(s.size, (size) => set({ size }))}</td>
                <td>
                  <select value={s.fill} onChange={(e) => set({ fill: e.target.value as "format" | "black" | "none" })}>
                    <option value="format">Format colour</option>
                    <option value="black">Black</option>
                    <option value="none">None</option>
                  </select>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>

      <h4>Text (right edge of cell)</h4>
      <table className="edit">
        <thead>
          <tr><th>Text</th><th>X</th><th>Y</th></tr>
        </thead>
        <tbody>
          {L.texts.map((t, i) => {
            const set = (patch: Partial<typeof t>) => setL({ texts: L.texts.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
            return (
              <tr key={i}>
                <td>{PART_NAMES[t.part]}</td>
                <td>{n(t.x, (x) => set({ x }))}</td>
                <td>{n(t.y, (y) => set({ y }))}</td>
              </tr>
            );
          })}
        </tbody>
      </table>

      <h4>Formats</h4>
      <table className="edit">
        <tbody>
          {value.formats.map((f, i) => (
            <tr key={f.id}>
              <td>{f.id}</td>
              <td>
                <input value={f.name} onChange={(e) => onChange({ ...value, formats: value.formats.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) })} />
              </td>
              <td>
                <input
                  type="color"
                  value={hex(f.rgb)}
                  onChange={(e) => {
                    const h = e.target.value;
                    const rgb: [number, number, number] = [1, 3, 5].map((k) => parseInt(h.slice(k, k + 2), 16)) as [number, number, number];
                    onChange({ ...value, formats: value.formats.map((x, j) => (j === i ? { ...x, rgb } : x)) });
                  }}
                />
              </td>
              <td className="muted">{f.rgb.join(", ")}</td>
            </tr>
          ))}
        </tbody>
      </table>

      <h4>Label colour per format</h4>
      <div className="grid2">
        {types.map((t) => (
          <label key={t}>
            <span>{t}</span>
            <select
              value={value.typeFormats[t] ?? ""}
              onChange={(e) => {
                const tf = { ...value.typeFormats };
                if (e.target.value === "") delete tf[t];
                else tf[t] = Number(e.target.value);
                onChange({ ...value, typeFormats: tf });
              }}
            >
              <option value="">(choose each time)</option>
              {value.formats.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.name}
                </option>
              ))}
            </select>
          </label>
        ))}
      </div>

      <h4>Barcodes</h4>
      <div className="grid2">
        <label>
          <span>Next-free search starts at</span>
          <input value={value.barcodeStart} onChange={(e) => onChange({ ...value, barcodeStart: e.target.value.replace(/\D/g, "") })} />
        </label>
      </div>
    </div>
  );
}
