import { invoke } from "@tauri-apps/api/core";

export type MediaFormat = { id: number; name: string; rgb: [number, number, number] };
export type CodePlacement = { x: number; y: number; w: number; h: number; rotated: boolean };
export type Square = { x: number; y: number; size: number; fill: "format" | "black" };
export type TextPart = "barcodeHead" | "barcodeTail" | "titleHead" | "titleTail";
export type TextCell = { x: number; y: number; part: TextPart };
export type Layout = {
  columns: number;
  rows: number;
  sheetScaleMmPerIn: number;
  marginLeftIn: number;
  marginTopIn: number;
  labelWidthIn: number;
  labelHeightIn: number;
  spacingHIn: number;
  spacingVIn: number;
  originOffsetXMm: number;
  originOffsetYMm: number;
  nudgeXMm: number;
  nudgeYMm: number;
  codes: CodePlacement[];
  squares: Square[];
  texts: TextCell[];
  fontSizePt: number;
  textCellWMm: number;
  textCellHMm: number;
  textCellMarginMm: number;
  dmModulePx: number;
  dmMarginPx: number;
};
export type LabelSettings = { layout: Layout; formats: MediaFormat[]; typeFormats: Record<string, number>; barcodeStart: string };
export type Label = { position: number; barcode: string; formatId: number; title: string };

export type BackupSettings = { enabled: boolean; keep: number; maxGb: number };
export type Snapshot = {
  id: string;
  created: string;
  kind: "before" | "after" | "manual" | "pre-restore" | string;
  note: string;
  meta: Record<string, string>;
  files: { name: string; source: string; size: number; sha256: string; chunks: number }[];
  addedBytes: number;
};
export type BackupStatus = { settings: BackupSettings; folder: string; sizeBytes: number; snapshots: Snapshot[]; baselineId: string | null };
export type VerifyReport = { snapshots: number; blocks: number; badBlocks: number; badSnapshots: string[]; fullCopyOk: boolean | null };

export type Settings = {
  labels: LabelSettings;
  backups: BackupSettings;
  profilePath: string;
  inventoryPath: string;
  exportFolder: string;
  tmdbToken: string;
  igdbClientId: string;
  igdbClientSecret: string;
};

export type Status = {
  profileOpen: boolean;
  tables: { name: string; rows: number }[];
  inventoryOpen: boolean;
  inventoryRecords: number;
  inventoryOrigin: string;
  inventoryCreated: string;
  errors: string[];
};

export type TitleRow = {
  productId: number;
  longName: string;
  sortName: string;
  productTypeId: number;
  productType: string;
  productFamily: string;
  rating: string;
  releaseDate: string;
  studio: string;
  genres: string;
  runningTime: string;
  stars: number | null;
  imageFile: string;
  sellThru: boolean | null;
  closedCaptioned: boolean | null;
};

export type TitleDetail = { key: string; fields: [string, string][]; raw: string };
export type TableRows = { columns: string[]; rows: Record<string, string>[] };
export type InvRow = { index: number; barcode: string; titleId: number; title: string; status: string; rentals: number };
export type InvSearch = { rows: InvRow[]; total: number; titles: number };
export type InvFind = { found: InvRow | null; position: number };

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Status>("save_settings", { settings }),
  status: () => invoke<Status>("status"),
  tableRows: (name: string) => invoke<TableRows>("table_rows", { name }),
  titles: () => invoke<TitleRow[]>("titles"),
  titleDetail: (productId: string) => invoke<TitleDetail | null>("title_detail", { productId }),
  cacheImage: (name: string) => invoke<string | null>("cache_image", { name }),
  inventoryPage: (start: number, count: number) => invoke<InvRow[]>("inventory_page", { start, count }),
  inventoryFind: (barcode: string) => invoke<InvFind>("inventory_find", { barcode }),
  inventoryByTitle: (titleId: number) => invoke<InvRow[]>("inventory_by_title", { titleId }),
  inventorySearch: (mode: string, query: string, limit: number) => invoke<InvSearch>("inventory_search", { mode, query, limit }),
  labelDefaults: () => invoke<LabelSettings>("label_defaults"),
  sheetGet: () => invoke<Label[]>("sheet_get"),
  sheetAdd: (label: Label) => invoke<Label[]>("sheet_add", { label }),
  sheetRemove: (position: number) => invoke<Label[]>("sheet_remove", { position }),
  sheetClear: () => invoke<Label[]>("sheet_clear"),
  sheetExport: (open: boolean) => invoke<string>("sheet_export", { open }),
  labelModules: (barcode: string) => invoke<boolean[][] | null>("label_modules", { barcode }),
  titleCode: (title: string) => invoke<string>("title_code", { title }),
  nextFreeBarcode: (start: string) => invoke<string>("next_free_barcode", { start }),
  backupsStatus: () => invoke<BackupStatus>("backups_status"),
  backupsSaveSettings: (backups: BackupSettings) => invoke<BackupStatus>("backups_save_settings", { backups }),
  backupNow: () => invoke<Snapshot>("backup_now"),
  backupRestore: (id: string) => invoke<void>("backup_restore", { id }),
  backupDelete: (id: string) => invoke<BackupStatus>("backup_delete", { id }),
  backupVerify: () => invoke<VerifyReport>("backup_verify"),
  backupOpenFolder: () => invoke<void>("backup_open_folder"),
};

export const fmtBytes = (n: number) =>
  n === 0 ? "0 KB" :
  n >= 1e9 ? `${(n / 1e9).toFixed(2)} GB` : n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`;

export const rgbCss = (rgb: [number, number, number]) => `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
