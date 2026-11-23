"""Build reference label PDFs with the legacy V6.2 script (needs pylibdmtx + libdmtx, Pillow, fpdf2, PyPDF2).
Usage: python3 make_reference.py <outdir>   -> <outdir>/sheet/Barcodes_pos20.pdf, single/Barcodes_pos7.pdf, *_jobs.json"""
import json, os, shutil, subprocess, sys
out = sys.argv[1]; here = os.path.dirname(os.path.abspath(__file__))
legacy = os.path.join(here, "..", "..", "input", "SLS12_TitleBarcodes.V6_2.py")
titles = ["Doctor Strange", "Kill Zone 2", "The Phoenix Incident", "Call of Duty: Modern Warfare 2 Xbox 360", "3:10 to Yuma (2007)",
          "Avatar: Book 2: Earth V4", "Cabin Fever (2016)", "Back In The Day (2016)", "Antboy 3", "Endgame", "Restoration", "Bling",
          "Andron", "Night Junkies", "Ultimate Gift", "Perfect Stranger", "Black Widow", "A", "Zelda: Tears of the Kingdom", "Spider-Man 2"]
for d in ("sheet", "single"):
    shutil.rmtree(os.path.join(out, d), ignore_errors=True); os.makedirs(os.path.join(out, d))
jobs = []
for i, t in enumerate(titles):
    bc, fmt = str(200000000 + i * 137), (i % 6) + 1
    subprocess.run(["python3", legacy, bc, os.path.join(out, "sheet"), str(fmt), t], check=True, capture_output=True)
    jobs.append({"position": i + 1, "barcode": bc, "format": fmt, "title": t})
json.dump(jobs, open(os.path.join(out, "sheet_jobs.json"), "w"), indent=1)
subprocess.run(["python3", legacy, "238508394", os.path.join(out, "single"), "2", "The Phoenix Incident", "-s", "7"], check=True, capture_output=True)
json.dump([{"position": 7, "barcode": "238508394", "format": 2, "title": "The Phoenix Incident"}], open(os.path.join(out, "single_jobs.json"), "w"))
