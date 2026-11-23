import { rgbCss, type Label, type MediaFormat } from "../api";

// Physical SLS12 sheet (sheetlabels.com): Letter, 20 x 1.57" round labels with a 15 mm hub hole,
// 4 columns x 5 rows, margins L/R 0.75" T/B 1.1", spacing 0.24" x 0.2375".
const SHEET = { w: 8.5, h: 11, left: 0.75, top: 1.1, d: 1.57, gapX: 0.24, gapY: 0.2375, hole: 15 / 25.4, cols: 4, rows: 5 };

export default function SheetPicker({
  sheet,
  formats,
  target,
  onPick,
}: {
  sheet: Label[];
  formats: MediaFormat[];
  target: number | null;
  onPick: (position: number) => void;
}) {
  const byPos = new Map(sheet.map((l) => [l.position, l]));
  const r = SHEET.d / 2;
  const cells = [];
  for (let p = 1; p <= SHEET.cols * SHEET.rows; p++) {
    const row = Math.floor((p - 1) / SHEET.cols);
    const col = (p - 1) % SHEET.cols;
    const cx = SHEET.left + col * (SHEET.d + SHEET.gapX) + r;
    const cy = SHEET.top + row * (SHEET.d + SHEET.gapY) + r;
    const l = byPos.get(p);
    const fmt = l && formats.find((f) => f.id === l.formatId);
    const isTarget = target === p;
    cells.push(
      <g key={p} className="sheet-cell" onClick={() => onPick(p)}>
        <title>{l ? `#${p}: ${l.barcode} - ${l.title} (${fmt?.name ?? "?"})` : `#${p}: empty`}</title>
        <circle
          cx={cx}
          cy={cy}
          r={r}
          fill={l ? "#eef1f5" : "#fff"}
          stroke={isTarget ? "var(--accent)" : l ? "#7b8494" : "#b8bec8"}
          strokeWidth={isTarget ? 0.06 : 0.02}
        />
        {fmt && (
          <circle cx={cx} cy={cy} r={r - 0.09} fill="none" stroke={rgbCss(fmt.rgb)} strokeWidth={0.14} opacity={fmt.rgb.every((c) => c > 240) ? 0 : 0.9} />
        )}
        <circle cx={cx} cy={cy} r={SHEET.hole / 2} fill="none" stroke="#c9ced6" strokeWidth={0.015} strokeDasharray="0.04 0.03" />
        <text x={cx} y={cy - r + 0.32} textAnchor="middle" fontSize={0.2} fill={isTarget ? "var(--accent)" : "#6b7280"} fontWeight={isTarget ? 700 : 400}>
          {p}
        </text>
        {l && (
          <text x={cx} y={cy + r - 0.2} textAnchor="middle" fontSize={0.17} fill="#1d2330">
            {l.barcode}
          </text>
        )}
      </g>,
    );
  }
  return (
    <svg className="sheet-picker" viewBox={`-0.1 -0.1 ${SHEET.w + 0.2} ${SHEET.h + 0.2}`} role="img" aria-label="SLS12 label sheet">
      <rect x={0} y={0} width={SHEET.w} height={SHEET.h} fill="#f3f4f6" stroke="#c9ced6" strokeWidth={0.02} rx={0.05} />
      {cells}
    </svg>
  );
}
