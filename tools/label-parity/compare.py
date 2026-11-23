"""Rasterize reference vs Rust PDFs at 300 dpi and check: every dark pixel within 1 px of the other
render, coloured pixels identical, and all DataMatrix codes decode (600 dpi).
Usage: python3 compare.py <outdir>   (after make_reference.py and the cargo example renders)"""
import json, os, subprocess, sys
import numpy as np
from PIL import Image, ImageFilter
from pylibdmtx.pylibdmtx import decode
out = sys.argv[1]; fail = False
def raster(pdf, stem, dpi):
    subprocess.run(["pdftoppm", "-r", str(dpi), "-png", "-singlefile", pdf, stem], check=True); return stem + ".png"
for n, ref in (("sheet", "sheet/Barcodes_pos20.pdf"), ("single", "single/Barcodes_pos7.pdf")):
    A = Image.open(raster(os.path.join(out, ref), os.path.join(out, f"ref_{n}"), 300)).convert("RGB")
    B = Image.open(raster(os.path.join(out, f"rust_{n}.pdf"), os.path.join(out, f"rust_{n}"), 300)).convert("RGB")
    a, b = np.array(A.convert("L")) < 128, np.array(B.convert("L")) < 128
    dil = lambda m: np.array(Image.fromarray(m.astype(np.uint8) * 255).filter(ImageFilter.MaxFilter(3))) > 0
    miss = int((a & ~dil(b)).sum() + (b & ~dil(a)).sum())
    ra, rb = np.array(A).astype(int), np.array(B).astype(int)
    col = np.abs(ra - ra.mean(axis=2, keepdims=True)).sum(axis=2) > 30
    cdiff = int(((np.abs(ra - rb).sum(axis=2) > 30) & col).sum())
    print(f"{n}: dark pixels outside 1px tolerance={miss}, coloured pixels differing={cdiff}")
    fail |= miss > 0 or cdiff > 0
img = Image.open(raster(os.path.join(out, "rust_sheet.pdf"), os.path.join(out, "rust600"), 600)).convert("L"); k = 600 / 25.4; ok = 0
for j in json.load(open(os.path.join(out, "sheet_jobs.json"))):
    row, col = divmod(j["position"] - 1, 4); cx = 24 * (0.68 + col * 1.92) + 15; cy = 24 * (0.68 + row * 1.92) + 10
    got = set()
    for dx, dy, w, h in [(0, 4, 14, 6), (0, 32, 14, 6), (-10, 14, 6, 14), (18, 14, 6, 14)]:
        r = decode(img.crop((int((cx + dx - 2) * k), int((cy + dy - 2) * k), int((cx + dx + w + 2) * k), int((cy + dy + h + 2) * k))), max_count=1, timeout=2000)
        got.add(r[0].data.decode() if r else None)
    ok += got == {j["barcode"]}
print(f"decode: {ok}/20 labels with all 4 codes correct"); fail |= ok != 20
sys.exit(1 if fail else 0)
