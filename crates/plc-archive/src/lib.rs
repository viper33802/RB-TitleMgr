//! Native reader/writer for Redbox ProductLookupCatalog (`inventory.data`) archives.
//!
//! Layout (from the decompiled `Redbox.ProductLookupCatalog.dll`, all little-endian):
//! ```text
//! header (312 bytes)
//!   0   8  "<~look~>"
//!   8   1  version (0)
//!   9   1  flags
//!   10  32 origin machine name, ASCII, left-padded with spaces
//!   42  14 created-on "yyyyMMddHHmmss" (UTC)
//!   56  256 zero
//! records (18 bytes each), sorted ascending by barcode string
//!   0   1  count of leading '0' characters in the barcode
//!   1   8  u64 numeric value of the remaining digits
//!   9   4  u32 TitleId
//!   13  1  u8  status code (InventoryStatusCode)
//!   14  4  u32 TotalRentalCount
//! ```
//! Barcodes are digit strings; the original compares them with `string.CompareTo`, which for
//! digit-only strings matches ordinal byte order (used here).

use std::{
    cmp::Ordering,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use memmap2::Mmap;

pub const HEADER_LEN: usize = 312;
pub const RECORD_LEN: usize = 18;
const MAGIC: &[u8; 8] = b"<~look~>";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a ProductLookupCatalog archive")]
    BadMagic,
    #[error("unsupported archive version {0}")]
    BadVersion(u8),
    #[error("file size is not header + whole records")]
    BadLength,
    #[error("barcode {0:?} is not a natural number")]
    BadBarcode(String),
    #[error("barcode {0} already exists")]
    Duplicate(String),
    #[error("barcode {0} not found")]
    NotFound(String),
}
pub type Result<T> = std::result::Result<T, Error>;

/// `Redbox.ProductLookupCatalog.InventoryStatusCode`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusCode {
    Known,
    WrongTitle,
    Damaged,
    Thinned,
    Pr1,
    Pr2,
    Fraud,
    Rebalancing,
    Redeployment,
    Other(u8),
}

impl StatusCode {
    pub fn from_u8(v: u8) -> Self {
        use StatusCode::*;
        match v {
            0 => Known,
            1 => WrongTitle,
            2 => Damaged,
            3 => Thinned,
            4 => Pr1,
            5 => Pr2,
            6 => Fraud,
            7 => Rebalancing,
            8 => Redeployment,
            o => Other(o),
        }
    }
    pub fn to_u8(self) -> u8 {
        use StatusCode::*;
        match self {
            Known => 0,
            WrongTitle => 1,
            Damaged => 2,
            Thinned => 3,
            Pr1 => 4,
            Pr2 => 5,
            Fraud => 6,
            Rebalancing => 7,
            Redeployment => 8,
            Other(o) => o,
        }
    }
    pub fn name(self) -> &'static str {
        use StatusCode::*;
        match self {
            Known => "Known",
            WrongTitle => "WrongTitle",
            Damaged => "Damaged",
            Thinned => "Thinned",
            Pr1 => "PR1",
            Pr2 => "PR2",
            Fraud => "Fraud",
            Rebalancing => "Rebalancing",
            Redeployment => "Redeployment",
            Other(_) => "Other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub barcode: String,
    pub title_id: u32,
    pub code: StatusCode,
    pub total_rental_count: u32,
}

impl Inventory {
    pub fn encode(&self) -> Result<[u8; RECORD_LEN]> {
        let (prefix, value) = compress_barcode(&self.barcode)?;
        let mut r = [0u8; RECORD_LEN];
        r[0] = prefix;
        r[1..9].copy_from_slice(&value.to_le_bytes());
        r[9..13].copy_from_slice(&self.title_id.to_le_bytes());
        r[13] = self.code.to_u8();
        r[14..18].copy_from_slice(&self.total_rental_count.to_le_bytes());
        Ok(r)
    }
    pub fn decode(r: &[u8]) -> Self {
        Inventory {
            barcode: decompress_barcode(r[0], u64::from_le_bytes(r[1..9].try_into().unwrap())),
            title_id: u32::from_le_bytes(r[9..13].try_into().unwrap()),
            code: StatusCode::from_u8(r[13]),
            total_rental_count: u32::from_le_bytes(r[14..18].try_into().unwrap()),
        }
    }
}

pub fn decompress_barcode(prefix: u8, value: u64) -> String {
    let mut s = "0".repeat(prefix as usize);
    s.push_str(&value.to_string());
    s
}

/// Same rule as the original: count leading zeros (keeping at least one digit), parse the rest.
pub fn compress_barcode(barcode: &str) -> Result<(u8, u64)> {
    if barcode.is_empty() || !barcode.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadBarcode(barcode.to_string()));
    }
    let mut zeros = barcode.bytes().take_while(|&b| b == b'0').count();
    if zeros == barcode.len() {
        zeros -= 1;
    }
    let value = barcode[zeros..].parse::<u64>().map_err(|_| Error::BadBarcode(barcode.to_string()))?;
    Ok((zeros as u8, value))
}

#[derive(Debug, Clone)]
pub struct Header {
    pub version: u8,
    pub flags: u8,
    pub origin_machine: String,
    pub created_on: String,
}

/// Read-only, memory-mapped view of an archive.
pub struct Archive {
    path: PathBuf,
    map: Mmap,
}

impl Archive {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        // SAFETY: read-only mapping; do not truncate the file while the Archive lives.
        let map = unsafe { Mmap::map(&file)? };
        if map.len() < HEADER_LEN || &map[..8] != MAGIC {
            return Err(Error::BadMagic);
        }
        if map[8] != 0 {
            return Err(Error::BadVersion(map[8]));
        }
        if !(map.len() - HEADER_LEN).is_multiple_of(RECORD_LEN) {
            return Err(Error::BadLength);
        }
        Ok(Archive { path, map })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn header(&self) -> Header {
        Header {
            version: self.map[8],
            flags: self.map[9],
            origin_machine: String::from_utf8_lossy(&self.map[10..42]).trim().to_string(),
            created_on: String::from_utf8_lossy(&self.map[42..56]).to_string(),
        }
    }

    pub fn len(&self) -> u64 {
        ((self.map.len() - HEADER_LEN) / RECORD_LEN) as u64
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn rec(&self, i: u64) -> &[u8] {
        let o = HEADER_LEN + i as usize * RECORD_LEN;
        &self.map[o..o + RECORD_LEN]
    }

    pub fn get(&self, i: u64) -> Option<Inventory> {
        (i < self.len()).then(|| Inventory::decode(self.rec(i)))
    }

    /// Records `[start, start+count)` clamped to the archive (for paged views).
    pub fn range(&self, start: u64, count: u64) -> Vec<Inventory> {
        let end = (start + count).min(self.len());
        (start.min(end)..end).map(|i| Inventory::decode(self.rec(i))).collect()
    }

    fn barcode_cmp(&self, i: u64, barcode: &str) -> Ordering {
        let r = self.rec(i);
        let s = decompress_barcode(r[0], u64::from_le_bytes(r[1..9].try_into().unwrap()));
        s.as_str().cmp(barcode)
    }

    /// Binary search: `Ok(index)` if found, `Err(insertion index)` otherwise.
    pub fn search(&self, barcode: &str) -> std::result::Result<u64, u64> {
        let (mut lo, mut hi) = (0u64, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.barcode_cmp(mid, barcode) {
                Ordering::Less => lo = mid + 1,
                Ordering::Greater => hi = mid,
                Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }

    pub fn find(&self, barcode: &str) -> Option<(u64, Inventory)> {
        self.search(barcode).ok().map(|i| (i, Inventory::decode(self.rec(i))))
    }

    /// All records for a title (linear scan; ~25M records takes well under a second).
    pub fn find_by_title(&self, title_id: u32) -> Vec<(u64, Inventory)> {
        let tid = title_id.to_le_bytes();
        (0..self.len())
            .filter(|&i| self.rec(i)[9..13] == tid)
            .map(|i| (i, Inventory::decode(self.rec(i))))
            .collect()
    }

    /// Record count per TitleId (one pass over the archive).
    pub fn title_counts(&self) -> std::collections::HashMap<u32, u64> {
        let mut m = std::collections::HashMap::new();
        for i in 0..self.len() {
            *m.entry(u32::from_le_bytes(self.rec(i)[9..13].try_into().unwrap())).or_insert(0) += 1;
        }
        m
    }

    /// All records whose TitleId is in `ids` (one pass over the archive).
    pub fn find_by_titles(&self, ids: &std::collections::HashSet<u32>, limit: usize) -> (Vec<(u64, Inventory)>, u64) {
        let mut out = Vec::new();
        let mut total = 0u64;
        for i in 0..self.len() {
            let r = self.rec(i);
            if ids.contains(&u32::from_le_bytes(r[9..13].try_into().unwrap())) {
                total += 1;
                if out.len() < limit {
                    out.push((i, Inventory::decode(r)));
                }
            }
        }
        (out, total)
    }

    /// Records whose barcode starts with `prefix` (contiguous because the archive is sorted).
    pub fn find_by_barcode_prefix(&self, prefix: &str, limit: usize) -> (Vec<(u64, Inventory)>, u64) {
        let start = match self.search(prefix) {
            Ok(i) => {
                // step back over duplicates of an exact match
                let mut i = i;
                while i > 0 && Inventory::decode(self.rec(i - 1)).barcode == prefix {
                    i -= 1;
                }
                i
            }
            Err(i) => i,
        };
        let mut out = Vec::new();
        let mut total = 0u64;
        let mut i = start;
        while i < self.len() {
            let r = Inventory::decode(self.rec(i));
            if !r.barcode.starts_with(prefix) {
                break;
            }
            total += 1;
            if out.len() < limit {
                out.push((i, r));
            }
            i += 1;
        }
        (out, total)
    }

    /// Smallest barcode >= `start` that is not in the archive (same digit width as `start`).
    pub fn next_free_barcode(&self, start: &str) -> Result<String> {
        let width = start.len();
        let (_, mut v) = compress_barcode(start)?;
        loop {
            let candidate = format!("{v:0width$}");
            if self.search(&candidate).is_err() {
                return Ok(candidate);
            }
            v += 1;
        }
    }

    /// Check the sort invariant (non-decreasing; Redbox's own files contain a few exact
    /// duplicate barcodes). Returns the duplicate indexes (second occurrence) on success,
    /// or the first out-of-order index.
    pub fn verify_sorted(&self) -> std::result::Result<Vec<u64>, u64> {
        let mut prev: Option<String> = None;
        let mut dups = Vec::new();
        for i in 0..self.len() {
            let b = Inventory::decode(self.rec(i)).barcode;
            match prev.as_deref().map(|p| p.cmp(b.as_str())) {
                Some(Ordering::Greater) => return Err(i),
                Some(Ordering::Equal) => dups.push(i),
                _ => {}
            }
            prev = Some(b);
        }
        Ok(dups)
    }
}

/// Insert a record keeping barcode order (shifts the tail by one record, like the legacy app).
/// The archive must not be memory-mapped elsewhere while this runs.
pub fn insert(path: impl AsRef<Path>, inv: &Inventory) -> Result<u64> {
    let at = {
        let a = Archive::open(&path)?;
        match a.search(&inv.barcode) {
            Ok(_) => return Err(Error::Duplicate(inv.barcode.clone())),
            Err(at) => at,
        }
    };
    let rec = inv.encode()?;
    let mut f = OpenOptions::new().read(true).write(true).open(&path)?;
    let len = f.metadata()?.len();
    let pos = (HEADER_LEN + at as usize * RECORD_LEN) as u64;
    // move [pos, len) up by RECORD_LEN, back to front, in 1 MiB chunks
    let mut buf = vec![0u8; 1 << 20];
    let mut end = len;
    while end > pos {
        let n = (end - pos).min(buf.len() as u64);
        let start = end - n;
        f.seek(SeekFrom::Start(start))?;
        f.read_exact(&mut buf[..n as usize])?;
        f.seek(SeekFrom::Start(start + RECORD_LEN as u64))?;
        f.write_all(&buf[..n as usize])?;
        end = start;
    }
    f.seek(SeekFrom::Start(pos))?;
    f.write_all(&rec)?;
    f.sync_all()?;
    Ok(at)
}

/// Overwrite TitleId / status / rental count of an existing barcode in place.
pub fn update(path: impl AsRef<Path>, inv: &Inventory) -> Result<u64> {
    let at = Archive::open(&path)?.search(&inv.barcode).map_err(|_| Error::NotFound(inv.barcode.clone()))?;
    let mut f = OpenOptions::new().write(true).open(&path)?;
    f.seek(SeekFrom::Start((HEADER_LEN + at as usize * RECORD_LEN) as u64))?;
    f.write_all(&inv.encode()?)?;
    f.sync_all()?;
    Ok(at)
}

/// Remove a barcode (shifts the tail down and truncates).
pub fn remove(path: impl AsRef<Path>, barcode: &str) -> Result<u64> {
    let at = Archive::open(&path)?.search(barcode).map_err(|_| Error::NotFound(barcode.to_string()))?;
    let mut f = OpenOptions::new().read(true).write(true).open(&path)?;
    let len = f.metadata()?.len();
    let mut src = (HEADER_LEN + (at as usize + 1) * RECORD_LEN) as u64;
    let mut buf = vec![0u8; 1 << 20];
    while src < len {
        let n = (len - src).min(buf.len() as u64);
        f.seek(SeekFrom::Start(src))?;
        f.read_exact(&mut buf[..n as usize])?;
        f.seek(SeekFrom::Start(src - RECORD_LEN as u64))?;
        f.write_all(&buf[..n as usize])?;
        src += n;
    }
    f.set_len(len - RECORD_LEN as u64)?;
    f.sync_all()?;
    Ok(at)
}

/// Result of [`rewrite`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RewriteReport {
    pub inserted: u64,
    pub updated: u64,
    pub records: u64,
}

/// Write a copy of `src` to `dst` with `upserts` applied: a barcode that exists has every
/// matching record replaced (Redbox files contain a few exact duplicates); a new barcode is
/// inserted in sort order. One sequential pass of raw copies, so a 25.8M-record archive takes
/// about as long as copying the file. `dst` is created or truncated and synced; the caller
/// verifies it and renames it over `src`. Later upserts for the same barcode win.
pub fn rewrite(src: impl AsRef<Path>, dst: impl AsRef<Path>, upserts: &[Inventory]) -> Result<RewriteReport> {
    let a = Archive::open(&src)?;
    let n = a.len();
    let mut last: std::collections::BTreeMap<&str, &Inventory> = std::collections::BTreeMap::new();
    for u in upserts {
        last.insert(u.barcode.as_str(), u);
    }
    let mut inserts: Vec<(u64, [u8; RECORD_LEN])> = Vec::new();
    let mut updates: Vec<(u64, [u8; RECORD_LEN])> = Vec::new();
    for (b, u) in &last {
        let rec = u.encode()?;
        match a.search(b) {
            Ok(i) => {
                let mut lo = i;
                while lo > 0 && a.barcode_cmp(lo - 1, b) == Ordering::Equal {
                    lo -= 1;
                }
                let mut hi = i + 1;
                while hi < n && a.barcode_cmp(hi, b) == Ordering::Equal {
                    hi += 1;
                }
                updates.extend((lo..hi).map(|j| (j, rec)));
            }
            Err(at) => inserts.push((at, rec)),
        }
    }
    // BTreeMap order = barcode order, so inserts at the same position are already sorted
    inserts.sort_by_key(|x| x.0);
    updates.sort_by_key(|x| x.0);
    let off = |i: u64| HEADER_LEN + i as usize * RECORD_LEN;
    let file = File::create(&dst)?;
    let mut w = std::io::BufWriter::with_capacity(8 << 20, file);
    w.write_all(&a.map[..HEADER_LEN])?;
    let (mut ins, mut upd) = (inserts.iter().peekable(), updates.iter().peekable());
    let mut i = 0u64;
    loop {
        let next_ins = ins.peek().map(|x| x.0).unwrap_or(u64::MAX);
        let next_upd = upd.peek().map(|x| x.0).unwrap_or(u64::MAX);
        let stop = next_ins.min(next_upd).min(n);
        if stop > i {
            w.write_all(&a.map[off(i)..off(stop)])?;
            i = stop;
        }
        if next_ins == i {
            w.write_all(&ins.next().unwrap().1)?;
            continue;
        }
        if i == n {
            break;
        }
        if next_upd == i {
            w.write_all(&upd.next().unwrap().1)?;
            i += 1;
        }
    }
    let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    f.sync_all()?;
    Ok(RewriteReport { inserted: inserts.len() as u64, updated: updates.len() as u64, records: n + inserts.len() as u64 })
}

/// Write a copy of `src` to `dst` passing every record through `f`, which may change it in
/// place (barcode bytes must not change, so the sort order is kept) and returns whether it did.
/// Returns the number of changed records. Used for whole-file maintenance (statuses, counts).
pub fn rewrite_each(src: impl AsRef<Path>, dst: impl AsRef<Path>, mut f: impl FnMut(&mut Inventory) -> bool) -> Result<u64> {
    let a = Archive::open(&src)?;
    let file = File::create(&dst)?;
    let mut w = std::io::BufWriter::with_capacity(8 << 20, file);
    w.write_all(&a.map[..HEADER_LEN])?;
    let mut changed = 0u64;
    for i in 0..a.len() {
        let raw = a.rec(i);
        let mut inv = Inventory::decode(raw);
        let before = inv.barcode.clone();
        if f(&mut inv) {
            if inv.barcode != before {
                return Err(Error::BadBarcode(format!("{before}: barcodes cannot be changed by rewrite_each")));
            }
            w.write_all(&inv.encode()?)?;
            changed += 1;
        } else {
            w.write_all(raw)?;
        }
    }
    let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    f.sync_all()?;
    Ok(changed)
}

/// Writes the barcode digits of a raw record into `buf` without allocating; returns the digits.
fn raw_barcode<'a>(r: &[u8], buf: &'a mut [u8; 280]) -> &'a [u8] {
    let zeros = r[0] as usize;
    let mut v = u64::from_le_bytes(r[1..9].try_into().unwrap());
    let mut tail = [0u8; 20];
    let mut n = 0;
    loop {
        tail[19 - n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    buf[..zeros].fill(b'0');
    buf[zeros..zeros + n].copy_from_slice(&tail[20 - n..]);
    &buf[..zeros + n]
}

fn raw_cmp(a: &[u8], b: &[u8]) -> Ordering {
    let (mut x, mut y) = ([0u8; 280], [0u8; 280]);
    raw_barcode(a, &mut x).cmp(raw_barcode(b, &mut y))
}

impl Archive {
    /// Records that sit below the record before them (0 for a sorted file).
    pub fn count_out_of_order(&self) -> (u64, Vec<String>) {
        let mut n = 0;
        let mut sample = Vec::new();
        for i in 1..self.len() {
            if raw_cmp(self.rec(i - 1), self.rec(i)) == Ordering::Greater {
                n += 1;
                if sample.len() < 8 {
                    sample.push(Inventory::decode(self.rec(i)).barcode);
                }
            }
        }
        (n, sample)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SortReport {
    pub records: u64,
    /// Records whose position changed.
    pub moved: u64,
}

/// Write `src` to `dst` with its records in barcode order (stable, so duplicates keep their
/// relative order). Same header, same records. Nearly sorted files sort in about linear time.
pub fn sort_rewrite(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> Result<SortReport> {
    let a = Archive::open(&src)?;
    let n = a.len();
    let mut idx: Vec<u32> = (0..u32::try_from(n).map_err(|_| Error::BadLength)?).collect();
    idx.sort_by(|&x, &y| raw_cmp(a.rec(x as u64), a.rec(y as u64)));
    let moved = idx.iter().enumerate().filter(|&(i, &j)| i as u32 != j).count() as u64;
    let file = File::create(&dst)?;
    let mut w = std::io::BufWriter::with_capacity(8 << 20, file);
    w.write_all(&a.map[..HEADER_LEN])?;
    for &j in &idx {
        w.write_all(a.rec(j as u64))?;
    }
    let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    f.sync_all()?;
    Ok(SortReport { records: n, moved })
}

/// Create an empty archive (header only), like `Archive.Create`.
pub fn create(path: impl AsRef<Path>, origin_machine: &str, created_on_utc: &str) -> Result<()> {
    let mut h = vec![0u8; HEADER_LEN];
    h[..8].copy_from_slice(MAGIC);
    let m: String = origin_machine.chars().take(32).collect();
    let padded = format!("{m:>32}");
    h[10..42].copy_from_slice(padded.as_bytes());
    let c = created_on_utc.as_bytes();
    h[42..42 + c.len().min(14)].copy_from_slice(&c[..c.len().min(14)]);
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(&h)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(b: &str, t: u32) -> Inventory {
        Inventory { barcode: b.into(), title_id: t, code: StatusCode::Known, total_rental_count: 0 }
    }

    #[test]
    fn rewrite_upserts() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("inv.data");
        create(&p, "TESTBOX", "20261123000000").unwrap();
        for (b, t) in [("0100", 1), ("0200", 2), ("0200", 2), ("0300", 3)] {
            // duplicate 0200 like Redbox's own files (insert refuses duplicates, so append raw)
            let mut f = OpenOptions::new().append(true).open(&p).unwrap();
            f.write_all(&inv(b, t).encode().unwrap()).unwrap();
        }
        let out = dir.path().join("out.data");
        let edits = [
            inv("0050", 9),                                                    // before the first
            inv("0250", 8),                                                    // middle
            inv("0400", 7),                                                    // after the last
            Inventory { code: StatusCode::Known, total_rental_count: 0, ..inv("0200", 5) }, // dup update
            inv("0100", 6),
            inv("0100", 4),                                                    // last one wins
        ];
        let r = rewrite(&p, &out, &edits).unwrap();
        assert_eq!(r, RewriteReport { inserted: 3, updated: 3, records: 7 });
        let a = Archive::open(&out).unwrap();
        let got: Vec<(String, u32)> = a.range(0, 10).into_iter().map(|x| (x.barcode, x.title_id)).collect();
        let want: Vec<(String, u32)> =
            [("0050", 9), ("0100", 4), ("0200", 5), ("0200", 5), ("0250", 8), ("0300", 3), ("0400", 7)].iter().map(|(b, t)| (b.to_string(), *t)).collect();
        assert_eq!(got, want);
        assert_eq!(a.verify_sorted(), Ok(vec![3]));
        assert_eq!(a.header().origin_machine, "TESTBOX");
        // no edits = identical copy
        let same = dir.path().join("same.data");
        rewrite(&p, &same, &[]).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&same).unwrap());
    }

    #[test]
    fn sort_rewrite_fixes_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("inv.data");
        create(&p, "TESTBOX", "20261123000000").unwrap();
        // "10" sorts before "9" (ordinal), leading zeros sort first; duplicates keep their order
        let recs = [("200000032", 1), ("0079", 2), ("9", 3), ("10", 4), ("200000032", 5), ("00", 6), ("0", 7)];
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        for (b, t) in recs {
            f.write_all(&inv(b, t).encode().unwrap()).unwrap();
        }
        drop(f);
        let a = Archive::open(&p).unwrap();
        assert!(a.verify_sorted().is_err());
        assert_eq!(a.count_out_of_order().0, 4);
        let out = dir.path().join("out.data");
        let r = sort_rewrite(&p, &out).unwrap();
        assert_eq!(r.records, 7);
        let o = Archive::open(&out).unwrap();
        let got: Vec<(String, u32)> = o.range(0, 10).into_iter().map(|x| (x.barcode, x.title_id)).collect();
        let want: Vec<(String, u32)> =
            [("0", 7), ("00", 6), ("0079", 2), ("10", 4), ("200000032", 1), ("200000032", 5), ("9", 3)].iter().map(|(b, t)| (b.to_string(), *t)).collect();
        assert_eq!(got, want);
        assert_eq!(o.verify_sorted(), Ok(vec![5]));
        assert_eq!(o.count_out_of_order().0, 0);
        // a sorted file comes out byte-identical
        let again = dir.path().join("again.data");
        assert_eq!(sort_rewrite(&out, &again).unwrap().moved, 0);
        assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&again).unwrap());
    }

    #[test]
    fn rewrite_each_changes_fields() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("inv.data");
        create(&p, "T", "20261123000000").unwrap();
        for (b, t) in [("0100", 1), ("0200", 2), ("0300", 3)] {
            insert(&p, &Inventory { code: StatusCode::Thinned, total_rental_count: 9, ..inv(b, t) }).unwrap();
        }
        let out = dir.path().join("out.data");
        let n = rewrite_each(&p, &out, |r| {
            if r.title_id == 2 {
                r.code = StatusCode::Known;
                r.total_rental_count = 0;
                true
            } else {
                false
            }
        })
        .unwrap();
        assert_eq!(n, 1);
        let a = Archive::open(&out).unwrap();
        assert_eq!(a.find("0200").unwrap().1, inv("0200", 2));
        assert_eq!(a.find("0100").unwrap().1.code, StatusCode::Thinned);
        assert!(rewrite_each(&p, &out, |r| {
            r.barcode = "9".into();
            true
        })
        .is_err());
    }

    #[test]
    fn barcode_compression_roundtrip() {
        for b in ["0000000097226165", "0", "000", "123", "18446744073709551615"] {
            let (p, v) = compress_barcode(b).unwrap();
            assert_eq!(decompress_barcode(p, v), b);
        }
        assert!(compress_barcode("12a").is_err());
        assert_eq!(compress_barcode("000").unwrap(), (2, 0));
    }

    #[test]
    fn insert_update_remove_keep_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("inv.data");
        create(&p, "TESTBOX", "20261123000000").unwrap();
        for (b, t) in [("0300", 3), ("0100", 1), ("0200", 2), ("0150", 9)] {
            insert(&p, &inv(b, t)).unwrap();
        }
        let a = Archive::open(&p).unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(a.verify_sorted(), Ok(vec![]));
        assert_eq!(a.header().origin_machine, "TESTBOX");
        assert_eq!(a.find("0150").unwrap().1.title_id, 9);
        assert_eq!(a.next_free_barcode("0100").unwrap(), "0101");
        drop(a);
        assert!(matches!(insert(&p, &inv("0200", 5)), Err(Error::Duplicate(_))));
        update(&p, &Inventory { code: StatusCode::Damaged, ..inv("0200", 7) }).unwrap();
        remove(&p, "0100").unwrap();
        let a = Archive::open(&p).unwrap();
        assert_eq!(a.range(0, 10).iter().map(|r| r.barcode.as_str()).collect::<Vec<_>>(), ["0150", "0200", "0300"]);
        assert_eq!(a.find("0200").unwrap().1, Inventory { code: StatusCode::Damaged, ..inv("0200", 7) });
        drop(a);
        insert(&p, &inv("0201", 7)).unwrap();
        insert(&p, &inv("1000", 8)).unwrap();
        let a = Archive::open(&p).unwrap();
        let (hits, total) = a.find_by_barcode_prefix("020", 10);
        assert_eq!((hits.iter().map(|h| h.1.barcode.as_str()).collect::<Vec<_>>(), total), (vec!["0200", "0201"], 2));
        let (hits, total) = a.find_by_titles(&[7u32].into_iter().collect(), 1);
        assert_eq!((hits.len(), total), (1, 2));
    }
}
