import type { GroupRow } from "../api";

/** One chip per catalog entry (format) of a title. */
export default function FormatChips({ formats }: { formats: GroupRow["formats"] }) {
  return (
    <span className="fmt-chips">
      {formats.map((f) => (
        <span key={f.productId} className={`fmt fmt-${f.productTypeId}`} title={`${f.typeName} ${f.productId}`}>
          {f.typeName}
        </span>
      ))}
    </span>
  );
}
