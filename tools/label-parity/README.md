# Label parity check (dev-only)
Proves `crates/labels` reproduces `input/SLS12_TitleBarcodes.V6_2.py`.
```
pip install pylibdmtx Pillow fpdf2 PyPDF2   # + libdmtx and poppler-utils from the OS
python3 tools/label-parity/make_reference.py work/labelref
cargo run -p labels --example render -- work/labelref/sheet_jobs.json  work/labelref/rust_sheet.pdf
cargo run -p labels --example render -- work/labelref/single_jobs.json work/labelref/rust_single.pdf
python3 tools/label-parity/compare.py work/labelref
```
Result 2026-11-23 (fpdf2 2.9.0, pylibdmtx/libdmtx 0.10): 0 dark pixels outside 1 px, 0 colour differences,
20/20 labels decode. DataMatrix modules are also checked bit-for-bit in `crates/labels/tests/dmtx.rs`.
The Rust renderer draws modules as vector rectangles at the same positions the script's stretched
110x60 px PNG occupies, so edges differ only by rasterization rounding.
