//! Checks against a real inventory.data. Set PLC_SAMPLE=<file>; skipped if unset.
use plc_archive::{Archive, StatusCode};

#[test]
fn sample_archive() {
    let Ok(p) = std::env::var("PLC_SAMPLE") else {
        eprintln!("PLC_SAMPLE not set; skipping");
        return;
    };
    let a = Archive::open(&p).unwrap();
    let h = a.header();
    eprintln!("header {h:?} records {}", a.len());
    assert_eq!(a.len(), 25_790_285);
    let first = a.get(0).unwrap();
    // values observed through the original DLL (MemoryArchive) on 2026-11-23
    assert_eq!(first.barcode, "0000000097226165");
    assert_eq!(first.title_id, 2496);
    assert_eq!(first.code, StatusCode::WrongTitle);
    let t = std::time::Instant::now();
    let dups = a.verify_sorted().expect("archive not in ordinal barcode order");
    assert_eq!(dups.len(), 23, "duplicate barcodes in sample");
    eprintln!("verify_sorted {:?}", t.elapsed());
    for i in [0, 1, 12_345_678, a.len() - 1] {
        let r = a.get(i).unwrap();
        assert_eq!(a.find(&r.barcode).map(|x| x.1.barcode), Some(r.barcode));
    }
    let lens: std::collections::BTreeMap<usize, u64> = a.range(0, a.len()).iter().fold(Default::default(), |mut m, r| {
        *m.entry(r.barcode.len()).or_default() += 1;
        m
    });
    eprintln!("barcode lengths: {lens:?}");
    let t = std::time::Instant::now();
    let hits = a.find_by_title(first.title_id);
    eprintln!("find_by_title({}) -> {} in {:?}", first.title_id, hits.len(), t.elapsed());
}
