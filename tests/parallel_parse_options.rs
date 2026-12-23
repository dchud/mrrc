//! The parsers that work outside a reader take the reader's encoding
//! settings and give the reader's result with them.

use std::io::Cursor;

use mrrc::boundary_scanner::RecordBoundaryScanner;
use mrrc::producer_consumer_pipeline::{PipelineConfig, ProducerConsumerPipeline};
use mrrc::rayon_parser_pool::{
    parse_batch_parallel_limited_with_options, parse_batch_parallel_with_options,
};
use mrrc::{
    CharacterCoding, MarcReader, ParseOptions, Record, Utf8Handling,
    parse_record_from_bytes_with_options,
};

/// A record with one 245 $a holding `value`, and `coding` at leader
/// position 09.
fn record(coding: u8, value: &[u8]) -> Vec<u8> {
    let field = [&b"10\x1fa"[..], value, b"\x1e"].concat();
    let directory = format!("245{:04}{:05}", field.len(), 0).into_bytes();
    let base = 24 + directory.len() + 1;
    let total = base + field.len() + 1;
    let mut out = format!("{total:05}nam {}22{base:05}   4500", coding as char).into_bytes();
    out.extend_from_slice(&directory);
    out.push(0x1E);
    out.extend_from_slice(&field);
    out.push(0x1D);
    out
}

type Outcome = Result<String, (String, String)>;

fn outcome(result: mrrc::Result<Record>) -> Outcome {
    result
        .map(|r| mrrc::json::record_to_json(&r).unwrap())
        .map_err(|e| (e.code().to_string(), e.to_string()))
}

#[test]
fn parsers_outside_a_reader_decode_as_the_reader_does() {
    let marc8_leader_utf8_bytes = record(b' ', "café".as_bytes());
    let invalid_utf8 = record(b'a', b"caf\xff");
    let codings = [
        CharacterCoding::Leader,
        CharacterCoding::Utf8,
        CharacterCoding::Detect,
    ];
    let handlings = [
        Utf8Handling::Strict,
        Utf8Handling::Replace,
        Utf8Handling::Ignore,
    ];
    for bytes in [&marc8_leader_utf8_bytes, &invalid_utf8] {
        let mut seen = std::collections::BTreeSet::new();
        for coding in codings {
            for handling in handlings {
                let options = ParseOptions::default()
                    .with_character_coding(coding)
                    .with_utf8_handling(handling);
                let label = format!("{coding:?} {handling:?} {:?}", &bytes[24..]);
                let expected = outcome(
                    MarcReader::new(Cursor::new(bytes.clone()))
                        .with_character_coding(coding)
                        .with_utf8_handling(handling)
                        .read_record()
                        .map(|r| r.expect("one record")),
                );
                seen.insert(expected.clone());

                let parsed = parse_record_from_bytes_with_options(bytes.clone(), options)
                    .map(|r| r.expect("one record"));
                assert_eq!(outcome(parsed), expected, "bytes {label}");

                let boundaries = RecordBoundaryScanner::new().scan(bytes).unwrap();
                let batch = parse_batch_parallel_with_options(&boundaries, bytes, options)
                    .map(|mut r| r.remove(0));
                assert_eq!(outcome(batch), expected, "batch {label}");
                let limited =
                    parse_batch_parallel_limited_with_options(&boundaries, bytes, 1, options)
                        .map(|mut r| r.remove(0));
                assert_eq!(outcome(limited), expected, "limited {label}");

                let config = PipelineConfig {
                    character_coding: coding,
                    utf8_handling: handling,
                    ..PipelineConfig::default()
                };
                let pipeline =
                    ProducerConsumerPipeline::from_reader(Cursor::new(bytes.clone()), &config);
                let piped = pipeline.next().map(|r| r.expect("one record"));
                assert_eq!(outcome(piped), expected, "pipeline {label}");
            }
        }
        // The settings change the result, so the comparison above is not
        // between parsers that all ignore them.
        assert!(seen.len() > 1, "{seen:?}");
    }
}
