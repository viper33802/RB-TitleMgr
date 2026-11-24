# Primary workflow: label a stack of discs

The app is optimized for this loop. It runs on a **second device** (the kiosk may have no printer or
internet), against **copies** of the kiosk's `profile.data` and `inventory.data`. Copying the files
back and restarting the kiosk app/service is outside the app.

```
copy kiosk DB files to the RB-TitleMgr device, grab a stack of discs
repeat for each disc:
  1. search the title in profile.data
     found     -> select it
     not found -> add it from a TMDB (movie) or IGDB (game) match, using the rules below
     found, but not in this disc's format (e.g. Blu-ray of a DVD-only group) -> add the format to the group
  2. barcode for the title (inventory.data)
     a suitable existing barcode exists -> use it
     none (always for new titles) or user chooses "new" -> add a new barcode record
  3. choose a position on the SLS12 sheet
print the sheet, label the discs
copy the DB files back to the kiosk (outside the app)
```

## Consequences for the app
- **No live-file contention**: the app edits copies, so "working copy" vs live-edit is moot. Edits are written to the selected files directly, with an automatic backup of each file taken once per session before its first write, plus a session log of what was added.
- **Writes needed**: profile.data (ProductCatalog insert/update, ProductGroup insert/update, Cache image insert) -> requires the VistaDB writer. inventory.data (barcode insert) -> `plc-archive` already supports sorted insert.
- **Internet** is needed only on the TMDB/IGDB branch; the rest works offline.
- One screen drives the loop (planned **Add discs** view): search -> resolve title -> barcode -> position -> next disc, with the sheet always visible. The existing Titles/Labels/Inventory tabs remain for browsing; DB browsers move to Tools later.

## Rules for new profile.data entries (from the legacy app)

### IDs
| What | Rule |
|---|---|
| New movie group | ProductGroup key = first free **2XXXXX** (200000-299999) whose last 5 digits are unused by any ProductCatalog key in 3XXXXX, 4XXXXX and 9XXXXX |
| Movie catalog IDs in that group | DVD **3XXXXX**, Blu-ray **4XXXXX**, 4K UHD **9XXXXX** (same last 5 digits as the group) |
| Add a format to an existing 6-digit group | prefix (3/4/9) + group's last 5 digits |
| Add a format to a legacy group (3-5 digit key) | first key 1000-29999 unused in ProductGroup and ProductCatalog |
| New game | first free ProductCatalog key in **5XXXXX** (500000-599999); no ProductGroup |

### Movie (TMDB `movie/{id}`, `/credits`, `/release_dates`)
| Field | Value |
|---|---|
| long_name | TMDB title; non-DVD formats get ` (Blu-ray)` / ` (4K UHD)` appended |
| sort_name | title with a leading "The " / "A " / "An " removed; same format suffix |
| stars | 1 |
| running_time | `H:MM` from runtime minutes |
| starring | first 3 unique cast names (known_for_department = Acting) |
| directors | first 3 unique crew names (known_for_department = Directing) |
| rating_id | ProductRating whose `name` = latest US certification |
| description | overview + `\r\n\r\nRated: <cert>` |
| release_date, sort_date, national_street_date, merchandise_date, sellthru_date | TMDB release_date as `yyyyMMdd000000` |
| genres | TMDB genre names that are valid for ProductFamily 1 -> Genres ids, `[id] = true` |
| studio | first production company |
| box_office_gross | revenue / 1,000,000 |
| sell_thru true, sell_thru_new false, coming_soon_days 0, closed_captioned false, sellthru_price 0, number_of_players_text "" | constants |
| image_file | TMDB poster file name; poster (w500) resized to **262x370 JPEG** and inserted into Cache (`Name`, `Data`, `Type` 0, `Size`) |
| ProductGroup | `{ product_group_id , product_group_name = title , product_group_type_id = 1 , product_id_list = { ids } }` |

### Game (IGDB `games`, genres, covers, release_dates, age_ratings)
| Field | Value |
|---|---|
| long_name, sort_name | IGDB name + " " + platform name (no article stripping) |
| product_type_id | game ProductType (family 2) whose name = selected platform |
| rating_id | ProductRating by mapped ESRB name (EC, E, E10+ -> "E 10+", T, M -> "M (17+)", RP) |
| genres | IGDB genres mapped (Hack and slash, Arcade, Shooter, Adventure -> Action-Games; Fighting; Music, Quiz/Trivia -> Music & Party; Sport, Racing -> Sports; Point-and-click, Puzzle, Card & Board, Pinball, Platform -> Family), kept if valid for ProductFamily 2 |
| starring `{ "N/A" }`, directors `{ "NA" }`, running_time "", studio "", box_office_gross 0, stars 1 | constants |
| dates | IGDB release date, same `yyyyMMddHHmmss` fields as movies |
| image | IGDB cover, 262x370 JPEG into Cache |

### Other
- "Carousel" (featured) = genre **1020** (also checks 1093); adding sets `sort_date` to today.
- Legacy bugs to fix, not copy: format-suffix check used an undefined variable (DVD adds got a suffix); game `starring`/`directors` constants were passed as pre-formatted strings and re-quoted; type->format label map missed several types.
- TitleRollupXREF (product_id -> product_group_id) is **not** written by the legacy app - see open questions.

## Barcodes (inventory.data)
- Existing barcodes for the title are offered first (status and rental count shown).
- New barcode: next free from the configured start (legacy 200000000), skipping barcodes already on the sheet; record = (barcode, TitleId, Known, 0 rentals).

## Open questions
1. What makes an existing barcode **suitable**? Candidates: status Known only (exclude WrongTitle / Damaged / Thinned / PR1 / PR2 / Fraud / Rebalancing / Redeployment), not already on the current sheet, not used earlier in this session.
2. Should new titles also get a **TitleRollupXREF** row (product_id -> product_group_id)? The kiosk data has 11,748 of them; the legacy app never added any.
3. New movie: offer only the disc's format (one catalog entry) as legacy did, or create DVD/Blu-ray/4K together?
