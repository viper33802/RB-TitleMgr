//! `cargo run -p labels --example render -- jobs.json out.pdf`  (jobs: [{position, barcode, format, title}])
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let jobs: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let labels: Vec<labels::Label> = jobs
        .iter()
        .map(|j| labels::Label {
            position: j["position"].as_u64().unwrap() as u32,
            barcode: j["barcode"].as_str().unwrap().into(),
            format_id: j["format"].as_u64().unwrap() as u32,
            title: j["title"].as_str().unwrap().into(),
        })
        .collect();
    let pdf = labels::render_sheet(&labels, &labels::Layout::default(), &labels::default_formats()).unwrap();
    std::fs::write(&a[2], pdf).unwrap();
}
