//! Writes to the kiosk HAL files (tables without indexes, rows with rollback copies), on copies.
//! Sample-data test: set `VISTADB_HAL_DIR` to a folder with `HALData.vdb3` and
//! `HALCounters.vdb3` (never committed); skipped otherwise.

use vistadb3::{Database, Error, Row, Value, apply};

fn rows(path: &std::path::Path, table: &str) -> Vec<Row> {
    let db = Database::open(path).unwrap();
    let t = db.table(table).unwrap();
    db.scan(t).map(|r| r.unwrap()).collect()
}

fn col(path: &std::path::Path, table: &str, name: &str) -> usize {
    let db = Database::open(path).unwrap();
    db.table(table).unwrap().columns.iter().position(|c| c.name.eq_ignore_ascii_case(name)).unwrap()
}

/// Header row count = scanned rows, and every node page still re-encodes byte-identically.
fn check_consistent(path: &std::path::Path) {
    let db = Database::open(path).unwrap();
    for t in db.tables() {
        assert_eq!(db.scan(t).count(), t.row_count as usize, "{}", t.name);
    }
    let (_, bad, _) = db.verify_reencode().unwrap();
    assert!(bad.is_empty(), "re-encode mismatches: {bad:?}");
}

#[test]
fn hal_writes_by_row_id() {
    let Ok(dir) = std::env::var("VISTADB_HAL_DIR") else {
        eprintln!("VISTADB_HAL_DIR not set; skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let hal = tmp.path().join("HALData.vdb3");
    let counters = tmp.path().join("HALCounters.vdb3");
    std::fs::copy(format!("{dir}/HALData.vdb3"), &hal).unwrap();
    std::fs::copy(format!("{dir}/HALCounters.vdb3"), &counters).unwrap();
    for f in [&hal, &counters] {
        let mut perm = std::fs::metadata(f).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(f, perm).unwrap();
    }

    // Inventory_v1: update every slot whose row has rollback copies spanning leaves (row 1 is one
    // in both images), plus a plain one; then append a row and use BarcodesInBin both ways.
    let before = rows(&hal, "Inventory_v1");
    let (id_c, ex_c, stuck_c) = (col(&hal, "Inventory_v1", "ID"), col(&hal, "Inventory_v1", "Excluded"), col(&hal, "Inventory_v1", "EmptyStuckCount"));
    let targets: Vec<u32> = vec![before[0].row_id, before[1].row_id, before[before.len() / 2].row_id, before.last().unwrap().row_id];
    let (new_inv, new_bin) = {
        let db = Database::open(&hal).unwrap();
        let mut tx = db.begin_write();
        for (i, &rid) in targets.iter().enumerate() {
            tx.update_by_row_id(
                "Inventory_v1",
                rid,
                &[("ID", Value::Text(format!("TEST{i}"))), ("Excluded", Value::Bool(true)), ("EmptyStuckCount", Value::Int(7))],
            )
            .unwrap();
        }
        let new_inv = tx
            .insert(
                "Inventory_v1",
                &[
                    ("Deck", Value::Int(99)),
                    ("Slot", Value::Int(1)),
                    ("ID", Value::Text("EMPTY".into())),
                    ("Excluded", Value::Bool(false)),
                    ("EmptyStuckCount", Value::Int(0)),
                    ("MerchFlags", Value::Int(0)),
                ],
            )
            .unwrap();
        let new_bin = tx
            .insert("BarcodesInBin", &[("Barcode", Value::Text("999999999".into())), ("PutTime", Value::DateTime(638_000_000_000_000_000))])
            .unwrap();
        let ch = tx.finish();
        drop(db);
        apply(&hal, &ch).unwrap();
        (new_inv, new_bin)
    };
    check_consistent(&hal);
    let after = rows(&hal, "Inventory_v1");
    assert_eq!(after.len(), before.len() + 1);
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(a.row_id, b.row_id);
        if let Some(i) = targets.iter().position(|&r| r == a.row_id) {
            assert_eq!(a.values[id_c], Value::Text(format!("TEST{i}")));
            assert_eq!(a.values[ex_c], Value::Bool(true));
            assert_eq!(a.values[stuck_c], Value::Int(7));
        } else {
            assert_eq!(a, b, "untouched row changed");
        }
    }
    assert_eq!(after.last().unwrap().row_id, new_inv);
    assert_eq!(after.last().unwrap().values[0], Value::Int(99));

    // delete the new bin row and one inventory row (one with rollback copies)
    {
        let db = Database::open(&hal).unwrap();
        let mut tx = db.begin_write();
        tx.delete_by_row_id("BarcodesInBin", new_bin).unwrap();
        tx.delete_by_row_id("Inventory_v1", targets[0]).unwrap();
        assert!(matches!(tx.delete_by_row_id("Inventory_v1", targets[0]), Err(Error::NotFound(_))));
        let ch = tx.finish();
        drop(db);
        apply(&hal, &ch).unwrap();
    }
    check_consistent(&hal);
    let after_del = rows(&hal, "Inventory_v1");
    assert_eq!(after_del.len(), before.len());
    assert!(after_del.iter().all(|r| r.row_id != targets[0]));
    assert!(rows(&hal, "BarcodesInBin").iter().all(|r| r.row_id != new_bin));

    // Counters: value update; KioskFunctionCheckData (compound index) is refused
    let c_before = rows(&counters, "Counters");
    let val_c = col(&counters, "Counters", "Value");
    {
        let db = Database::open(&counters).unwrap();
        let mut tx = db.begin_write();
        tx.update_by_row_id("Counters", c_before[0].row_id, &[("Value", Value::Int(42))]).unwrap();
        assert!(tx.insert("KioskFunctionCheckData", &[("SampleDate", Value::DateTime(0))]).is_err());
        let ch = tx.finish();
        drop(db);
        apply(&counters, &ch).unwrap();
    }
    check_consistent(&counters);
    let c_after = rows(&counters, "Counters");
    assert_eq!(c_after[0].values[val_c], Value::Int(42));
    assert_eq!(c_after[1..], c_before[1..]);
}

/// #20: deleting a table's last rows empties its interior root. The root becomes an empty root
/// leaf (like every empty table in the kiosk files), the table reads back as empty, and rows can
/// be inserted again in a later transaction.
#[test]
fn hal_delete_last_rows() {
    let Ok(dir) = std::env::var("VISTADB_HAL_DIR") else {
        eprintln!("VISTADB_HAL_DIR not set; skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let hal = tmp.path().join("HALData.vdb3");
    std::fs::copy(format!("{dir}/HALData.vdb3"), &hal).unwrap();
    let mut perm = std::fs::metadata(&hal).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&hal, perm).unwrap();

    // make sure the table has rows spread over more than one leaf (the capture's is empty)
    {
        let db = Database::open(&hal).unwrap();
        let mut tx = db.begin_write();
        for i in 0..60 {
            tx.insert("BarcodesInBin", &[("Barcode", Value::Text(format!("{:09}", 900_000_000 + i))), ("PutTime", Value::DateTime(638_000_000_000_000_000))])
                .unwrap();
        }
        let ch = tx.finish();
        drop(db);
        apply(&hal, &ch).unwrap();
    }
    check_consistent(&hal);
    let ids: Vec<u32> = rows(&hal, "BarcodesInBin").iter().map(|r| r.row_id).collect();
    assert!(ids.len() >= 60);

    {
        let db = Database::open(&hal).unwrap();
        let mut tx = db.begin_write();
        for &id in &ids {
            tx.delete_by_row_id("BarcodesInBin", id).unwrap();
        }
        let ch = tx.finish();
        drop(db);
        apply(&hal, &ch).unwrap();
    }
    check_consistent(&hal);
    assert!(rows(&hal, "BarcodesInBin").is_empty());

    let new_id = {
        let db = Database::open(&hal).unwrap();
        let mut tx = db.begin_write();
        let id = tx
            .insert("BarcodesInBin", &[("Barcode", Value::Text("123456789".into())), ("PutTime", Value::DateTime(638_000_000_000_000_000))])
            .unwrap();
        let ch = tx.finish();
        drop(db);
        apply(&hal, &ch).unwrap();
        id
    };
    check_consistent(&hal);
    let after = rows(&hal, "BarcodesInBin");
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].row_id, new_id);
    assert!(new_id > *ids.last().unwrap(), "row ids are not reused");
    assert_eq!(after[0].values[0], Value::Text("123456789".into()));
}
