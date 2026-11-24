use plc_archive::{rewrite, Archive, Inventory, StatusCode};
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let edits: Vec<Inventory> = (0..40u32)
        .map(|k| Inventory { barcode: format!("{}", 299000000 + k * 7919), title_id: 312130, code: StatusCode::Known, total_rental_count: 0 })
        .collect();
    let t = Instant::now();
    let r = rewrite(&a[0], &a[1], &edits).unwrap();
    println!("{r:?} in {:.2}s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let o = Archive::open(&a[1]).unwrap();
    let dups = o.verify_sorted().unwrap();
    println!("verify sorted: {} dups, {} records in {:.2}s", dups.len(), o.len(), t.elapsed().as_secs_f64());
}
