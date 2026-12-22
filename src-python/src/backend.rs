//! Backend abstraction for `ReaderBackend` enum
//!
//! This module provides a unified interface for different input sources:
//! - `RustFile`: chunked reads from a `std::fs::File`
//! - `PyBytesBuffer` / `OwnedBytes`: in-memory reads from bytes
//! - `PythonFile`: chunked reads from a Python file-like object (calls
//!   `.read()`)
//!
//! Every backend cuts its input into records with [`next_step`], which
//! applies the core reader's rules ([`mrrc::iso2709::frame_record`]), so
//! they read the same records from the same bytes, including damaged ones.

use crate::chunked_reader::{ChunkedReader, PyReadMethod};
use crate::parse_error::ParseError;
use mrrc::RecoveryMode;
use mrrc::iso2709::{Frame, LEADER_LEN, find_record_terminator, frame_record};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::fs::File;

/// A source of complete ISO 2709 record byte-slices, read one record at a
/// time. Abstracts over the concrete input backends so the batching and
/// parsing layer ([`crate::batched_reader::BatchedReader`]) is generic and
/// unit-testable against a mock source.
pub trait RecordByteSource: std::fmt::Debug {
    /// Read the next record's raw bytes. `Ok(None)` signals the end of the
    /// input; `Err` is an I/O failure or a record that cannot be read. A
    /// record that cannot be read is consumed before its error is returned,
    /// so the next call reads the record after it. An I/O failure ends the
    /// input.
    fn next_record_bytes(&mut self, py: Python<'_>) -> Result<Option<Vec<u8>>, ParseError>;

    /// Bytes consumed from the source so far: the stream offset of the next
    /// read.
    fn position(&self) -> usize;

    /// Stream offset of the first byte of the record the last
    /// [`RecordByteSource::next_record_bytes`] call returned or reported,
    /// after any whitespace before it. Equal to [`RecordByteSource::position`]
    /// after an error that consumed no record.
    fn record_start(&self) -> usize;

    /// Backend kind for diagnostics: `"rust_file"`, `"cursor"`, or
    /// `"python_file"`.
    fn backend_kind(&self) -> &'static str;
}

impl RecordByteSource for ReaderBackend {
    fn next_record_bytes(&mut self, py: Python<'_>) -> Result<Option<Vec<u8>>, ParseError> {
        self.read_next_bytes(py)
    }

    fn position(&self) -> usize {
        match &self.kind {
            BackendKind::RustFile(chunked) => chunked.position(),
            BackendKind::PyBytesBuffer { pos, .. } | BackendKind::OwnedBytes { pos, .. } => *pos,
            BackendKind::PythonFile(chunked) => chunked.position(),
        }
    }

    fn record_start(&self) -> usize {
        match &self.kind {
            BackendKind::RustFile(chunked) => chunked.record_start(),
            BackendKind::PyBytesBuffer { .. } | BackendKind::OwnedBytes { .. } => {
                self.slice_record_start
            },
            BackendKind::PythonFile(chunked) => chunked.record_start(),
        }
    }

    fn backend_kind(&self) -> &'static str {
        self.backend_type()
    }
}

/// What a source does next with its unread input, as decided by
/// [`next_step`].
#[derive(Debug)]
pub enum Step {
    /// The next record is the first `n` bytes. In lenient/permissive mode
    /// this may be fewer bytes than its leader declares, when the input
    /// ends first; the parser records the truncation on `record.errors`.
    Record(usize),
    /// Not decidable until at least this many bytes are available. Only
    /// returned before the end of the input.
    NeedMore(usize),
    /// The input begins with `n` bytes of whitespace before a leader:
    /// consume them and decide again.
    Gap(usize),
    /// The input has ended.
    End,
    /// The next `len` bytes are a record that cannot be read: consume them,
    /// then report `error`.
    Bad { error: ParseError, len: usize },
    /// The next record's length cannot be used, so its end is unknown:
    /// consume from its first byte through the next record terminator (or
    /// to the end of the input when there is none), then report the error.
    Skip(ParseError),
}

/// Decide what the unread input `buf` begins with, by the core reader's
/// rules ([`frame_record`]); `at_end` says no bytes follow `buf`. A record
/// whose body the input cuts short is a `TruncatedRecord` in strict mode;
/// lenient/permissive pass the short record to the parser.
///
/// Errors carry offsets relative to the record's first byte; the caller adds
/// the record's stream position.
pub fn next_step(buf: &[u8], at_end: bool, recovery_mode: RecoveryMode) -> Step {
    match frame_record(buf, at_end) {
        Frame::NeedMore(n) => Step::NeedMore(n),
        Frame::Gap(n) => Step::Gap(n),
        Frame::End => Step::End,
        Frame::PartialLeader(len) => Step::Bad {
            error: ParseError::truncated_record(LEADER_LEN, len)
                .with_record_byte_offset(0)
                .with_bytes_near(&buf[..len], 0),
            len,
        },
        Frame::BadLength(expected) => Step::Skip(
            ParseError::record_length_invalid(&buf[0..5], expected)
                .with_bytes_near(&buf[..LEADER_LEN], 0),
        ),
        // In strict mode a short body is a fatal E005 whose
        // record_byte_offset (24) marks where the shortfall begins;
        // lenient/permissive hand the leader and partial body to the
        // parser, which records its own E005 on `record.errors`.
        Frame::Truncated { len, declared } if recovery_mode == RecoveryMode::Strict => Step::Bad {
            error: ParseError::truncated_record(declared - LEADER_LEN, len - LEADER_LEN)
                .with_record_byte_offset(LEADER_LEN),
            len,
        },
        Frame::Record(len) | Frame::Truncated { len, .. } => Step::Record(len),
    }
}

/// Read the next record from in-memory bytes `data`, starting at `*pos`.
/// `*start` is set to the record's first byte, after any whitespace.
fn next_record_from_slice(
    data: &[u8],
    pos: &mut usize,
    start: &mut usize,
    recovery_mode: RecoveryMode,
) -> Result<Option<Vec<u8>>, ParseError> {
    loop {
        *start = *pos;
        let rest = &data[*pos..];
        match next_step(rest, true, recovery_mode) {
            Step::Gap(len) => *pos += len,
            Step::Record(len) => {
                *pos += len;
                return Ok(Some(rest[..len].to_vec()));
            },
            Step::End => return Ok(None),
            Step::Bad { error, len } => {
                *pos += len;
                return Err(error);
            },
            Step::Skip(error) => {
                *pos += find_record_terminator(rest).map_or(rest.len(), |i| i + 1);
                return Err(error);
            },
            Step::NeedMore(_) => unreachable!("in-memory input is complete"),
        }
    }
}

/// Unified backend interface for reading MARC records from different sources
///
/// Supports these input types:
/// - str, pathlib.Path → `RustFile`
/// - bytes → `PyBytesBuffer` (borrowed)
/// - bytearray → `OwnedBytes`
/// - file object, `BytesIO`, socket.socket → `PythonFile`
///
/// The backend carries the active [`RecoveryMode`] so that short body
/// reads can route to either a fatal `TruncatedRecord` (strict) or a
/// pass-through to the parser's `record.errors` dispatch
/// (lenient/permissive). The mode is set at construction by the
/// owning reader and never changes for the lifetime of the backend.
#[derive(Debug)]
pub struct ReaderBackend {
    kind: BackendKind,
    recovery_mode: RecoveryMode,
    /// First byte of the last record read from an in-memory backend.
    slice_record_start: usize,
}

#[derive(Debug)]
enum BackendKind {
    /// Chunked reads from a file.
    /// Input: str path or pathlib.Path
    RustFile(ChunkedReader<File>),

    /// Zero-copy in-memory reads from an immutable Python `bytes` object.
    /// Input: bytes
    /// Holds the `bytes` alive and slices each record out of its borrowed
    /// buffer, avoiding a full-dataset copy at reader construction. The
    /// borrow is taken only while the GIL is held (per-record read phase);
    /// the per-record bytes are still copied into owned `Vec`s that feed
    /// the GIL-released parse phase, so parallelism is unchanged. Reports
    /// the `"cursor"` backend kind for diagnostics, like `OwnedBytes`.
    PyBytesBuffer { obj: Py<PyBytes>, pos: usize },

    /// In-memory reads from an owned byte buffer.
    /// Input: bytearray (a mutable buffer, copied to a snapshot at
    /// construction) and other buffer-like inputs that extract to `Vec<u8>`
    /// Enables thread-safe parallel parsing without Python interaction
    OwnedBytes { data: Vec<u8>, pos: usize },

    /// Python file-like object (fallback for custom types)
    /// Input: Any object with .`read()` method
    /// Reads in large chunks and slices records out in Rust; the GIL is
    /// held only while a chunk is being read, not per record.
    PythonFile(ChunkedReader<PyReadMethod>),
}

impl ReaderBackend {
    /// Create a `ReaderBackend` from a Python object
    ///
    /// Type detection order:
    /// 1. str → `RustFile`
    /// 2. pathlib.Path → `RustFile`
    /// 3. bytes → `PyBytesBuffer` (borrowed, no whole-buffer copy)
    /// 4. bytearray (and other `Vec<u8>`-extractable buffers) → `OwnedBytes`
    /// 5. Object with .`read()` method → `PythonFile`
    /// 6. Unknown type → `TypeError`
    ///
    /// # Arguments
    /// * `source` - Python object (str, Path, bytes, bytearray, or file-like)
    /// * `recovery_mode` - The owning reader's recovery mode
    ///
    /// # Errors
    /// - `TypeError` if input type is not supported
    /// - `FileNotFoundError` if file path doesn't exist (`RustFile`)
    /// - `IOError` if file cannot be opened (`RustFile`)
    pub fn from_python(source: &Bound<'_, PyAny>, recovery_mode: RecoveryMode) -> PyResult<Self> {
        let kind = Self::kind_from_python(source, recovery_mode)?;
        Ok(ReaderBackend {
            kind,
            recovery_mode,
            slice_record_start: 0,
        })
    }

    fn kind_from_python(
        source: &Bound<'_, PyAny>,
        recovery_mode: RecoveryMode,
    ) -> PyResult<BackendKind> {
        // 1-2. Try a str path or a pathlib.Path (via __fspath__).
        if let Some(file) = crate::reader_helpers::try_open_as_path(source)? {
            return Ok(BackendKind::RustFile(ChunkedReader::new(
                file,
                recovery_mode,
            )));
        }

        // 3. Try bytes (immutable): borrow the buffer instead of copying the
        // whole input into an owned Vec. The data is immutable for the life of
        // the object, so holding the `Py<PyBytes>` and slicing records out of
        // its borrowed bytes is sound; each record is still copied per-record
        // by the read loop.
        if let Ok(py_bytes) = source.cast::<PyBytes>() {
            return Ok(BackendKind::PyBytesBuffer {
                obj: py_bytes.clone().unbind(),
                pos: 0,
            });
        }

        // 4. Try bytearray (and other buffer-like inputs): a bytearray is
        // mutable, so snapshot it into an owned Vec at construction.
        if let Ok(data) = source.extract::<Vec<u8>>() {
            return Ok(BackendKind::OwnedBytes { data, pos: 0 });
        }

        // 5. Try file-like object with .read() method
        if let Ok(method) = source.getattr("read")
            && method.is_callable()
        {
            crate::reader_helpers::reject_text_stream(source)?;
            return Ok(BackendKind::PythonFile(ChunkedReader::new(
                PyReadMethod::new(source)?,
                recovery_mode,
            )));
        }

        // 6. Unknown type - fail fast with descriptive error
        let type_name = source.get_type().name()?;
        Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "Unsupported input type: {type_name}. Supported types: str (file path), pathlib.Path, \
             bytes, bytearray, or file-like object (with .read() method). \
             Examples: 'records.mrc', Path('records.mrc'), b'binary data', \
             open('records.mrc', 'rb'), io.BytesIO(data), socket.socket(...)"
        )))
    }

    /// Return the backend type as a string for diagnostics
    pub fn backend_type(&self) -> &'static str {
        match &self.kind {
            BackendKind::RustFile(_) => "rust_file",
            // Both in-memory byte backends report "cursor"; the borrowed
            // `bytes` path is an implementation detail of the same kind.
            BackendKind::PyBytesBuffer { .. } | BackendKind::OwnedBytes { .. } => "cursor",
            BackendKind::PythonFile(_) => "python_file",
        }
    }

    /// Read the next MARC record from this backend
    ///
    /// # Arguments
    /// * `py` - Python interpreter handle (required for `PythonFile` and
    ///   for borrowing a `bytes` buffer)
    ///
    /// # Returns
    /// - `Ok(Some(bytes))` - Successfully read record bytes
    /// - `Ok(None)` - End of input
    /// - `Err(ParseError)` - I/O failure, or a record that cannot be read
    ///   (consumed; see [`next_step`])
    pub fn read_next_bytes(&mut self, py: Python) -> Result<Option<Vec<u8>>, ParseError> {
        let recovery_mode = self.recovery_mode;
        match &mut self.kind {
            BackendKind::RustFile(chunked) => chunked.read_next_record_bytes(py),
            BackendKind::PyBytesBuffer { obj, pos } => {
                // The GIL is held in this per-record read phase, so borrowing
                // the immutable `bytes` buffer is sound. The record is copied
                // into an owned Vec (the buffer that later feeds the
                // GIL-released parse phase). No whole-input copy is taken.
                next_record_from_slice(
                    obj.bind(py).as_bytes(),
                    pos,
                    &mut self.slice_record_start,
                    recovery_mode,
                )
            },
            BackendKind::OwnedBytes { data, pos } => {
                next_record_from_slice(data, pos, &mut self.slice_record_start, recovery_mode)
            },
            BackendKind::PythonFile(chunked) => {
                // GIL is held only while a chunk is read; the chunked reader
                // serves most records straight from its buffer.
                chunked.read_next_record_bytes(py)
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(len: usize) -> Vec<u8> {
        let mut bytes = format!("{len:05}nam a2200025   4500").into_bytes();
        bytes.resize(len - 1, b' ');
        bytes.push(0x1D);
        bytes
    }

    #[test]
    fn next_step_reads_a_complete_record() {
        let data = record(30);
        assert!(matches!(
            next_step(&data, false, RecoveryMode::Strict),
            Step::Record(30)
        ));
    }

    #[test]
    fn next_step_asks_for_more_before_the_end() {
        let data = record(30);
        assert!(matches!(
            next_step(&data[..10], false, RecoveryMode::Strict),
            Step::NeedMore(24)
        ));
        assert!(matches!(
            next_step(&data[..26], false, RecoveryMode::Strict),
            Step::NeedMore(30)
        ));
    }

    #[test]
    fn next_step_skips_whitespace_before_a_leader() {
        assert!(matches!(
            next_step(b"\r\n", true, RecoveryMode::Strict),
            Step::Gap(2)
        ));
        assert!(matches!(
            next_step(b"", true, RecoveryMode::Strict),
            Step::End
        ));
        let data = [b"\n".to_vec(), record(30)].concat();
        assert!(matches!(
            next_step(&data, false, RecoveryMode::Strict),
            Step::Gap(1)
        ));
    }

    #[test]
    fn next_step_reports_a_trailing_partial_leader() {
        for mode in [RecoveryMode::Strict, RecoveryMode::Permissive] {
            assert!(matches!(
                next_step(b"00150nam", true, mode),
                Step::Bad { len: 8, .. }
            ));
        }
    }

    #[test]
    fn next_step_skips_an_unusable_length() {
        let mut data = record(30);
        data[0] = b'X';
        assert!(matches!(
            next_step(&data, true, RecoveryMode::Permissive),
            Step::Skip(_)
        ));
        data[..5].copy_from_slice(b"00010");
        assert!(matches!(
            next_step(&data, true, RecoveryMode::Permissive),
            Step::Skip(_)
        ));
    }

    #[test]
    fn next_step_short_body_depends_on_mode() {
        let data = record(30);
        assert!(matches!(
            next_step(&data[..27], true, RecoveryMode::Strict),
            Step::Bad { len: 27, .. }
        ));
        assert!(matches!(
            next_step(&data[..27], true, RecoveryMode::Lenient),
            Step::Record(27)
        ));
    }

    #[test]
    fn slice_reader_resumes_after_the_terminator() {
        let mut bad = record(30);
        bad[0] = b'X';
        let data = [record(30), bad, b"\r\n".to_vec(), record(40)].concat();
        let (mut pos, mut start) = (0, 0);
        let mode = RecoveryMode::Strict;
        let mut next = || next_record_from_slice(&data, &mut pos, &mut start, mode);
        assert_eq!(next().unwrap().unwrap().len(), 30);
        assert!(next().is_err());
        assert_eq!(next().unwrap().unwrap().len(), 40);
        assert!(next().unwrap().is_none());
        assert_eq!((pos, start), (102, 102));
    }

    #[test]
    fn slice_reader_reports_the_record_start_after_whitespace() {
        let data = [record(30), b" \n".to_vec(), record(40)].concat();
        let (mut pos, mut start) = (0, 0);
        let mode = RecoveryMode::Strict;
        next_record_from_slice(&data, &mut pos, &mut start, mode).unwrap();
        assert_eq!(start, 0);
        next_record_from_slice(&data, &mut pos, &mut start, mode).unwrap();
        assert_eq!(start, 32);
    }
}
