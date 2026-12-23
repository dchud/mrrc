#![no_main]

use libfuzzer_sys::fuzz_target;
use mrrc::json::{json_to_record, json_to_records, record_to_json};

// Drive the MARC-in-JSON reader over arbitrary bytes, and check that every
// record it reads survives a write and a second read unchanged. An `Err`
// from the reader is correct behavior on malformed input, so it is
// discarded; libfuzzer flags panics, OOMs, timeouts, and failed asserts.
fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(records) = json_to_records(text) else {
        return;
    };
    for record in records {
        let again = json_to_record(&record_to_json(&record).unwrap())
            .expect("a record read from MARC-in-JSON reads back from its own output");
        assert_eq!(again.leader, record.leader);
        assert_eq!(again.fields(), record.fields());
    }
});
