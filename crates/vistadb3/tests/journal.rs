use std::fs;

use vistadb3::{apply_journaled, journal, recover, Changes};

fn base() -> Vec<u8> {
    (0..64 * 1024u32).map(|i| (i * 31 % 251) as u8).collect()
}

fn changes() -> Changes {
    let mut c = Changes::default();
    c.pages.insert(1024, vec![0xAA; 1024]);
    c.pages.insert(10 * 1024, vec![0xBB; 1024]);
    c.pages.insert(64 * 1024, vec![0xCC; 1024]); // appended page
    c.pages.insert(65 * 1024, vec![0xDD; 1024]);
    c.new_len = 66 * 1024;
    c
}

#[test]
fn applies_and_removes_journal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("profile.data");
    fs::write(&p, base()).unwrap();
    apply_journaled(&p, &changes()).unwrap();
    let got = fs::read(&p).unwrap();
    assert_eq!(got.len(), 66 * 1024);
    assert!(got[1024..2048].iter().all(|b| *b == 0xAA));
    assert!(!journal::journal_path(&p).exists());
    assert!(!recover(&p).unwrap());
}

#[test]
fn crash_mid_write_rolls_back() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("profile.data");
    fs::write(&p, base()).unwrap();
    let c = changes();
    journal::write_journal(&p, &c).unwrap();
    // simulate a crash after part of the pages were written and the file was extended
    let mut half = fs::read(&p).unwrap();
    half[1024..2048].fill(0xAA);
    half.resize(65 * 1024, 0xCC);
    fs::write(&p, &half).unwrap();
    assert!(recover(&p).unwrap());
    assert_eq!(fs::read(&p).unwrap(), base());
    assert!(!journal::journal_path(&p).exists());
}

#[test]
fn incomplete_journal_is_discarded() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("profile.data");
    fs::write(&p, base()).unwrap();
    journal::write_journal(&p, &changes()).unwrap();
    let jp = journal::journal_path(&p);
    let mut j = fs::read(&jp).unwrap();
    j.truncate(j.len() - 100); // crash while the journal itself was being written
    fs::write(&jp, &j).unwrap();
    assert!(!recover(&p).unwrap());
    assert_eq!(fs::read(&p).unwrap(), base());
    assert!(!jp.exists());
}

#[test]
fn refuses_to_write_over_pending_journal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("profile.data");
    fs::write(&p, base()).unwrap();
    journal::write_journal(&p, &changes()).unwrap();
    assert!(apply_journaled(&p, &changes()).is_err());
}
