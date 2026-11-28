//! Applies the three title plans to a copy of profile.data the way the app does (one journaled
//! transaction per step), for checking the result with the original engine (vistadb-oracle).
//! cargo run -p rb-titlemgr --release --example plan_apply -- <profile.data copy> <poster image>
use rb_titlemgr_lib::catalog::{self, Op, TitleSpec};
use vistadb3::Database;

fn apply(path: &str, plan: &catalog::Plan) {
    let changes = {
        let db = Database::open(path).unwrap();
        let mut tx = db.begin_write();
        for op in &plan.ops {
            match op {
                Op::Insert { table, values, .. } => {
                    tx.insert(table, values).unwrap();
                }
                Op::Update { table, key, values } => tx.update(table, key, values).unwrap(),
                Op::Delete { table, key } => tx.delete(table, key).unwrap(),
            }
        }
        tx.finish()
    };
    vistadb3::apply_journaled(path, &changes).unwrap();
    println!("{} ({} ops, {} pages)", plan.result.summary, plan.ops.len(), changes.pages.len());
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let path = &a[0];
    let poster = catalog::poster_from_bytes(&std::fs::read(&a[1]).unwrap()).unwrap();
    let spec = TitleSpec {
        product_type_id: catalog::DVD,
        title: "The Oracle Test".into(),
        running_time: "1:42".into(),
        starring: vec!["Actor One".into(), "Actor \"Two\"".into()],
        directors: vec!["Director".into()],
        rating_id: 7,
        description: "First line.\nSecond line.".into(),
        genres: vec![1000, 1004],
        release_date: "2024-05-10".into(),
        studio: "Studio".into(),
        box_office_gross: 12.5,
        ..Default::default()
    };
    let p1 = { let db = Database::open(path).unwrap(); catalog::plan_new_title(&db, &spec, Some(&poster), &Default::default()).unwrap() };
    apply(path, &p1);
    let p2 = { let db = Database::open(path).unwrap(); catalog::plan_add_format(&db, p1.result.product_id, catalog::BLURAY, &Default::default()).unwrap() };
    apply(path, &p2);
    let p3 = { let db = Database::open(path).unwrap(); catalog::plan_add_format(&db, 1000, catalog::UHD, &Default::default()).unwrap() };
    apply(path, &p3);
    let game = TitleSpec { product_type_id: 18, title: "Oracle Game".into(), rating_id: 15, genres: vec![1026], release_date: "2020-01-01".into(), ..Default::default() };
    let p4 = { let db = Database::open(path).unwrap(); catalog::plan_new_title(&db, &game, None, &Default::default()).unwrap() };
    apply(path, &p4);
    let db = Database::open(path).unwrap();
    let rep = db.verify_reencode().unwrap();
    println!("re-encode: {} nodes, {} mismatches", rep.0, rep.1.len());
    for (t, k) in [("ProductCatalog", p1.result.product_id), ("ProductCatalog", p2.result.product_id), ("ProductCatalog", p3.result.product_id), ("ProductCatalog", p4.result.product_id), ("ProductGroup", p1.result.group_id.unwrap()), ("ProductGroup", p3.result.group_id.unwrap())] {
        let r = catalog::record(&db, t, &k.to_string()).unwrap().unwrap();
        println!("{t} {k}: {}", r.to_string().chars().take(160).collect::<String>());
    }
    println!("KEYS {} {} {} {} {} {} {}", p1.result.product_id, p2.result.product_id, p3.result.product_id, p4.result.product_id, p1.result.group_id.unwrap(), p3.result.group_id.unwrap(), poster.name);
}
