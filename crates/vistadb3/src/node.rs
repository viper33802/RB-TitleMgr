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
    pub fn is_rollback_copy(&self) -> bool {
        is_rollback_copy(self.version)
    }
}

/// Entry version = `transaction id | 0x80000000` marks a rollback copy: the engine's before-image
/// of a row a transaction updated or deleted, stored next to the live entry (same row id, sorted
/// after an unflagged entry of the same transaction). Readers never see it once that transaction
/// committed, and the engine treats any transaction it has no record of as committed, so on a
/// file at rest these are leftovers: skip them. The live row is the entry without the flag.
pub(crate) fn is_rollback_copy(version: i32) -> bool {
    version < 0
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

// ------------------------------------------------------------------ stored form (for writing)

use crate::codec::{write_bigint, write_int, write_string};
use crate::{ColSpec, ColumnType};

/// Extended (Text/NText/Image) column as stored in the row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ext {
    /// value bytes when `is_inline`, else `extents` u64 start offsets
    pub inline: Vec<u8>,
    pub total: u32,
    pub pad: u8,
    pub is_inline: bool,
    pub packed: u32,
    pub per_extent: u16,
    pub extents: u16,
    pub blob_type: Option<u8>,
}

/// A column exactly as serialized (no extent resolution).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stored {
    Null,
    Int(i32),
    BigInt(i64),
    U8(u8),
    I16(i16),
    /// DateTime ticks, 8 raw bytes.
    Ticks(i64),
    Str(String),
    Bin(Vec<u8>),
    Ext(Ext),
}

/// One node entry in stored form. `cols` is empty for data-tree interior entries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EntryData {
    pub row_id: u32,
    pub child: Option<u64>,
    pub version: i32,
    pub bitmap: Vec<u8>,
    pub cols: Vec<Stored>,
}

fn prev_col(prev: Option<&EntryData>, i: usize) -> Option<&Stored> {
    prev.and_then(|p| p.cols.get(i)).filter(|s| !matches!(s, Stored::Null))
}

pub(crate) fn decode_stored(b: &[u8], e: &Entry<'_>, specs: &[ColSpec], prev: Option<&EntryData>) -> Result<EntryData> {
    let mut cols = Vec::new();
    if e.cols_len > 0 {
        let mut o = e.cols_start;
        for (i, s) in specs.iter().enumerate() {
            if e.null_bitmap.get(i / 8).is_some_and(|byte| byte & (1 << (i % 8)) != 0) {
                cols.push(Stored::Null);
                continue;
            }
            let pv = prev_col(prev, i);
            let v = match s.ty {
                ColumnType::Int => {
                    let (v, n) = read_int(b, o, pv.map(|p| if let Stored::Int(x) = p { *x } else { 0 }))?;
                    o = n;
                    Stored::Int(v)
                }
                ColumnType::BigInt => {
                    let (v, n) = crate::codec::read_bigint(b, o, pv.map(|p| if let Stored::BigInt(x) = p { *x } else { 0 }))?;
                    o = n;
                    Stored::BigInt(v)
                }
                ColumnType::TinyInt | ColumnType::Bit => {
                    o += 1;
                    Stored::U8(byte_at(b, o - 1)?)
                }
                ColumnType::SmallInt => {
                    o += 2;
                    Stored::I16(u16_at(b, o - 2)? as i16)
                }
                ColumnType::Char | ColumnType::VarChar | ColumnType::NChar | ColumnType::NVarChar => {
                    let (v, n) = crate::codec::read_string(b, o, pv.and_then(|p| if let Stored::Str(x) = p { Some(x.as_str()) } else { None }), s.enc, s.max_len)?;
                    o = n;
                    Stored::Str(v)
                }
                ColumnType::VarBinary => {
                    let len = u16_at(b, o)? as usize;
                    let v = crate::codec::slice(b, o + 2, len)?.to_vec();
                    o += 2 + len;
                    Stored::Bin(v)
                }
                ColumnType::Text | ColumnType::NText | ColumnType::Image => {
                    let image = s.ty == ColumnType::Image;
                    let ln = (u16_at(b, o)? as usize).checked_sub(if image { 15 } else { 14 }).ok_or(Error::Corrupt("ext len"))?;
                    let inline = crate::codec::slice(b, o + 2, ln)?.to_vec();
                    let p = o + 2 + ln;
                    let ext = Ext {
                        inline,
                        total: u32_at(b, p)?,
                        pad: byte_at(b, p + 4)?,
                        is_inline: byte_at(b, p + 5)? == 1,
                        packed: u32_at(b, p + 6)?,
                        per_extent: u16_at(b, p + 10)?,
                        extents: u16_at(b, p + 12)?,
                        blob_type: if image { Some(byte_at(b, p + 14)?) } else { None },
                    };
                    o = p + 14 + usize::from(image);
                    Stored::Ext(ext)
                }
                ColumnType::DateTime => {
                    o += 8;
                    Stored::Ticks(crate::codec::u64_at(b, o - 8)? as i64)
                }
                ColumnType::Other(c) => return Err(Error::UnsupportedType(c)),
            };
            cols.push(v);
        }
        if o != e.end() {
            return Err(Error::Corrupt("stored column length mismatch"));
        }
    }
    Ok(EntryData { row_id: e.row_id, child: e.child, version: e.version, bitmap: e.null_bitmap.to_vec(), cols })
}

pub(crate) fn encode_entry(out: &mut Vec<u8>, e: &EntryData, prev: Option<&EntryData>, specs: &[ColSpec]) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]); // headerLen, patched below
    write_int(out, e.row_id as i32, prev.map(|p| p.row_id as i32));
    match e.child {
        Some(k) => out.extend_from_slice(&k.to_le_bytes()),
        None => out.push(1),
    }
    write_int(out, e.version, prev.map(|p| p.version));
    out.extend_from_slice(&e.bitmap);
    let hlen = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&hlen.to_le_bytes());
    let cstart = out.len();
    out.extend_from_slice(&[0; 4]); // colsLen
    for (i, (v, s)) in e.cols.iter().zip(specs).enumerate() {
        let pv = prev_col(prev, i);
        match v {
            Stored::Null => {}
            Stored::Int(x) => write_int(out, *x, pv.map(|p| if let Stored::Int(y) = p { *y } else { 0 })),
            Stored::BigInt(x) => write_bigint(out, *x, pv.map(|p| if let Stored::BigInt(y) = p { *y } else { 0 })),
            Stored::U8(x) => out.push(*x),
            Stored::I16(x) => out.extend_from_slice(&x.to_le_bytes()),
            Stored::Ticks(x) => out.extend_from_slice(&x.to_le_bytes()),
            Stored::Str(x) => write_string(out, x, pv.and_then(|p| if let Stored::Str(y) = p { Some(y.as_str()) } else { None }), s.enc, s.max_len),
            Stored::Bin(x) => {
                out.extend_from_slice(&(x.len() as u16).to_le_bytes());
                out.extend_from_slice(x);
            }
            Stored::Ext(x) => {
                let inherited = if x.blob_type.is_some() { 15 } else { 14 };
                out.extend_from_slice(&((x.inline.len() + inherited) as u16).to_le_bytes());
                out.extend_from_slice(&x.inline);
                out.extend_from_slice(&x.total.to_le_bytes());
                out.push(x.pad);
                out.push(u8::from(x.is_inline));
                out.extend_from_slice(&x.packed.to_le_bytes());
                out.extend_from_slice(&x.per_extent.to_le_bytes());
                out.extend_from_slice(&x.extents.to_le_bytes());
                if let Some(bt) = x.blob_type {
                    out.push(bt);
                }
            }
        }
    }
    let clen = (out.len() - cstart - 4) as u32;
    out[cstart..cstart + 4].copy_from_slice(&clen.to_le_bytes());
}

/// Node header fields needed to (re)write a node page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodeHeader {
    pub version: i32,
    pub flags: i32,
    pub left: u64,
    pub right: u64,
}

impl Node<'_> {
    pub fn header(&self) -> Result<NodeHeader> {
        Ok(NodeHeader { version: read_entry(self.page, 0, None)?.version, flags: self.flags, left: self.left, right: self.right })
    }
}

/// Serialize a node page: 48-byte header row, zero gap, entries packed at the end.
pub(crate) fn encode_node(page_size: usize, h: &NodeHeader, entries: &[EntryData], specs: &[ColSpec]) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    let mut prev = None;
    for e in entries {
        encode_entry(&mut body, e, prev, specs);
        prev = Some(e);
    }
    if body.len() + NODE_HEADER_LEN > page_size {
        return None;
    }
    let mut page = vec![0u8; page_size];
    let mut hdr = Vec::with_capacity(NODE_HEADER_LEN);
    hdr.extend_from_slice(&14u32.to_le_bytes());
    hdr.extend_from_slice(&HEADER_INDEX_NODE.to_le_bytes());
    hdr.push(1); // k: none
    hdr.extend_from_slice(&h.version.to_le_bytes());
    hdr.push(0x80); // null bitmap: trailing blob column NULL
    hdr.extend_from_slice(&30u32.to_le_bytes());
    hdr.extend_from_slice(&h.flags.to_le_bytes());
    hdr.extend_from_slice(&(entries.len() as i32).to_le_bytes());
    hdr.extend_from_slice(&h.left.to_le_bytes());
    hdr.extend_from_slice(&h.right.to_le_bytes());
    hdr.extend_from_slice(&(body.len() as u16).to_le_bytes());
    hdr.extend_from_slice(&(body.len() as u16).to_le_bytes());
    hdr.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    page[..NODE_HEADER_LEN].copy_from_slice(&hdr);
    let n = body.len();
    page[page_size - n..].copy_from_slice(&body);
    Some(page)
}

pub(crate) const NODE_HEADER_LEN: usize = 48;
