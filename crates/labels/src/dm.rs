//! ECC200 Data Matrix, rectangular 8x18 (same symbol size the legacy script forced via pylibdmtx).

use datamatrix::{DataMatrix, SymbolList, SymbolSize};

/// Module matrix, `rows[r][c] == true` = dark module. 8 rows x 18 columns, no quiet zone.
pub fn encode_8x18(data: &str) -> Option<Vec<Vec<bool>>> {
    let dm = DataMatrix::encode(data.as_bytes(), SymbolList::with_whitelist([SymbolSize::Rect8x18])).ok()?;
    let bmp = dm.bitmap();
    let (w, h) = (bmp.width(), bmp.height());
    let mut rows = vec![vec![false; w]; h];
    for (x, y) in bmp.pixels() {
        rows[y][x] = true;
    }
    Some(rows)
}
