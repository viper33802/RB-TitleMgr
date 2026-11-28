import { rgbCss, type Layout, type MediaFormat } from "../api";

const PT_PER_MM = 72 / 25.4;
const IN = 25.4;
// Physical SLS12 geometry (inches): label centre of position p, 1.57" diameter, 15 mm hub hole.
const SLS12 = { left: 0.75, top: 1.1, d: 1.57, gapX: 0.24, gapY: 0.2375, cols: 4 };

/**
 * One label as the PDF will print it (same math as crates/labels, page mm), drawn over the
 * physical SLS12 label at that position - so scale/offset/nudge changes show real alignment.
 */
export default function LabelPreview({
  layout,
  position,
  format,
  barcode,
  titleCode,
  modules,
}: {
  layout: Layout;
  position: number;
  format: MediaFormat | undefined;
  barcode: string;
  titleCode: string;
  modules: boolean[][] | null;
}) {
  const p = Math.max(1, position) - 1;
  const row = Math.floor(p / layout.columns);
  const col = p % layout.columns;
  const s = layout.sheetScaleMmPerIn;
  // label origin in page mm (Layout::origin)
  const ox = s * (layout.marginLeftIn + col * (layout.labelWidthIn + layout.spacingHIn)) + layout.originOffsetXMm + layout.nudgeXMm;
  const oy = s * (layout.marginTopIn + row * (layout.labelHeightIn + layout.spacingVIn)) + layout.originOffsetYMm + layout.nudgeYMm;
  // physical label centre (page mm), using the sheet's real 4-column grid
  const prow = Math.floor(p / SLS12.cols);
  const pcol = p % SLS12.cols;
  const cx = (SLS12.left + pcol * (SLS12.d + SLS12.gapX) + SLS12.d / 2) * IN;
  const cy = (SLS12.top + prow * (SLS12.d + SLS12.gapY) + SLS12.d / 2) * IN;
  const R = (SLS12.d / 2) * IN;
  const hole = 7.5; // die-cut centre: waste dot, used for the title abbreviation

  const m = layout.dmModulePx;
  const q = layout.dmMarginPx;
  const els: React.ReactNode[] = [];
  if (modules) {
    const mr = modules.length;
    const mc = modules[0].length;
    layout.codes.forEach((c, i) => {
      const imgW = c.rotated ? mr * m + 2 * q : mc * m + 2 * q;
      const imgH = c.rotated ? mc * m + 2 * q : mr * m + 2 * q;
      const sx = c.w / imgW;
      const sy = c.h / imgH;
      els.push(<rect key={`cb${i}`} x={ox + c.x} y={oy + c.y} width={c.w} height={c.h} fill="none" stroke="#9ab" strokeWidth={0.08} strokeDasharray="0.4 0.3" />);
      modules.forEach((r, ri) =>
        r.forEach((dark, ci) => {
          if (!dark) return;
          const gx = c.rotated ? mr - 1 - ri : ci;
          const gy = c.rotated ? ci : ri;
          els.push(<rect key={`m${i}-${ri}-${ci}`} x={ox + c.x + (q + gx * m) * sx} y={oy + c.y + (q + gy * m) * sy} width={m * sx} height={m * sy} fill="#000" />);
        }),
      );
    });
  }
  layout.squares.forEach((sq, i) => {
    if (sq.fill === "none" || sq.size <= 0) return; // not drawn (#10), same as the PDF
    els.push(
      <rect key={`s${i}`} x={ox + sq.x} y={oy + sq.y} width={sq.size} height={sq.size} fill={sq.fill === "black" ? "#000" : format ? rgbCss(format.rgb) : "#ccc"} stroke="#999" strokeWidth={0.05} />,
    );
  });
  const fontMm = layout.fontSizePt / PT_PER_MM;
  const chars = [...titleCode];
  const half = Math.floor(chars.length / 2);
  const parts = {
    barcodeHead: barcode.slice(0, 5),
    barcodeTail: barcode.slice(5),
    titleHead: chars.slice(0, half).join(""),
    titleTail: chars.slice(half).join(""),
  };
  layout.texts.forEach((t, i) =>
    els.push(
      <text
        key={`t${i}`}
        x={ox + t.x + layout.textCellWMm - layout.textCellMarginMm}
        y={oy + t.y + 0.5 * layout.textCellHMm + 0.3 * fontMm}
        fontSize={fontMm}
        fontFamily="Helvetica, Arial, sans-serif"
        textAnchor="end"
      >
        {parts[t.part]}
      </text>,
    ),
  );

  const pad = 3;
  return (
    <figure className="label-preview">
      <svg viewBox={`${cx - R - pad} ${cy - R - pad} ${2 * (R + pad)} ${2 * (R + pad)}`}>
        <rect x={cx - R - pad} y={cy - R - pad} width={2 * (R + pad)} height={2 * (R + pad)} fill="#f3f4f6" />
        <circle cx={cx} cy={cy} r={R} fill="#fff" stroke="#b8bec8" strokeWidth={0.2} />
        <circle cx={cx} cy={cy} r={hole} fill="#fafafa" stroke="#9aa1ad" strokeWidth={0.2} />
        <line x1={cx - 1} y1={cy} x2={cx + 1} y2={cy} stroke="#c00" strokeWidth={0.1} />
        <line x1={cx} y1={cy - 1} x2={cx} y2={cy + 1} stroke="#c00" strokeWidth={0.1} />
        {els}
      </svg>
      <figcaption className="muted">
        Position {p + 1} as printed at 100% over the physical SLS12 label (red cross = centre; inner circle = 15 mm waste dot with the title code)
      </figcaption>
    </figure>
  );
}
