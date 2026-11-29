# Dev-only tools (never shipped)

## vistadb-patch
Byte-patches `input/VistaDB.NET20.dll` so it runs on Linux/macOS .NET (stubs its WMI free-memory probe).
Needs `work/tools/Mono.Cecil.dll` (from the ILSpy 11.2 release zip; used read-only to locate the method).
```
cd tools/vistadb-patch
dotnet build -c Release
mkdir -p ../../work/oracle
dotnet bin/Release/net10.0/patch.dll ../../input/VistaDB.NET20.dll ../../work/oracle/VistaDB.NET20.dll
```

## vistadb-oracle
Runs the patched DLL as the reference implementation for the Rust `vistadb3` crate.
```
cd tools/vistadb-oracle
dotnet build -c Release
dotnet bin/Release/net8.0/oracle.dll schema ../../input/profile.data
dotnet bin/Release/net8.0/oracle.dll dump   ../../input/profile.data ../../work/oracle-dump
dotnet bin/Release/net8.0/oracle.dll exp1   ../../work/exp/t.vdb3
```
Requires .NET 8 runtime + .NET 10 SDK. `nuget.config` clears package sources (no packages needed).

## Differential test for crates/vistadb3
```
dotnet tools/vistadb-oracle/bin/Release/net8.0/oracle.dll dump input/profile.data work/oracle-dump
VISTADB_SAMPLE=input/profile.data VISTADB_DUMP=work/oracle-dump cargo test -p vistadb3 --release -- --nocapture
```
`oracle.dll exp2 <file>` builds a small DB exercising node splits, out-of-line NText, Image/TinyInt/Int and NULLs.

## Other sample-based tests
```
PLC_SAMPLE=input/inventory.data cargo test -p plc-archive --release -- --nocapture
RBRECORD_DUMP=work/oracle-dump  cargo test -p rbrecord   --release -- --nocapture
```

## Writer parity (crates/vistadb3 write path)
`oracle.dll ops <file> <ops.json>` applies insert/update/delete operations through the original engine.
The op lists used for the writer tests are in `tools/vistadb-oracle/experiments/`.
```
mkdir -p work/exp
O=tools/vistadb-oracle/bin/Release/net8.0/oracle.dll
for e in e1_catalog_insert e2_rollup_insert e3_catalog_update e4_cache_insert e6_rollup_80 e7_catalog_60 \
         e8_img_then_catalog e9_group_update e10_catalog_grow e11_catalog_shrink e12_rollup_1500; do
  cp input/profile.data work/exp/$e.data && dotnet $O ops work/exp/$e.data tools/vistadb-oracle/experiments/$e.json
done
dotnet $O exp2 work/exp/small_base.vdb3
for e in e13_root_split e14_small_ext; do
  cp work/exp/small_base.vdb3 work/exp/$e.data && dotnet $O ops work/exp/$e.data tools/vistadb-oracle/experiments/$e.json
done
cp tools/vistadb-oracle/experiments/*.json work/exp/
VISTADB_SAMPLE=input/profile.data VISTADB_EXPDIR=work/exp cargo test -p vistadb3 --release --test writer_oracle -- --nocapture
```

## wiki-pdf
Builds one PDF user guide (cover, contents, every wiki page, screenshots embedded, links between
pages kept) from the Gitea wiki, for sharing with testers. Needs Python 3.10+ and Chrome,
Chromium or Edge (set `CHROME=/path/to/chrome` if it isn't found).
```
python3 tools/wiki-pdf/build.py              # -> work/wiki-pdf/RB-TitleManager-User-Guide.pdf
python3 tools/wiki-pdf/build.py --html-only  # HTML only; print it from any browser
```
The pages and images are fetched from the wiki on the server, so publish wiki changes first.
Output goes to `work/` (gitignored): the PDF is a hand-out, not part of the repo.
