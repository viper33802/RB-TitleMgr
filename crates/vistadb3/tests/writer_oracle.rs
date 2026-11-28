//! Replays oracle experiments (inserts, updates and deletes) through the Rust writer and compares with the files the original
//! engine produced. VISTADB_SAMPLE=<profile.data>, VISTADB_EXPDIR=<dir with eN_*.json + eN_*.data>.
//! Node pages are compared on header + used entry area (the gap holds stale bytes the engine
//! never clears); every other page must be identical; file lengths must match.
use base64::Engine;
use serde_json::Value as J;
use vistadb3::{apply, Database, Value};

fn compare(ours: &[u8], theirs: &[u8], p: usize) -> Vec<String> {
    let mut diffs = Vec::new();
    if ours.len() != theirs.len() {
        diffs.push(format!("length {} vs {}", ours.len(), theirs.len()));
    }
    for i in 0..ours.len().min(theirs.len()) / p {
        let (a, b) = (&ours[i * p..(i + 1) * p], &theirs[i * p..(i + 1) * p]);
        if a == b {
            continue;
        }
        let is_node = |x: &[u8]| x[0..8] == [14, 0, 0, 0, 2, 0, 0, 0];
        if is_node(a) && is_node(b) {
            let ua = u16::from_le_bytes([a[42], a[43]]) as usize;
            let ub = u16::from_le_bytes([b[42], b[43]]) as usize;
            if a[..48] == b[..48] && ua == ub && a[p - ua..] == b[p - ub..] {
                continue;
            }
            diffs.push(format!("node page {i} differs (used {ua} vs {ub}, flags {} vs {}, count {} vs {})", a[26], b[26], a[30], b[30]));
        } else {
            let first = a.iter().zip(b).position(|(x, y)| x != y).unwrap();
            diffs.push(format!("page {i} differs at byte {first}"));
        }
    }
    diffs
}

#[test]
fn inserts_match_original_engine() {
    let (Ok(sample), Ok(dir)) = (std::env::var("VISTADB_SAMPLE"), std::env::var("VISTADB_EXPDIR")) else {
        eprintln!("VISTADB_SAMPLE/VISTADB_EXPDIR not set; skipping");
        return;
    };
    let tmp = std::env::temp_dir().join("vistadb3_writer_test.data");
    let mut failed = false;
    for exp in [
        "e1_catalog_insert",
        "e2_rollup_insert",
        "e3_catalog_update",
        "e4_cache_insert",
        "e6_rollup_80",
        "e7_catalog_60",
        "e8_img_then_catalog",
        "e9_group_update",
        "e10_catalog_grow",
        "e11_catalog_shrink",
        "e12_rollup_1500",
        // on a small fresh database (oracle `exp2` -> small_base.vdb3): root splits, small-file extents
        "e13_root_split",
        "e14_small_ext",
        // deletes (#17): first entry of the leftmost leaf (separators up to the root), two rows,
        // middle, last of a leaf, a whole leaf (unlinked), delete then insert (freed extents reused),
        // first entry of a later leaf
        "e5_rollup_delete",
        "e15_catalog_delete_first",
        "e16_catalog_delete_two",
        "e17_catalog_delete_middle",
        "e18_catalog_delete_last",
        "e19_catalog_delete_leaf",
        "e20_delete_then_insert",
        "e21_catalog_delete_leaf_first",
    ] {
        let ops: Vec<J> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{exp}.json")).unwrap()).unwrap();
        let base = if exp.starts_with("e13") || exp.starts_with("e14") { format!("{dir}/small_base.vdb3") } else { sample.clone() };
        if !std::path::Path::new(&base).exists() {
            eprintln!("{exp}: {base} missing (oracle `exp2` does not run on every OS); skipped");
            continue;
        }
        std::fs::copy(&base, &tmp).unwrap();
        let changes = {
            let db = Database::open(&tmp).unwrap();
            let mut tx = db.begin_write();
            for op in &ops {
                let table = op["table"].as_str().unwrap();
                let key = op["key"].as_str().unwrap();
                let keycol = db.table(table).unwrap().columns[0].name.clone();
                let insert = op["op"] == "insert";
                if op["op"] == "delete" {
                    tx.delete(table, key).unwrap_or_else(|e| panic!("{exp}: delete {key}: {e}"));
                    continue;
                }
                let mut vals: Vec<(String, Value)> = if insert { vec![(keycol, Value::Text(key.into()))] } else { Vec::new() };
                for (k, v) in op["values"].as_object().into_iter().flatten() {
                    let v = match v {
                        J::String(s) => Value::Text(s.clone()),
                        J::Number(n) => Value::Int(n.as_i64().unwrap()),
                        J::Object(o) => Value::Bytes(base64::engine::general_purpose::STANDARD.decode(o["base64"].as_str().unwrap()).unwrap()),
                        _ => panic!("value {v}"),
                    };
                    vals.push((k.clone(), v));
                }
                let refs: Vec<(&str, Value)> = vals.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                if insert {
                    tx.insert(table, &refs).unwrap_or_else(|e| panic!("{exp}: insert {key}: {e}"));
                } else {
                    assert_eq!(op["op"], "update");
                    tx.update(table, key, &refs).unwrap_or_else(|e| panic!("{exp}: update {key}: {e}"));
                }
            }
            tx.finish()
        };
        apply(&tmp, &changes).unwrap();
        let ours = std::fs::read(&tmp).unwrap();
        let theirs = std::fs::read(format!("{dir}/{exp}.data")).unwrap();
        let d = compare(&ours, &theirs, 1024);
        eprintln!("{exp}: {} ops, {} pages written, {}", ops.len(), changes.pages.len(), if d.is_empty() { "IDENTICAL".to_string() } else { format!("{} differences", d.len()) });
        for x in d.iter().take(8) {
            eprintln!("   {x}");
        }
        failed |= !d.is_empty();
    }
    let _ = std::fs::remove_file(&tmp);
    assert!(!failed);
}

/// After a delete empties (abandons) a node, inserts/updates in the same transaction are refused:
/// whether the engine reuses that page is unverified.
#[test]
fn insert_after_emptied_node_is_refused() {
    let (Ok(sample), Ok(dir)) = (std::env::var("VISTADB_SAMPLE"), std::env::var("VISTADB_EXPDIR")) else { return };
    let ops: Vec<J> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/e19_catalog_delete_leaf.json")).unwrap()).unwrap();
    let db = Database::open(&sample).unwrap();
    let mut tx = db.begin_write();
    for op in &ops {
        tx.delete(op["table"].as_str().unwrap(), op["key"].as_str().unwrap()).unwrap();
    }
    assert!(tx.insert("ProductCatalog", &[("Key", Value::Text("999998".into())), ("Value", Value::Text("x".into()))]).is_err());
}
