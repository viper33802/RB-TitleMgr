//! Module-for-module parity with pylibdmtx (libdmtx) `encode(data, size="8x18")`, captured from
//! the legacy toolchain into dmtx_ref.json.
#[test]
fn matches_pylibdmtx() {
    let refs: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("dmtx_ref.json")).unwrap();
    let mut diff = Vec::new();
    for (code, rows) in &refs {
        let got = labels::dm::encode_8x18(code).unwrap_or_else(|| panic!("encode {code}"));
        let got: Vec<String> = got.iter().map(|r| r.iter().map(|&b| if b { '1' } else { '0' }).collect()).collect();
        if &got != rows {
            diff.push((code.clone(), got, rows.clone()));
        }
    }
    for (c, g, e) in diff.iter().take(3) {
        eprintln!("{c}\n got {g:?}\n exp {e:?}");
    }
    assert!(diff.is_empty(), "{} of {} differ", diff.len(), refs.len());
    assert!(labels::dm::encode_8x18("12345678901").is_none(), "11 digits must not fit 8x18");
}
