//! Native reader for VistaDB 3.5 database files (writer: planned).
//!
//! Format reverse-engineered from `VistaDB.NET20.dll` 3.5.1.84; see `docs/vistadb3-format.md`.
//! Validated row-for-row against the original DLL (dev-only oracle in `tools/vistadb-oracle`).
//!
//! ```no_run
//! let db = vistadb3::Database::open("profile.data")?;
//! let t = db.table("ProductCatalog").unwrap();
//! for row in db.scan(t) { let row = row?; /* row.values */ }
//! let r = db.find_by_key(t, "1000")?;
//! # Ok::<(), vistadb3::Error>(())
//! ```

mod codec;
pub mod journal;
mod node;
mod write;

pub use journal::{apply_journaled, recover};
pub use write::{apply, key_cmp, Changes, WriteTx};

use std::{fs::File, path::Path};

use codec::{read_bigint, read_int, read_string, u16_at, u32_at, u64_at, TextEncoding};
use memmap2::Mmap;
use node::{Entry, Node, decode_stored, encode_node};

pub use node::NONE;

/// (nodes checked, mismatching (tree, page offset), pages with stale bytes in the gap)
pub type ReencodeReport = (usize, Vec<(String, u64)>, usize);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("truncated data at offset {0}")]
    Truncated(usize),
    #[error("corrupt or unsupported data: {0}")]
    Corrupt(&'static str),
    #[error("unsupported column type {0}")]
    UnsupportedType(u8),
    #[error("duplicate key {0}")]
    Duplicate(String),
    #[error("key {0} not found")]
    NotFound(String),
    #[error("{0}")]
    Journal(String),
}
pub type Result<T> = std::result::Result<T, Error>;

/// VistaDB column types (values match `VistaDB.VistaDBType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    Char,
    NChar,
    VarChar,
    NVarChar,
    Text,
    NText,
    TinyInt,
    SmallInt,
    Int,
    BigInt,
    Bit,
    Image,
    VarBinary,
    /// VistaDBType 19: .NET `DateTime`, stored as 8 raw little-endian bytes of `Ticks`.
    DateTime,
    Other(u8),
}

impl ColumnType {
    fn from_code(c: u8) -> Self {
        match c {
            1 => Self::Char,
            2 => Self::NChar,
            3 => Self::VarChar,
            4 => Self::NVarChar,
            5 => Self::Text,
            6 => Self::NText,
            8 => Self::TinyInt,
            9 => Self::SmallInt,
            10 => Self::Int,
            11 => Self::BigInt,
            17 => Self::Bit,
            20 => Self::Image,
            19 => Self::DateTime,
            21 => Self::VarBinary,
            o => Self::Other(o),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Column {
    pub name: String,
    pub ordinal: usize,
    pub ty: ColumnType,
    pub max_len: u16,
    pub code_page: u16,
    pub allow_null: bool,
}

impl Column {
    fn encoding(&self) -> TextEncoding {
        match self.ty {
            ColumnType::NChar | ColumnType::NVarChar => TextEncoding::Utf16Le,
            _ => TextEncoding::from_code_page(self.code_page),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Index {
    pub name: String,
    pub key_expression: String,
    pub header_offset: u64,
    pub root: u64,
    pub options: i64,
}

#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub header_offset: u64,
    pub root: u64,
    pub row_count: u32,
    pub next_row_id: u32,
    pub columns: Vec<Column>,
    pub indexes: Vec<Index>,
}

impl Table {
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Bool(bool),
    Text(String),
    Bytes(Vec<u8>),
    /// A `DateTime` column: .NET ticks (100 ns units since 0001-01-01 00:00:00, kind unspecified).
    DateTime(i64),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Text(s) = self { Some(s) } else { None }
    }

    /// Ticks of a `DateTime` value.
    pub fn as_datetime_ticks(&self) -> Option<i64> {
        if let Value::DateTime(t) = self { Some(*t) } else { None }
    }
}

/// Largest valid .NET `DateTime` tick count (`DateTime.MaxValue.Ticks`, 9999-12-31 23:59:59.9999999).
pub const MAX_DATETIME_TICKS: i64 = 3_155_378_975_999_999_999;

/// Checks a tick count the way `new DateTime(long)` does (0..=MaxValue.Ticks).
pub(crate) fn check_ticks(t: i64) -> Result<i64> {
    if (0..=MAX_DATETIME_TICKS).contains(&t) { Ok(t) } else { Err(Error::Corrupt("DateTime ticks out of range")) }
}

/// Formats ticks as `YYYY-MM-DD HH:MM:SS.fffffff` (proleptic Gregorian, as .NET).
pub fn format_datetime_ticks(ticks: i64) -> String {
    let days = ticks.div_euclid(864_000_000_000);
    let rem = ticks.rem_euclid(864_000_000_000);
    // Days since 0001-01-01 -> civil date (algorithm from H. Hinnant, shifted to 0000-03-01 epoch).
    let z = days + 306; // 0001-01-01 is day 306 after 0000-03-01
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let secs = rem / 10_000_000;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:07}", secs / 3600, secs / 60 % 60, secs % 60, rem % 10_000_000)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub row_id: u32,
    pub values: Vec<Value>,
}

/// Column decoder spec used internally (also for system header rows).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColSpec {
    ty: ColumnType,
    max_len: u16,
    enc: TextEncoding,
}

const fn spec(ty: ColumnType) -> ColSpec {
    ColSpec { ty, max_len: 0, enc: TextEncoding::Windows1252 }
}
const fn nchar() -> ColSpec {
    ColSpec { ty: ColumnType::NChar, max_len: 128, enc: TextEncoding::Utf16Le }
}

/// Columns of ROWSET_HEADER / DATABASE_HEADER rows (prefix shared by INDEX_HEADER).
/// [1] row count, [2] page size (KB), [3] LCID, [4] next row id, [9] B-tree root offset.
const ROWSET_HDR: [ColSpec; 13] = {
    use ColumnType::*;
    [spec(Int), spec(Int), spec(SmallInt), spec(Int), spec(Int), spec(BigInt), spec(Bit), spec(Int), spec(BigInt), spec(BigInt), spec(Bit), spec(Int), spec(Int)]
};
const INDEX_HDR: usize = 11;

/// System catalog columns: typeId, foreignReference, name, objectId, reference, options,
/// status, scriptValue, description, extraBinary, extraBlob.
const CATALOG: [ColSpec; 11] = {
    use ColumnType::*;
    [spec(Int), spec(BigInt), nchar(), spec(BigInt), spec(BigInt), spec(BigInt), spec(Bit), nchar(), nchar(), spec(VarBinary), spec(Image)]
};

const OBJ_TABLE: i64 = 1;
const OBJ_INDEX: i64 = 2;
const OBJ_COLUMN: i64 = 3;

pub struct Database {
    map: Mmap,
    page_size: usize,
    lcid: u32,
    tables: Vec<Table>,
}

impl Database {
    /// Open read-only. The file is memory-mapped; do not modify it while open.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file = File::open(path)?;
        // SAFETY: read-only mapping; callers must not truncate the file while the Database lives.
        let map = unsafe { Mmap::map(&file)? };
        let mut db = Database { map, page_size: 1024, lcid: 0, tables: Vec::new() };
        let hdr = db.header_row(0, &ROWSET_HDR)?;
        if hdr.0 != 5 {
            return Err(Error::Corrupt("page 0 is not a DATABASE_HEADER"));
        }
        db.page_size = int(&hdr.1[2])? as usize * 1024;
        db.lcid = int(&hdr.1[3])? as u32;
        let catalog_root = int(&hdr.1[9])? as u64;
        db.tables = db.load_catalog(catalog_root)?;
        Ok(db)
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }
    pub fn lcid(&self) -> u32 {
        self.lcid
    }
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// All rows in row-id order (same order as the original engine's default scan).
    pub fn scan<'a>(&'a self, table: &'a Table) -> impl Iterator<Item = Result<Row>> + 'a {
        let specs: Vec<ColSpec> = table.columns.iter().map(col_spec).collect();
        ScanIter { db: self, specs, leaf: Some(self.leftmost_leaf(table.root)), rows: Vec::new().into_iter() }
    }

    /// Fetch one row by row id (descends the data tree).
    pub fn get_by_row_id(&self, table: &Table, row_id: u32) -> Result<Option<Row>> {
        let specs: Vec<ColSpec> = table.columns.iter().map(col_spec).collect();
        let mut off = table.root;
        loop {
            let node = self.node(off)?;
            if node.is_leaf() {
                break;
            }
            // Strictly below: one row id's entries (live + rollback copies) can span leaves, and
            // the live one may sit before the leaf whose first entry carries that row id.
            let entries = node.entries()?;
            let child = entries
                .iter()
                .rev()
                .find(|e| e.row_id < row_id)
                .or(entries.first())
                .and_then(|e| e.child)
                .ok_or(Error::Corrupt("interior entry without child"))?;
            off = child;
        }
        // Walk right until past the row id.
        while off != NONE {
            let node = self.node(off)?;
            let rows = self.leaf_rows(&node, &specs)?;
            if let Some(r) = rows.iter().find(|r| r.row_id == row_id) {
                return Ok(Some(r.clone()));
            }
            if node.entries()?.last().is_some_and(|e| e.row_id > row_id) {
                return Ok(None);
            }
            off = node.right;
        }
        Ok(None)
    }

    /// Look up a row by primary-key value using the table's primary index leaves.
    pub fn find_by_key(&self, table: &Table, key: &str) -> Result<Option<Row>> {
        let Some(ix) = table.indexes.first() else { return Ok(None) };
        let key_col = table
            .column(ix.key_expression.trim())
            .ok_or(Error::Corrupt("index key column not found"))?;
        let specs = [col_spec(key_col)];
        let mut leaf = self.leftmost_leaf(ix.root)?;
        while leaf != NONE {
            let node = self.node(leaf)?;
            for r in self.leaf_rows(&node, &specs)? {
                if r.values.first().and_then(Value::as_str) == Some(key) {
                    return self.get_by_row_id(table, r.row_id);
                }
            }
            leaf = node.right;
        }
        Ok(None)
    }

    /// Dev check: decode every node page of every tree to stored form, re-encode it and compare
    /// with the file. Returns (nodes checked, mismatching page offsets, pages with non-zero gap).
    #[doc(hidden)]
    pub fn verify_reencode(&self) -> Result<ReencodeReport> {
        // (name, root, leaf column specs, interior column specs)
        let mut trees: Vec<(String, u64, Vec<ColSpec>, Vec<ColSpec>)> = Vec::new();
        let hdr = self.header_row(0, &ROWSET_HDR)?;
        // catalog: clustered on (typeId, foreignReference, name); interiors carry those 3 columns
        trees.push(("<catalog>".into(), int(&hdr.1[9])? as u64, CATALOG.to_vec(), CATALOG[..3].to_vec()));
        for t in &self.tables {
            // data trees are keyed by row id: interior entries carry no columns
            trees.push((t.name.clone(), t.root, t.columns.iter().map(col_spec).collect(), Vec::new()));
            // compound keys (HALCounters KioskFunctionCheckData `SampleDate;UserToken`) have no
            // single key column spec: their index trees are not checked
            for ix in t.indexes.iter().filter(|ix| !ix.key_expression.contains(';')) {
                let key = t.column(ix.key_expression.trim()).ok_or(Error::Corrupt("index key column"))?;
                trees.push((format!("{}.{}", t.name, ix.name), ix.root, vec![col_spec(key)], vec![col_spec(key)]));
            }
        }
        let (mut checked, mut bad, mut gaps) = (0, Vec::new(), 0);
        for (name, root, leaf_specs, inner_specs) in trees {
            let mut stack = vec![root];
            while let Some(off) = stack.pop() {
                let page = self.page(off)?;
                let node = self.node(off)?;
                let specs = if node.is_leaf() { &leaf_specs } else { &inner_specs };
                let mut stored = Vec::with_capacity(node.count);
                for (ei, e) in node.entries()?.into_iter().enumerate() {
                    let d = decode_stored(page, &e, specs, stored.last()).inspect_err(|err| {
                        eprintln!("decode failed: tree {name} page {} entry {ei} leaf={} rid={} clen={} bitmap={:?}: {err}", off / self.page_size as u64, node.is_leaf(), e.row_id, e.cols_len, e.null_bitmap);
                    })?;
                    if !node.is_leaf() {
                        stack.push(d.child.ok_or(Error::Corrupt("interior without child"))?);
                    }
                    stored.push(d);
                }
                let re = encode_node(self.page_size, &node.header()?, &stored, specs).ok_or(Error::Corrupt("re-encoded node overflows"))?;
                let n = self.page_size - node.used;
                if re[..node::NODE_HEADER_LEN] != page[..node::NODE_HEADER_LEN] || re[n..] != page[n..] {
                    bad.push((name.clone(), off));
                }
                if page[node::NODE_HEADER_LEN..n].iter().any(|&b| b != 0) {
                    gaps += 1;
                }
                checked += 1;
            }
        }
        Ok((checked, bad, gaps))
    }

    // ---- internals ----

    fn page(&self, off: u64) -> Result<&[u8]> {
        let o = off as usize;
        self.map.get(o..o + self.page_size).ok_or(Error::Truncated(o))
    }

    fn node(&self, off: u64) -> Result<Node<'_>> {
        Node::parse(self.page(off)?)
    }

    fn leftmost_leaf(&self, root: u64) -> Result<u64> {
        let mut off = root;
        loop {
            let n = self.node(off)?;
            if n.is_leaf() {
                return Ok(off);
            }
            off = n.entries()?.first().and_then(|e| e.child).ok_or(Error::Corrupt("empty interior node"))?;
        }
    }

    fn leaf_rows(&self, node: &Node<'_>, specs: &[ColSpec]) -> Result<Vec<Row>> {
        let mut out = Vec::with_capacity(node.count);
        let mut prev: Option<Vec<Value>> = None;
        for e in node.entries()? {
            // Rollback copies still take part in the delta chain, so decode every entry.
            let values = self.decode_cols(node.page, &e, specs, prev.as_deref())?;
            if !e.is_rollback_copy() {
                out.push(Row { row_id: e.row_id, values: values.clone() });
            }
            prev = Some(values);
        }
        Ok(out)
    }

    fn header_row(&self, off: u64, specs: &[ColSpec]) -> Result<(u32, Vec<Value>)> {
        let page = self.page(off)?;
        let e = node::read_entry(page, 0, None)?;
        Ok((e.row_id, self.decode_cols_ex(page, &e, specs, None, false)?))
    }

    fn decode_cols(&self, b: &[u8], e: &Entry<'_>, specs: &[ColSpec], prev: Option<&[Value]>) -> Result<Vec<Value>> {
        self.decode_cols_ex(b, e, specs, prev, true)
    }

    /// `exact`: require the specs to consume the whole column area (false for header rows,
    /// where only a leading subset of columns is decoded).
    fn decode_cols_ex(&self, b: &[u8], e: &Entry<'_>, specs: &[ColSpec], prev: Option<&[Value]>, exact: bool) -> Result<Vec<Value>> {
        let mut o = e.cols_start;
        let mut out = Vec::with_capacity(specs.len());
        for (i, s) in specs.iter().enumerate() {
            let is_null = e.null_bitmap.get(i / 8).is_some_and(|byte| byte & (1 << (i % 8)) != 0);
            if is_null {
                out.push(Value::Null);
                continue;
            }
            let pv = prev.map(|p| &p[i]).filter(|v| !matches!(v, Value::Null));
            let v = match s.ty {
                ColumnType::Int => {
                    let (v, n) = read_int(b, o, pv.map(|v| int(v).unwrap_or(0) as i32))?;
                    o = n;
                    Value::Int(v as i64)
                }
                ColumnType::BigInt => {
                    let (v, n) = read_bigint(b, o, pv.map(|v| int(v).unwrap_or(0)))?;
                    o = n;
                    Value::Int(v)
                }
                ColumnType::TinyInt => {
                    o += 1;
                    Value::Int(b[o - 1] as i64)
                }
                ColumnType::Bit => {
                    o += 1;
                    Value::Bool(b[o - 1] != 0)
                }
                ColumnType::SmallInt => {
                    let v = u16_at(b, o)? as i16;
                    o += 2;
                    Value::Int(v as i64)
                }
                ColumnType::Char | ColumnType::VarChar | ColumnType::NChar | ColumnType::NVarChar => {
                    let (v, n) = read_string(b, o, pv.and_then(Value::as_str), s.enc, s.max_len)?;
                    o = n;
                    Value::Text(v)
                }
                ColumnType::VarBinary => {
                    let len = u16_at(b, o)? as usize;
                    let v = codec::slice(b, o + 2, len)?.to_vec();
                    o += 2 + len;
                    Value::Bytes(v)
                }
                ColumnType::Text | ColumnType::NText | ColumnType::Image => {
                    let (raw, n) = self.read_extended(b, o, s.ty == ColumnType::Image)?;
                    o = n;
                    match s.ty {
                        ColumnType::Image => Value::Bytes(raw),
                        _ => Value::Text(s.enc.decode(&raw)),
                    }
                }
                ColumnType::DateTime => {
                    let t = codec::u64_at(b, o)? as i64;
                    o += 8;
                    Value::DateTime(check_ticks(t)?)
                }
                ColumnType::Other(c) => return Err(Error::UnsupportedType(c)),
            };
            out.push(v);
        }
        if exact && o != e.cols_start + e.cols_len {
            return Err(Error::Corrupt("column data length mismatch"));
        }
        Ok(out)
    }

    /// Extended (Text/NText/Image) value: `u16 (inlineLen + inherited)` + inline bytes +
    /// `u32 total, u8, u8 inline, u32, u16 pagesPerExtent, u16 extentCount` (+ `u8 blobType` for Image).
    /// Out-of-line: inline bytes are `extentCount` u64 start offsets of raw page runs.
    fn read_extended(&self, b: &[u8], o: usize, image: bool) -> Result<(Vec<u8>, usize)> {
        let inherited = if image { 15 } else { 14 };
        let ln = (u16_at(b, o)? as usize).checked_sub(inherited).ok_or(Error::Corrupt("extended length"))?;
        let inline = codec::slice(b, o + 2, ln)?;
        let mut p = o + 2 + ln;
        let total = u32_at(b, p)? as usize;
        let is_inline = b[p + 5] == 1;
        let per_extent = u16_at(b, p + 10)? as usize;
        let extents = u16_at(b, p + 12)? as usize;
        p += 14 + usize::from(image);
        if is_inline {
            return Ok((inline.to_vec(), p));
        }
        let mut out = Vec::with_capacity(total);
        let mut rem = total;
        for j in 0..extents {
            let start = u64_at(inline, j * 8)? as usize;
            for k in 0..per_extent {
                if rem == 0 {
                    break;
                }
                let take = rem.min(self.page_size);
                let s = start + k * self.page_size;
                out.extend_from_slice(self.map.get(s..s + take).ok_or(Error::Truncated(s))?);
                rem -= take;
            }
        }
        if rem != 0 {
            return Err(Error::Corrupt("extended value shorter than declared"));
        }
        Ok((out, p))
    }

    fn load_catalog(&self, root: u64) -> Result<Vec<Table>> {
        let mut rows = Vec::new();
        let mut leaf = self.leftmost_leaf(root)?;
        while leaf != NONE {
            let n = self.node(leaf)?;
            rows.extend(self.leaf_rows(&n, &CATALOG)?);
            leaf = n.right;
        }
        let mut tables = Vec::new();
        for r in rows.iter().filter(|r| int(&r.values[0]).ok() == Some(OBJ_TABLE)) {
            let header_offset = int(&r.values[3])? as u64;
            let (_, h) = self.header_row(header_offset, &ROWSET_HDR)?;
            tables.push(Table {
                name: text(&r.values[2]),
                header_offset,
                root: int(&h[9])? as u64,
                row_count: int(&h[1])? as u32,
                next_row_id: int(&h[4])? as u32,
                columns: Vec::new(),
                indexes: Vec::new(),
            });
        }
        for r in &rows {
            let parent = int(&r.values[1]).unwrap_or(-1) as u64;
            let Some(t) = tables.iter_mut().find(|t| t.header_offset == parent) else { continue };
            match int(&r.values[0])? {
                OBJ_COLUMN => {
                    let opt = int(&r.values[5])? as u64;
                    t.columns.push(Column {
                        name: text(&r.values[2]),
                        ordinal: int(&r.values[3])? as usize,
                        ty: ColumnType::from_code((opt >> 56) as u8),
                        max_len: ((opt >> 24) & 0xFFFF) as u16,
                        code_page: ((opt >> 8) & 0xFFFF) as u16,
                        allow_null: opt & 1 == 1,
                    });
                }
                OBJ_INDEX => {
                    let header_offset = int(&r.values[3])? as u64;
                    let (_, h) = self.header_row(header_offset, &ROWSET_HDR[..INDEX_HDR])?;
                    t.indexes.push(Index {
                        name: text(&r.values[2]),
                        key_expression: text(&r.values[7]),
                        header_offset,
                        root: int(&h[9])? as u64,
                        options: int(&r.values[5])?,
                    });
                }
                _ => {}
            }
        }
        for t in &mut tables {
            t.columns.sort_by_key(|c| c.ordinal);
        }
        Ok(tables)
    }
}

fn col_spec(c: &Column) -> ColSpec {
    ColSpec { ty: c.ty, max_len: c.max_len, enc: c.encoding() }
}

fn int(v: &Value) -> Result<i64> {
    match v {
        Value::Int(i) => Ok(*i),
        _ => Err(Error::Corrupt("expected integer")),
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

struct ScanIter<'a> {
    db: &'a Database,
    specs: Vec<ColSpec>,
    leaf: Option<Result<u64>>,
    rows: std::vec::IntoIter<Row>,
}

impl Iterator for ScanIter<'_> {
    type Item = Result<Row>;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(r) = self.rows.next() {
                return Some(Ok(r));
            }
            let off = match self.leaf.take()? {
                Ok(NONE) => return None,
                Ok(o) => o,
                Err(e) => return Some(Err(e)),
            };
            let res = self.db.node(off).and_then(|n| Ok((n.right, self.db.leaf_rows(&n, &self.specs)?)));
            match res {
                Ok((right, rows)) => {
                    self.leaf = Some(Ok(right));
                    self.rows = rows.into_iter();
                }
                Err(e) => return Some(Err(e)),
            }
        }
    }
}
