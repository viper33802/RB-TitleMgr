//! Snapshot timing/size on real files:
//! cargo run -p snapstore --release --example sample -- <profile.data> <inventory.data> <scratch dir>
use std::{collections::BTreeMap, fs, path::Path, time::Instant};

use snapstore::{Policy, Source, Store};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let scratch = Path::new(&a[2]);
    let _ = fs::remove_dir_all(scratch);
    fs::create_dir_all(scratch).unwrap();
    let (p, i) = (scratch.join("profile.data"), scratch.join("inventory.data"));
    fs::copy(&a[0], &p).unwrap();
    fs::copy(&a[1], &i).unwrap();
    let mut st = Store::open(scratch.join("backups")).unwrap();
    let src = [Source { name: "profile.data", path: &p }, Source { name: "inventory.data", path: &i }];
    let t = Instant::now();
    let s1 = st.snapshot(&src, "before", "", "", BTreeMap::new()).unwrap();
    println!("baseline: +{:.1} MB in {:.1}s", s1.added_bytes as f64 / 1e6, t.elapsed().as_secs_f64());
    let t = Instant::now();
    st.ensure_full_copy().unwrap();
    println!("full copy: {:.1}s, store {:.1} MB", t.elapsed().as_secs_f64(), st.size().unwrap() as f64 / 1e6);

    // a session: 40 page rewrites + 700 KB appended in profile, 20 inserts in inventory
    let mut pd = fs::read(&p).unwrap();
    for k in 0..40u64 {
        let o = ((k * 7919 * 1024 * 97) % (pd.len() as u64 - 2048)) as usize & !1023;
        for b in &mut pd[o..o + 1024] { *b = b.wrapping_add(k as u8 + 1); }
    }
    pd.extend((0..700_000u32).map(|x| (x.wrapping_mul(2654435761) >> 24) as u8));
    fs::write(&p, &pd).unwrap();
    let mut id = fs::read(&i).unwrap();
    for k in 0..20usize {
        let o = 312 + ((k * 1_234_567) % ((id.len() - 312) / 18)) * 18;
        id.splice(o..o, [k as u8; 18]);
    }
    fs::write(&i, &id).unwrap();
    let t = Instant::now();
    let s2 = st.snapshot(&src, "after", "", "", BTreeMap::new()).unwrap();
    println!("session snapshot: +{:.2} MB in {:.1}s", s2.added_bytes as f64 / 1e6, t.elapsed().as_secs_f64());

    let t = Instant::now();
    let (rp, ri) = (scratch.join("r.profile"), scratch.join("r.inventory"));
    st.restore(&s1.id, &[("profile.data", &rp), ("inventory.data", &ri)]).unwrap();
    println!("restore baseline: {:.1}s, identical: {}", t.elapsed().as_secs_f64(),
        fs::read(&rp).unwrap() == fs::read(&a[0]).unwrap() && fs::read(&ri).unwrap() == fs::read(&a[1]).unwrap());
    let t = Instant::now();
    let v = st.verify().unwrap();
    println!("verify: {:?} in {:.1}s", v, t.elapsed().as_secs_f64());
    st.prune(Policy { keep: 50, max_bytes: 2 << 30 }).unwrap();
    println!("store total {:.1} MB", st.size().unwrap() as f64 / 1e6);
}
