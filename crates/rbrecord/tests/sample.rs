//! Round-trip every Value in an oracle dump. Set RBRECORD_DUMP=<dump dir>; skipped if unset.
#[test]
fn roundtrip_all_sample_values() {
    let Ok(dir) = std::env::var("RBRECORD_DUMP") else {
        eprintln!("RBRECORD_DUMP not set; skipping");
        return;
    };
    let mut n = 0;
    let mut keys: std::collections::BTreeMap<String, usize> = Default::default();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        if name == "Cache" || name == "Version" {
            continue; // not record text
        }
        for (i, line) in std::fs::read_to_string(&path).unwrap().lines().enumerate() {
            let row: Vec<serde_json::Value> = serde_json::from_str(line).unwrap();
            let Some(v) = row[1].as_str() else { continue };
            let t = rbrecord::Table::parse(v).unwrap_or_else(|e| panic!("{name} row {i} key {}: {e}\n{v}", row[0]));
            assert_eq!(t.to_string(), v, "{name} row {i} round trip");
            // canonical re-serialization must re-parse to the same structure
            let mut c = t.clone();
            c.fields_mut();
            let canon = c.to_string();
            assert_eq!(rbrecord::Table::parse(&canon).unwrap(), t, "{name} row {i} canonical");
            // first field is the record's id and equals the row key (except XREF tables)
            if !name.ends_with("XREF") {
                let first = &t.fields()[0];
                let key = row[0].as_str().unwrap();
                assert_eq!(first.value.display(), key, "{name} row {i} id field");
            }
            *keys.entry(name.clone()).or_default() += t.fields().len();
            n += 1;
        }
    }
    eprintln!("{n} records round-tripped; field totals {keys:?}");
}
