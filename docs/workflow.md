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
- **No live-file contention**: the app edits copies, so "working copy" vs live-edit is moot. Edits are written to the selected files directly. A backup snapshot of both files is taken automatically before the first write of each session (and at Finish), each write step is crash-safe, and the session keeps a log of what was added. Details: `docs/backups.md`.
- **Writes needed**: profile.data (ProductCatalog insert/update, ProductGroup insert/update, TitleRollupXREF insert, Cache image insert) -> requires the VistaDB writer. inventory.data (barcode insert) -> `plc-archive` already supports sorted insert.
- **Internet** is needed only on the TMDB/IGDB branch; the rest works offline.
- One screen drives the loop (the **Add discs** tab, `src/views/AddDiscs.tsx`), with the sheet and session always visible on the right:
  1. **Find**: a large search box over a full-height list of titles (one row per title group, with its formats as chips). Arrow keys + Enter or click. Below the list: *Not listed? Look up "query" on TMDB / IGDB*.
  2. **Look up** (only when not listed): the list is replaced by the new-title form, which runs the lookup with the search text right away and shows the matches large; picking one fills the form (or *fill it in by hand*). *Create title and continue* goes to step 3 with the new title. *Back to search* returns.
  3. **Disc**: poster and title; *This disc is* format buttons (DVD / Blu-ray / 4K UHD for movies, the title's platforms for games). Missing formats are dashed with a `+`; clicking one confirms and adds that format to the group. The last used format is preselected for the next disc. The best barcode is filled in and selected; *Add to sheet #N* (or Enter) adds it and returns to an empty search box.
  Finish writes inventory.data.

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
| rating_id | ProductRating whose `name` = latest US certification (none -> NR) |
| description | overview + `\r\n\r\nRated: <cert>` |
| release_date, sort_date, national_street_date, merchandise_date, sellthru_date | TMDB release_date as `yyyyMMdd000000` |
| genres | TMDB genre names that are valid for ProductFamily 1 -> Genres ids, `[id] = true`. The rewrite also maps names the legacy app dropped: Science Fiction / Fantasy -> Sci-Fi & Fantasy, Thriller / Mystery -> Suspense, Music -> Musical; Action / Adventure also add Action & Adventure (the kiosk's Action button and carousel fallback). |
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
| rating_id | ProductRating by mapped ESRB name (EC, E, E10+ -> "E 10+", T, M -> "M (17+)", RP, AO). Redbox's profile.data has no AO row, so the app offers AO (id 20, the kiosk's own id for it) anyway and adds the row when the first AO title is saved |
| genres | IGDB genres mapped (Hack and slash, Arcade, Shooter, Adventure -> Action-Games; Fighting; Music, Quiz/Trivia -> Music & Party; Sport, Racing -> Sports; Point-and-click, Puzzle, Card & Board, Pinball, Platform -> Family), kept if valid for ProductFamily 2 |
| starring `{ "N/A" }`, directors `{ "NA" }`, running_time "", studio "", box_office_gross 0, stars 1 | constants |
| dates | IGDB release date, same `yyyyMMddHHmmss` fields as movies |
| image | IGDB cover (`t_cover_big`), 262x370 JPEG into Cache |
| platforms | legacy IGDB ids, plus PS5 (167) and Xbox Series X\|S (169); the form warns that the kiosk shows those as DVD |
| rating | ESRB via `age_ratings.organization = 1` + `rating_category.rating` (current IGDB API), falling back to the older `category = 1` + `rating` fields |

### TitleRollupXREF (decided: write it)
*Kiosk finding (`docs/kiosk-data-usage.md`): the kiosk's loader never reads this table and rebuilds the mapping from ProductGroup type 1, so these rows are for consistency with Redbox's exports only. ProductGroup membership is what matters.*
New catalog entries also get a TitleRollupXREF row: Key = product_id, Value `{ product_id = <id> , product_group_id = <group> }` (same form as the existing 11,748 rows). Movies use their ProductGroup; adding a format to a group adds a row for the new id. **Games get no row**: in the sample none of the 1,196 game titles (family 2) has one, while 10,383 of 10,499 movie titles do. The 116 movie titles without a row (e.g. 312130, 312557-312559) look like legacy-app additions; no backfill (the kiosk never reads this table).

### Formats (decided)
A new movie gets only the catalog entry for the disc's format (plus its ProductGroup). Other formats are added later via "add format to group" when such a disc shows up.

### Carousel / featured titles (legacy feature, keep)
The kiosk's featured carousel is driven by genres: **1020 "Hit Movies"** and **1093 "Top 20 Movies"** (sample: 57 and 24 titles).
- *In carousel* = any title of the group has genre 1020 or 1093.
- *Add to carousel* (whole ProductGroup): for every product id in the group set `genres[1020] = true` and `sort_date` = now (`yyyyMMddHHmmss`; the legacy app used `yyyyMMdd000000`, the time keeps same-day moves in order).
- *Remove from carousel*: for every product id in the group remove genres 1020 and 1093 and restore `sort_date` = `release_date`.
- *Move to front* (rewrite): `sort_date` = now on every product id of the group.
- *▲ / ▼* (one place within its list, Hit Movies or Top 20; never across): the two titles swap places by giving the upper one the lower one's `sort_date` plus one second. Titles above that would then tie or fall out of order get the same treatment, one at a time, until the order holds; titles below are not touched. Every product id of each changed group gets the new date.
- **Titles > Carousel** shows what the kiosk home screen cycles through while idle (`KioskProductView.GetCarouselProducts`, see `docs/kiosk-data-usage.md`): flagged movies in kiosk order (Hit Movies first, then Top 20; each by sort date desc, box office desc, name desc), numbered; the first 11 that are in stock are shown, the rest are standby. Titles the kiosk skips (no poster, marked new for sale, passed do-not-rent date) are greyed with the reason; a carousel genre set on a non-primary format only is flagged. Below: the New Releases (1000) titles the kiosk tops up from. If fewer than 9 qualify, the kiosk hides the carousel. Stock is only known on the kiosk, so the list shows what *can* show.

### Other
- Legacy bugs to fix, not copy: format-suffix check used an undefined variable (DVD adds got a suffix); game `starring`/`directors` constants were passed as pre-formatted strings and re-quoted; type->format label map missed several types.
- TitleRollupXREF (product_id -> product_group_id) was **not** written by the legacy app - the rewrite writes it (see above).

## Barcodes (inventory.data)
- **Suitable existing barcode (decided):** status **Known** only (never WrongTitle, Damaged, Thinned, PR1, PR2, Fraud, Rebalancing, Redeployment), **lowest rental count first**, and not already on the current sheet or used earlier in the session. Suitable ones are offered first, best pick preselected; unsuitable ones are shown greyed with their status for reference.
- **Reusing a barcode (decided):** the record gets the new title, status **Known** and rental count **0**, written at Finish together with the new barcodes. That clears a Damaged / WrongTitle / Fraud / PR1 / PR2 flag, which described the old disc. Those flags are cleared only this way, never globally.
- New barcode: next free from the configured start (legacy 200000000), skipping barcodes already on the sheet; record = (barcode, TitleId, Known, 0 rentals).

## Open questions
None at the moment.
