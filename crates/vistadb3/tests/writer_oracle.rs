//! Replays oracle experiments through the Rust writer and compares with the files the original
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
    for exp in ["e1_catalog_insert", "e2_rollup_insert", "e4_cache_insert", "e6_rollup_80", "e7_catalog_60", "e8_img_then_catalog"] {
        let ops: Vec<J> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{exp}.json")).unwrap()).unwrap();
        std::fs::copy(&sample, &tmp).unwrap();
        let changes = {
            let db = Database::open(&tmp).unwrap();
            let mut tx = db.begin_write();
            for op in &ops {
                assert_eq!(op["op"], "insert");
                let table = op["table"].as_str().unwrap();
                let keycol = db.table(table).unwrap().columns[0].name.clone();
                let mut vals: Vec<(String, Value)> = vec![(keycol, Value::Text(op["key"].as_str().unwrap().into()))];
                for (k, v) in op["values"].as_object().unwrap() {
                    let v = match v {
                        J::String(s) => Value::Text(s.clone()),
                        J::Number(n) => Value::Int(n.as_i64().unwrap()),
                        J::Object(o) => Value::Bytes(base64::engine::general_purpose::STANDARD.decode(o["base64"].as_str().unwrap()).unwrap()),
                        _ => panic!("value {v}"),
                    };
                    vals.push((k.clone(), v));
                }
                let refs: Vec<(&str, Value)> = vals.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                tx.insert(table, &refs).unwrap_or_else(|e| panic!("{exp}: insert {}: {e}", op["key"]));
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
