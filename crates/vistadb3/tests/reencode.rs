//! Every node page of a real file must re-encode byte-identically. VISTADB_SAMPLE=<file>.
#[test]
fn reencode_all_nodes() {
    let Ok(sample) = std::env::var("VISTADB_SAMPLE") else {
        eprintln!("VISTADB_SAMPLE not set; skipping");
        return;
    };
    let db = vistadb3::Database::open(&sample).unwrap();
    let (checked, bad, gaps) = db.verify_reencode().unwrap();
    eprintln!("checked {checked} node pages; mismatches {}; pages with non-zero gap {gaps}", bad.len());
    for b in bad.iter().take(10) {
        eprintln!("  mismatch {} page {}", b.0, b.1 / db.page_size() as u64);
    }
    assert!(bad.is_empty());
}
