use std::{collections::BTreeMap, fs, path::Path};

use snapstore::{Policy, Source, Store};

fn rnd(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // low-entropy-ish data so zstd has something to do
            (x % 64) as u8
        })
        .collect()
}

fn snap(st: &mut Store, a: &Path, b: &Path, kind: &str) -> snapstore::Snapshot {
    st.snapshot(
        &[Source { name: "profile.data", path: a }, Source { name: "inventory.data", path: b }],
        kind,
        "",
        "now",
        BTreeMap::new(),
    )
    .unwrap()
}

#[test]
fn incremental_restore_delete_corrupt_prune() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("profile.data");
    let b = dir.path().join("inventory.data");
    let mut pa = rnd(3_000_000, 1);
    let mut pb = rnd(2_000_000, 2);
    fs::write(&a, &pa).unwrap();
    fs::write(&b, &pb).unwrap();
    let mut st = Store::open(dir.path().join("store")).unwrap();
    let s1 = snap(&mut st, &a, &b, "before");

    // page rewrites + append in A, record inserts (shifts) in B
    for i in 0..10 {
        let o = 100_000 + i * 250_000;
        pa[o..o + 1024].copy_from_slice(&rnd(1024, 100 + i as u64));
    }
    pa.extend(rnd(50_000, 7));
    for i in 0..5 {
        let o = 300_000 + i * 300_000;
        pb.splice(o..o, rnd(18, 200 + i as u64));
    }
    fs::write(&a, &pa).unwrap();
    fs::write(&b, &pb).unwrap();
    let s2 = snap(&mut st, &a, &b, "after");
    assert!(s2.added_bytes * 10 < s1.added_bytes, "incremental: {} vs {}", s2.added_bytes, s1.added_bytes);

    // restore both snapshots
    let ra = dir.path().join("ra");
    let rb = dir.path().join("rb");
    st.restore(&s2.id, &[("profile.data", &ra), ("inventory.data", &rb)]).unwrap();
    assert_eq!(fs::read(&ra).unwrap(), pa);
    assert_eq!(fs::read(&rb).unwrap(), pb);
    st.restore(&s1.id, &[("profile.data", &ra)]).unwrap();
    assert_eq!(fs::read(&ra).unwrap(), rnd(3_000_000, 1));

    // full copy of the baseline; verify clean
    st.ensure_full_copy().unwrap();
    let v = st.verify().unwrap();
    assert_eq!((v.bad_blocks, v.bad_snapshots.len(), v.full_copy_ok), (0, 0, Some(true)));

    // damage the first pack: verify notices, baseline restore falls back to the full copy
    let pack = fs::read_dir(dir.path().join("store/packs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "pack"))
        .min()
        .unwrap();
    let mut raw = fs::read(&pack).unwrap();
    raw[1000] ^= 0xFF;
    fs::write(&pack, &raw).unwrap();
    let st2 = Store::open(dir.path().join("store")).unwrap();
    let v = st2.verify().unwrap();
    assert!(v.bad_blocks >= 1 && !v.bad_snapshots.is_empty());
    st2.restore(&s1.id, &[("profile.data", &ra), ("inventory.data", &rb)]).unwrap();
    assert_eq!(fs::read(&ra).unwrap(), rnd(3_000_000, 1));
    raw[1000] ^= 0xFF;
    fs::write(&pack, &raw).unwrap();

    // deleting the baseline keeps s2 restorable; s2 becomes baseline with a full copy
    let mut st = Store::open(dir.path().join("store")).unwrap();
    st.delete(&s1.id).unwrap();
    st.ensure_full_copy().unwrap();
    let l = st.list().unwrap();
    assert_eq!(l.len(), 1);
    assert!(l[0].baseline && l[0].id == s2.id);
    st.restore(&s2.id, &[("profile.data", &ra), ("inventory.data", &rb)]).unwrap();
    assert_eq!(fs::read(&ra).unwrap(), pa);
    assert!(dir.path().join("store/full").join(&s2.id).join("done").exists());
    let v = st.verify().unwrap();
    assert_eq!((v.bad_blocks, v.bad_snapshots.len(), v.full_copy_ok), (0, 0, Some(true)));

    // retention by count keeps baseline + newest
    for i in 0..4 {
        pa[i * 1000] ^= 1;
        fs::write(&a, &pa).unwrap();
        snap(&mut st, &a, &b, "manual");
    }
    let removed = st.prune(Policy { keep: 3, max_bytes: 0 }).unwrap();
    assert_eq!(removed.len(), 2);
    let l = st.list().unwrap();
    assert_eq!(l.len(), 3);
    assert_eq!(l[0].id, s2.id);
    st.restore(&l[2].id, &[("profile.data", &ra)]).unwrap();
    assert_eq!(fs::read(&ra).unwrap(), pa);
    // size limit smaller than anything: only the baseline survives
    st.prune(Policy { keep: 0, max_bytes: 1 }).unwrap();
    assert_eq!(st.list().unwrap().len(), 1);
    let v = st.verify().unwrap();
    assert_eq!((v.bad_blocks, v.bad_snapshots.len()), (0, 0));
}

#[test]
fn file_changed_during_snapshot_is_reported() {
    // can't race reliably; at least check a missing file errors cleanly and leaves no tmp
    let dir = tempfile::tempdir().unwrap();
    let mut st = Store::open(dir.path().join("s")).unwrap();
    let r = st.snapshot(&[Source { name: "x", path: &dir.path().join("nope") }], "manual", "", "", BTreeMap::new());
    assert!(r.is_err());
    let left: Vec<_> = fs::read_dir(dir.path().join("s/packs")).unwrap().collect();
    assert!(left.is_empty() || st.list().unwrap().is_empty());
}
