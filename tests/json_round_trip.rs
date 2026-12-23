//! MARC-in-JSON round trip over the test fixtures: every bibliographic
//! record in `tests/data/fixtures/*.mrc`, and the authority and holdings
//! fixtures, written with `record_to_json` and read back with
//! `json_to_record` and `json_to_records`, keeps its leader, its field
//! order, and each field's indicators and subfields in order, repeated
//! codes included. The same records serialized and deserialized with serde
//! give the same JSON and the same records.

use mrrc::json::{json_to_record, json_to_records, record_to_json};
use mrrc::{
    AuthorityMarcReader, AuthorityRecord, HoldingsMarcReader, HoldingsRecord, MarcReader,
    MarcRecord,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::File;
use std::path::PathBuf;

fn fixture_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir("tests/data/fixtures")
        .expect("fixtures directory")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "mrc"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    paths
}

/// Assert that `restored` has `original`'s leader and fields.
fn assert_same<R: MarcRecord, S: MarcRecord>(original: &R, restored: &S, context: &str) {
    assert_eq!(restored.leader(), original.leader(), "{context}: leader");
    assert_eq!(restored.fields(), original.fields(), "{context}: fields");
}

/// Assert that serde writes `record` as `record_to_json` does, and reads
/// it back, as type `R`, from both texts.
fn assert_serde_matches<R: MarcRecord + Serialize + DeserializeOwned>(record: &R, context: &str) {
    let text = record_to_json(record).unwrap();
    let serde_text = serde_json::to_string(record).expect(context);
    // `record_to_json` writes characters outside ASCII as `\uXXXX`
    // escapes, as pymarc does; `serde_json` writes them as UTF-8.
    if serde_text.bytes().all(|byte| byte < 0x7f) {
        assert_eq!(serde_text, text, "{context}: text");
    }
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&serde_text).expect(context),
        serde_json::from_str::<serde_json::Value>(&text).expect(context),
        "{context}: JSON"
    );
    assert_eq!(
        serde_json::to_value(record).expect(context),
        serde_json::from_str::<serde_json::Value>(&text).expect(context),
        "{context}: value"
    );
    assert_same(
        record,
        &serde_json::from_str::<R>(&serde_text).expect(context),
        &format!("{context}: serde round trip"),
    );
    assert_same(
        record,
        &serde_json::from_str::<R>(&text).expect(context),
        &format!("{context}: serde read of record_to_json"),
    );
}

#[test]
fn every_bibliographic_fixture_record_round_trips() {
    let mut total = 0;
    let mut repeated_codes = 0;
    for path in fixture_paths() {
        let mut reader = MarcReader::new(File::open(&path).expect("open fixture"));
        let mut records = Vec::new();
        while let Some(record) = reader.read_record().expect("read fixture record") {
            records.push(record);
        }
        let mut array = String::from("[");
        for (index, record) in records.iter().enumerate() {
            let context = format!("{} record {}", path.display(), index + 1);
            let text = record_to_json(record).unwrap();
            assert_same(record, &json_to_record(&text).expect(&context), &context);
            assert_serde_matches(record, &context);
            if index > 0 {
                array.push(',');
            }
            array.push_str(&text);
            repeated_codes += record
                .data_fields()
                .filter(|field| {
                    let codes: Vec<char> = field.subfields.iter().map(|sf| sf.code).collect();
                    (1..codes.len()).any(|i| codes[..i].contains(&codes[i]))
                })
                .count();
        }
        array.push(']');
        let restored = json_to_records(&array).expect("read fixture array");
        assert_eq!(restored.len(), records.len(), "{}", path.display());
        for (index, (original, restored)) in records.iter().zip(&restored).enumerate() {
            assert_same(
                original,
                restored,
                &format!("{} array record {}", path.display(), index + 1),
            );
        }
        total += records.len();
    }
    assert!(total > 8000, "read {total} fixture records");
    // The fixtures have data fields that repeat a subfield code, which a
    // serialization that keys subfields by code would lose.
    assert!(repeated_codes > 0);
}

#[test]
fn authority_fixture_records_round_trip() {
    let mut reader = AuthorityMarcReader::new(
        File::open("tests/data/simple_authority.mrc").expect("open fixture"),
    );
    let mut count = 0;
    while let Some(record) = reader.read_record().expect("read authority record") {
        let text = record_to_json(&record).unwrap();
        assert_same(
            &record,
            &json_to_record(&text).expect("read back"),
            "authority",
        );
        assert_serde_matches::<AuthorityRecord>(&record, "authority");
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn holdings_fixture_records_round_trip() {
    let mut reader = HoldingsMarcReader::new(
        File::open("tests/data/simple_holdings.mrc").expect("open fixture"),
    );
    let mut count = 0;
    while let Some(record) = reader.read_record().expect("read holdings record") {
        let text = record_to_json(&record).unwrap();
        assert_same(
            &record,
            &json_to_record(&text).expect("read back"),
            "holdings",
        );
        assert_serde_matches::<HoldingsRecord>(&record, "holdings");
        count += 1;
    }
    assert!(count > 0);
}
