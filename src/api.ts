import { invoke } from "@tauri-apps/api/core";

export type Settings = {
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
export type InvRow = { index: number; barcode: string; titleId: number; status: string; rentals: number };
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
};
