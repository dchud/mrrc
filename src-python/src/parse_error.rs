// ParseError — error type used by the buffered reader while it cuts its
// input into records. Holds owned data, except for an exception raised by a
// Python file object's `read()`, which it keeps (a `PyErr`, which is `Send`
// and `Sync`) to raise again unchanged.
//
// ParseError carries an optional positional context (record index, byte
// offset, source filename) populated by callers that have that information
// at construction time. Conversion to a Python exception via [`to_py_err`]
// routes through the main `MarcError` → typed-exception mapping so callers
// see the same Python class hierarchy as the synchronous reader path,
// including positional attributes when populated.

use mrrc::{BytesNear, MarcError};
use pyo3::{PyErr, Python};
use std::fmt;
use std::sync::Arc;

/// Error type for record parsing operations.
///
/// `context` is boxed so the `Result<_, ParseError>` returned from the
/// reader hot paths stays small (`kind` plus a single pointer) and the
/// `clippy::result_large_err` lint is satisfied. The context struct
/// itself carries an optional bytes-near hex-dump window and several
/// optional positional fields whose combined size dominates an
/// unboxed layout.
#[derive(Debug, Clone)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub context: Box<ParseErrorContext>,
}

/// Discriminator for [`ParseError`] kinds. Exposed publicly so callers can
/// match on the specific failure mode.
#[derive(Debug, Clone)]
pub enum ParseErrorKind {
    /// The record structure is invalid or malformed.
    InvalidRecord(String),
    /// ISO 2709 record boundary detection failed.
    RecordBoundaryError(String),
    /// The record was truncated mid-stream. Carries the expected and
    /// actual byte counts when known.
    TruncatedRecord {
        expected_length: Option<usize>,
        actual_length: Option<usize>,
    },
    /// The leader's record-length field (bytes 0-4) is invalid: not five
    /// ASCII digits, or parsed to a value smaller than the leader itself.
    /// Fires from the FFI segmenter before the core's `Leader::from_bytes`
    /// runs, so the typed [`MarcError::RecordLengthInvalid`] (E001) surfaces
    /// at the Python boundary as well as in pure-Rust paths.
    RecordLengthInvalid { found: Vec<u8>, expected: String },
    /// I/O error reading from a file.
    IoError(String),
    /// The exception a Python file object's `read()` raised; raised again
    /// unchanged.
    Python(Arc<PyErr>),
    /// A Python file object's `read()` returned something other than
    /// bytes; raised as `TypeError` with this message.
    TypeError(String),
}

/// Optional positional context attached to a [`ParseError`]. Populated by
/// call sites that have the information at construction time; left
/// at default (all `None`) when not.
#[derive(Debug, Clone, Default)]
pub struct ParseErrorContext {
    /// 1-based record index in the input stream.
    pub record_index: Option<usize>,
    /// Absolute byte offset within the input stream.
    pub byte_offset: Option<usize>,
    /// Byte offset relative to the current record's start.
    pub record_byte_offset: Option<usize>,
    /// Source filename or stream identifier.
    pub source_name: Option<String>,
    /// Byte window around the error for hex-dump rendering.
    pub bytes_near: Option<BytesNear>,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ParseErrorKind::InvalidRecord(msg) => write!(f, "Invalid record: {msg}"),
            ParseErrorKind::RecordBoundaryError(msg) => write!(f, "Record boundary error: {msg}"),
            ParseErrorKind::TruncatedRecord {
                expected_length,
                actual_length,
            } => match (expected_length, actual_length) {
                (Some(e), Some(a)) => write!(f, "Truncated record: expected {e} bytes, got {a}"),
                _ => write!(f, "Truncated record"),
            },
            ParseErrorKind::RecordLengthInvalid { expected, .. } => {
                write!(f, "Invalid record length: expected {expected}")
            },
            ParseErrorKind::IoError(msg) => write!(f, "IO error: {msg}"),
            ParseErrorKind::Python(err) => write!(f, "{err}"),
            ParseErrorKind::TypeError(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for ParseError {}

impl From<std::io::Error> for ParseError {
    fn from(err: std::io::Error) -> Self {
        ParseError::io_error(err.to_string())
    }
}

// The builder methods below are infrastructure for callers that have
// positional context to attach. Few existing call sites in the boundary
// scanner / buffered reader paths track this information today; populating
// it requires per-reader records_read counters that don't currently exist.
// The methods are deliberately retained so context can be added incrementally
// at sites that gain tracking without further ParseError surgery.
#[allow(dead_code)]
impl ParseError {
    /// Construct an `InvalidRecord` error with the given message and no
    /// positional context. Use builder methods (`with_record_index`,
    /// `with_byte_offset`, `with_source`) to attach context.
    pub fn invalid_record(msg: impl Into<String>) -> Self {
        Self {
            kind: ParseErrorKind::InvalidRecord(msg.into()),
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Construct a `RecordBoundaryError` with the given message and no
    /// positional context.
    pub fn record_boundary_error(msg: impl Into<String>) -> Self {
        Self {
            kind: ParseErrorKind::RecordBoundaryError(msg.into()),
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Construct a `TruncatedRecord` error with the expected/actual byte
    /// counts. The boundary-scanner / buffered-reader paths use this when
    /// they detect a record shorter than its declared length so the typed
    /// Python exception (`mrrc.TruncatedRecord`) surfaces with byte-count
    /// metadata rather than a generic `InvalidField`.
    pub fn truncated_record(expected_length: usize, actual_length: usize) -> Self {
        Self {
            kind: ParseErrorKind::TruncatedRecord {
                expected_length: Some(expected_length),
                actual_length: Some(actual_length),
            },
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Construct a `RecordLengthInvalid` error for a leader whose bytes 0-4
    /// did not parse to a valid record length. `found` is the offending
    /// byte slice (typically all five leader bytes); `expected` describes
    /// what the parser was looking for ("5 ASCII digits", "at least 24",
    /// etc.).
    pub fn record_length_invalid(found: &[u8], expected: impl Into<String>) -> Self {
        Self {
            kind: ParseErrorKind::RecordLengthInvalid {
                found: found.to_vec(),
                expected: expected.into(),
            },
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Construct an `IoError` with the given stringified cause and no
    /// positional context.
    pub fn io_error(msg: impl Into<String>) -> Self {
        Self {
            kind: ParseErrorKind::IoError(msg.into()),
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Keep the exception a Python file object's `read()` raised, to raise
    /// it again unchanged.
    pub fn python(err: PyErr) -> Self {
        Self {
            kind: ParseErrorKind::Python(Arc::new(err)),
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Construct a `TypeError` with the given message: a source that does
    /// not supply bytes.
    pub fn type_error(msg: impl Into<String>) -> Self {
        Self {
            kind: ParseErrorKind::TypeError(msg.into()),
            context: Box::new(ParseErrorContext::default()),
        }
    }

    /// Attach a 1-based record index to this error.
    #[must_use]
    pub fn with_record_index(mut self, n: usize) -> Self {
        self.context.record_index = Some(n);
        self
    }

    /// Attach an absolute byte offset to this error.
    #[must_use]
    pub fn with_byte_offset(mut self, n: usize) -> Self {
        self.context.byte_offset = Some(n);
        self
    }

    /// Attach a byte offset relative to the current record's start. Used
    /// by leaf call sites (e.g., the boundary scanner) that know how far
    /// into a record the error occurred but not the absolute stream
    /// offset; the caller layer attaches the absolute offset separately.
    #[must_use]
    pub fn with_record_byte_offset(mut self, n: usize) -> Self {
        self.context.record_byte_offset = Some(n);
        self
    }

    /// Place an error raised for one record in its stream. The record is
    /// the `record_index`-th (1-based) and starts at stream offset
    /// `record_start`; the error's `byte_offset` becomes `record_start` plus
    /// its record-relative offset (zero when unset), and a captured
    /// `bytes_near` window, taken with record-relative offsets, moves by
    /// `record_start`.
    #[must_use]
    pub fn at_record(mut self, record_index: usize, record_start: usize) -> Self {
        let relative = self.context.record_byte_offset.unwrap_or(0);
        self.context.record_index = Some(record_index);
        self.context.byte_offset = Some(record_start.saturating_add(relative));
        if let Some(window) = self.context.bytes_near.as_mut() {
            window.start_offset = window.start_offset.saturating_add(record_start);
        }
        self
    }

    /// Attach a source filename or stream identifier to this error.
    #[must_use]
    pub fn with_source(mut self, name: impl Into<String>) -> Self {
        self.context.source_name = Some(name.into());
        self
    }

    /// Capture a byte window around the given absolute offset for hex-dump
    /// rendering. `buffer_start_offset` is the absolute stream offset of
    /// `buffer[0]`. The anchor is the error's current `byte_offset` when
    /// set, or `buffer_start_offset` otherwise. No-op if the anchor falls
    /// outside `buffer`.
    #[must_use]
    pub fn with_bytes_near(mut self, buffer: &[u8], buffer_start_offset: usize) -> Self {
        let anchor = self.context.byte_offset.unwrap_or(buffer_start_offset);
        if let Some(window) = BytesNear::capture(buffer, buffer_start_offset, anchor) {
            self.context.bytes_near = Some(window);
            if self.context.byte_offset.is_none() {
                self.context.byte_offset = Some(buffer_start_offset);
            }
        }
        self
    }

    /// Convert to a Python exception. Must be called with the GIL held.
    ///
    /// Each kind maps to the equivalent `MarcError`, with any populated
    /// positional context attached, and is then routed through the main
    /// typed-exception construction so callers see the same Python class
    /// hierarchy as the synchronous reader path. An exception raised by a
    /// file object's `read()` is returned as the same exception object.
    pub fn to_py_err(&self) -> PyErr {
        let marc_err = match &self.kind {
            ParseErrorKind::Python(err) => return Python::attach(|py| err.clone_ref(py)),
            ParseErrorKind::TypeError(msg) => {
                return pyo3::exceptions::PyTypeError::new_err(msg.clone());
            },
            ParseErrorKind::InvalidRecord(msg) => MarcError::invalid_field(msg.clone()),
            ParseErrorKind::RecordBoundaryError(msg) => {
                MarcError::invalid_field(format!("record boundary error: {msg}"))
            },
            ParseErrorKind::TruncatedRecord {
                expected_length,
                actual_length,
            } => MarcError::truncated_record(*expected_length, *actual_length),
            ParseErrorKind::RecordLengthInvalid { found, expected } => {
                MarcError::record_length_invalid(Some(found.clone()), Some(expected.clone()))
            },
            ParseErrorKind::IoError(msg) => MarcError::from(std::io::Error::other(msg.clone())),
        };
        // Attach the positional context uniformly; the setters are no-ops
        // for slots a variant does not carry (e.g. bytes_near on IoError).
        let marc_err = marc_err
            .with_record_index(self.context.record_index)
            .with_byte_offset(self.context.byte_offset)
            .with_record_byte_offset(self.context.record_byte_offset)
            .with_source_name(self.context.source_name.clone())
            .with_bytes_near_window(self.context.bytes_near.clone());
        crate::error::marc_error_to_py_err(marc_err)
    }
}
