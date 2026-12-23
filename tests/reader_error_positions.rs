//! Stream positions on reader errors, and how the readers move past a bad
//! record.
//!
//! Every error carries the 1-based index of its record in the stream and a
//! byte offset counted from the start of the stream, whichever record it is
//! in and whether or not an earlier record failed. A reader consumes each
//! record it reads, whatever the outcome: by the leader's record length, or,
//! when that length cannot be used, through the next record terminator.

use std::io::Cursor;

use mrrc::authority_reader::AuthorityMarcReader;
use mrrc::holdings_reader::HoldingsMarcReader;
use mrrc::rayon_parser_pool::parse_batch_parallel;
use mrrc::{MarcError, MarcReader, RecoveryMode, ValidationLevel};

const MODES: [RecoveryMode; 3] = [
    RecoveryMode::Strict,
    RecoveryMode::Lenient,
    RecoveryMode::Permissive,
];

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/data/{name}")).expect("fixture exists")
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// Record index, absolute byte offset, and record-relative byte offset.
fn position(err: &MarcError) -> (Option<usize>, Option<usize>, Option<usize>) {
    let md = err.metadata();
    (md.record_index, md.byte_offset, md.record_byte_offset)
}

/// One read outcome: a record (with its recovered errors) or an error.
#[derive(Debug)]
enum Outcome {
    Record(Vec<MarcError>),
    Error(MarcError),
}

fn read_all(data: &[u8], mode: RecoveryMode, level: ValidationLevel) -> Vec<Outcome> {
    let mut reader = MarcReader::new(Cursor::new(data.to_vec()))
        .with_recovery_mode(mode)
        .with_validation_level(level);
    let mut out = Vec::new();
    loop {
        assert!(out.len() < 50, "reader did not reach the end of its input");
        match reader.read_record() {
            Ok(Some(record)) => out.push(Outcome::Record(record.errors.to_vec())),
            Ok(None) => return out,
            Err(e) => out.push(Outcome::Error(e)),
        }
    }
}

/// The error a bad record produced: raised in strict mode, recorded on the
/// record in the recovery modes.
fn bad_record_error(outcome: &Outcome) -> &MarcError {
    match outcome {
        Outcome::Error(e) => e,
        Outcome::Record(errors) => errors.first().expect("a recovered error"),
    }
}

#[test]
fn body_errors_after_the_first_record_carry_stream_positions() {
    let good = fixture("simple_book.mrc");
    for (name, level, relative) in [
        (
            "e101_directory_non_digit_length.bin",
            ValidationLevel::Structural,
            27,
        ),
        (
            "e106_expected_subfield_delimiter.bin",
            ValidationLevel::Structural,
            61,
        ),
        ("e201_bad_indicator.bin", ValidationLevel::StrictMarc, 86),
    ] {
        let bad = fixture(&format!("error_fixtures/{name}"));
        let data = concat(&[&good, &bad, &good, &bad]);
        let second_bad_start = 2 * good.len() + bad.len();
        for mode in MODES {
            let out = read_all(&data, mode, level);
            assert_eq!(out.len(), 4, "{name} {mode:?}: {out:?}");
            assert_eq!(
                position(bad_record_error(&out[1])),
                (Some(2), Some(good.len() + relative), Some(relative)),
                "{name} {mode:?}"
            );
            assert_eq!(
                position(bad_record_error(&out[3])),
                (Some(4), Some(second_bad_start + relative), Some(relative)),
                "{name} {mode:?}"
            );
        }
    }
}

#[test]
fn unusable_record_length_is_skipped_through_the_next_terminator() {
    let good = fixture("simple_book.mrc");
    for name in [
        "e001_record_length_non_digit.bin",
        "e001_record_length_below_24.bin",
    ] {
        let bad = fixture(&format!("error_fixtures/{name}"));
        for (data, bad_at) in [
            (concat(&[&bad, &good, &good]), 0),
            (concat(&[&good, &bad, &good]), 1),
            (concat(&[&good, &good, &bad]), 2),
        ] {
            for mode in MODES {
                let out = read_all(&data, mode, ValidationLevel::Structural);
                assert_eq!(out.len(), 3, "{name} {mode:?} at {bad_at}: {out:?}");
                for (i, outcome) in out.iter().enumerate() {
                    if i == bad_at {
                        let Outcome::Error(e) = outcome else {
                            panic!("{name} {mode:?}: expected an error, got {outcome:?}");
                        };
                        assert_eq!(e.code(), "E001");
                        assert_eq!(position(e).0, Some(i + 1));
                        assert_eq!(position(e).1, Some(i * good.len()));
                    } else {
                        assert!(
                            matches!(outcome, Outcome::Record(errors) if errors.is_empty()),
                            "{name} {mode:?}: record {i} is {outcome:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn unusable_record_length_without_terminator_skips_to_end() {
    let good = fixture("simple_book.mrc");
    let mut bad = fixture("error_fixtures/e001_record_length_non_digit.bin");
    bad.retain(|&b| b != 0x1D);
    for mode in MODES {
        let out = read_all(&concat(&[&good, &bad]), mode, ValidationLevel::Structural);
        assert_eq!(out.len(), 2, "{mode:?}: {out:?}");
        assert!(matches!(&out[1], Outcome::Error(e) if e.code() == "E001"));
    }
}

#[test]
fn terminator_inside_an_unusable_leader_resumes_at_the_next_byte() {
    // The bytes after a record whose declared length is too short: its tail
    // (ending in a record terminator) and then a good record. The reader
    // takes the tail's first 24 bytes as a leader, finds the terminator in
    // them, and reads the good record that starts after it.
    let good = fixture("simple_book.mrc");
    let tail = b"tail of a record\x1e\x1d";
    for mode in MODES {
        let out = read_all(
            &concat(&[&good, tail, &good]),
            mode,
            ValidationLevel::Structural,
        );
        assert_eq!(out.len(), 3, "{mode:?}: {out:?}");
        assert!(matches!(&out[1], Outcome::Error(e) if e.code() == "E001"));
        assert!(matches!(&out[2], Outcome::Record(errors) if errors.is_empty()));
    }
}

#[test]
fn invalid_leader_consumes_its_record_in_strict_mode() {
    let good = fixture("simple_book.mrc");
    let bad = fixture("error_fixtures/e002_invalid_record_status.bin");
    let out = read_all(
        &concat(&[&good, &bad, &good]),
        RecoveryMode::Strict,
        ValidationLevel::StrictMarc,
    );
    assert_eq!(out.len(), 3, "{out:?}");
    let Outcome::Error(e) = &out[1] else {
        panic!("expected an error, got {:?}", out[1]);
    };
    assert_eq!(e.code(), "E002");
    assert_eq!(position(e), (Some(2), Some(good.len()), Some(0)));
    assert!(matches!(&out[2], Outcome::Record(errors) if errors.is_empty()));
}

#[test]
fn trailing_partial_leader_is_a_truncated_record() {
    let good = fixture("simple_book.mrc");
    for mode in MODES {
        let out = read_all(
            &concat(&[&good, b"00150nam"]),
            mode,
            ValidationLevel::Structural,
        );
        assert_eq!(out.len(), 2, "{mode:?}: {out:?}");
        let Outcome::Error(e) = &out[1] else {
            panic!("expected an error, got {:?}", out[1]);
        };
        assert_eq!(e.code(), "E005");
        assert_eq!(position(e), (Some(2), Some(good.len()), Some(0)));
    }
}

#[test]
fn trailing_whitespace_is_the_end_of_input() {
    let good = fixture("simple_book.mrc");
    for tail in [&b"\n"[..], b"\r\n", b"  \n\n"] {
        for mode in MODES {
            let out = read_all(&concat(&[&good, tail]), mode, ValidationLevel::Structural);
            assert_eq!(out.len(), 1, "{tail:?} {mode:?}: {out:?}");
        }
    }
}

#[test]
fn authority_reader_errors_carry_stream_positions() {
    let good = fixture("simple_authority.mrc");
    let bad = fixture("error_fixtures/e106_authority_field_too_short.bin");
    let data = concat(&[&good, &bad, &good, &bad]);
    for mode in MODES {
        let mut reader =
            AuthorityMarcReader::new(Cursor::new(data.clone())).with_recovery_mode(mode);
        let mut errors = Vec::new();
        for _ in 0..4 {
            match reader.read_record() {
                Ok(Some(record)) => errors.extend(record.errors.iter().map(position)),
                Ok(None) => panic!("{mode:?}: stream ended early"),
                Err(e) => errors.push(position(&e)),
            }
        }
        assert!(reader.read_record().unwrap().is_none());
        assert_eq!(errors.len(), 2, "{mode:?}: {errors:?}");
        let relative = errors[0].2.expect("record-relative offset");
        assert_eq!(errors[0].0, Some(2));
        assert_eq!(errors[0].1, Some(good.len() + relative));
        assert_eq!(errors[1].0, Some(4));
        assert_eq!(
            errors[1].1,
            Some(2 * good.len() + bad.len() + relative),
            "{mode:?}"
        );
    }
}

#[test]
fn holdings_reader_errors_carry_stream_positions() {
    let good = fixture("simple_holdings.mrc");
    // A non-digit in the first directory entry's field length (E101).
    let mut bad = good.clone();
    bad[27] = b'X';
    let data = concat(&[&good, &bad, &good, &bad]);
    for mode in MODES {
        let mut reader =
            HoldingsMarcReader::new(Cursor::new(data.clone())).with_recovery_mode(mode);
        let mut errors = Vec::new();
        for _ in 0..4 {
            match reader.read_record() {
                Ok(Some(record)) => errors.extend(record.errors.iter().map(position)),
                Ok(None) => panic!("{mode:?}: stream ended early"),
                Err(e) => errors.push(position(&e)),
            }
        }
        assert!(reader.read_record().unwrap().is_none());
        assert_eq!(
            errors,
            vec![
                (Some(2), Some(good.len() + 27), Some(27)),
                (Some(4), Some(3 * good.len() + 27), Some(27)),
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn parallel_parse_errors_carry_buffer_positions() {
    let good = fixture("simple_book.mrc");
    let bad = fixture("error_fixtures/e101_directory_non_digit_length.bin");
    let data = concat(&[&good, &good, &bad]);
    let boundaries = [
        (0, good.len()),
        (good.len(), good.len()),
        (2 * good.len(), bad.len()),
    ];
    let err = parse_batch_parallel(&boundaries, &data).expect_err("third record is bad");
    assert_eq!(
        position(&err),
        (Some(3), Some(2 * good.len() + 27), Some(27))
    );
}

#[test]
fn whitespace_between_records_is_skipped() {
    let good = fixture("simple_book.mrc");
    let authority = fixture("simple_authority.mrc");
    let holdings = fixture("simple_holdings.mrc");
    for gap in [&b"\n"[..], b"\r\n", b"   ", b"\t", b"\r\n\r\n"] {
        for mode in MODES {
            let data = concat(&[gap, &good, gap, &good, gap]);
            let out = read_all(&data, mode, ValidationLevel::Structural);
            assert!(
                matches!(&out[..], [Outcome::Record(a), Outcome::Record(b)] if a.is_empty() && b.is_empty()),
                "{gap:?} {mode:?}: {out:?}"
            );

            let data = concat(&[&authority, gap, &authority]);
            let mut reader = AuthorityMarcReader::new(Cursor::new(data)).with_recovery_mode(mode);
            assert!(reader.read_record().unwrap().is_some());
            assert!(reader.read_record().unwrap().is_some());
            assert!(reader.read_record().unwrap().is_none());

            let data = concat(&[&holdings, gap, &holdings]);
            let mut reader = HoldingsMarcReader::new(Cursor::new(data)).with_recovery_mode(mode);
            assert!(reader.read_record().unwrap().is_some());
            assert!(reader.read_record().unwrap().is_some());
            assert!(reader.read_record().unwrap().is_none());
        }
    }
}

#[test]
fn errors_after_whitespace_point_at_the_record() {
    let good = fixture("simple_book.mrc");
    let bad = fixture("error_fixtures/e101_directory_non_digit_length.bin");
    let data = concat(&[&good, b"\r\n", &bad]);
    let out = read_all(&data, RecoveryMode::Strict, ValidationLevel::Structural);
    assert_eq!(
        position(bad_record_error(&out[1])),
        (Some(2), Some(good.len() + 2 + 27), Some(27))
    );
}

/// Returns `data`, then fails every read.
struct FailAfter(Cursor<Vec<u8>>);

impl std::io::Read for FailAfter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.read(buf)? {
            0 => Err(std::io::Error::other("device error")),
            n => Ok(n),
        }
    }
}

#[test]
fn read_error_while_skipping_a_record_ends_the_stream() {
    let good = fixture("simple_book.mrc");
    let mut bad = good.clone();
    bad[0] = b'X';
    bad.pop();
    let data = concat(&[&good, &bad]);
    let mut reader = MarcReader::new(FailAfter(Cursor::new(data)));
    assert!(reader.read_record().unwrap().is_some());
    let err = reader.read_record().expect_err("the second record is bad");
    assert_eq!(err.code(), "E001");
    assert_eq!(position(&err).0, Some(2));
    let err = reader.read_record().expect_err("then the read error");
    assert!(matches!(err, MarcError::IoError { .. }), "{err:?}");
    assert_eq!(position(&err).0, Some(3));
    assert!(reader.read_record().unwrap().is_none());
    assert!(reader.read_record().unwrap().is_none());
}

#[test]
fn read_error_ends_every_reader() {
    let mut reader = MarcReader::new(FailAfter(Cursor::new(Vec::new())));
    assert!(reader.read_record().is_err());
    assert!(reader.read_record().unwrap().is_none());
    let mut reader = AuthorityMarcReader::new(FailAfter(Cursor::new(Vec::new())));
    assert!(reader.read_record().is_err());
    assert!(reader.read_record().unwrap().is_none());
    let mut reader = HoldingsMarcReader::new(FailAfter(Cursor::new(Vec::new())));
    assert!(reader.read_record().is_err());
    assert!(reader.read_record().unwrap().is_none());
}

#[test]
fn recovery_cap_error_points_at_the_record_that_tripped_it() {
    let good = fixture("simple_book.mrc");
    let bad_length = fixture("error_fixtures/e001_record_length_non_digit.bin");
    let bad_directory = fixture("error_fixtures/e101_directory_non_digit_length.bin");
    let data = concat(&[&bad_length, &bad_directory, &bad_directory, &good]);
    let mut reader = MarcReader::new(Cursor::new(data))
        .with_recovery_mode(RecoveryMode::Lenient)
        .with_max_errors(1);
    assert_eq!(reader.read_record().unwrap_err().code(), "E001");
    assert_eq!(reader.read_record().unwrap().unwrap().errors.len(), 1);
    let err = reader.read_record().expect_err("the cap trips");
    assert_eq!(err.code(), "E099");
    assert_eq!(
        (position(&err).0, position(&err).1),
        (Some(3), Some(bad_length.len() + bad_directory.len()))
    );
    assert!(reader.read_record().unwrap().is_none());

    for good in [
        fixture("simple_authority.mrc"),
        fixture("simple_holdings.mrc"),
    ] {
        let mut bad_length = good.clone();
        bad_length[0] = b'X';
        let mut bad_directory = good.clone();
        bad_directory[27] = b'X';
        let data = concat(&[&bad_length, &bad_directory, &bad_directory, &good]);
        let expected = (Some(3), Some(2 * good.len()));
        if good[6] == b'z' {
            let mut reader = AuthorityMarcReader::new(Cursor::new(data))
                .with_recovery_mode(RecoveryMode::Lenient)
                .with_max_errors(1);
            assert_eq!(reader.read_record().unwrap_err().code(), "E001");
            assert!(reader.read_record().unwrap().is_some());
            let err = reader.read_record().expect_err("the cap trips");
            assert_eq!(err.code(), "E099");
            assert_eq!((position(&err).0, position(&err).1), expected);
        } else {
            let mut reader = HoldingsMarcReader::new(Cursor::new(data))
                .with_recovery_mode(RecoveryMode::Lenient)
                .with_max_errors(1);
            assert_eq!(reader.read_record().unwrap_err().code(), "E001");
            assert!(reader.read_record().unwrap().is_some());
            let err = reader.read_record().expect_err("the cap trips");
            assert_eq!(err.code(), "E099");
            assert_eq!((position(&err).0, position(&err).1), expected);
        }
    }
}

/// Every error a reader reports, raised or recorded on a record, carries
/// its record index and stream byte offset, whatever the damage.
#[test]
fn every_error_carries_its_position() {
    let good = fixture("simple_book.mrc");
    let mut damaged: Vec<Vec<u8>> = std::fs::read_dir("tests/data/error_fixtures")
        .expect("fixture directory")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "bin"))
        .map(|path| std::fs::read(path).expect("fixture"))
        .collect();
    // A record length shorter than the record: the next record starts
    // inside this one, and its directory walk meets non-digits.
    damaged.push(concat(&[b"00030", &good[5..]]));
    damaged.push(concat(&[b"99999", &good[5..]]));
    let mut errors_seen = 0;
    for bad in &damaged {
        for data in [
            concat(&[bad]),
            concat(&[&good, bad, &good]),
            concat(&[&good, b"\n", bad]),
        ] {
            for mode in MODES {
                for level in [ValidationLevel::Structural, ValidationLevel::StrictMarc] {
                    let mut errors = Vec::new();
                    for outcome in read_all(&data, mode, level) {
                        match outcome {
                            Outcome::Record(recorded) => errors.extend(recorded),
                            Outcome::Error(e) => errors.push(e),
                        }
                    }
                    let mut reader = AuthorityMarcReader::new(Cursor::new(data.clone()))
                        .with_recovery_mode(mode);
                    let mut reader2 =
                        HoldingsMarcReader::new(Cursor::new(data.clone())).with_recovery_mode(mode);
                    for _ in 0..20 {
                        match reader.read_record() {
                            Ok(Some(record)) => errors.extend(record.errors.iter().cloned()),
                            Ok(None) => break,
                            Err(e) => errors.push(e),
                        }
                    }
                    for _ in 0..20 {
                        match reader2.read_record() {
                            Ok(Some(record)) => errors.extend(record.errors.iter().cloned()),
                            Ok(None) => break,
                            Err(e) => errors.push(e),
                        }
                    }
                    for e in &errors {
                        let (record_index, byte_offset, _) = position(e);
                        assert!(
                            record_index.is_some() && byte_offset.is_some(),
                            "{mode:?} {level:?}: {e:?}"
                        );
                    }
                    errors_seen += errors.len();
                }
            }
        }
    }
    assert!(errors_seen > 1000, "{errors_seen}");
}

/// Each record's outcome from a reader: `Ok(())` for a record, the error
/// code otherwise.
fn outcomes<T>(mut next: impl FnMut() -> mrrc::Result<Option<T>>) -> Vec<Result<(), String>> {
    let mut out = Vec::new();
    loop {
        assert!(out.len() < 10, "reader did not reach the end of its input");
        match next() {
            Ok(Some(_)) => out.push(Ok(())),
            Ok(None) => return out,
            Err(e) => out.push(Err(e.code().to_string())),
        }
    }
}

#[test]
#[allow(clippy::result_large_err)] // the closures return the readers' own Result
fn non_ascii_leader_byte_is_an_invalid_leader_in_every_reader() {
    let expected = vec![Ok(()), Err("E002".to_string()), Ok(())];
    for position in [5, 9, 17, 19, 22] {
        let patch = |good: &[u8]| {
            let mut bad = good.to_vec();
            bad[position] = 0xE9;
            concat(&[good, &bad, good])
        };

        let book = fixture("simple_book.mrc");
        let data = patch(&book);
        let mut reader = MarcReader::new(Cursor::new(data.clone()));
        assert_eq!(
            outcomes(|| reader.read_record()),
            expected,
            "bib {position}"
        );

        let authority = fixture("simple_authority.mrc");
        let mut reader = AuthorityMarcReader::new(Cursor::new(patch(&authority)));
        assert_eq!(
            outcomes(|| reader.read_record()),
            expected,
            "auth {position}"
        );

        let holdings = fixture("simple_holdings.mrc");
        let mut reader = HoldingsMarcReader::new(Cursor::new(patch(&holdings)));
        assert_eq!(
            outcomes(|| reader.read_record()),
            expected,
            "hold {position}"
        );

        let config = mrrc::producer_consumer_pipeline::PipelineConfig::default();
        let pipeline = mrrc::producer_consumer_pipeline::ProducerConsumerPipeline::from_reader(
            Cursor::new(data.clone()),
            &config,
        );
        assert_eq!(
            outcomes(|| pipeline.next()),
            expected,
            "pipeline {position}"
        );

        let boundaries = [(book.len(), book.len())];
        let err = parse_batch_parallel(&boundaries, &data).expect_err("non-ASCII leader");
        assert_eq!(err.code(), "E002", "batch {position}");
    }
}
