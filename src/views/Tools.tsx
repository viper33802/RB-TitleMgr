import { useState } from "react";
import Inventory from "./Inventory";
import Maintenance from "./Maintenance";
import Tables from "./Tables";

const SUB = ["Maintenance", "Tables", "Inventory"] as const;
type Sub = (typeof SUB)[number];

/** Tools: DB maintenance and the raw browsers (kept for troubleshooting). */
export default function Tools({
  profileOpen,
  inventoryOpen,
  tables,
  inventoryRecords,
  onDataChanged,
}: {
  profileOpen: boolean;
  inventoryOpen: boolean;
  tables: { name: string; rows: number }[];
  inventoryRecords: number;
  onDataChanged: () => void;
}) {
  const [sub, setSub] = useState<Sub>("Maintenance");
  const show = (s: Sub) => ({ display: sub === s ? "flex" : "none" });
  return (
    <div className="tools">
      <div className="subnav">
        {SUB.map((s) => (
          <button key={s} className={s === sub ? "active" : ""} onClick={() => setSub(s)}>
            {s}
          </button>
        ))}
      </div>
      <div className="view" style={show("Maintenance")}>
        {profileOpen && inventoryOpen ? (
          <Maintenance tables={tables.map((t) => t.name)} onDataChanged={onDataChanged} />
        ) : (
          <p className="hint">Open the kiosk files first: Settings → Data files, then Save &amp; open.</p>
        )}
      </div>
      <div className="view" style={show("Tables")}>
        <Tables enabled={profileOpen} tables={tables} />
      </div>
      <div className="view" style={show("Inventory")}>
        <Inventory enabled={inventoryOpen} total={inventoryRecords} />
      </div>
    </div>
  );
}
