# Backups and crash safety

Replaces the legacy Working / Backup / Replace buttons. The legacy buttons had five problems:

- a single `.backup` slot that was overwritten with `-Force`;
- backups were manual;
- each statement committed on its own, so half-added titles were possible;
- Replace copied over the live files non-atomically, without checking them and without keeping the pair together;
- there was no verification, no restore and no record of what changed.

## Decisions
- Backups live in the app data folder: `<app data>/backups`. Settings has an **Open folder** link.
  - macOS: `~/Library/Application Support/com.viper33802.rbtitlemgr/backups`
  - Windows: `%APPDATA%\com.viper33802.rbtitlemgr\backups`
  - Linux: `~/.local/share/com.viper33802.rbtitlemgr/backups`
- Backups can be turned off (Settings > Backups). Crash safety (below) stays on either way.
- Retention: keep **50** backups **and/or** stay under **2 GB**, whichever limit is hit first. The oldest backups are removed first. The baseline is never removed automatically.
- One independent compressed full copy is kept, of the **oldest** backup (the baseline): the untouched starting point, and a fallback if the block store is ever damaged.
- Edits go straight to the selected copies of the kiosk files. There is no separate "ready for kiosk" folder; Finish will remind you to copy both files back together.

## Snapshots (`crates/snapstore`)
- Both files are cut into content-defined chunks (FastCDC, 4 / 16 / 64 KB min / avg / max).
- Each chunk is stored once, zstd level 3, named by its SHA-256.
- A snapshot is a list of chunk hashes, so:
  - every snapshot restores on its own (no diff chain);
  - deleting one never breaks another.
- Content-defined boundaries keep inventory.data inserts cheap. An 18-byte insert shifts the rest of the file, but only the chunk around the insert changes.
- Store layout:
  - pack files plus binary indexes;
  - per-snapshot chunk lists and JSON metadata, where the JSON is the commit point.
- Writes go to `*.tmp`, are synced, then renamed. Leftovers are cleaned up on open.
- New blocks are read back and hash-checked before a pack is committed.
- Restore:
  - every block and the whole-file SHA-256 are checked;
  - each file is rebuilt into `<file>.tmp`, then all files are renamed into place;
  - the baseline's full copy is used if blocks are damaged.
- Pruning removes snapshots, then garbage-collects: packs with no live blocks are deleted, and packs that are at least 30% dead are repacked.

Measured on the sample pair (796 MB), on the 2-core build VM:

| | Size | Time |
|---|---|---|
| First (baseline) snapshot | +264 MB | 8 s |
| Baseline full copy | +263 MB | 5–8 s, in the background |
| Session snapshot (20 titles' worth of pages, 20 barcode inserts) | +0.8 MB | 2 s |
| Restore both files | | 4.5 s |
| Verify everything | | 3.7 s |

Simulated between-session kiosk activity (3,000 rental/status edits, 200 changed pages) adds about 9 MB per snapshot. The real figure needs two exports of the same kiosk taken on different days.

## When snapshots are taken
| Type | When |
|---|---|
| Before changes | Automatically, before the first change of each app session (`ensure_session_backup`, called by every write command). |
| After finish | At Finish (Add discs workflow): the exact pair copied back to the kiosk. |
| Manual | Back up now. |
| Before restore | Automatically, before a restore, so the restore can be undone. |

Retention and the baseline full copy run in a background thread after each snapshot.

## Crash safety (always on)
- **profile.data**: `vistadb3::apply_journaled`.
  - Before a write step's pages are written, their current contents and the old file length go to `profile.data.rbtm-journal`, which is synced. The pages are then written and synced, and the journal is deleted.
  - On the next open, `vistadb3::recover` puts the old pages back. The status bar reports "an interrupted change was rolled back".
  - A journal with a bad checksum was never completed, which means the file was not touched; it is discarded.
- **inventory.data** (`crates/titlemgr-core/src/session.rs`, `plc_archive::rewrite`):
  - New and reused barcodes are kept in `session.json` in the app data folder, and the app treats them as already present (next free barcode, barcode checks, barcode options).
  - Finish writes a new file next to inventory.data (`inventory.data.rbtm-new`) in one pass of raw copies (about 1.6 s for the 25.8M-record sample). It then checks the record count, the sort order and that every edit reads back, and renames it over the old file. If any check fails, the old file is untouched.
  - Finish refuses if inventory.data changed outside the app since the first edit was queued.
  - After a crash or quit, the session file is still there. The next launch shows it as unfinished: Finish writes it, Discard drops the pending barcode changes.
  - Finished and discarded sessions are kept in `sessions/<id>.json` as a change log.
- **profile.data guards** (`crates/titlemgr-core/src/profile_write.rs`): every write step checks that the file is writable and unchanged since the app opened it, takes the session's "before" snapshot, writes one journaled transaction, then reads every written row back through its index.

## UI (Settings > Backups)
- The backups checkbox and the keep / GB fields. The fields are hidden when backups are off.
- The backup count and size, **Open folder**, **Back up now**, **Verify** and **Show backups**.
- The list shows date, type (with a baseline tag) and the size each backup added, with Restore and Delete.
- Restore and Delete ask for confirmation.
