import { call, capabilities, downloadSheetPdf } from "./platform";

export type MediaFormat = { id: number; name: string; rgb: [number, number, number] };
export type CodePlacement = { x: number; y: number; w: number; h: number; rotated: boolean };
export type Square = { x: number; y: number; size: number; fill: "format" | "black" | "none" };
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

export type Appearance = { theme: "system" | "light" | "dark"; textScale: number };
export type Settings = {
  labels: LabelSettings;
  backups: BackupSettings;
  appearance: Appearance;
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
  inventoryOutOfOrder: number;
  inventoryUnsortedSample: string[];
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

export type Choice = { id: number; name: string; family: number; warning: string | null };
export type Lookups = { types: Choice[]; ratings: Choice[]; genres: Choice[] };
export type GroupMember = { productId: number; longName: string; productTypeId: number };
export type TitleGroup = { groupId: number | null; groupName: string; members: GroupMember[] };
export type PlanResult = { productId: number; groupId: number | null; longName: string; summary: string };
export type TitleSpec = {
  productTypeId: number;
  title: string;
  runningTime: string;
  starring: string[];
  directors: string[];
  ratingId: number;
  description: string;
  genres: number[];
  releaseDate: string;
  studio: string;
  boxOfficeGross: number;
  closedCaptioned: boolean;
  numberOfPlayersText: string;
  family?: number;
};
/** What removing a format / title group takes out of profile.data (#17). */
export type RemovePreview = {
  titles: [number, string][];
  groupDeleted: [number, string] | null;
  groupUpdated: [number, string] | null;
  posters: string[];
  barcodes: number;
  pending: number;
};
export type BarcodeOption = { barcode: string; status: string; rentals: number; suitable: boolean; note: string };
export type BarcodeOptions = { options: BarcodeOption[]; nextFree: string | null };
export type BarcodeCheck = { state: "new" | "same" | "other" | "invalid"; message: string };
export type InvEdit = {
  barcode: string;
  titleId: number;
  title: string;
  kind: "new" | "reuse";
  previous: { titleId: number; status: string; rentals: number } | null;
  position: number;
};
export type LogEntry = { time: string; text: string };
export type SessionView = {
  active: boolean;
  started: string;
  newBarcodes: number;
  reusedBarcodes: number;
  edits: InvEdit[];
  log: LogEntry[];
  fromEarlierRun: boolean;
  filesChanged: boolean;
};
export type DiscResult = { sheet: Label[]; session: SessionView; message: string };
export type FinishReport = {
  newBarcodes: number;
  reusedBarcodes: number;
  inventoryRecords: number;
  log: LogEntry[];
  backup: string | null;
  warnings: string[];
};

export type SearchHit = { id: number; title: string; year: string; productTypeId: number | null; platform: string };
export type Prefill = {
  title: string;
  productTypeId: number | null;
  releaseDate: string;
  runningTime: string;
  starring: string[];
  directors: string[];
  ratingId: number | null;
  ratingName: string;
  description: string;
  genres: number[];
  studio: string;
  boxOfficeGross: number;
  posterPath: string | null;
  notes: string[];
};

export type TitleEdit = {
  productId: number;
  productTypeId: number;
  longName: string;
  sortName: string;
  runningTime: string;
  starring: string[];
  directors: string[];
  ratingId: number;
  description: string;
  genres: number[];
  releaseDate: string;
  sortDate: string;
  nationalStreetDate: string;
  doNotRentDate: string;
  studio: string;
  boxOfficeGross: number;
  sellThru: boolean;
  sellThruNew: boolean;
  closedCaptioned: boolean;
  imageFile: string;
  groupId: number | null;
  groupName: string;
  inCarousel: boolean;
};

export type MaintResult = { applied: boolean; count: number; sample: string[]; change: string; noun: string; message: string };
export type InvScope = { titleId: number | null; barcodePrefix: string; status: string };
export type CheckReport = {
  profileNodes: number;
  profileMismatches: number;
  profileTables: string[];
  inventoryRecords: number;
  inventorySorted: boolean;
  duplicateBarcodes: string[];
  orphanRecords: number;
  orphanTitles: { titleId: number; records: number }[];
  problems: string[];
};

export type FormatRef = { productId: number; productTypeId: number; typeName: string };
export type GroupRow = {
  key: string;
  groupId: number | null;
  productId: number;
  name: string;
  family: number;
  formats: FormatRef[];
  rating: string;
  releaseDate: string;
  studio: string;
  genres: string;
  genreIds: number[];
  runningTime: string;
  imageFile: string;
  sortDate: string;
  boxOfficeGross: number;
  carousel: boolean;
  carouselMismatch: boolean;
  carouselBlockers: string[];
};
export type CarouselView = { flagged: GroupRow[]; fill: GroupRow[]; maxItems: number; minItems: number };

/** A pending barcode that no longer matches inventory.data (#12). */
export interface Conflict {
  barcode: string;
  position: number;
  title: string;
  expected: string;
  found: string;
}

/** A poster image: a file on the machine the app runs on (downloaded poster, or picked in the
 * desktop app), or the image itself, base64 (a file chosen in the browser). */
export type PosterSource = { path?: string; data?: string };

/** Reads a file the user chose (file input) into a poster upload. */
export const posterFromFile = (file: File): Promise<PosterSource> =>
  new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve({ data: String(r.result) });
    r.onerror = () => reject(`could not read ${file.name}`);
    r.readAsDataURL(file);
  });

export const api = {
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Status>("save_settings", { settings }),
  status: () => call<Status>("status"),
  appearanceSave: (appearance: Appearance) => call<void>("appearance_save", { appearance }),
  tableRows: (name: string) => call<TableRows>("table_rows", { name }),
  titles: () => call<TitleRow[]>("titles"),
  titleDetail: (productId: string) => call<TitleDetail | null>("title_detail", { productId }),
  cacheImage: (name: string) => call<string | null>("cache_image", { name }),
  inventoryPage: (start: number, count: number) => call<InvRow[]>("inventory_page", { start, count }),
  inventoryFind: (barcode: string) => call<InvFind>("inventory_find", { barcode }),
  inventoryByTitle: (titleId: number) => call<InvRow[]>("inventory_by_title", { titleId }),
  inventorySearch: (mode: string, query: string, limit: number) => call<InvSearch>("inventory_search", { mode, query, limit }),
  labelDefaults: () => call<LabelSettings>("label_defaults"),
  sheetGet: () => call<Label[]>("sheet_get"),
  sheetAdd: (label: Label) => call<Label[]>("sheet_add", { label }),
  sheetRemove: (position: number) => call<Label[]>("sheet_remove", { position }),
  sheetClear: () => call<Label[]>("sheet_clear"),
  sheetExport: (open: boolean) => call<string>("sheet_export", { open }),
  labelModules: (barcode: string) => call<boolean[][] | null>("label_modules", { barcode }),
  titleCode: (title: string) => call<string>("title_code", { title }),
  nextFreeBarcode: (start: string) => call<string>("next_free_barcode", { start }),
  catalogLookups: () => call<Lookups>("catalog_lookups"),
  titleGroup: (productId: number) => call<TitleGroup>("title_group", { productId }),
  createTitle: (spec: TitleSpec, poster: PosterSource | null) => call<PlanResult>("create_title", { spec, poster }),
  addFormat: (memberId: number, productTypeId: number) => call<PlanResult>("add_format", { memberId, productTypeId }),
  titleEditGet: (productId: number) => call<TitleEdit>("title_edit_get", { productId }),
  titleUpdate: (edit: TitleEdit, poster: PosterSource | null, allFormats: boolean) => call<TitleEdit>("title_update", { edit, poster, allFormats }),
  titleGroups: () => call<GroupRow[]>("title_groups"),
  carouselView: () => call<CarouselView>("carousel_view"),
  carouselFront: (productId: number) => call<void>("carousel_front", { productId }),
  carouselMove: (productId: number, up: boolean) => call<void>("carousel_move", { productId, up }),
  titleCarousel: (productId: number, add: boolean) => call<TitleEdit>("title_carousel", { productId, add }),
  posterPreview: (poster: PosterSource) => call<string>("poster_preview", { poster }),
  barcodeOptions: (productId: number) => call<BarcodeOptions>("barcode_options", { productId }),
  barcodeCheck: (barcode: string, productId: number) => call<BarcodeCheck>("barcode_check", { barcode, productId }),
  removePreview: (productId: number, wholeGroup: boolean) => call<RemovePreview>("remove_preview", { productId, wholeGroup }),
  removeTitle: (productId: number, wholeGroup: boolean) => call<PlanResult>("remove_title", { productId, wholeGroup }),
  titleDuplicates: (productTypeId: number, title: string, releaseDate: string) =>
    call<{ productId: number; label: string }[]>("title_duplicates", { productTypeId, title, releaseDate }),
  tmdbSearch: (query: string) => call<SearchHit[]>("tmdb_search", { query }),
  tmdbMovie: (id: number) => call<Prefill>("tmdb_movie", { id }),
  igdbSearch: (query: string) => call<SearchHit[]>("igdb_search", { query }),
  igdbGame: (id: number, productTypeId: number) => call<Prefill>("igdb_game", { id, productTypeId }),
  maintInventory: (action: string, scope: InvScope, dryRun: boolean) => call<MaintResult>("maint_inventory", { action, scope, dryRun }),
  maintProfile: (action: string, table: string, field: string, dryRun: boolean) => call<MaintResult>("maint_profile", { action, table, field, dryRun }),
  maintCheck: () => call<CheckReport>("maint_check"),
  sessionGet: () => call<SessionView>("session_get"),
  discAdd: (productId: number, barcode: string, position: number, formatId: number) =>
    call<DiscResult>("disc_add", { productId, barcode, position, formatId }),
  discRemove: (position: number) => call<DiscResult>("disc_remove", { position }),
  sessionFinish: () => call<FinishReport>("session_finish"),
  sessionDiscard: () => call<SessionView>("session_discard"),
  sessionConflicts: () => call<Conflict[]>("session_conflicts"),
  sessionAcceptConflict: (barcode: string) => call<SessionView>("session_accept_conflict", { barcode }),
  backupsStatus: () => call<BackupStatus>("backups_status"),
  backupsSaveSettings: (backups: BackupSettings) => call<BackupStatus>("backups_save_settings", { backups }),
  backupNow: () => call<Snapshot>("backup_now"),
  backupRestore: (id: string) => call<void>("backup_restore", { id }),
  backupDelete: (id: string) => call<BackupStatus>("backup_delete", { id }),
  backupVerify: () => call<VerifyReport>("backup_verify"),
  backupOpenFolder: () => call<void>("backup_open_folder"),
};

/** Exports the label sheet as a PDF: into the export folder and opened (desktop), or downloaded
 * by the browser. Returns the message to show. */
export async function exportSheet(): Promise<string> {
  if ((await capabilities()).exportFolder) return `Exported ${await api.sheetExport(true)}`;
  await downloadSheetPdf();
  return "Label PDF downloaded.";
}

export const fmtBytes = (n: number) =>
  n === 0 ? "0 KB" :
  n >= 1e9 ? `${(n / 1e9).toFixed(2)} GB` : n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`;

export const rgbCss = (rgb: [number, number, number]) => `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
