//! Write path: row inserts (and in-place value updates) reproducing VistaDB 3.5's own on-disk
//! behaviour, so the result is what the original engine would have written.
//!
//! Rules (from the decompiled engine + oracle diffs, see docs/vistadb3-format.md):
//! * Pages are only ever appended: allocation = next page at the end of the file.
//! * Text/NText/Image values <= page_size/4 bytes are stored inline; larger values go to raw page
//!   extents: pages = ceil(len/P), X = pages/4 + 1 pages per extent, extents = ceil(pages/X),
//!   laid out contiguously (only `pages` pages are written).
//! * Data trees are keyed by row id (new row = last row id + 1, appended at the right edge);
//!   indexes are keyed by the key column (case-insensitive order) with the row id as payload.
//! * A node is full when its entries exceed page_size - 63 bytes. Split: data trees keep
//!   count-1 entries, indexes keep count*3/4; the root page never moves (its entries go to a new
//!   child first). Siblings, parents (new separator after the split node) and the old right
//!   neighbour's left link are updated; affected nodes are re-checked in the engine's order.
//! * Rowset header: row count and last row id are patched in place.
//! * Delete (oracle d1-d9): the row's entry leaves the data leaf and every index leaf (the next
//!   entry is re-encoded, its delta base changed); a new first entry refreshes the separators
//!   above, as for inserts. The row's out-of-line values go to the free list. A node whose last
//!   entry goes is unlinked (siblings re-linked, separator removed from the parent, recursively)
//!   and its page is left as it was. Row count - 1; last row id unchanged. When the last rows
//!   go, the root (which never moves) becomes an empty root leaf: flags 3, no entries, no
//!   siblings - the node header of every empty table in the kiosk files (#20).
//! * Rows are addressed by primary key (`update`/`delete`, via the first index) or by row id
//!   (`update_by_row_id`/`delete_by_row_id`, for tables without indexes such as the kiosk HAL
//!   files). Data-tree entries sort by (row id, transaction id, rollback flag); only the live
//!   entry of a row is ever touched, rollback copies stay. Updates re-encode the live entry in
//!   place with version 0 - the engine's non-transactional path (`BC.BB.w`, transaction id 0).
//!   That HAL's own engine leaves the same picture after its transactional updates is inferred
//!   from the files (all live entries have version 0), not oracle-verified.
//! * Inserts into tables without indexes need no key column; compound index keys are refused.

use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fs::OpenOptions,
    io::{Seek, SeekFrom, Write},
    path::Path,
};

use crate::{
    codec::u32_at,
    col_spec,
    node::{decode_stored, encode_node, is_rollback_copy, read_entry, EntryData, Ext, Node, NodeHeader, Stored},
    ColSpec, ColumnType, Database, Error, Result, Table, Value, NONE,
};

const FLAG_ROOT: i32 = 1;
const FLAG_LEAF: i32 = 2;
/// node header (48) + reserved space for its blob column (15)
const NODE_RESERVED: usize = 63;

/// Pages produced by a write transaction, applied to the file with [`apply`].
#[derive(Debug, Default)]
pub struct Changes {
    pub pages: BTreeMap<u64, Vec<u8>>,
    pub new_len: u64,
}

#[derive(Clone, Copy)]
enum SplitPolicy {
    /// data trees (`ij.bz`): keep count-1
    Data,
    /// indexes (`iB.bz` = k): keep count*3/4
    Index,
}

impl SplitPolicy {
    fn keep(self, count: usize) -> usize {
        match self {
            SplitPolicy::Data => count - 1,
            SplitPolicy::Index => count * 3 / 4,
        }
    }
}

/// Interior nodes walked to reach a node: (page offset, child index taken).
type TreePath = Vec<(u64, usize)>;

struct NodeBuf {
    off: u64,
    header: NodeHeader,
    entries: Vec<EntryData>,
}

impl NodeBuf {
    fn is_leaf(&self) -> bool {
        self.header.flags & FLAG_LEAF != 0
    }
    fn is_root(&self) -> bool {
        self.header.flags & FLAG_ROOT != 0
    }
}

struct Tree {
    leaf_specs: Vec<ColSpec>,
    inner_specs: Vec<ColSpec>,
    policy: SplitPolicy,
    /// index trees compare the key column; data trees compare row ids
    keyed: bool,
}

/// The engine's in-memory free-cluster list (`aP.ah`, a .NET `Dictionary<ulong, block>`):
/// freed extent blocks are reused only by a request for exactly the same page count, scanning
/// in dictionary order (insertion order, with removed slots reused by later adds). It is not
/// persisted, so blocks still free when the session ends are simply orphaned.
#[derive(Default)]
struct FreeList {
    slots: Vec<Option<(u64, usize)>>,
    free_slots: Vec<usize>,
}

impl FreeList {
    fn add(&mut self, off: u64, pages: usize) {
        if self.slots.iter().flatten().any(|(o, _)| *o == off) {
            return;
        }
        match self.free_slots.pop() {
            Some(i) => self.slots[i] = Some((off, pages)),
            None => self.slots.push(Some((off, pages))),
        }
    }
    fn take(&mut self, pages: usize) -> Option<u64> {
        let i = self.slots.iter().position(|s| matches!(s, Some((_, n)) if *n == pages))?;
        let (off, _) = self.slots[i].take()?;
        self.free_slots.push(i);
        Some(off)
    }
}

/// A write transaction over an open [`Database`] (one engine "session"). Nothing touches the
/// file until [`WriteTx::finish`] + [`apply`].
pub struct WriteTx<'a> {
    db: &'a Database,
    pages: BTreeMap<u64, Vec<u8>>,
    end: u64,
    free: FreeList,
    /// A delete emptied (and abandoned) a node. Whether the engine reuses such pages for later
    /// allocations in the same session is unverified, so inserts/updates are refused after it.
    node_abandoned: bool,
}

impl Database {
    pub fn begin_write(&self) -> WriteTx<'_> {
        WriteTx { db: self, pages: BTreeMap::new(), end: self.map.len() as u64, free: FreeList::default(), node_abandoned: false }
    }
}

/// Write the changed/new pages into the file (must be the file the Database was opened from,
/// and that Database must be dropped first).
pub fn apply(path: impl AsRef<Path>, changes: &Changes) -> Result<()> {
    let mut f = OpenOptions::new().write(true).open(path)?;
    for (off, page) in &changes.pages {
        f.seek(SeekFrom::Start(*off))?;
        f.write_all(page)?;
    }
    f.set_len(changes.new_len)?;
    f.sync_all()?;
    Ok(())
}

/// Data-tree entry order (`iT.iv` comparator): row id, then transaction id (version low 31
/// bits), then live before rollback copy. Live entries in files at rest have version 0, so the
/// live entry is the first of its row id.
fn data_key(e: &EntryData) -> (u32, u32, bool) {
    (e.row_id, e.version as u32 & 0x7fff_ffff, is_rollback_copy(e.version))
}

/// Key ordering used by VistaDB indexes for the keys in these files: culture compare that is
/// case-insensitive first (verified: zero inversions over every index of the sample), ordinal
/// as the tie-break.
pub fn key_cmp(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

impl<'a> WriteTx<'a> {
    pub fn finish(self) -> Changes {
        Changes { pages: self.pages, new_len: self.end }
    }

    fn page_size(&self) -> usize {
        self.db.page_size
    }

    fn page(&self, off: u64) -> Result<Vec<u8>> {
        match self.pages.get(&off) {
            Some(p) => Ok(p.clone()),
            None => Ok(self.db.page(off)?.to_vec()),
        }
    }

    fn alloc(&mut self, pages: usize) -> u64 {
        let off = self.end;
        self.end += (pages * self.page_size()) as u64;
        off
    }

    fn load(&self, tree: &Tree, off: u64) -> Result<NodeBuf> {
        let page = self.page(off)?;
        let node = Node::parse(&page)?;
        let specs = if node.is_leaf() { &tree.leaf_specs } else { &tree.inner_specs };
        let mut entries: Vec<EntryData> = Vec::with_capacity(node.count);
        for e in node.entries()? {
            let d = decode_stored(&page, &e, specs, entries.last())?;
            entries.push(d);
        }
        Ok(NodeBuf { off, header: node.header()?, entries })
    }

    fn specs<'t>(&self, tree: &'t Tree, n: &NodeBuf) -> &'t [ColSpec] {
        if n.is_leaf() { &tree.leaf_specs } else { &tree.inner_specs }
    }

    /// Serialize; `None` if the node exceeds capacity (or the page).
    fn encode(&self, tree: &Tree, n: &NodeBuf) -> Option<Vec<u8>> {
        let page = encode_node(self.page_size(), &n.header, &n.entries, self.specs(tree, n))?;
        let used = u16::from_le_bytes([page[42], page[43]]) as usize;
        (used <= self.page_size() - NODE_RESERVED || n.entries.len() <= 3).then_some(page)
    }

    fn cmp_entries(&self, tree: &Tree, a: &EntryData, b: &EntryData) -> Ordering {
        if tree.keyed {
            match (a.cols.first(), b.cols.first()) {
                (Some(Stored::Str(x)), Some(Stored::Str(y))) => key_cmp(x, y).then(a.row_id.cmp(&b.row_id)),
                _ => a.row_id.cmp(&b.row_id),
            }
        } else {
            data_key(a).cmp(&data_key(b))
        }
    }

    /// Separator entry for a child: copy of its first entry (key columns for indexes, none for
    /// data trees) pointing at the child page.
    fn separator(&self, tree: &Tree, first: &EntryData, child: u64) -> EntryData {
        let cols = if tree.keyed { first.cols.iter().take(tree.inner_specs.len()).cloned().collect() } else { Vec::new() };
        EntryData { row_id: first.row_id, child: Some(child), version: first.version, bitmap: first.bitmap.clone(), cols }
    }

    /// Insert an entry into a tree (root never moves).
    fn tree_insert(&mut self, tree: &Tree, root: u64, entry: EntryData) -> Result<()> {
        // descend, remembering (node, child index) for every interior level
        let mut path: Vec<(u64, usize)> = Vec::new();
        let mut off = root;
        loop {
            let n = self.load(tree, off)?;
            if n.is_leaf() {
                break;
            }
            let idx = n
                .entries
                .iter()
                .rposition(|e| self.cmp_entries(tree, e, &entry) != Ordering::Greater)
                .unwrap_or(0);
            path.push((off, idx));
            off = n.entries[idx].child.ok_or(Error::Corrupt("interior entry without child"))?;
        }
        let mut leaf = self.load(tree, off)?;
        let pos = leaf.entries.iter().position(|e| self.cmp_entries(tree, e, &entry) == Ordering::Greater).unwrap_or(leaf.entries.len());
        leaf.entries.insert(pos, entry);
        if pos == 0 {
            self.update_separators(tree, &path, &leaf)?;
        }
        self.flush(tree, leaf, &path)
    }

    /// New first entry in a non-root node: refresh the separator(s) above it.
    fn update_separators(&mut self, tree: &Tree, path: &[(u64, usize)], child: &NodeBuf) -> Result<()> {
        let mut first = child.entries[0].clone();
        let mut child_off = child.off;
        for &(poff, idx) in path.iter().rev() {
            let mut p = self.load(tree, poff)?;
            p.entries[idx] = self.separator(tree, &first, child_off);
            let page = self.encode(tree, &p).ok_or(Error::Corrupt("separator update overflow"))?;
            self.pages.insert(poff, page);
            if idx != 0 {
                break;
            }
            first = p.entries[0].clone();
            child_off = poff;
        }
        Ok(())
    }

    /// Write a node, splitting (recursively, engine order) while it does not fit.
    fn flush(&mut self, tree: &Tree, node: NodeBuf, path: &[(u64, usize)]) -> Result<()> {
        if let Some(page) = self.encode(tree, &node) {
            self.pages.insert(node.off, page);
            return Ok(());
        }
        self.split(tree, node, path)
    }

    fn split(&mut self, tree: &Tree, mut node: NodeBuf, path: &[(u64, usize)]) -> Result<()> {
        let mut path = path.to_vec();
        if node.is_root() {
            // move everything into a new child; the root becomes an interior node over it
            let child_off = self.alloc(1);
            let child = NodeBuf {
                off: child_off,
                header: NodeHeader { version: node.header.version, flags: node.header.flags & FLAG_LEAF, left: NONE, right: NONE },
                entries: std::mem::take(&mut node.entries),
            };
            node.header.flags = FLAG_ROOT;
            node.entries = vec![self.separator(tree, &child.entries[0], child_off)];
            let page = self.encode(tree, &node).ok_or(Error::Corrupt("root rewrite overflow"))?;
            self.pages.insert(node.off, page);
            path.push((node.off, 0));
            node = child;
        }
        let &(parent_off, idx) = path.last().ok_or(Error::Corrupt("split without parent"))?;
        let new_off = self.alloc(1);
        let keep = tree.policy.keep(node.entries.len()).max(1);
        let moved = node.entries.split_off(keep);
        let old_right = node.header.right;
        let new = NodeBuf {
            off: new_off,
            header: NodeHeader { version: node.header.version, flags: node.header.flags & FLAG_LEAF, left: node.off, right: old_right },
            entries: moved,
        };
        node.header.right = new_off;
        // old right neighbour points back to the new node
        if old_right != NONE {
            let mut r = self.load(tree, old_right)?;
            r.header.left = new_off;
            let page = self.encode(tree, &r).ok_or(Error::Corrupt("neighbour rewrite overflow"))?;
            self.pages.insert(old_right, page);
        }
        // parent gets a separator right after the split node, then is re-checked
        let mut parent = self.load(tree, parent_off)?;
        let sep = self.separator(tree, &new.entries[0], new_off);
        parent.entries.insert(idx + 1, sep);
        let parent_path = &path[..path.len() - 1];
        self.flush(tree, parent, parent_path)?;
        // the split halves may still be too big (only with very large entries)
        let new_idx = self.child_index(tree, &path, new_off, idx + 1)?;
        let mut new_path = path[..path.len() - 1].to_vec();
        new_path.push(new_idx);
        self.flush(tree, new, &new_path)?;
        let node_idx = self.child_index(tree, &path, node.off, idx)?;
        let mut node_path = path[..path.len() - 1].to_vec();
        node_path.push(node_idx);
        self.flush(tree, node, &node_path)
    }

    /// After a parent split the parent page of a child may have changed; find it again.
    fn child_index(&self, tree: &Tree, path: &[(u64, usize)], child: u64, guess: usize) -> Result<(u64, usize)> {
        let (poff, _) = *path.last().unwrap();
        let p = self.load(tree, poff)?;
        if let Some(i) = p.entries.iter().position(|e| e.child == Some(child)) {
            return Ok((poff, i));
        }
        // moved to the parent's new right sibling
        let mut off = p.header.right;
        while off != NONE {
            let s = self.load(tree, off)?;
            if let Some(i) = s.entries.iter().position(|e| e.child == Some(child)) {
                return Ok((off, i));
            }
            off = s.header.right;
        }
        Ok((poff, guess))
    }

    // ------------------------------------------------------------------ values

    fn store_value(&mut self, col: &crate::Column, v: &Value) -> Result<Stored> {
        let bad = || Error::Corrupt("value does not match column type");
        Ok(match (col.ty, v) {
            (_, Value::Null) => Stored::Null,
            (ColumnType::Int, Value::Int(i)) => Stored::Int(*i as i32),
            (ColumnType::BigInt, Value::Int(i)) => Stored::BigInt(*i),
            (ColumnType::TinyInt, Value::Int(i)) => Stored::U8(*i as u8),
            (ColumnType::Bit, Value::Bool(b)) => Stored::U8(u8::from(*b)),
            (ColumnType::SmallInt, Value::Int(i)) => Stored::I16(*i as i16),
            (ColumnType::DateTime, Value::DateTime(t)) => Stored::Ticks(crate::check_ticks(*t)?),
            (ColumnType::Char | ColumnType::VarChar | ColumnType::NChar | ColumnType::NVarChar, Value::Text(s)) => {
                if col.max_len > 0 && s.encode_utf16().count() > col.max_len as usize {
                    return Err(Error::Corrupt("text longer than column max length"));
                }
                Stored::Str(s.clone())
            }
            (ColumnType::VarBinary, Value::Bytes(b)) => Stored::Bin(b.clone()),
            (ColumnType::Text | ColumnType::NText, Value::Text(s)) => Stored::Ext(self.store_ext(&col_spec(col).enc.encode(s), false)),
            (ColumnType::Image, Value::Bytes(b)) => Stored::Ext(self.store_ext(b, true)),
            _ => return Err(bad()),
        })
    }

    /// Extended value: inline if <= page/4, else written to extents. Each extent of X pages comes
    /// from the free list (exact size) or is appended; only the pages actually used are written.
    fn store_ext(&mut self, bytes: &[u8], image: bool) -> Ext {
        let p = self.page_size();
        let blob_type = image.then_some(0);
        if bytes.len() <= p / 4 {
            return Ext { inline: bytes.to_vec(), total: 0, pad: 0, is_inline: true, packed: 0, per_extent: 1, extents: 0, blob_type };
        }
        let pages = bytes.len().div_ceil(p);
        let per = pages / 4 + 1;
        let extents = pages.div_ceil(per);
        let mut inline = Vec::with_capacity(extents * 8);
        let mut chunks = bytes.chunks(p);
        let mut remaining = pages;
        for _ in 0..extents {
            let used = remaining.min(per);
            let start = match self.free.take(per) {
                Some(off) => off,
                None => self.alloc(used),
            };
            for k in 0..used {
                let mut page = vec![0u8; p];
                if let Some(c) = chunks.next() {
                    page[..c.len()].copy_from_slice(c);
                }
                self.pages.insert(start + (k * p) as u64, page);
            }
            remaining -= used;
            inline.extend_from_slice(&start.to_le_bytes());
        }
        Ext { inline, total: bytes.len() as u32, pad: 0, is_inline: false, packed: 0, per_extent: per as u16, extents: extents as u16, blob_type }
    }

    /// Release an out-of-line value's extents to the free list (`kl.Q`: per extent, the pages
    /// actually used).
    fn free_ext(&mut self, e: &Ext) {
        if e.is_inline || e.total == 0 {
            return;
        }
        let p = self.page_size() as i64;
        let per = e.per_extent as i64;
        let mut num = e.total as i64;
        for j in 0..e.extents as usize {
            num -= per * p;
            let mut used = per;
            if num < 0 {
                num = -num;
                used -= num / p;
            }
            let off = u64::from_le_bytes(e.inline[j * 8..j * 8 + 8].try_into().unwrap());
            self.free.add(off, used as usize);
        }
    }

    // ------------------------------------------------------------------ public API

    /// Insert a row. `values` are (column name, value); missing columns are NULL. Returns the
    /// new row id. Fails on a duplicate key.
    pub fn insert(&mut self, table: &str, values: &[(&str, Value)]) -> Result<u32> {
        self.check_no_abandoned()?;
        let t: &Table = self.db.table(table).ok_or(Error::Corrupt("no such table"))?;
        let t = t.clone();
        // row id + header bookkeeping
        let (hdr_page, count_at, last_at) = self.rowset_counters(t.header_offset)?;
        let count = u32_at(&hdr_page, count_at)?;
        let last = u32_at(&hdr_page, last_at)?;
        let row_id = last + 1;

        // unique key check (before any allocation); tables without indexes have no key
        check_simple_indexes(&t)?;
        if let Some(ix) = t.indexes.first() {
            let key = values
                .iter()
                .find(|(c, _)| c.eq_ignore_ascii_case(ix.key_expression.trim()))
                .and_then(|(_, v)| v.as_str())
                .ok_or(Error::Corrupt("missing key column"))?
                .to_string();
            if self.find_key(&t, &key)?.is_some() {
                return Err(Error::Duplicate(key));
            }
        }

        // columns (extents are allocated here, before any node split - engine order)
        let mut cols = Vec::with_capacity(t.columns.len());
        let mut bitmap = vec![0u8; t.columns.len().div_ceil(8)];
        for (i, c) in t.columns.iter().enumerate() {
            let v = values.iter().find(|(n, _)| n.eq_ignore_ascii_case(&c.name)).map(|(_, v)| v.clone()).unwrap_or(Value::Null);
            if matches!(v, Value::Null) && !c.allow_null {
                return Err(Error::Corrupt("NULL in a NOT NULL column"));
            }
            let s = self.store_value(c, &v)?;
            if matches!(s, Stored::Null) {
                bitmap[i / 8] |= 1 << (i % 8);
            }
            cols.push(s);
        }

        // indexes first: when an insert splits both an index leaf and the data leaf, the engine
        // (which splits while flushing at commit) allocates the index page first (oracle e12)
        for ix in &t.indexes {
            let (ci, kc) = t
                .columns
                .iter()
                .enumerate()
                .find(|(_, c)| c.name.eq_ignore_ascii_case(ix.key_expression.trim()))
                .ok_or(Error::Corrupt("index key column"))?;
            let spec = vec![col_spec(kc)];
            let tree = Tree { leaf_specs: spec.clone(), inner_specs: spec, policy: SplitPolicy::Index, keyed: true };
            let e = EntryData { row_id, child: None, version: 0, bitmap: vec![0], cols: vec![cols[ci].clone()] };
            self.tree_insert(&tree, ix.root, e)?;
        }

        // data tree
        let data_tree = data_tree(&t);
        let row = EntryData { row_id, child: None, version: 0, bitmap, cols: cols.clone() };
        self.tree_insert(&data_tree, t.root, row)?;
        // rowset header: count + last row id (raw ints in the first header row)
        let mut hp = self.page(t.header_offset)?;
        hp[count_at..count_at + 4].copy_from_slice(&(count + 1).to_le_bytes());
        hp[last_at..last_at + 4].copy_from_slice(&row_id.to_le_bytes());
        self.pages.insert(t.header_offset, hp);
        Ok(row_id)
    }

    /// Update columns of the row with primary key `key` (the table's first index). Key columns
    /// cannot change. Out-of-line values are re-stored the way the engine does it (old extents
    /// freed, then reallocated).
    pub fn update(&mut self, table: &str, key: &str, values: &[(&str, Value)]) -> Result<()> {
        let t = self.db.table(table).ok_or(Error::Corrupt("no such table"))?.clone();
        let row_id = self.find_key(&t, key)?.ok_or_else(|| Error::NotFound(key.to_string()))?;
        self.update_by_row_id(table, row_id, values)
    }

    /// Update columns of the row with row id `row_id` (see [`Row::row_id`](crate::Row)); works on
    /// tables without indexes. Index key columns cannot change. The live entry is re-encoded in
    /// place with version 0, which is what the engine writes outside a transaction (`BC.BB.w`
    /// with transaction id 0); rollback copies of the row are left alone (never visible).
    pub fn update_by_row_id(&mut self, table: &str, row_id: u32, values: &[(&str, Value)]) -> Result<()> {
        self.check_no_abandoned()?;
        let t = self.db.table(table).ok_or(Error::Corrupt("no such table"))?.clone();
        check_simple_indexes(&t)?;
        let tree = data_tree(&t);
        let (path, mut leaf, pos) = self.locate_row(&tree, t.root, row_id)?;
        for (name, v) in values {
            let (ci, c) = t.columns.iter().enumerate().find(|(_, c)| c.name.eq_ignore_ascii_case(name)).ok_or(Error::Corrupt("no such column"))?;
            if is_index_key(&t, ci) {
                return Err(Error::Corrupt("key columns cannot be updated"));
            }
            if matches!(v, Value::Null) && !c.allow_null {
                return Err(Error::Corrupt("NULL in a NOT NULL column"));
            }
            if let Stored::Ext(old) = &leaf.entries[pos].cols[ci] {
                let old = old.clone();
                self.free_ext(&old);
            }
            let s = self.store_value(c, v)?;
            let e = &mut leaf.entries[pos];
            if matches!(s, Stored::Null) {
                e.bitmap[ci / 8] |= 1 << (ci % 8);
            } else {
                e.bitmap[ci / 8] &= !(1 << (ci % 8));
            }
            e.cols[ci] = s;
        }
        self.flush(&tree, leaf, &path)
    }

    /// Descend to the live entry of `row_id`: (path, leaf, position in the leaf).
    fn locate_row(&self, tree: &Tree, root: u64, row_id: u32) -> Result<(TreePath, NodeBuf, usize)> {
        let probe = EntryData { row_id, child: None, version: 0, bitmap: Vec::new(), cols: Vec::new() };
        let (path, leaf) = self.descend(tree, root, |e| data_key(e) <= data_key(&probe))?;
        let pos = leaf
            .entries
            .iter()
            .position(|e| e.row_id == row_id && !is_rollback_copy(e.version))
            .ok_or_else(|| Error::NotFound(format!("row id {row_id}")))?;
        Ok((path, leaf, pos))
    }

    fn check_no_abandoned(&self) -> Result<()> {
        if self.node_abandoned {
            return Err(Error::Corrupt("insert/update after a delete emptied a B-tree node: do the deletes last, or in their own transaction"));
        }
        Ok(())
    }

    /// Delete the row with primary key `key` (engine order: out-of-line values freed, then the
    /// index entries, then the data-tree entry; row count - 1).
    pub fn delete(&mut self, table: &str, key: &str) -> Result<()> {
        let t = self.db.table(table).ok_or(Error::Corrupt("no such table"))?.clone();
        let row_id = self.find_key(&t, key)?.ok_or_else(|| Error::NotFound(key.to_string()))?;
        self.delete_by_row_id(table, row_id)
    }

    /// Delete the row with row id `row_id`; works on tables without indexes. Only the live entry
    /// goes; rollback copies of the row stay (never visible), as the engine leaves them.
    pub fn delete_by_row_id(&mut self, table: &str, row_id: u32) -> Result<()> {
        let t = self.db.table(table).ok_or(Error::Corrupt("no such table"))?.clone();
        check_simple_indexes(&t)?;
        let data_tree = data_tree(&t);
        // the row (for its key columns and extents)
        let (_, leaf, pos) = self.locate_row(&data_tree, t.root, row_id)?;
        let row = leaf.entries[pos].clone();
        drop(leaf);
        for c in &row.cols {
            if let Stored::Ext(e) = c {
                self.free_ext(e);
            }
        }
        for ix in &t.indexes {
            let (ci, kc) = t
                .columns
                .iter()
                .enumerate()
                .find(|(_, c)| c.name.eq_ignore_ascii_case(ix.key_expression.trim()))
                .ok_or(Error::Corrupt("index key column"))?;
            let spec = vec![col_spec(kc)];
            let tree = Tree { leaf_specs: spec.clone(), inner_specs: spec, policy: SplitPolicy::Index, keyed: true };
            let probe = EntryData { row_id, child: None, version: 0, bitmap: vec![0], cols: vec![row.cols[ci].clone()] };
            let (path, leaf) = self.descend(&tree, ix.root, |e| self.cmp_entries(&tree, e, &probe) != Ordering::Greater)?;
            let pos = leaf.entries.iter().position(|e| e.row_id == row_id && !is_rollback_copy(e.version)).ok_or(Error::Corrupt("row not in index"))?;
            self.remove_entry(&tree, leaf, pos, &path)?;
        }
        let (path, leaf, pos) = self.locate_row(&data_tree, t.root, row_id)?;
        self.remove_entry(&data_tree, leaf, pos, &path)?;
        let (mut hp, count_at, _) = self.rowset_counters(t.header_offset)?;
        let count = u32_at(&hp, count_at)?;
        hp[count_at..count_at + 4].copy_from_slice(&(count - 1).to_le_bytes());
        self.pages.insert(t.header_offset, hp);
        Ok(())
    }

    /// Walk to the leaf: at each interior node take the last entry for which `go_right` holds.
    fn descend(&self, tree: &Tree, root: u64, go_right: impl Fn(&EntryData) -> bool) -> Result<(Vec<(u64, usize)>, NodeBuf)> {
        let mut path = Vec::new();
        let mut off = root;
        loop {
            let n = self.load(tree, off)?;
            if n.is_leaf() {
                return Ok((path, n));
            }
            let idx = n.entries.iter().rposition(&go_right).unwrap_or(0);
            path.push((off, idx));
            off = n.entries[idx].child.ok_or(Error::Corrupt("interior entry without child"))?;
        }
    }

    /// Remove entry `pos` from a node; an emptied non-root node is unlinked from its siblings and
    /// its parent (recursively) and its page left untouched.
    fn remove_entry(&mut self, tree: &Tree, mut node: NodeBuf, pos: usize, path: &[(u64, usize)]) -> Result<()> {
        if node.entries.len() > 1 || node.is_root() {
            node.entries.remove(pos);
            if node.entries.is_empty() && !node.is_leaf() {
                // The table's last rows are gone: the root (which never moves) becomes an empty
                // root leaf - the shape of every empty table in the kiosk files (flags 3, no
                // entries, no siblings). Whether the engine itself does exactly this on deleting
                // the last row is not oracle-checked; an interior node without entries is
                // unreadable (#20).
                node.header.flags = FLAG_ROOT | FLAG_LEAF;
                node.header.left = NONE;
                node.header.right = NONE;
            }
            if pos == 0 && !node.entries.is_empty() && !path.is_empty() {
                self.update_separators(tree, path, &node)?;
            }
            let page = self.encode(tree, &node).ok_or(Error::Corrupt("node rewrite overflow"))?;
            self.pages.insert(node.off, page);
            return Ok(());
        }
        self.node_abandoned = true;
        for (nb, is_left) in [(node.header.left, true), (node.header.right, false)] {
            if nb == NONE {
                continue;
            }
            let mut n = self.load(tree, nb)?;
            if is_left {
                n.header.right = node.header.right;
            } else {
                n.header.left = node.header.left;
            }
            let page = self.encode(tree, &n).ok_or(Error::Corrupt("neighbour rewrite overflow"))?;
            self.pages.insert(nb, page);
        }
        let (&(parent_off, idx), parent_path) = path.split_last().ok_or(Error::Corrupt("non-root node without parent"))?;
        let parent = self.load(tree, parent_off)?;
        self.remove_entry(tree, parent, idx, parent_path)
    }

    /// Byte offsets of the row-count and last-row-id ints in a rowset header page.
    fn rowset_counters(&self, hdr: u64) -> Result<(Vec<u8>, usize, usize)> {
        let page = self.page(hdr)?;
        let e = read_entry(&page, 0, None)?;
        // columns: [0] Int, [1] Int count, [2] SmallInt, [3] Int, [4] Int last row id
        let c = e.cols_start;
        Ok((page.clone(), c + 4, c + 14))
    }

    /// Row id for a key via the table's first index (sees uncommitted changes).
    fn find_key(&self, t: &Table, key: &str) -> Result<Option<u32>> {
        let Some(ix) = t.indexes.first() else { return Ok(None) };
        let kc = t.column(ix.key_expression.trim()).ok_or(Error::Corrupt("index key column"))?;
        let spec = vec![col_spec(kc)];
        let tree = Tree { leaf_specs: spec.clone(), inner_specs: spec, policy: SplitPolicy::Index, keyed: true };
        let mut off = ix.root;
        loop {
            let n = self.load(&tree, off)?;
            if n.is_leaf() {
                return Ok(n.entries.iter().find(|e| !is_rollback_copy(e.version) && matches!(e.cols.first(), Some(Stored::Str(s)) if s == key)).map(|e| e.row_id));
            }
            let idx = n
                .entries
                .iter()
                .rposition(|e| matches!(e.cols.first(), Some(Stored::Str(s)) if key_cmp(s, key) != Ordering::Greater))
                .unwrap_or(0);
            off = n.entries[idx].child.ok_or(Error::Corrupt("interior entry without child"))?;
        }
    }
}

fn data_tree(t: &Table) -> Tree {
    Tree { leaf_specs: t.columns.iter().map(col_spec).collect(), inner_specs: Vec::new(), policy: SplitPolicy::Data, keyed: false }
}

/// Column `ci` is an index key (index keys are single columns here; see [`check_simple_indexes`]).
fn is_index_key(t: &Table, ci: usize) -> bool {
    t.indexes.iter().any(|ix| ix.key_expression.trim().eq_ignore_ascii_case(&t.columns[ci].name))
}

/// The writer maintains single-column string indexes only (profile.data). A compound key such
/// as HALCounters `KioskFunctionCheckData` (`SampleDate;UserToken`) is refused up front.
fn check_simple_indexes(t: &Table) -> Result<()> {
    if t.indexes.iter().any(|ix| ix.key_expression.contains(';')) {
        return Err(Error::Corrupt("compound index keys are not supported by the writer"));
    }
    Ok(())
}
