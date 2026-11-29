//! DateTime (VistaDBType 19) columns in the kiosk HAL files. Sample-data test: set `VISTADB_HAL_DIR` to a
//! folder with `HALData.vdb3` and `HALCounters.vdb3` (never committed); skipped otherwise.

use vistadb3::{ColumnType, Database, MAX_DATETIME_TICKS, Value, format_datetime_ticks};

#[test]
fn format_ticks() {
    assert_eq!(format_datetime_ticks(0), "0001-01-01 00:00:00.0000000");
    assert_eq!(format_datetime_ticks(MAX_DATETIME_TICKS), "9999-12-31 23:59:59.9999999");
    // 2000-02-29 12:34:56.789 (leap day): DateTime(2000,2,29,12,34,56,789).Ticks
    assert_eq!(format_datetime_ticks(630_874_244_967_890_000), "2000-02-29 12:34:56.7890000");
    // 1970-01-01 = 621355968000000000 ticks (the Unix epoch in .NET).
    assert_eq!(format_datetime_ticks(621_355_968_000_000_000), "1970-01-01 00:00:00.0000000");
}

#[test]
fn hal_files_decode_every_datetime() {
    let Ok(dir) = std::env::var("VISTADB_HAL_DIR") else {
        eprintln!("VISTADB_HAL_DIR not set; skipping");
        return;
    };
    for file in ["HALData.vdb3", "HALCounters.vdb3"] {
        let db = Database::open(format!("{dir}/{file}")).expect("open");
        for table in db.tables() {
            let dt_cols: Vec<usize> = table
                .columns
                .iter()
                .enumerate()
                .filter(|(_, c)| c.ty == ColumnType::DateTime)
                .map(|(i, _)| i)
                .collect();
            if dt_cols.is_empty() {
                continue;
            }
            let mut rows = 0;
            let mut values = 0;
            let mut min = i64::MAX;
            let mut max = i64::MIN;
            for row in db.scan(table) {
                let row = row.unwrap_or_else(|e| panic!("{file} {}: {e}", table.name));
                rows += 1;
                for &i in &dt_cols {
                    match &row.values[i] {
                        Value::Null => {}
                        Value::DateTime(t) => {
                            values += 1;
                            min = min.min(*t);
                            max = max.max(*t);
                        }
                        other => panic!("{file} {} col {i}: {other:?}", table.name),
                    }
                }
            }
            if values > 0 {
                eprintln!(
                    "{file} {}: {rows} rows, {values} DateTime values, {} .. {}",
                    table.name,
                    format_datetime_ticks(min),
                    format_datetime_ticks(max)
                );
            } else {
                eprintln!("{file} {}: {rows} rows, all DateTime values NULL", table.name);
            }
        }
    }
}
