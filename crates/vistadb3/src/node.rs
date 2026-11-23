//! B-tree node pages (HeaderId 2) and the shared entry/row header codec.

use crate::codec::{byte_at, i32_at, read_int, u16_at, u32_at, u64_at};
use crate::{Error, Result};

/// "No page" marker for sibling/child links.
pub const NONE: u64 = u64::MAX;

const HEADER_INDEX_NODE: u32 = 2;
const FLAG_LEAF: i32 = 2;

/// One serialized entry: `[u32 headerLen][rowId:int][k: 0x01 | u64][version:int][null bitmap]`
/// then `[u32 colsLen][cols]`. rowId/version are delta-coded against the previous entry.
pub(crate) struct Entry<'a> {
    pub row_id: u32,
    /// Interior nodes: child page byte offset. Header rows: an associated page offset.
    pub child: Option<u64>,
    pub version: i32,
    pub null_bitmap: &'a [u8],
    pub cols_start: usize,
    pub cols_len: usize,
}

impl Entry<'_> {
    pub fn end(&self) -> usize {
        self.cols_start + self.cols_len
    }
}

pub(crate) fn read_entry<'a>(b: &'a [u8], o: usize, prev: Option<(u32, i32)>) -> Result<Entry<'a>> {
    let start = o;
    let hlen = u32_at(b, o)? as usize;
    let (rid, mut p) = read_int(b, o + 4, prev.map(|p| p.0 as i32))?;
    let child = if byte_at(b, p)? == 0 {
        let k = u64_at(b, p)?;
        p += 8;
        Some(k)
    } else {
        p += 1;
        None
    };
    let (version, p) = read_int(b, p, prev.map(|p| p.1))?;
    let hdr_end = start + hlen;
    let null_bitmap = b.get(p..hdr_end).ok_or(Error::Truncated(p))?;
    let cols_len = u32_at(b, hdr_end)? as usize;
    Ok(Entry { row_id: rid as u32, child, version, null_bitmap, cols_start: hdr_end + 4, cols_len })
}

/// Node header columns (after `u32 colsLen` = 30): `[int flags][int count][u64 left][u64 right]
/// [u16 usedBytes][u16][u16 count][blob null]`. Entries occupy the last `usedBytes` of the page.
pub(crate) struct Node<'a> {
    pub page: &'a [u8],
    pub flags: i32,
    pub count: usize,
    #[allow(dead_code)]
    pub left: u64,
    pub right: u64,
    pub used: usize,
}

impl<'a> Node<'a> {
    pub fn parse(page: &'a [u8]) -> Result<Self> {
        if u32_at(page, 4)? != HEADER_INDEX_NODE {
            return Err(Error::Corrupt("not an INDEX_NODE page"));
        }
        let hdr = read_entry(page, 0, None)?;
        let o = hdr.cols_start - 4; // node header columns start after the u32 colsLen (=30)
        let flags = i32_at(page, o + 4)?;
        let count = i32_at(page, o + 8)? as usize;
        let left = u64_at(page, o + 12)?;
        let right = u64_at(page, o + 20)?;
        let used = u16_at(page, o + 28)? as usize;
        if used > page.len() {
            return Err(Error::Corrupt("node used bytes exceed page"));
        }
        Ok(Node { page, flags, count, left, right, used })
    }

    pub fn is_leaf(&self) -> bool {
        self.flags & FLAG_LEAF != 0
    }

    pub fn entries(&self) -> Result<Vec<Entry<'a>>> {
        let mut out = Vec::with_capacity(self.count);
        let mut o = self.page.len() - self.used;
        let mut prev = None;
        for _ in 0..self.count {
            let e = read_entry(self.page, o, prev)?;
            prev = Some((e.row_id, e.version));
            o = e.end();
            out.push(e);
        }
        Ok(out)
    }
}
