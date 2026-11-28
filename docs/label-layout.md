# Label layout parameters (from `SLS12_TitleBarcodes.V6_2.py`)

Implemented in `crates/labels` (`Layout`, defaults = script) and editable on the **Labels** tab (Adjust layout...). Defaults reproduce the V6.2 script; verified by `tools/label-parity` (rasterized diff + DataMatrix decode). A whole-sheet nudge (X/Y mm) was added for printer alignment.

## Units quirk (must be preserved)
fpdf's default unit is **mm**. The script converts sheet geometry with `inches_to_points(in) = in * 24`, so 1 sheet-inch is placed at 24 mm instead of 25.4 mm (a 0.945 scale). All other offsets below are raw **mm**. This was tuned against the printer, so the default stays `24.0` and it is exposed as `sheet_scale_mm_per_in`.

## Sheet
| Setting | Default | Unit |
|---|---|---|
| page | Letter 8.5 x 11 | in |
| columns x rows | 4 x 5 (20 positions, numbered row-major from 1) | |
| sheet_scale_mm_per_in | 24.0 | mm/in |
| margin_left | 0.68 | in |
| margin_top | 0.68 | in |
| label_width | 1.57 | in |
| label_height | 1.57 | in |
| spacing_h | 0.35 | in |
| spacing_v | 0.35 | in |

`base_x = scale * (margin_left + col * (label_width + spacing_h))`, `base_y` likewise with rows.

## Label origin
| Setting | Default | Unit |
|---|---|---|
| center_offset_x | 15 | mm (center_x = base_x + 15) |
| center_offset_y | 10 | mm (center_y = base_y + 10) |

## DataMatrix
Symbol: ECC200 rectangular **8x18**, payload = barcode number as ASCII digits. Rotated copy = rotated -90 deg (clockwise).

| Element | x | y | w x h (mm) |
|---|---|---|---|
| top (normal) | cx | cy + 4 | 14 x 6 |
| bottom (normal) | cx | cy + 32 | 14 x 6 |
| left (rotated) | cx - 10 | cy + 14 | 6 x 14 |
| right (rotated) | cx + 18 | cy + 14 | 6 x 14 |

## Security squares (6 x 6 mm filled)
| Element | x | y | fill |
|---|---|---|---|
| top-right | cx + 15 | cy + 7 | format color |
| top-left | cx - 6 | cy + 7 | black |
| bottom-left | cx - 6 | cy + 29 | format color |
| bottom-right | cx + 15 | cy + 29 | black |

Format colors (RGB): 1 DVD (255,255,255) - 2 Blu-ray (110,175,225) - 3 4K UHD (255,165,0) - 4 Nintendo (255,255,0) - 5 Xbox (0,255,0) - 6 PlayStation (0,0,139). Should be editable in settings too.

## Text (Helvetica 5 pt, right-aligned in a 4 x 1 mm cell)
| Element | x | y | content |
|---|---|---|---|
| number line 1 | cx - 4 | cy + 31 | barcode digits [0..5) |
| number line 2 | cx - 4 | cy + 33 | barcode digits [5..) |
| title line 1 | cx + 7 | cy + 20 | title code first half |
| title line 2 | cx + 7 | cy + 22 | title code second half |

Title code = first 6 + last 6 alphanumeric characters of the title, uppercased (`extract_title_code`).

## Sheet accumulation behaviour (legacy)
The script keeps a running sheet as `Barcodes_pos<N>.pdf` in the export folder: next position = highest N + 1 (unless a start position > 1 is given), overlays the new label onto the previous file, deletes the previous file, and refuses positions > 20. The app replaces this with an in-app sheet model (current position, preview, print/export). Exports are named `Barcodes_<YYYYMMDD-HHMMSS>.pdf`; the legacy `Barcodes_pos<N>.pdf` naming is not kept.
