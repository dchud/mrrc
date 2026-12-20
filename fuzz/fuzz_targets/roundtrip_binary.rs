#![no_main]

use libfuzzer_sys::fuzz_target;
use mrrc::{MarcReader, MarcWriter};
use std::io::Cursor;

/// Directory tags of a record the writer emitted, in directory order.
fn directory_tags(buf: &[u8]) -> Vec<&[u8]> {
    let base: usize = std::str::from_utf8(&buf[12..17])
        .expect("writer emits an ASCII base address")
        .parse()
        .expect("writer emits a numeric base address");
    buf[24..base - 1]
        .chunks_exact(12)
        .map(|entry| &entry[..3])
        .collect()
}

// Reader → writer → reader coupling. `Err` from either is correct behavior
// on inputs outside the writer's representable range. Field order must
// survive: the writer's directory lists the record's fields in record
// order, and reading the written bytes gives back the same tag sequence.
// See docs/contributing/fuzzing.md for the asserted property.
fuzz_target!(|data: &[u8]| {
    let mut reader = MarcReader::new(Cursor::new(data));
    while let Ok(Some(record)) = reader.read_record() {
        let mut buf = Vec::new();
        if MarcWriter::new(&mut buf).write_record(&record).is_err() {
            continue;
        }
        let tags: Vec<&[u8]> = record.fields().iter().map(|f| f.tag().as_bytes()).collect();
        assert_eq!(directory_tags(&buf), tags, "directory order differs from record order");

        let mut second = MarcReader::new(Cursor::new(&buf[..]));
        if let Ok(Some(reparsed)) = second.read_record() {
            let reparsed_tags: Vec<&[u8]> =
                reparsed.fields().iter().map(|f| f.tag().as_bytes()).collect();
            assert_eq!(reparsed_tags, tags, "re-read order differs from record order");
        }
        while let Ok(Some(_)) = second.read_record() {}
    }
});
