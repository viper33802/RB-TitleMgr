fn main() {
    let p = std::env::args().nth(1).unwrap();
    let db = vistadb3::Database::open(&p).unwrap();
    for t in db.tables() {
        let cols: Vec<String> = t.columns.iter().map(|c| format!("{}:{:?}{}", c.name, c.ty, if c.allow_null { "?" } else { "" })).collect();
        println!("{} rows={} cols=[{}] idx={:?}", t.name, t.row_count, cols.join(", "), t.indexes.iter().map(|i| i.key_expression.clone()).collect::<Vec<_>>());
    }
}
