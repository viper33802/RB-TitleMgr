# How the kiosk uses profile.data and inventory.data

Research notes from decompiling `Redbox.Rental.Services.dll` (assembly version 1.88.0.80, the community-modified build), diffed against the unmodified `Redbox.Rental.Services.orig.dll` (same version), plus `Redbox.Rental.Model.dll` and the data layer `Redbox.Rental.Data.dll` (stock 2024-04-25 and community `.mod` 2024-10-21). This is not a re-implementation. It records which data elements the kiosk reads, what each one controls, and what that means for RB-TitleMgr.

**Method.** The DLL was decompiled with ICSharpCode.Decompiler (500 source files), then data access was traced from `DataService`, `InventoryService` and `KioskProductView` out to the controllers. Field names were matched to the database using `KioskProductExtensions.ToDictionary()`. That method exports every title property under its snake_case profile.data name, so the mapping below is confirmed, not guessed.

**Evidence labels used below:**
- **verified**: read directly in this DLL's code.
- **inferred**: the code points to it, but the deciding code is in another assembly.
- **not seen**: the element is not read anywhere in this DLL.

`Redbox.Rental.Model.dll` holds only contracts and data classes: interfaces, DTOs and enums. `Redbox.Rental.Data.dll` contains the code that actually reads profile.data, the kiosk cache and inventory.data (`ProfileData`, `CacheData`, `InventoryData`). The Lua scripts and the `Redbox.KioskEngine.*` assemblies were not examined.

---

## 1. Data sources

`DataService` builds the kiosk's product list from four stores. A fifth, inventory.data, is reached through `InventoryService`.

| Store (interface) | What it holds | Relevance |
|---|---|---|
| `IProfileData`, i.e. **profile.data** | Titles, ProductGroups, ProductTypes, SubPlatforms, Stores, Markets, MultiDiscWorkaroundXREF, plus an images folder | Everything the kiosk shows about a title. |
| `ICacheData`, the local **kiosk cache** (not profile.data) | One `TitleCache` per product: the barcodes in the machine with their status and position, product history, and the last date the title went out of stock | Decides **which titles exist on this kiosk** and whether they are in stock. |
| `IInventoryData`, i.e. **inventory.data** (the ProductLookupCatalog archive, called "RapidStatus" in code) | Barcode → title ID, status, total rental count; header with created-on date, origin machine and record count | Barcode → title fallback, and choosing which copy to vend. |
| `ILocalData`, `IReservationData` | Offline bad-card list, removed-queue items, reservation files | Not part of our files. |

**Load and refresh** (verified):
- On start, the cache, local and reservation data are loaded once.
- profile.data is loaded at start, then every **120 s** the data service asks the loader whether a new version is staged (`HasStaged()` → `Activate()` → load).
- A newly loaded profile is swapped in only when the Start screen calls `RentalRefreshIfNeeded()`, i.e. when the kiosk is idle. The product view is then rebuilt from scratch.
- **How staging works, from `Redbox.Rental.Data.ProfileData`:**

| | Stock DLL | Community `.mod` DLL |
|---|---|---|
| `HasStaged()` | True if a file named **`profile.active`** exists in the data folder. The names really are this way round in the code: the staged file is `profile.active`. | **Always true.** |
| `Activate()` | Deletes `profile.data`, then renames `profile.active` → `profile.data`. | Does nothing. |
| Result | Drop a new file in as `profile.active`; it goes live within about 2 minutes, at the next idle Start screen. | **profile.data is re-read from disk every 120 s.** Overwriting it goes live within about 2 minutes, at the next idle Start screen. No restart is needed. |

- The loader opens profile.data briefly for each load (`NonExclusiveReadWrite`) and closes it again, so the file is not held open between loads.
- With the `.mod` DLL, copy a new profile.data in under a temporary name, then rename it over the old one. A plain copy could be read half-written by a load that starts mid-copy. Restarting the app/service also works.

**Images** (verified): the kiosk shows posters from files on disk, not from the database.
- `GetImage(name)` reads `<data folder>/<images folder>/<name>`; `image_file` is the file name.
- On every profile load, the loader writes each Cache table row (`NAME` → `DATA`) to that folder, **but only if a file with that name doesn't exist yet**. Existing files are never overwritten, and old ones are never deleted.
- **A new poster only needs a Cache row named exactly like `image_file`.**
- **A changed poster must get a new file name.** Under the old name the kiosk keeps showing the old file. Naming posters by the SHA-1 of their contents (the legacy convention) handles this automatically.

---

## 2. How a title ends up on the kiosk screen

All of the following must hold (verified unless marked):

1. **The title is in the kiosk cache.**
   - Products are built from `CacheData.Titles`, and a profile title with no cache entry is never shown.
   - Cache entries are created when barcodes for the title are seen in the machine. The `producttobarcode` / `barcodeposition` updates come from outside this DLL, from the inventory/scan scripts (inferred).
   - Group members with no cache entry are added as empty entries, so the whole rollup shows.
   - **Consequence:** adding a title to profile.data alone does nothing visible. The title appears once a disc with a barcode mapped to it is put into the kiosk.
2. **The title exists in profile.data** under the same product ID. Otherwise the log shows "Profile title {id} not found" and the title is skipped.
3. **It is valid.**
   - A rollup is valid only if **every** member is valid.
   - A multi-disc (MDV) group is invalid if any member has no `disc_number`, if any member is missing, or if no member has `disc_number = 1`.
4. **It is rentable:** not do-not-rent, valid, not DigitalCode (type 17), and available. For sale: `sell_thru` must also be true and the store must allow used sales.
5. **It is in stock:** at least one of its barcodes in the cache has status **Known, Thinned, Redeployment or Rebalancing**.
   - Otherwise it is shown as out of stock only if it went out of stock less than 25 days ago and was not thinned out, or if it has never been in stock but has a server sort position. Otherwise it is hidden.
6. **Games only:** the platform must be enabled in kiosk config (`system/Games/GameEnable*`, see §4).

---

## 3. profile.data → ProductCatalog fields

Field names are the record keys (verified via `ToDictionary`). The "sample" column is the number of the 11,695 sample titles that have the field.

| Field | Used for | Notes / consequence | Sample |
|---|---|---|---|
| `product_id` | Key everywhere: cache, groups, pricing, reservations | Must match inventory.data `TitleId` for the barcodes. | all |
| `product_type_id` | **Format.** `TitleType` is the product type ID cast directly; family (movie / game) comes from it | IDs not in the `TitleType` enum **fall back to 1 (DVD)**. The enum in `Redbox.Rental.Model.dll` defines only **0–12, 17, 18, 19**, so **PS5 (20), Xbox Series X/S (21) and 3D Blu-ray (22) load as DVD movies** (verified; see §7). | all |
| `long_name` | Title name for single titles, details screen, ADA view | A rollup shows the **group name** instead (§4). | all |
| `sort_name` | Alphabetical sort and the last tie-breaker of the default sort | Lower-cased; must not be null (`ToLower()` would throw). | all |
| `sort_date` | **Main browse order and carousel order**: out-of-stock last, then `sort_date` descending, `box_office_gross` descending, `sort_name` descending | Missing → treated as *now*, which floats the title to the top. This is why the legacy carousel rule sets it. | all |
| `box_office_gross` | Second sort key (default and merchandise sorts) | | all |
| `merchandise_date` | **Sorting only** in this build (merchandise and "coming soon" sorts) | Availability no longer looks at it: the modified DLL returns *now − 30 days* (§6). In the stock DLL a title became available on this date, and a missing date meant *now + 10 years*. The sample has dates as far ahead as 2070, so with the stock DLL those titles would never become available. | all |
| `release_date` | "Coming soon MM/dd" label; customer-offer age filter ("older than N days") | | all |
| `national_street_date` | **Release year shown on the details screen** | Missing → no year shown. Set it for new titles. | 7,629 |
| `do_not_rent_date` | **Still enforced:** on or after this date the title is not rentable, not sellable and not "coming soon" | The modified `DoNotRentDate` property returns null, but the `DoNotRent` check reads the raw field (§6). Clearing it (roadmap DB maintenance) re-enables a title. | 0 |
| `genres` | Browse genre filters; carousel membership | See §4 for the genre IDs the UI uses. | all |
| `rating_id` | Rating filter (buttons G 5, PG 6, PG-13 7, R 8, NR 10) and the rating badge | Labels come from the built-in `Ratings` enum (5–8, 10, 13–26), **not** the ProductRating table. **NC-17 (27) is not in the enum**, so it gets no label. | all |
| `image_file` | Poster: browse tiles, details, carousel | **Required for the carousel** (empty → excluded). | all |
| `description` | Details text, text-to-speech | | all |
| `running_time` | Details screen (movies only; hidden if empty) | Shown as stored. The sample mixes "1:35" and "01:41", and both display. | all |
| `starring`, `directors` | Details screen, joined with ", " | Lists. | all |
| `closed_captioned` | CC badge (movies) | | all |
| `coming_soon_days` | Coming-soon window | Ineffective while availability is forced (§6). | all |
| `sell_thru`, `sell_thru_new`, `sellthru_date`, `sellthru_price` | For sale or not; `sell_thru_new = true` **excludes a title from the carousel** | Purchase price comes from the pricing service, not `sellthru_price`. | all / 23 |
| `studio` | Studio browse filter; cart/checkout | Compared lower-cased. | all |
| `sub_platform_id` | Game accessory badge and add-to-cart warning (SubPlatform table) | | 20 |
| `number_of_players_text` | Exported to Lua (game details) | | all |
| `disc_number` | **Required for every member of a multi-disc group**; disc 1 is the primary | | 12 |
| `stars` | not seen | | all |
| `redbox_plus_eligible_date`, `discount_restriction`, digital SD/HD rent prices | Redbox+ browse, discount rules | Not in the sample; absent means not eligible and no restriction. | 0 |

**Parsing rules** (verified in `ProfileData.LoadTitles`; the same rules apply to every table):
- **Dates must be `yyyyMMdd` or `yyyyMMddHHmmss`.** Anything else throws.
- Numbers and booleans must parse as their type.
- **One bad value skips the whole record.** The kiosk logs "Unhandled exception occurred, skipping Key: … Value: …" and the title is simply missing.
- Unknown keys are ignored.
- The loader also understands `digital_hd_rent_price`, `digital_sd_rent_price`, `redbox_plus_eligible_date` and `discount_restriction`. All four are optional.
- `genres` entries count only when their value is `true`.

**Hard-coded product:** `1139` "Replacement Case" (empty case). It is always sellable, never in the carousel or "coming soon", and is sorted separately. Don't reuse that ID.

---

## 4. Groups, genres and other profile tables

**ProductGroup** (verified): `product_group_type_id` picks the behaviour; `product_id_list` gives the members.

| Type | Meaning | Rules |
|---|---|---|
| **1** | **Title rollup**: one browse tile for all formats of a title (9,515 in sample) | **Tile name = `product_group_name`.** The primary member supplies poster, description, rating, sort fields and type: the **DVD** member (type 1) for movies, the **Xbox 360** member (type 3) for games, otherwise the **first ID in `product_id_list`**. A movie in no type-1 group still shows, but is logged as "Title has no rollup". |
| **3** | Multi-disc (MDV) set | Every member needs `disc_number`; disc 1 is primary. Unequal barcode counts across discs are reported as "unmatched multi-disc barcodes". |
| 2 | Categories | Defined in the Model enum; not used by this DLL and none in the sample. |
| **6** | Multi-disc workaround | Paired with **MultiDiscWorkaroundXREF** (`product_id → product_group_id`): renting one member requires the others. |

**Consequences for adding a format to an existing group:**
- The group name is what customers see, so it should be the plain title.
- For a group with no DVD, the order of `product_id_list` decides which member's poster and metadata are shown.

**Genres:** the IDs are hard-coded in the UI, and the Genres table names are not read here. The `Genres` enum in the Model DLL covers 1000–1104. **1105 "New Releases"** exists only in the database.
- Carousel, in fill order: **1020 Hit Movies → 1093 Top 20 Movies → 1000 Action & Adventure**, up to the configured maximum.
  - Each group is ordered by the default sort.
  - Only rentable, in-stock titles with a poster and `sell_thru_new = false` are included.
  - This confirms the legacy carousel feature and adds the 1000 fallback.
- Movie genre buttons: 1000, 1004, 1005, 1006, 1009. The genre pop-up adds 1010, 1012, 1013, 1016, 1018, 1019.
- Game genre buttons: 1026, 1028, 1030, 1034, 1094.
- Quick-sort tabs: 1093, 1000, 1005, 1009, 1004, 1006.
- A genre outside these lists only affects carousel membership (1020, 1093, 1000) or nothing at all.

**ProductType** (verified): the product type ID *is* the kiosk's `TitleType`. Games are shown only when kiosk config enables the platform:

| Type | Platform | Config flag |
|---|---|---|
| 3 | Xbox 360 | `GameEnableXbox360` |
| 12 | Xbox One | `GameEnableXboxOne` |
| 5 | PS3 | `GameEnablePS3` |
| 11 | PS4 | `GameEnablePS4` |
| **20** | **PS5** | **`GameEnablePS4`** (community change; ineffective with this Model DLL, because type 20 loads as DVD) |
| 7 | Wii | `GameEnableWii` |
| 10 | Wii U | `GameEnableWiiU` |
| 18 | Switch | `GameEnableNintendoSwitch` |

PS2 (4), PSP (6), DS (8), PC (9) and **Xbox Series X/S (21)** are never shown as games.

**Store / Market** (verified): the kiosk looks up its own `store_id` (the kiosk ID from the registry) and uses:
- `sell_thru`, `purchase_price`, `state`;
- `rental_tax_rate`, `purchase_tax_rate`, `digital_purchase_tax_rate`;
- `service_fee`, `service_fee_tax_rate`, `zip`;
- `market_id` → Market.

If its row is missing, the kiosk falls back to hard-coded values (IL, 8% tax, $5 purchase) and logs "Store is not set". RB-TitleMgr should never touch these tables.

**SubPlatform**: badge and warning lookup by `sub_platform_id`.

**Tables the loader reads** (`Redbox.Rental.Data.ProfileData`): Market, ProductCatalog, ProductFamily, ProductGroup, ProductType, Store, SubPlatform, Version and Cache (images).
- Store: only the kiosk's own row (`Key` = kiosk ID) is loaded, or every row if no kiosk ID is set.

**Tables the loader never reads:** **TitleRollupXREF, MultiDiscXREF, MultiDiscWorkaroundXREF**, ProductRating, Genres, Banner, Vendor, Review.
- The three XREF tables are **rebuilt in memory from ProductGroup**: types 1, 3 and 6 respectively. The database tables are ignored.
- **TitleRollupXREF rows therefore have no effect on the kiosk.** Only ProductGroup membership matters.
- `Version` becomes `ProfileDataVersion` (origin machine and generated-on) and is reported by the data service.
- Rollups here come only from ProductGroup type 1. Keep writing TitleRollupXREF rows as decided in `docs/workflow.md`; it costs nothing and keeps the file consistent with Redbox's own exports.

---

## 5. inventory.data

**Read through `InventoryService` (verified):**

| Element | Used for |
|---|---|
| `TitleId` (by barcode) | Fallback when a reserved barcode isn't in the product view: barcode → title → product. |
| `TotalRentalCount` (by barcode) | **Which physical copy to vend** (see below) and multi-disc matching (discs sorted by rental count). |
| Header: created-on, origin machine, record count | Reported by the inventory service (health / diagnostics). |
| Inventory action file (rebalances in, fill quantity, completed date) | Nightly thin job. A separate file, not inventory.data. |

**Where a lookup is answered** (verified, `Redbox.Rental.Data.InventoryData`):
1. `RapidStatus.active` (staged as `RapidStatus.data`; same ProductLookupCatalog format) is an overlay in the data folder that Redbox pushed. Merchandising orders are merged into it, and it **wins over inventory.data** for any barcode it contains.
2. Otherwise inventory.data. It is **opened per lookup** (`Archive.Open` … `Dispose`) and is not held open, so replacing it between lookups is safe if done by rename.
3. When `UseMerchOrdersForThinning` is on, codes 3 Thinned, 7 Rebalancing and 8 Redeployment are reported as 0 Known.

With Redbox's servers gone, a `RapidStatus.active` left on a kiosk is stale. Anything in it overrides inventory.data, which could hide or contradict edits made by RB-TitleMgr. Check whether the kiosk's data folder still has one.

**Status:**
- The inventory.data status is not read in this DLL.
- The status that decides stock and vendability is the one in the kiosk cache's barcode list. It is very likely seeded from inventory.data when a disc is scanned (inferred; that path is outside this DLL).
- Vendable statuses: **Known, Thinned, Redeployment, Rebalancing**. Every other status (WrongTitle, Damaged, PR1, PR2, Fraud) makes a copy invisible to stock and vending.

**Barcode selection for a rental or purchase** (`GetBarcodesForProducts`, verified):
1. Group the title's cached barcodes by status, skipping barcodes already in the cart or excluded.
2. Try the statuses in the order Known → Thinned → Redeployment → Rebalancing, and take the first status that has any copies.
3. Within that status, pick the **lowest** `TotalRentalCount` for a rental, or the **highest** for a purchase.
4. If nothing is found, report either "last barcode not reservable" or "no vendable barcodes".

---

## 6. Community changes (verified by diff against `Redbox.Rental.Services.orig.dll`)

Nine source files differ. The changes that affect the data:

| Change | Stock behaviour | Modified behaviour |
|---|---|---|
| **Games re-enabled** (`TitleProduct.IsRentable` / `IsSellable`, `TitleRollupUtilities`) | Games (family 2) are never rentable or sellable, and their format buttons are hidden. Redbox had retired games. | Games follow the same rules as movies. |
| **Availability** (`TitleProduct.MerchandiseDate`) | `merchandise_date`, or *now + 10 years* if missing. | Always *now − 30 days*, so every title counts as released. |
| **`DoNotRentDate` property** | Returns `do_not_rent_date`. | Returns null. This only affects the Lua export: the `DoNotRent` check still reads the database field, so the field is still enforced. |
| **Sellable** | Also required a purchase price > 0, and excluded games. | Price-engine rules only (sell-thru flag, store settings, available, not do-not-rent). |
| **PS5** (`Configuration`, `KioskProductView`, format parsing) | No PS5 handling. | PS5 (20) added, sharing the PS4 enable/content flags, and the string "PS5" maps to type 20. Ineffective with the stock Model DLL, because its `TitleType` enum has no 20 (§3). |

Changes not related to the data files:
- authentication succeeds in stand-alone mode;
- the checkout card-read step is skipped (credited to codeHusky in the code);
- browse menu default sort and filter changes.

## 7. Implications for RB-TitleMgr

1. **New movies:**
   - Set `sort_date`, `national_street_date` (release year), `image_file` plus a Cache row, `sort_name`, and `genres`.
   - Leave `do_not_rent_date` empty, keep `sell_thru_new = false` (otherwise the title is kept out of the carousel), and set a real `rating_id` (5/6/7/8/10 for movies).
2. **Rollups:**
   - The group name is what customers see.
   - Put the DVD first, or make sure the first ID in `product_id_list` is the member whose poster and metadata should be shown.
   - Every member must be valid, or the whole tile disappears.
3. **Multi-disc sets:** every member needs `disc_number`, with exactly one disc 1.
4. **Format types 20 (PS5), 21 (Xbox Series X/S) and 22 (3D Blu-ray) load as DVD movies** with this Model DLL. That is verified: the enum stops at 19, and unknown types fall back to DVD.
   - The app should warn before creating titles of these types, unless the kiosk runs a modified Model DLL.
   - The sample has one PS5 title. Checking how it shows on your kiosk would confirm this.
5. **Games:** only types 3, 5, 7, 10, 11, 12 and 18 can appear, each subject to kiosk config, and only because the community build re-enabled games.
6. **Barcode reuse** (`docs/workflow.md` "suitable barcode"):
   - The kiosk treats Known, Thinned, Redeployment and Rebalancing as vendable.
   - Low rental count matters: it is what the kiosk itself uses to pick the copy to vend.
   - Damaged, Fraud, WrongTitle, PR1 and PR2 should never be reused for a new label.
   - NC-17 (27) has no rating label on the kiosk; prefer R or NR when mapping TMDB ratings.
7. **New barcodes** must map in inventory.data to the right `product_id`; that mapping is the only link the kiosk has from a scanned disc to a title. The title appears once the disc is scanned in and the cache picks it up.
8. **DB maintenance (roadmap):**
   - *Clear `do_not_rent_date`*: confirmed useful, since the field is still enforced.
   - *Clear rental counts*: affects which copy gets vended first, nothing else.
   - *Clear statuses to Known*: makes copies vendable again, if the kiosk takes status from inventory.data on re-scan (inferred).
9. **Hot reload:** with the community Data DLL, profile.data is re-read every 120 s and swapped in at the next idle Start screen. Copy-back can be "copy as a temp name, rename over profile.data" with no restart. With the stock DLL, copy it in as `profile.active` instead.
10. **Never edit** Store, Market, Banner or Vendor: they hold tax, pricing and identity data for the kiosk.
11. **TitleRollupXREF is ignored by the kiosk** (rebuilt from ProductGroup type 1). Writing it for movies stays harmless, but the roadmap "backfill TitleRollupXREF" maintenance item has no effect on the kiosk and can be dropped.
12. **Validate before writing:** dates in `yyyyMMdd` / `yyyyMMddHHmmss`, numeric fields numeric. One bad value makes the kiosk silently skip the whole title.
13. **Poster changes need a new file name** (the kiosk never overwrites an extracted image).

## 8. Open questions

Answered:
- `TitleType` members (Model DLL).
- Community changes (§6).
- How profile.data, Cache images and staging are loaded, and that the XREF tables are ignored (Data DLL).

Remaining. It is outside the data files and **not needed for this project**:

| Question | Where | Impact |
|---|---|---|
| Who writes a barcode's status into the kiosk cache (the `BarcodePosition` entries of the KioskEngine `cache` data store) when a disc is scanned, and from what? | Lua inventory scripts / KioskEngine data store | Only whether "reset statuses to Known" in inventory.data changes what the kiosk shows for copies already in the machine. Answering it requires the scan-flow Lua scripts, which is the rabbit hole to avoid. A test on the kiosk answers it faster: reset one barcode's status, re-scan the disc, and see whether the title shows in stock. |
