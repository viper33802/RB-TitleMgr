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

export type Settings = {
  labels: LabelSettings;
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
};

export const rgbCss = (rgb: [number, number, number]) => `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
