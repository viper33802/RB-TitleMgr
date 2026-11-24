//! dev: replay an ops JSON (text values; inserts/updates) through the writer:
//! `replay <sample> <ops.json> <out>`
use vistadb3::{apply, Database, Value};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::copy(&a[1], &a[3]).unwrap();
    let ops: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let changes = {
        let db = Database::open(&a[3]).unwrap();
        let mut tx = db.begin_write();
        for op in &ops {
            let table = op["table"].as_str().unwrap();
            let key = op["key"].as_str().unwrap();
            let keycol = db.table(table).unwrap().columns[0].name.clone();
            let mut vals: Vec<(String, Value)> = if op["op"] == "insert" { vec![(keycol, Value::Text(key.into()))] } else { vec![] };
            for (k, v) in op["values"].as_object().unwrap() {
                vals.push((k.clone(), Value::Text(v.as_str().unwrap().into())));
            }
            let refs: Vec<(&str, Value)> = vals.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            if op["op"] == "insert" {
                tx.insert(table, &refs).unwrap();
            } else {
                tx.update(table, key, &refs).unwrap();
            }
        }
        tx.finish()
    };
    apply(&a[3], &changes).unwrap();
}
