import { AgGridReact } from "ag-grid-react";
import { AllCommunityModule, ModuleRegistry, type ColDef } from "ag-grid-community";
import { useState } from "react";
import "./App.css";

ModuleRegistry.registerModules([AllCommunityModule]);

type Row = { key: number; longName: string; productType: string };

// Placeholder rows until the vistadb3 reader is wired in.
const sample: Row[] = [
  { key: 1000, longName: "Doctor Strange", productType: "DVD" },
];

export default function App() {
  const [cols] = useState<ColDef<Row>[]>([
    { field: "key", headerName: "Key", width: 110 },
    { field: "longName", headerName: "Title", flex: 1 },
    { field: "productType", headerName: "Type", width: 140 },
  ]);
  return (
    <div className="app">
      <header>RB TitleManager</header>
      <main>
        <AgGridReact<Row> rowData={sample} columnDefs={cols} />
      </main>
    </div>
  );
}
