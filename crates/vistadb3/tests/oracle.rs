//! Differential test against the dev-only VistaDB oracle (tools/vistadb-oracle `dump`).
//! Set VISTADB_SAMPLE=<file> and VISTADB_DUMP=<dump dir>; skipped if unset.
use base64::Engine;
use serde_json::Value as J;
use vistadb3::{Database, Value};

fn to_json(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Int(i) => J::from(*i),
        Value::Bool(b) => J::from(*b),
        Value::Text(s) => J::from(s.as_str()),
        Value::Bytes(b) => J::from(base64::engine::general_purpose::STANDARD.encode(b)),
        Value::DateTime(t) => J::from(vistadb3::format_datetime_ticks(*t)),
    }
}

#[test]
fn matches_oracle_dump() {
    let (Ok(sample), Ok(dump)) = (std::env::var("VISTADB_SAMPLE"), std::env::var("VISTADB_DUMP")) else {
        eprintln!("VISTADB_SAMPLE/VISTADB_DUMP not set; skipping");
        return;
    };
    let db = Database::open(&sample).expect("open");
    assert!(!db.tables().is_empty());
    let mut total = 0;
    for t in db.tables() {
        let expected: Vec<J> = std::fs::read_to_string(format!("{dump}/{}.jsonl", t.name))
            .expect("dump file")
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let got: Vec<J> = db
            .scan(t)
            .map(|r| J::Array(r.expect("row").values.iter().map(to_json).collect()))
            .collect();
        assert_eq!(got.len(), expected.len(), "{} row count", t.name);
        assert_eq!(got.len() as u32, t.row_count, "{} header row count", t.name);
        for (i, (g, e)) in got.iter().zip(&expected).enumerate() {
            assert_eq!(g, e, "{} row {i}", t.name);
        }
        total += got.len();
        // spot-check keyed + row-id lookup on first/last rows
        let rows: Vec<_> = db.scan(t).map(|r| r.unwrap()).collect();
        for r in rows.iter().take(3).chain(rows.iter().rev().take(3)) {
            assert_eq!(db.get_by_row_id(t, r.row_id).unwrap().as_ref(), Some(r), "{} rowid {}", t.name, r.row_id);
            if let Some(k) = r.values[0].as_str() {
                assert_eq!(db.find_by_key(t, k).unwrap().as_ref(), Some(r), "{} key {k}", t.name);
            }
        }
        eprintln!("{:26} {:6} rows OK", t.name, got.len());
    }
    eprintln!("total {total} rows match");
}
