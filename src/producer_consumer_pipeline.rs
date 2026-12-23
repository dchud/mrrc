//! Producer-Consumer Pipeline with Backpressure
//!
//! Implements a bounded channel pipeline for high-performance batch reading
//! from Rust file I/O backend (no GIL overhead).
//!
//! Design:
//! - **Producer:** Background task reading file chunks, cutting them into records, parsing batches
//! - **Consumer:** Python-facing iterator that drains the bounded channel
//! - **Backpressure:** Channel holds a small number of parsed batches; blocks the producer when full
//! - **GIL:** Producer runs without GIL; consumer manages GIL on retrieval
//!
//! The producer cuts the input into records by the rules every reader uses
//! ([`crate::iso2709::frame_record`]: the record length in each leader,
//! whitespace between records skipped, a record whose length cannot be used
//! skipped through the next record terminator) and parses them in strict
//! mode. The consumer receives each record's outcome in input order: a
//! record, or the error that record raised, with the record index and byte
//! offset [`crate::MarcReader`] reports for it in strict mode. A read error
//! from the source ends the stream after it is delivered.

use crate::encoding::{CharacterCoding, Utf8Handling};
use crate::error::{MarcError, Result};
use crate::iso2709::{Frame, LEADER_LEN, ParseContext, find_record_terminator, frame_record};
use crate::iso2709_skeleton::ParseOptions;
use crate::reader::parse_record_from_shared_bytes_with_options;
use crate::record::Record;
use crossbeam_channel::{Receiver, Sender, bounded};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// Configuration for the producer-consumer pipeline
#[derive(Debug, Clone)]
pub struct PipelineConfig {
    /// Bytes read from the source per chunk; the records that end in one
    /// chunk are parsed together as one batch. Values below 1 read 1 byte
    /// per chunk.
    pub buffer_size: usize,
    /// Channel capacity in parsed batches (one batch is one parsed file chunk)
    pub channel_capacity: usize,
    /// How each record's encoding is chosen, as
    /// [`MarcReader::with_character_coding`](crate::MarcReader::with_character_coding)
    /// chooses it.
    pub character_coding: CharacterCoding,
    /// What to do with invalid UTF-8, as
    /// [`MarcReader::with_utf8_handling`](crate::MarcReader::with_utf8_handling)
    /// does.
    pub utf8_handling: Utf8Handling,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            buffer_size: 512 * 1024, // 512 KB
            channel_capacity: 4,     // up to 4 parsed batches buffered
            character_coding: CharacterCoding::default(),
            utf8_handling: Utf8Handling::default(),
        }
    }
}

/// One parsed chunk: each record's outcome, in input order.
type Batch = Vec<Result<Record>>;

/// A record cut from the input: where its bytes are in the framer's
/// buffer, to parse, or the error it raised while being cut.
enum Slot {
    Record {
        at: usize,
        len: usize,
        record_index: usize,
        record_start: usize,
    },
    Failed(MarcError),
}

/// Cuts the input into records as it arrives, chunk by chunk.
#[derive(Default)]
struct Framer {
    /// Bytes read; those before `pos` are consumed.
    pending: Vec<u8>,
    pos: usize,
    /// Stream offset of `pending[pos]`.
    offset: usize,
    /// Records cut so far, including records that raised errors.
    records: usize,
    /// Inside a record whose length cannot be used: consume through the
    /// next record terminator.
    skipping: bool,
    /// No bytes follow `pending`.
    at_end: bool,
}

impl Framer {
    /// Append a chunk read from the source.
    fn push(&mut self, chunk: &[u8]) {
        self.pending.drain(..self.pos);
        self.pos = 0;
        self.pending.extend_from_slice(chunk);
    }

    fn consume(&mut self, n: usize) {
        self.pos += n;
        self.offset += n;
    }

    /// Start the next record at the current offset: a context positioned
    /// at its first byte, for its errors.
    fn begin_record(&mut self) -> ParseContext {
        let mut ctx = ParseContext::new();
        ctx.record_index = self.records;
        ctx.stream_byte_offset = self.offset;
        ctx.begin_record();
        self.records += 1;
        ctx
    }

    /// Cut every record the bytes read so far complete, in input order, into
    /// `slots`, which point into `pending` until the next [`Framer::push`].
    /// Returns `false` once the input has ended.
    fn cut(&mut self, slots: &mut Vec<Slot>) -> bool {
        loop {
            let buf = &self.pending[self.pos..];
            if self.skipping {
                if let Some(i) = find_record_terminator(buf) {
                    self.consume(i + 1);
                    self.skipping = false;
                    continue;
                }
                self.consume(buf.len());
                return !self.at_end;
            }
            match frame_record(buf, self.at_end) {
                Frame::Gap(len) => self.consume(len),
                Frame::NeedMore(_) => return true,
                Frame::End => return false,
                Frame::Record(len) => {
                    self.records += 1;
                    slots.push(Slot::Record {
                        at: self.pos,
                        len,
                        record_index: self.records,
                        record_start: self.offset,
                    });
                    self.consume(len);
                },
                Frame::Truncated { len, declared } => {
                    let mut ctx = self.begin_record();
                    ctx.advance(LEADER_LEN);
                    let err = ctx
                        .err_truncated_record(Some(declared - LEADER_LEN), Some(len - LEADER_LEN));
                    slots.push(Slot::Failed(err));
                    self.consume(len);
                },
                Frame::PartialLeader(len) => {
                    let bytes = buf[..len].to_vec();
                    let err = self.begin_record().err_partial_leader(&bytes);
                    slots.push(Slot::Failed(err));
                    self.consume(len);
                },
                Frame::BadLength(expected) => {
                    let leader: [u8; LEADER_LEN] = buf[..LEADER_LEN]
                        .try_into()
                        .expect("frame_record read a full leader");
                    let err = self.begin_record().err_record_length(&leader, expected);
                    slots.push(Slot::Failed(err));
                    // The skip starts at the record's first byte: the
                    // terminator may fall inside the leader.
                    self.skipping = true;
                },
            }
        }
    }
}

/// Parse the records cut from `buf` in parallel, keeping their order.
fn parse_slots(buf: &[u8], slots: Vec<Slot>, options: ParseOptions) -> Batch {
    slots
        .into_par_iter()
        .map(|slot| match slot {
            Slot::Record {
                at,
                len,
                record_index,
                record_start,
            } => parse_record_from_shared_bytes_with_options(
                &Arc::new(buf[at..at + len].to_vec()),
                options,
                record_index,
                record_start,
            )
            .and_then(|record| {
                record.ok_or_else(|| {
                    MarcError::invalid_field_msg(format!(
                        "Record {record_index} at offset {record_start} parsed as empty"
                    ))
                })
            }),
            Slot::Failed(err) => Err(err),
        })
        .collect()
}

/// Producer task: reads the source, cuts it into records, parses each
/// chunk's records in parallel, and sends their outcomes to the channel.
/// Stops at the end of the input, after a read error, or when the consumer
/// is gone.
fn producer_task<R: Read>(mut source: R, sender: &Sender<Batch>, config: &PipelineConfig) {
    let mut chunk = vec![0u8; config.buffer_size.max(1)];
    let mut framer = Framer::default();
    let options = ParseOptions::default()
        .with_character_coding(config.character_coding)
        .with_utf8_handling(config.utf8_handling);

    loop {
        let mut slots = Vec::new();
        let more = framer.cut(&mut slots);
        // Send the whole parsed batch as one channel message (blocks if
        // full = backpressure). One send per chunk instead of one per
        // record; the consumer drains a local buffer. A send fails only
        // when the consumer has been dropped.
        if !slots.is_empty()
            && sender
                .send(parse_slots(&framer.pending, slots, options))
                .is_err()
        {
            return;
        }
        if !more {
            return;
        }
        match source.read(&mut chunk) {
            Ok(0) => framer.at_end = true,
            Ok(n) => framer.push(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {},
            Err(e) => {
                let err = MarcError::from(e)
                    .with_record_index(Some(framer.records + 1))
                    .with_byte_offset(Some(framer.offset));
                let _ = sender.send(vec![Err(err)]);
                return;
            },
        }
    }
}

/// Consumer-facing pipeline handle
#[derive(Debug)]
pub struct ProducerConsumerPipeline {
    receiver: Receiver<Batch>,
    /// Outcomes drained from the most recent batch but not yet handed out.
    /// The channel delivers a batch per chunk; the consumer hands outcomes
    /// out one at a time from here. A `Mutex` provides the interior
    /// mutability the `&self` accessors need; the consumer is
    /// single-threaded, so the lock is uncontended and is never held across
    /// the blocking channel `recv`.
    buffer: Mutex<VecDeque<Result<Record>>>,
    /// The producer thread, joined once the channel closes so that a panic
    /// in it reaches the consumer.
    producer: Mutex<Option<thread::JoinHandle<()>>>,
}

impl ProducerConsumerPipeline {
    /// Create a new pipeline from a file path
    ///
    /// Spawns producer thread that reads and parses in background.
    /// Consumer drains results via `next()`.
    ///
    /// # Errors
    ///
    /// Returns [`MarcError::IoError`] if the file cannot be opened.
    pub fn from_file(path: impl AsRef<Path>, config: &PipelineConfig) -> Result<Self> {
        let path = path.as_ref();
        let file = File::open(path)
            .map_err(|e| MarcError::from(e).with_source_name(Some(path.display().to_string())))?;
        Ok(Self::from_reader(file, config))
    }

    /// Create a new pipeline over any byte source, read on a background
    /// thread.
    pub fn from_reader<R: Read + Send + 'static>(source: R, config: &PipelineConfig) -> Self {
        let (sender, receiver) = bounded(config.channel_capacity);
        let producer_config = config.clone();
        let producer = thread::spawn(move || producer_task(source, &sender, &producer_config));

        ProducerConsumerPipeline {
            receiver,
            buffer: Mutex::new(VecDeque::new()),
            producer: Mutex::new(Some(producer)),
        }
    }

    /// Lock the local outcome buffer, recovering from a poisoned lock (a
    /// poisoned buffer still holds valid outcomes — no need to abort).
    fn lock_buffer(&self) -> MutexGuard<'_, VecDeque<Result<Record>>> {
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called once the channel is closed and drained: join the producer
    /// and, if it panicked, continue the panic in the consumer.
    fn finish(&self) {
        let handle = self
            .producer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle
            && let Err(payload) = handle.join()
        {
            std::panic::resume_unwind(payload);
        }
    }

    /// Try to get the next record without blocking.
    ///
    /// Returns:
    /// - `Ok(Some(record))` if a record is buffered or a batch is waiting
    /// - `Ok(None)` if nothing is available yet, or the input is exhausted
    /// - `Err` with the error of the next record, if it failed to parse or
    ///   the source could not be read
    ///
    /// # Errors
    ///
    /// The next record's parse error, or the source's read error.
    pub fn try_next(&self) -> Result<Option<Record>> {
        use crossbeam_channel::TryRecvError;

        loop {
            if let Some(outcome) = self.lock_buffer().pop_front() {
                return outcome.map(Some);
            }
            // Buffer empty: pull the next batch without blocking and refill.
            match self.receiver.try_recv() {
                Ok(batch) => self.lock_buffer().extend(batch),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => {
                    self.finish();
                    return Ok(None);
                },
            }
        }
    }

    /// Get the next record, blocking if necessary.
    ///
    /// Returns:
    /// - `Ok(Some(record))` if a record is available (buffered or from a batch)
    /// - `Ok(None)` at the end of the input
    /// - `Err` with the error of the next record, if it failed to parse or
    ///   the source could not be read
    ///
    /// # Errors
    ///
    /// The next record's parse error, or the source's read error.
    pub fn next(&self) -> Result<Option<Record>> {
        loop {
            if let Some(outcome) = self.lock_buffer().pop_front() {
                return outcome.map(Some);
            }
            // Buffer empty: block for the next batch, then refill. The lock is
            // not held across recv, so a blocked consumer never holds it.
            if let Ok(batch) = self.receiver.recv() {
                self.lock_buffer().extend(batch);
            } else {
                // Channel closed and drained: the end of the input.
                self.finish();
                return Ok(None);
            }
        }
    }

    /// Consume pipeline and return an iterator over records
    ///
    /// Yields each record's outcome until the end of the input. Blocks if
    /// producer is slow.
    #[allow(clippy::should_implement_trait)]
    pub fn into_iter(self) -> impl Iterator<Item = Result<Record>> {
        // Hand out any outcomes already buffered by next()/try_next(), then
        // flatten the remaining batches off the channel, then join the
        // producer so a panic in it reaches the consumer.
        let buffered = self
            .buffer
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        let mut producer = self
            .producer
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        buffered
            .into_iter()
            .chain(self.receiver.into_iter().flatten())
            .chain(std::iter::from_fn(move || {
                if let Some(handle) = producer.take()
                    && let Err(payload) = handle.join()
                {
                    std::panic::resume_unwind(payload);
                }
                None
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pipeline_config_default() {
        let config = PipelineConfig::default();
        assert_eq!(config.buffer_size, 512 * 1024);
        assert_eq!(config.channel_capacity, 4);
    }

    #[test]
    fn test_pipeline_file_not_found() {
        let config = PipelineConfig::default();
        let result = ProducerConsumerPipeline::from_file("/nonexistent/path", &config);
        let Err(MarcError::IoError { cause, .. }) = result else {
            panic!("expected an I/O error");
        };
        assert_eq!(cause.kind(), std::io::ErrorKind::NotFound);
    }

    /// Build a valid bibliographic record with the given 001 control number.
    fn build_record(control_number: &str) -> Record {
        use crate::leader::Leader;
        use crate::record::Field;
        let leader = Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: ' ',
            character_coding: 'a',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };
        let mut record = Record::new(leader);
        record.add_control_field("001", control_number.to_string());
        let field = Field::builder("245", '1', '0')
            .subfield_str('a', "Title")
            .build();
        record.add_field(field);
        record
    }

    /// The pipeline must deliver every record exactly once, in input order,
    /// across many file chunks. A small buffer and channel capacity force the
    /// records to span many chunks (and exercise backpressure), so the test
    /// guards the producer's batching and the consumer's drain regardless of
    /// how records are grouped onto the channel.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_preserves_order_and_count_across_chunks() {
        use crate::writer::MarcWriter;
        use std::io::Write;

        let n = 50;
        let mut bytes = Vec::new();
        for i in 0..n {
            let record = build_record(&format!("rec{i:04}"));
            let mut buf = Vec::new();
            MarcWriter::new(&mut buf)
                .write_record(&record)
                .expect("write should succeed");
            bytes.extend_from_slice(&buf);
        }

        let mut tmp = tempfile::NamedTempFile::new().expect("temp file");
        tmp.write_all(&bytes).expect("write temp");

        // Small buffer + small capacity force many chunks and backpressure.
        let config = PipelineConfig {
            buffer_size: 256,
            channel_capacity: 4,
            ..PipelineConfig::default()
        };
        let pipeline =
            ProducerConsumerPipeline::from_file(tmp.path().to_str().expect("utf8 path"), &config)
                .expect("pipeline opens");

        let got: Vec<Record> = pipeline.into_iter().map(|r| r.expect("record")).collect();

        assert_eq!(got.len(), n, "all records delivered");
        for (i, rec) in got.iter().enumerate() {
            assert_eq!(
                rec.get_control_field("001"),
                Some(format!("rec{i:04}").as_str()),
                "record {i} out of order or corrupted"
            );
        }
    }

    /// `next()` and `try_next()` must hand out records one at a time in order
    /// even though the channel now delivers whole batches — the local buffer
    /// has to be drained before the next batch is pulled.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_next_drains_batches_in_order() {
        use crate::writer::MarcWriter;
        use std::io::Write;

        let n = 30;
        let mut bytes = Vec::new();
        for i in 0..n {
            let record = build_record(&format!("rec{i:04}"));
            let mut buf = Vec::new();
            MarcWriter::new(&mut buf)
                .write_record(&record)
                .expect("write should succeed");
            bytes.extend_from_slice(&buf);
        }

        let mut tmp = tempfile::NamedTempFile::new().expect("temp file");
        tmp.write_all(&bytes).expect("write temp");

        let config = PipelineConfig {
            buffer_size: 512,
            channel_capacity: 2,
            ..PipelineConfig::default()
        };
        let pipeline =
            ProducerConsumerPipeline::from_file(tmp.path().to_str().expect("utf8 path"), &config)
                .expect("pipeline opens");

        let mut seen = 0;
        while let Some(record) = pipeline.next().expect("next should succeed") {
            assert_eq!(
                record.get_control_field("001"),
                Some(format!("rec{seen:04}").as_str()),
                "record {seen} out of order"
            );
            seen += 1;
        }
        assert_eq!(seen, n, "next() delivered every record");
    }

    /// Serialize records with the given 001 values into one byte stream.
    fn stream_of(control_numbers: &[&str]) -> Vec<u8> {
        use crate::writer::MarcWriter;
        let mut bytes = Vec::new();
        for cn in control_numbers {
            MarcWriter::new(&mut bytes)
                .write_record(&build_record(cn))
                .expect("write should succeed");
        }
        bytes
    }

    /// A record that fails to parse reaches the consumer as its error, in
    /// input order and with its stream position, and the records after it
    /// are still delivered.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_delivers_parse_errors_in_order() {
        let good = stream_of(&["rec0"]);
        let mut bad = good.clone();
        // A non-digit in the first directory entry's field length (E101).
        bad[27] = b'X';
        let data = [good.clone(), bad, good.clone()].concat();
        for buffer_size in [7, 64, 4096] {
            let config = PipelineConfig {
                buffer_size,
                channel_capacity: 2,
                ..PipelineConfig::default()
            };
            let pipeline =
                ProducerConsumerPipeline::from_reader(std::io::Cursor::new(data.clone()), &config);
            let outcomes: Vec<Result<Record>> = pipeline.into_iter().collect();
            assert_eq!(outcomes.len(), 3, "buffer_size {buffer_size}");
            assert!(outcomes[0].is_ok());
            let err = outcomes[1].as_ref().expect_err("second record is bad");
            assert_eq!(err.code(), "E101");
            let md = err.metadata();
            assert_eq!(md.record_index, Some(2));
            assert_eq!(md.byte_offset, Some(good.len() + 27));
            assert!(outcomes[2].is_ok());
        }
    }

    /// `next()` returns a bad record's error and then continues.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_next_returns_errors_then_continues() {
        let good = stream_of(&["rec0"]);
        let mut bad = good.clone();
        bad[0] = b'X';
        let data = [bad, good].concat();
        let pipeline = ProducerConsumerPipeline::from_reader(
            std::io::Cursor::new(data),
            &PipelineConfig::default(),
        );
        let err = pipeline.next().expect_err("first record is bad");
        assert_eq!(err.code(), "E001");
        assert!(pipeline.next().expect("second record").is_some());
        assert!(pipeline.next().expect("end of input").is_none());
    }

    /// Bytes after the last record terminator: whitespace is the end of
    /// the input; anything else raises an error.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_trailing_bytes() {
        let good = stream_of(&["rec0"]);
        for (tail, expected) in [(&b"\n"[..], None), (b"00150nam", Some("E005"))] {
            let data = [good.clone(), tail.to_vec()].concat();
            let pipeline = ProducerConsumerPipeline::from_reader(
                std::io::Cursor::new(data),
                &PipelineConfig::default(),
            );
            let outcomes: Vec<Result<Record>> = pipeline.into_iter().collect();
            assert!(outcomes[0].is_ok());
            let codes: Vec<&str> = outcomes[1..]
                .iter()
                .map(|o| o.as_ref().expect_err("trailing outcome").code())
                .collect();
            assert_eq!(codes, expected.into_iter().collect::<Vec<_>>(), "{tail:?}");
        }
    }

    /// What a reader produced for one record: its 001, or its error's code
    /// and position.
    fn summarize(outcome: &Result<Record>) -> String {
        match outcome {
            Ok(record) => format!("{:?}", record.get_control_field("001")),
            Err(e) => {
                let md = e.metadata();
                format!("{} {:?} {:?}", e.code(), md.record_index, md.byte_offset)
            },
        }
    }

    /// The pipeline cuts its input into records as `MarcReader` does, and
    /// reports the same outcomes and positions as `MarcReader` in strict
    /// mode, for damaged input and for whitespace between records, whatever
    /// the chunk size.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_matches_marc_reader() {
        use crate::reader::MarcReader;
        let good = stream_of(&["rec0"]);
        let next = stream_of(&["rec1"]);
        let mut no_terminator = good.clone();
        no_terminator.pop();
        let mut bad_length = good.clone();
        bad_length[0] = b'X';
        let short_length = [b"00030", &good[5..]].concat();
        let long_length = [format!("{:05}", good.len() + 50).as_bytes(), &good[5..]].concat();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("no terminator", [&good[..], &no_terminator, &next].concat()),
            ("short length", [&good[..], &short_length, &next].concat()),
            ("long length", [&long_length[..], &good, &next].concat()),
            ("bad length", [&good[..], &bad_length, &next].concat()),
            (
                "bad length, no terminator",
                [&good[..], &bad_length[..40]].concat(),
            ),
            ("newline between", [&good[..], b"\n", &next].concat()),
            ("CRLF between", [&good[..], b"\r\n", &next].concat()),
            ("spaces between", [&good[..], b"   ", &next].concat()),
            ("leading whitespace", [&b" \n"[..], &good, &next].concat()),
            (
                "truncated tail",
                [&good[..], &next[..next.len() - 10]].concat(),
            ),
            ("partial leader tail", [&good[..], b"00150nam"].concat()),
        ];
        for (name, data) in cases {
            let mut reader = MarcReader::new(std::io::Cursor::new(data.clone()));
            let mut expected = Vec::new();
            loop {
                match reader.read_record() {
                    Ok(Some(record)) => expected.push(summarize(&Ok(record))),
                    Ok(None) => break,
                    Err(e) => expected.push(summarize(&Err(e))),
                }
            }
            for buffer_size in [1, 7, 64, 4096] {
                let config = PipelineConfig {
                    buffer_size,
                    channel_capacity: 2,
                    ..PipelineConfig::default()
                };
                let pipeline = ProducerConsumerPipeline::from_reader(
                    std::io::Cursor::new(data.clone()),
                    &config,
                );
                let got: Vec<String> = pipeline.into_iter().map(|o| summarize(&o)).collect();
                assert_eq!(got, expected, "{name}, buffer_size {buffer_size}");
            }
        }
    }

    /// Input with no record terminator after an unusable record length is
    /// skipped as it is read, to the end of the input.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_skips_unterminated_input_to_the_end() {
        let data = vec![b'X'; 2 * 1024 * 1024];
        let config = PipelineConfig {
            buffer_size: 4096,
            channel_capacity: 2,
            ..PipelineConfig::default()
        };
        let pipeline = ProducerConsumerPipeline::from_reader(std::io::Cursor::new(data), &config);
        let got: Vec<String> = pipeline.into_iter().map(|o| summarize(&o)).collect();
        assert_eq!(got, vec!["E001 Some(1) Some(0)".to_string()]);
    }

    /// A panic in the producer is raised again in the consumer once the
    /// records sent before it have been delivered.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_reraises_a_producer_panic() {
        struct PanicAfter(std::io::Cursor<Vec<u8>>);
        impl Read for PanicAfter {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.0.read(buf)? {
                    0 => panic!("synthetic producer panic"),
                    n => Ok(n),
                }
            }
        }
        let data = stream_of(&["rec0"]);
        let pipeline = ProducerConsumerPipeline::from_reader(
            PanicAfter(std::io::Cursor::new(data.clone())),
            &PipelineConfig::default(),
        );
        assert!(pipeline.next().expect("first record").is_some());
        let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pipeline.next()))
            .expect_err("the producer's panic reaches the consumer");
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"synthetic producer panic")
        );

        let pipeline = ProducerConsumerPipeline::from_reader(
            PanicAfter(std::io::Cursor::new(data)),
            &PipelineConfig::default(),
        );
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pipeline.into_iter().count()
        }));
        assert!(result.is_err());
    }

    /// A read error from the source reaches the consumer after the records
    /// read before it.
    #[test]
    #[cfg_attr(miri, ignore)]
    fn test_pipeline_delivers_read_errors() {
        struct FailAfter(std::io::Cursor<Vec<u8>>);
        impl Read for FailAfter {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.0.read(buf)? {
                    0 => Err(std::io::Error::other("synthetic read failure")),
                    n => Ok(n),
                }
            }
        }
        let data = stream_of(&["rec0", "rec1"]);
        let data_len = data.len();
        let pipeline = ProducerConsumerPipeline::from_reader(
            FailAfter(std::io::Cursor::new(data)),
            &PipelineConfig::default(),
        );
        let outcomes: Vec<Result<Record>> = pipeline.into_iter().collect();
        assert_eq!(outcomes.len(), 3);
        assert!(outcomes[0].is_ok() && outcomes[1].is_ok());
        assert!(matches!(outcomes[2], Err(MarcError::IoError { .. })));
        let md = outcomes[2].as_ref().unwrap_err().metadata();
        assert_eq!((md.record_index, md.byte_offset), (Some(3), Some(data_len)));
    }
}
