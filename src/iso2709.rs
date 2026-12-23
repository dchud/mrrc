//! Shared ISO 2709 parsing primitives used by all three MARC readers
//! (bibliographic, authority, holdings).
//!
//! Consolidates the byte-level parsing logic that would otherwise be
//! duplicated across [`crate::reader`], [`crate::authority_reader`], and
//! [`crate::holdings_reader`]. Each reader still owns its own record-type
//! dispatch (which `Record`/`AuthorityRecord`/`HoldingsRecord` to instantiate
//! and how fields are routed by tag); only the format-level primitives live
//! here.
//!
//! # Scope
//!
//! Provides the I/O loop for reading a leader, the truncation-aware
//! record-data read, single-entry directory parsing, ASCII numeric helpers,
//! and the control-field-tag predicate.
//!
//! Subfield-level parsing lives in each reader: the bib, authority, and
//! holdings readers use subtly different semantics (lossy vs strict UTF-8
//! decoding, error vs skip on unrecognized bytes) that have not been
//! unified.

use crate::encoding::{MarcEncoding, Utf8Handling};
use crate::error::{BytesNear, MarcError, Result};
use crate::record::{Field, Subfield, VariableField};
use crate::recovery::RecoveryMode;
use crate::tag::Tag;
use crate::validation::IndicatorValidator;
use smallvec::SmallVec;
use std::io::{Read, Write};
use std::sync::OnceLock;

/// MARC 21 Bibliographic per-tag indicator rules, lazily built once and
/// reused by every `parse_data_field` call when `IndicatorMode::Strict` is
/// selected.
fn marc21_indicator_validator() -> &'static IndicatorValidator {
    static V: OnceLock<IndicatorValidator> = OnceLock::new();
    V.get_or_init(IndicatorValidator::new)
}

/// ASCII record terminator (`0x1D`).
pub const RECORD_TERMINATOR: u8 = 0x1D;

/// ASCII field terminator (`0x1E`).
pub const FIELD_TERMINATOR: u8 = 0x1E;

/// ASCII subfield delimiter (`0x1F`).
pub const SUBFIELD_DELIMITER: u8 = 0x1F;

/// Length in bytes of the MARC leader.
pub const LEADER_LEN: usize = 24;

/// Length in bytes of a single directory entry (3 tag + 4 length + 5 start).
pub const DIRECTORY_ENTRY_LEN: usize = 12;

/// Per-stream parsing context carrying positional metadata used to enrich
/// errors raised during ISO 2709 parsing.
///
/// Construction errors via the `ParseContext::err_*` methods automatically
/// inherit the current state (record index, byte offset, source filename,
/// 001 control number, and the field/subfield being parsed) so call sites
/// don't have to thread these fields manually.
///
/// A typical reader loop looks like:
///
/// ```no_run
/// # use mrrc::iso2709::ParseContext;
/// let mut ctx = ParseContext::new().with_source_name("harvest.mrc");
/// loop {
///     ctx.begin_record();
///     // ... read bytes, advance ctx, raise errors via ctx.err_* helpers ...
/// }
/// ```
#[derive(Debug, Clone, Default)]
pub struct ParseContext {
    /// Filename or stream identifier, propagated to every error raised via
    /// the `err_*` helpers as `source_name`.
    pub source_name: Option<String>,
    /// 1-based record index in the current stream. Incremented by
    /// [`ParseContext::begin_record`].
    pub record_index: usize,
    /// Absolute byte offset in the underlying stream. Should be advanced by
    /// the reader as bytes are consumed.
    pub stream_byte_offset: usize,
    /// Stream byte offset where the current record began. Set by
    /// [`ParseContext::begin_record`] and used to compute the
    /// record-relative byte offset for errors.
    pub record_start_offset: usize,
    /// 001 control field value, populated opportunistically once the field
    /// has been parsed. `None` for errors raised before 001 is available.
    pub record_control_number: Option<String>,
    /// Field tag currently being parsed (3 ASCII bytes per MARC spec).
    /// The fixed-size representation keeps `ParseContext` compact enough
    /// that `parse_data_field` can be `#[inline(always)]` without busting
    /// L1-i cache on parallel workloads — see `parse_data_field` for the
    /// pairing. Converted to `String` lazily via `field_tag_as_string`.
    pub current_field_tag: Option<[u8; 3]>,
    /// Subfield code currently being parsed, when known.
    pub current_subfield_code: Option<u8>,
    /// Indicator position currently being parsed (1 or 2), when known.
    pub current_indicator_position: Option<u8>,
    /// Most recently captured parse buffer, used to populate `bytes_near`
    /// on errors. Shared via `Arc` so the context has no lifetime
    /// parameters and taking the buffer is a refcount bump, not a copy;
    /// callers hand it over via [`ParseContext::set_parse_buffer`].
    current_buffer: Option<std::sync::Arc<Vec<u8>>>,
    /// Absolute stream offset of `current_buffer[0]`.
    current_buffer_base_offset: Option<usize>,
}

impl ParseContext {
    /// Construct a fresh, empty context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder-style setter for the source name (filename or stream id).
    #[must_use]
    pub fn with_source_name(mut self, name: impl Into<String>) -> Self {
        self.source_name = Some(name.into());
        self
    }

    /// Begin parsing a new record: increments the record index, resets the
    /// per-record state, and snapshots the current stream byte offset as the
    /// record's start offset.
    pub fn begin_record(&mut self) {
        self.record_index = self.record_index.saturating_add(1);
        self.record_start_offset = self.stream_byte_offset;
        self.record_control_number = None;
        self.current_field_tag = None;
        self.current_subfield_code = None;
        self.current_indicator_position = None;
        self.current_buffer = None;
        self.current_buffer_base_offset = None;
    }

    /// Advance the stream byte offset by `n`.
    pub fn advance(&mut self, n: usize) {
        self.stream_byte_offset = self.stream_byte_offset.saturating_add(n);
    }

    /// Compute the byte offset relative to the start of the current record.
    #[must_use]
    pub fn record_byte_offset(&self) -> usize {
        self.stream_byte_offset
            .saturating_sub(self.record_start_offset)
    }

    fn record_index_opt(&self) -> Option<usize> {
        if self.record_index == 0 {
            None
        } else {
            Some(self.record_index)
        }
    }

    /// Decode [`ParseContext::current_field_tag`] (stored as 3 ASCII bytes)
    /// back into an owned `String` for inclusion in a `MarcError` variant.
    /// Allocates only on the error path, once per emitted error.
    fn field_tag_as_string(&self) -> Option<String> {
        self.current_field_tag
            .and_then(|bytes| std::str::from_utf8(&bytes).ok().map(String::from))
    }

    /// Hand the parser's current byte buffer to the context so subsequent
    /// `err_*` helpers can capture a hex-dump-ready window around the error
    /// offset. `buffer_start_offset` is the absolute stream offset of
    /// `buffer[0]`. Takes a shared handle, so this is a refcount bump —
    /// every record passes through here, and copying each record's bytes
    /// just for the under-1% that error was the read path's largest
    /// avoidable cost.
    pub fn set_parse_buffer(
        &mut self,
        buffer: std::sync::Arc<Vec<u8>>,
        buffer_start_offset: usize,
    ) {
        self.current_buffer = Some(buffer);
        self.current_buffer_base_offset = Some(buffer_start_offset);
    }

    /// Clear any previously-set parse buffer; call after a record is
    /// successfully parsed so a later error on a fresh buffer doesn't
    /// capture stale bytes.
    pub fn clear_parse_buffer(&mut self) {
        self.current_buffer = None;
        self.current_buffer_base_offset = None;
    }

    /// Capture a byte-window around the current stream offset for attaching
    /// to an error. Returns `None` when no buffer has been provided or the
    /// current offset is outside the buffer.
    fn capture_bytes_near(&self) -> Option<BytesNear> {
        let buffer = self.current_buffer.as_deref()?;
        let base = self.current_buffer_base_offset?;
        BytesNear::capture(buffer, base, self.stream_byte_offset)
    }

    /// Construct an [`MarcError::DirectoryInvalid`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_directory_invalid(
        &self,
        found: Option<&[u8]>,
        expected: impl Into<String>,
    ) -> MarcError {
        let found_bytes = found.map(crate::error::truncate_bytes);
        MarcError::DirectoryInvalid {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            found: found_bytes,
            expected: Some(expected.into()),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::TruncatedRecord`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_truncated_record(
        &self,
        expected_length: Option<usize>,
        actual_length: Option<usize>,
    ) -> MarcError {
        MarcError::TruncatedRecord {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            expected_length,
            actual_length,
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct the [`MarcError::TruncatedRecord`] for `bytes`, fewer than a
    /// leader, left at the end of the input. The context points at their
    /// first byte, the start of the record they begin.
    #[must_use]
    pub fn err_partial_leader(&self, bytes: &[u8]) -> MarcError {
        self.err_truncated_record(Some(LEADER_LEN), Some(bytes.len()))
            .with_bytes_near(bytes, self.stream_byte_offset)
    }

    /// Construct the [`MarcError::RecordLengthInvalid`] for a record whose
    /// `leader` holds a record length that cannot be used; `expected` says
    /// what bytes 0-4 must hold (see [`leader_record_length`]). The context
    /// points at the record's first byte.
    #[must_use]
    pub fn err_record_length(&self, leader: &[u8; LEADER_LEN], expected: &str) -> MarcError {
        MarcError::record_length_invalid(
            Some(crate::error::truncate_bytes(&leader[0..5])),
            Some(expected.to_string()),
        )
        .with_position(self)
        .with_bytes_near(leader, self.stream_byte_offset)
    }

    /// Construct an [`MarcError::EndOfRecordNotFound`] inheriting the
    /// current stream/record positional state.
    #[must_use]
    pub fn err_end_of_record_not_found(&self) -> MarcError {
        MarcError::EndOfRecordNotFound {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::InvalidIndicator`] inheriting the current
    /// stream/record positional state. The indicator position, 1 or 2 as
    /// MARC numbers indicators, is taken from the explicit argument (the
    /// context's `current_indicator_position` may not yet be set when this
    /// is called).
    #[must_use]
    pub fn err_invalid_indicator(
        &self,
        indicator_position: u8,
        found: &[u8],
        expected: impl Into<String>,
    ) -> MarcError {
        let found_bytes = crate::error::truncate_bytes(found);
        MarcError::InvalidIndicator {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            indicator_position: Some(indicator_position),
            found: Some(found_bytes),
            expected: Some(expected.into()),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::BadSubfieldCode`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_bad_subfield_code(&self, subfield_code: u8) -> MarcError {
        MarcError::BadSubfieldCode {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            subfield_code,
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::InvalidField`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_invalid_field(&self, message: impl Into<String>) -> MarcError {
        MarcError::InvalidField {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            record_byte_offset: Some(self.record_byte_offset()),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            message: message.into(),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::EncodingError`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_encoding(&self, message: impl Into<String>) -> MarcError {
        MarcError::EncodingError {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            message: message.into(),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::Marc8Error`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_marc8(&self, message: impl Into<String>) -> MarcError {
        MarcError::Marc8Error {
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            source_name: self.source_name.clone(),
            record_control_number: self.record_control_number.clone(),
            field_tag: self.field_tag_as_string(),
            message: message.into(),
            bytes_near: self.capture_bytes_near(),
        }
    }

    /// Construct an [`MarcError::IoError`] inheriting the current
    /// stream/record positional state.
    #[must_use]
    pub fn err_io(&self, cause: std::io::Error) -> MarcError {
        MarcError::IoError {
            cause,
            record_index: self.record_index_opt(),
            byte_offset: Some(self.stream_byte_offset),
            source_name: self.source_name.clone(),
        }
    }

    /// Construct an [`MarcError::XmlError`] wrapping a `quick_xml` error type.
    /// Any error implementing `std::error::Error + Send + Sync + 'static` is
    /// accepted (handles both `quick_xml::Error` and `quick_xml::DeError`).
    #[must_use]
    pub fn err_xml(&self, cause: impl std::error::Error + Send + Sync + 'static) -> MarcError {
        MarcError::XmlError {
            cause: Box::new(cause),
            record_index: self.record_index_opt(),
            byte_offset: None,
            source_name: self.source_name.clone(),
        }
    }
}

/// What [`read_leader_bytes`] found at a record boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaderRead {
    /// A complete 24-byte leader.
    Leader([u8; LEADER_LEN]),
    /// The end of the input: no bytes were left after the whitespace
    /// [`is_record_gap`] accepts.
    End,
    /// The input ended after `len` bytes, fewer than a leader: a truncated
    /// record. `bytes[..len]` holds them.
    Partial {
        /// The bytes read, in `bytes[..len]`.
        bytes: [u8; LEADER_LEN],
        /// How many bytes were read.
        len: usize,
    },
}

/// Read the 24-byte MARC leader from `reader`, after skipping the
/// whitespace that may separate records (see [`is_record_gap`]).
///
/// Returns how many whitespace bytes were skipped, with
/// [`LeaderRead::Leader`] when a full leader follows them,
/// [`LeaderRead::End`] when the input ends, and [`LeaderRead::Partial`] when
/// it ends after fewer than 24 bytes. Reads no byte past the leader.
///
/// # Errors
///
/// Returns [`MarcError::IoError`] if reading from the underlying source
/// fails. The error carries no position: the caller, which knows the
/// stream offset and the index of the record about to be read, adds it.
pub fn read_leader_bytes<R: Read>(reader: &mut R) -> Result<(usize, LeaderRead)> {
    let mut buf = [0u8; LEADER_LEN];
    let mut filled = 0;
    let mut skipped = 0;
    let mut at_end = false;
    loop {
        while !at_end && filled < LEADER_LEN {
            match reader.read(&mut buf[filled..]) {
                Ok(0) => at_end = true,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {},
                Err(e) => return Err(e.into()),
            }
        }
        let gap = buf[..filled]
            .iter()
            .take_while(|&&b| is_record_gap(b))
            .count();
        if gap == 0 {
            break;
        }
        skipped += gap;
        buf.copy_within(gap..filled, 0);
        filled -= gap;
        if at_end && filled == 0 {
            break;
        }
    }
    let read = if filled == LEADER_LEN {
        LeaderRead::Leader(buf)
    } else if filled == 0 {
        LeaderRead::End
    } else {
        LeaderRead::Partial {
            bytes: buf,
            len: filled,
        }
    };
    Ok((skipped, read))
}

/// Whether `byte` may separate records, or follow the last one: a space,
/// tab, line feed, or carriage return, such as the line ending many files
/// carry after each record. A leader cannot begin with one, since its first
/// five bytes are the record length in digits, so the readers skip these
/// bytes wherever a leader is expected, and input that holds nothing else
/// after the last record ends there.
#[must_use]
pub fn is_record_gap(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// Whether `bytes` holds only whitespace that may separate records (see
/// [`is_record_gap`]). An empty slice does.
#[must_use]
pub fn is_trailing_padding(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| is_record_gap(b))
}

/// Read the record length from leader bytes 0-4.
///
/// # Errors
///
/// Returns what the field must hold, for a
/// [`MarcError::RecordLengthInvalid`] (E001) message, when the length cannot
/// be used to find the record's end: `"5 ASCII digits"` when the bytes are
/// not five ASCII digits, `"at least 24"` when the length is shorter than
/// the leader.
pub fn leader_record_length(leader: &[u8; LEADER_LEN]) -> std::result::Result<usize, &'static str> {
    let digits = &leader[0..5];
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err("5 ASCII digits");
    }
    let length = digits
        .iter()
        .fold(0usize, |n, d| n * 10 + usize::from(d - b'0'));
    if length < LEADER_LEN {
        return Err("at least 24");
    }
    Ok(length)
}

/// Position of the first [`RECORD_TERMINATOR`] in `bytes`.
///
/// A reader that meets a leader whose record length cannot be used (see
/// [`leader_record_length`]) does not know where that record ends; it skips
/// from the leader's first byte through the next record terminator and reads
/// the next record from the byte after it.
#[must_use]
pub fn find_record_terminator(bytes: &[u8]) -> Option<usize> {
    memchr::memchr(RECORD_TERMINATOR, bytes)
}

/// How the unread input of a buffered ISO 2709 reader begins, as decided by
/// [`frame_record`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The next record is the first `n` bytes, as long as its leader says.
    Record(usize),
    /// The input ends inside the next record: it holds `len` bytes of a
    /// record whose leader declares `declared` bytes. Strict mode reports a
    /// [`MarcError::TruncatedRecord`]; the other modes parse what is there.
    Truncated {
        /// Bytes left in the input, leader included.
        len: usize,
        /// The record length the leader declares.
        declared: usize,
    },
    /// Not decidable until at least this many bytes are available. Only
    /// returned before the end of the input.
    NeedMore(usize),
    /// The input begins with `n` bytes of whitespace (see
    /// [`is_record_gap`]): consume them and frame again.
    Gap(usize),
    /// The input has ended.
    End,
    /// The input ends after `n` bytes, fewer than a leader: a
    /// [`MarcError::TruncatedRecord`].
    PartialLeader(usize),
    /// The next record's length cannot be used (see
    /// [`leader_record_length`]; the value says what bytes 0-4 must hold), so
    /// its end is unknown: report a [`MarcError::RecordLengthInvalid`], then
    /// skip from its first byte through the next record terminator, or to
    /// the end of the input when there is none.
    BadLength(&'static str),
}

/// Decide what the unread input `buf` of a buffered reader begins with;
/// `at_end` says no bytes follow `buf`. Every reader cuts its input into
/// records by these rules, the streaming readers included:
///
/// - Whitespace before a leader (see [`is_record_gap`]) is skipped, and
///   input that holds nothing else has ended.
/// - A record is as long as the record length in its leader.
/// - Fewer than 24 bytes at the end of the input are a truncated record.
/// - A record length that is not five ASCII digits, or is less than 24,
///   cannot be used; the record runs through the next record terminator.
#[must_use]
pub fn frame_record(buf: &[u8], at_end: bool) -> Frame {
    let gap = buf.iter().take_while(|&&b| is_record_gap(b)).count();
    if gap > 0 {
        return Frame::Gap(gap);
    }
    let Some(leader) = buf.first_chunk::<LEADER_LEN>() else {
        return if !at_end {
            Frame::NeedMore(LEADER_LEN)
        } else if buf.is_empty() {
            Frame::End
        } else {
            Frame::PartialLeader(buf.len())
        };
    };
    match leader_record_length(leader) {
        Err(expected) => Frame::BadLength(expected),
        Ok(length) if buf.len() >= length => Frame::Record(length),
        Ok(length) if !at_end => Frame::NeedMore(length),
        Ok(length) => Frame::Truncated {
            len: buf.len(),
            declared: length,
        },
    }
}

/// A byte source for the ISO 2709 streaming readers that can take back bytes
/// read past a record boundary, and that ends after an I/O error.
///
/// Skipping a record whose length cannot be used means reading to the next
/// record terminator; the bytes read after the terminator belong to the next
/// record and are returned here, to be read again first.
///
/// An I/O error leaves the source at an unknown point inside a record, so
/// after returning one error the stream reads as ended. An error met while
/// skipping a record is held back and returned by the next read, so the
/// reader reports the skipped record's error first.
#[derive(Debug)]
pub struct RecordStream<R> {
    inner: R,
    /// Bytes returned by [`RecordStream::unread`], served before `inner`.
    pending: Vec<u8>,
    /// Offset of the first unserved byte of `pending`.
    pending_pos: usize,
    /// An I/O error met while skipping, returned by the next read.
    held_error: Option<std::io::Error>,
    /// Set by an I/O error: later reads return end of input.
    failed: bool,
}

impl<R: Read> RecordStream<R> {
    /// Wrap `inner`.
    pub fn new(inner: R) -> Self {
        RecordStream {
            inner,
            pending: Vec::new(),
            pending_pos: 0,
            held_error: None,
            failed: false,
        }
    }

    /// Put `bytes` back in front of the unread input.
    pub fn unread(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut pending = Vec::with_capacity(bytes.len() + self.pending.len() - self.pending_pos);
        pending.extend_from_slice(bytes);
        pending.extend_from_slice(&self.pending[self.pending_pos..]);
        self.pending = pending;
        self.pending_pos = 0;
    }

    /// Skip a record whose length cannot be used: `leader` is its first 24
    /// bytes, already read. Consumes input through the next
    /// [`RECORD_TERMINATOR`], counting from the leader's first byte, or to the
    /// end of the input when there is none, and returns how many bytes the
    /// record occupied, leader included.
    ///
    /// An I/O error ends the skip there; the next read returns it, and the
    /// stream ends after it.
    pub fn skip_record(&mut self, leader: &[u8; LEADER_LEN]) -> usize {
        if let Some(i) = find_record_terminator(leader) {
            self.unread(&leader[i + 1..]);
            return i + 1;
        }
        let mut skipped = LEADER_LEN;
        let mut buf = [0u8; 4096];
        loop {
            let n = match self.read(&mut buf) {
                Ok(0) => return skipped,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    self.held_error = Some(e);
                    return skipped;
                },
            };
            if let Some(i) = find_record_terminator(&buf[..n]) {
                self.unread(&buf[i + 1..n]);
                return skipped + i + 1;
            }
            skipped += n;
        }
    }
}

impl<R: Read> Read for RecordStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pending_pos < self.pending.len() {
            let available = &self.pending[self.pending_pos..];
            let n = available.len().min(buf.len());
            buf[..n].copy_from_slice(&available[..n]);
            self.pending_pos += n;
            if self.pending_pos == self.pending.len() {
                self.pending.clear();
                self.pending_pos = 0;
            }
            return Ok(n);
        }
        if let Some(e) = self.held_error.take() {
            return Err(e);
        }
        if self.failed {
            return Ok(0);
        }
        let result = self.inner.read(buf);
        if let Err(e) = &result
            && e.kind() != std::io::ErrorKind::Interrupted
        {
            self.failed = true;
        }
        result
    }
}

/// Growth step for [`read_record_data`]'s record buffer. The buffer is
/// extended one chunk at a time as bytes actually arrive, so its capacity
/// never exceeds the smaller of the leader's claimed length and the bytes
/// the stream delivered plus one chunk — a stub record claiming the ISO
/// 2709 maximum cannot force a maximum-length allocation.
pub const READ_CHUNK_LEN: usize = 8192;

/// Read the remaining `record_length - 24` bytes of a MARC record after the
/// leader has already been consumed.
///
/// Returns `(data, bytes_read)` where `data` holds exactly the bytes the
/// stream delivered (`data.len() == bytes_read`); a count short of
/// `record_length - 24` means the read hit EOF mid-record. The buffer grows
/// in [`READ_CHUNK_LEN`] steps, so its capacity is bounded by
/// `min(record_length - 24, bytes_read + READ_CHUNK_LEN)` rather than by
/// the leader's claim. In [`RecoveryMode::Strict`] a short read returns a
/// [`MarcError::TruncatedRecord`] enriched with the current positional
/// context (record index, byte offset, source filename, 001 if already
/// extracted) plus the expected/actual byte counts.
///
/// # Errors
///
/// - [`MarcError::TruncatedRecord`] when EOF is reached mid-record and
///   `recovery_mode` is [`RecoveryMode::Strict`].
/// - [`MarcError::IoError`] for other underlying I/O failures.
pub fn read_record_data<R: Read>(
    reader: &mut R,
    record_length: usize,
    recovery_mode: RecoveryMode,
    ctx: &ParseContext,
) -> Result<(Vec<u8>, usize)> {
    let expected_len = record_length.saturating_sub(LEADER_LEN);
    let mut data: Vec<u8> = Vec::new();
    let mut bytes_read = 0;
    while bytes_read < expected_len {
        if bytes_read == data.len() {
            let target = expected_len.min(bytes_read + READ_CHUNK_LEN);
            // reserve_exact (not resize's amortized reserve) keeps the
            // capacity bound exact; at most ceil(99975 / 8192) = 13
            // reallocations for a maximum-length record.
            data.reserve_exact(target - data.len());
            data.resize(target, 0);
        }
        match reader.read(&mut data[bytes_read..]) {
            Ok(0) => break,
            Ok(n) => bytes_read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {},
            Err(e) => return Err(ctx.err_io(e)),
        }
    }
    data.truncate(bytes_read);
    if bytes_read < expected_len && recovery_mode == RecoveryMode::Strict {
        return Err(ctx.err_truncated_record(Some(expected_len), Some(bytes_read)));
    }
    Ok((data, bytes_read))
}

/// A parsed 12-byte directory entry: tag, field length in bytes, and start
/// position relative to the record's data area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    /// Three-character field tag (e.g., `"245"`).
    pub tag: Tag,
    /// Field length in bytes, including indicators, subfields, and field terminator.
    pub length: usize,
    /// Field start position, relative to the start of the record's data area.
    pub start: usize,
}

/// Parse a single 12-byte directory entry: 3 bytes tag + 4 bytes length + 5 bytes start.
///
/// # Errors
///
/// Returns an error if the slice is shorter than 12 bytes,
/// the tag is not valid UTF-8, or either numeric field contains a non-digit byte.
pub fn parse_directory_entry(entry: &[u8]) -> Result<DirectoryEntry> {
    if entry.len() < DIRECTORY_ENTRY_LEN {
        return Err(MarcError::invalid_field_msg(format!(
            "Directory entry too short: expected {DIRECTORY_ENTRY_LEN} bytes, got {}",
            entry.len()
        )));
    }
    let tag = std::str::from_utf8(&entry[0..3])
        .map_err(|_| MarcError::invalid_field_msg("Invalid tag encoding".to_string()))?
        .into();
    let length = parse_4digits(&entry[3..7])?;
    let start = parse_5digits(&entry[7..12])?;
    Ok(DirectoryEntry { tag, length, start })
}

/// Parse a 4-digit ASCII number from bytes.
///
/// # Errors
///
/// Returns an error if `bytes` is not exactly 4 bytes long
/// or contains any non-digit byte.
pub fn parse_4digits(bytes: &[u8]) -> Result<usize> {
    if bytes.len() != 4 {
        return Err(MarcError::invalid_field_msg(format!(
            "Expected 4-digit field, got {} bytes",
            bytes.len()
        )));
    }
    parse_ascii_digits(bytes)
}

/// Parse a 5-digit ASCII number from bytes.
///
/// # Errors
///
/// Returns an error if `bytes` is not exactly 5 bytes long
/// or contains any non-digit byte.
pub fn parse_5digits(bytes: &[u8]) -> Result<usize> {
    if bytes.len() != 5 {
        return Err(MarcError::invalid_field_msg(format!(
            "Expected 5-digit field, got {} bytes",
            bytes.len()
        )));
    }
    parse_ascii_digits(bytes)
}

/// Parse an arbitrary slice of ASCII digit bytes into a `usize`. Internal helper
/// behind the fixed-width [`parse_4digits`] / [`parse_5digits`] entry points;
/// performs no length check of its own.
fn parse_ascii_digits(bytes: &[u8]) -> Result<usize> {
    let mut result = 0usize;
    for &byte in bytes {
        if byte.is_ascii_digit() {
            result = result * 10 + (byte - b'0') as usize;
        } else {
            return Err(MarcError::invalid_field_msg(format!(
                "Invalid numeric field: expected digits, got byte {}",
                byte as char
            )));
        }
    }
    Ok(result)
}

/// Whether a tag identifies a control field (`001`–`009`, plus `00X`-style
/// numeric tags below `010`).
#[must_use]
pub fn is_control_field_tag(tag: &str) -> bool {
    tag.len() == 3 && tag.starts_with('0') && tag.chars().all(|c| c.is_ascii_digit()) && tag < "010"
}

/// Append `value` to `buf` as a zero-padded ASCII decimal of at least
/// `width` digits, written directly without a heap `format!` allocation.
///
/// Used for the ISO 2709 directory's field-length (width 4) and
/// starting-position (width 5) entries — written once per field by all three
/// writers. Matches `format!("{value:0width$}")`: a value needing more than
/// `width` digits is written in full (the directory entry is then malformed,
/// exactly as the `format!` path was).
pub(crate) fn push_zero_padded(buf: &mut Vec<u8>, value: usize, width: usize) {
    const DIGITS: &[u8; 10] = b"0123456789";
    let mut digits = 1;
    let mut n = value;
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    let total = digits.max(width);
    let start = buf.len();
    buf.resize(start + total, b'0');
    let mut n = value;
    let mut i = start + total;
    while n > 0 {
        i -= 1;
        buf[i] = DIGITS[n % 10];
        n /= 10;
    }
}

/// Validate that a field tag fits the ISO 2709 directory's fixed-width
/// 3-byte tag field. Tags must be exactly 3 ASCII bytes; non-ASCII
/// characters re-encode to multiple UTF-8 bytes when written and
/// overflow the directory entry. The bibliographic, authority, and
/// holdings writers all share this rule; the reader's directory walker
/// enforces the parse-side counterpart by firing
/// [`MarcError::DirectoryInvalid`] (E101) on non-ASCII tag bytes.
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) when `tag.len() != 3` or
/// any byte of `tag` is not ASCII. The caller may pass `None` for
/// `record_index` and `record_control_number` if no per-record context
/// is available.
pub fn validate_directory_tag(
    tag: &Tag,
    record_index: Option<usize>,
    record_control_number: Option<&str>,
) -> Result<()> {
    if tag.is_inline() {
        return Ok(());
    }
    Err(MarcError::WriterError {
        record_index,
        record_control_number: record_control_number.map(String::from),
        message: format!(
            "Field tag {tag:?} is not 3 ASCII bytes (got {} bytes); cannot fit into the ISO 2709 directory entry's tag field",
            tag.len()
        ),
    })
}

/// ISO 2709 stores both record length and base-address-of-data as
/// 5-ASCII-digit fields in the leader (bytes 0-4 and 12-16). Values
/// above this cannot be represented; the writer must refuse the record
/// before serialization rather than emit a 6-digit field that produces
/// an unparseable leader.
pub const ISO2709_MAX_FIELD: usize = 99_999;

/// Reject a record whose serialized total length or base address would
/// overflow the leader's 5-digit fields. Shared by the bibliographic,
/// authority, and holdings writers; the bound is fixed by the ISO 2709
/// leader layout, not by writer convention.
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) with the documented
/// positional context (`record_index`, `record_control_number`) and a
/// `message` naming which limit was exceeded.
pub fn check_iso2709_size(
    record_length: usize,
    base_address: usize,
    record_index: Option<usize>,
    record_control_number: Option<&str>,
) -> Result<()> {
    if record_length > ISO2709_MAX_FIELD {
        return Err(MarcError::WriterError {
            record_index,
            record_control_number: record_control_number.map(String::from),
            message: format!(
                "Record length exceeds ISO 2709 limit ({record_length} bytes; max {ISO2709_MAX_FIELD})"
            ),
        });
    }
    if base_address > ISO2709_MAX_FIELD {
        return Err(MarcError::WriterError {
            record_index,
            record_control_number: record_control_number.map(String::from),
            message: format!(
                "Base address exceeds ISO 2709 limit ({base_address} bytes; max {ISO2709_MAX_FIELD})"
            ),
        });
    }
    Ok(())
}

/// ISO 2709 stores each field's length in the directory entry's 4-ASCII-digit
/// length subfield (bytes 3-6 of the 12-byte entry). A field whose serialized
/// length exceeds this cannot be represented: writing it would emit a 5-digit
/// length, producing a 13-byte directory entry and a corrupt directory that
/// misparses on read-back. The writer must refuse such a field at serialize
/// time. This bound is fixed by the ISO 2709 directory layout, independent of
/// the per-record [`ISO2709_MAX_FIELD`] leader limit (a record can stay well
/// under 99999 bytes while still carrying a single field over 9999).
pub const ISO2709_MAX_DIRECTORY_FIELD_LEN: usize = 9_999;

/// Reject a single field whose serialized length would overflow the directory
/// entry's 4-digit length subfield. Shared by the bibliographic, authority,
/// and holdings writers; the bound is fixed by the ISO 2709 directory layout,
/// not by writer convention. `field_length` is the field's serialized byte
/// count including indicators, subfield delimiters/codes, value bytes, and the
/// trailing field terminator.
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) with the documented positional
/// context (`record_index`, `record_control_number`) and a `message` naming
/// the offending tag and length.
pub fn check_directory_field_length(
    tag: &Tag,
    field_length: usize,
    record_index: Option<usize>,
    record_control_number: Option<&str>,
) -> Result<()> {
    if field_length > ISO2709_MAX_DIRECTORY_FIELD_LEN {
        return Err(MarcError::WriterError {
            record_index,
            record_control_number: record_control_number.map(String::from),
            message: format!(
                "Field {tag} length exceeds ISO 2709 directory entry limit ({field_length} bytes; max {ISO2709_MAX_DIRECTORY_FIELD_LEN}); cannot fit into the directory entry's 4-digit length field"
            ),
        });
    }
    Ok(())
}

/// A [`MarcError::WriterError`] for the record being written.
fn writer_error(
    record_index: Option<usize>,
    record_control_number: Option<&str>,
    message: String,
) -> MarcError {
    MarcError::WriterError {
        record_index,
        record_control_number: record_control_number.map(String::from),
        message,
    }
}

/// Whether `byte` is one of the ISO 2709 structure bytes: a subfield
/// delimiter, field terminator, or record terminator (0x1D-0x1F).
#[inline]
fn is_structure_byte(byte: u8) -> bool {
    (RECORD_TERMINATOR..=SUBFIELD_DELIMITER).contains(&byte)
}

/// Whether `bytes` holds a structure byte. Every byte is checked, with no
/// early exit, so the compiler can vectorize the loop: values are short, and
/// a structure byte in one is rare.
#[inline]
fn holds_structure_byte(bytes: &[u8]) -> bool {
    // The structure bytes are 0x1D-0x1F: subtracting 0x1D maps them to 0-2
    // and every other byte, wrapping, to 3 or more.
    bytes.iter().fold(u8::MAX, |least, &byte| {
        least.min(byte.wrapping_sub(RECORD_TERMINATOR))
    }) < 3
}

/// How many structure bytes (0x1D-0x1F) `bytes` holds. Counted in chunks
/// of 255 bytes with a one-byte counter, which the compiler vectorizes.
fn count_structure_bytes(bytes: &[u8]) -> usize {
    bytes
        .chunks(255)
        .map(|chunk| {
            let count = chunk.iter().fold(0u8, |count, &byte| {
                count + u8::from(is_structure_byte(byte))
            });
            usize::from(count)
        })
        .sum()
}

/// The error for the first field in `fields` whose value holds a structure
/// byte, or `None` if no value does.
fn value_structure_error(fields: &[VariableField]) -> Option<String> {
    fields.iter().find_map(|field| match field {
        VariableField::Control(control) => {
            holds_structure_byte(control.value.as_bytes()).then(|| {
                format!(
                    "Control field {} holds a delimiter or terminator byte",
                    control.tag
                )
            })
        },
        VariableField::Data(data) => data
            .subfields
            .iter()
            .find(|subfield| holds_structure_byte(subfield.value.as_bytes()))
            .map(|subfield| {
                format!(
                    "Field {} subfield ${} holds a delimiter or terminator byte",
                    data.tag, subfield.code
                )
            }),
    })
}

/// [`is_control_field_tag`] for a tag already known to be 3 bytes.
#[inline]
fn is_control_tag_bytes(tag: &[u8]) -> bool {
    matches!(tag, [b'0', b'0', last] if last.is_ascii_digit())
}

/// Serialize `fields`, in order, into an ISO 2709 directory and data area,
/// appending one 12-byte entry to `directory` and the field's bytes to
/// `data` for each field. Directory start positions count from the beginning
/// of `data`. Shared by the bibliographic, authority, and holdings writers.
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) for a field ISO 2709 cannot
/// represent: a tag that is not 3 ASCII bytes; a control field whose tag is
/// not 001-009, or a data field whose tag is; an indicator or subfield code
/// that is not one ASCII byte; a structure byte (0x1D, 0x1E, 0x1F) in a tag,
/// indicator, subfield code, or value; or a field too long for its
/// directory entry.
pub(crate) fn write_fields(
    fields: &[VariableField],
    directory: &mut Vec<u8>,
    data: &mut Vec<u8>,
    record_index: Option<usize>,
    record_control_number: Option<&str>,
) -> Result<()> {
    let error = |message: String| writer_error(record_index, record_control_number, message);
    let data_start = data.len();
    let mut subfields = 0;
    for field in fields {
        let tag = field.tag();
        validate_directory_tag(tag, record_index, record_control_number)?;
        let tag_bytes = tag.as_bytes();
        if tag_bytes.iter().any(|&b| is_structure_byte(b)) {
            return Err(error(format!(
                "Field tag {tag:?} holds a delimiter or terminator byte"
            )));
        }
        let start = data.len();
        match field {
            VariableField::Control(control) => {
                if !is_control_tag_bytes(tag_bytes) {
                    return Err(error(format!(
                        "Control field {tag} needs a tag from 001 to 009; ISO 2709 would read it back as a data field"
                    )));
                }
                data.extend_from_slice(control.value.as_bytes());
            },
            VariableField::Data(field) => {
                if is_control_tag_bytes(tag_bytes) {
                    return Err(error(format!(
                        "Data field {tag} needs a tag of 010 or above; ISO 2709 would read it back as a control field"
                    )));
                }
                for (position, indicator) in [(1, field.indicator1), (2, field.indicator2)] {
                    match u8::try_from(indicator) {
                        Ok(byte) if byte.is_ascii() && !is_structure_byte(byte) => data.push(byte),
                        _ => {
                            return Err(error(format!(
                                "Field {tag} indicator {position} {indicator:?} is not one ASCII byte other than a delimiter or terminator"
                            )));
                        },
                    }
                }
                for subfield in &field.subfields {
                    let code = match u8::try_from(subfield.code) {
                        Ok(byte) if byte.is_ascii() && !is_structure_byte(byte) => byte,
                        _ => {
                            return Err(error(format!(
                                "Field {tag} subfield code {:?} is not one ASCII byte other than a delimiter or terminator",
                                subfield.code
                            )));
                        },
                    };
                    data.push(SUBFIELD_DELIMITER);
                    data.push(code);
                    data.extend_from_slice(subfield.value.as_bytes());
                }
                subfields += field.subfields.len();
            },
        }
        data.push(FIELD_TERMINATOR);
        let length = data.len() - start;
        check_directory_field_length(tag, length, record_index, record_control_number)?;
        directory.extend_from_slice(tag.as_bytes());
        push_zero_padded(directory, length, 4);
        push_zero_padded(directory, start, 5);
    }
    // Tags, indicators, and codes are checked above, so the data area holds
    // exactly one structure byte per field (its terminator) and one per
    // subfield (its delimiter) unless a value holds one. One pass over the
    // data area checks every value at once.
    if count_structure_bytes(&data[data_start..]) != fields.len() + subfields {
        return Err(error(value_structure_error(fields).unwrap_or_else(|| {
            "A field holds a delimiter or terminator byte".to_string()
        })));
    }
    Ok(())
}

/// The ISO 2709 record writer shared by [`crate::MarcWriter`],
/// [`crate::AuthorityMarcWriter`], and [`crate::HoldingsMarcWriter`]. It
/// counts the records written, refuses records after [`Self::finish`], and
/// gives every error the record's 1-based index and 001 control number.
#[derive(Debug)]
pub(crate) struct Iso2709Writer<W: Write> {
    writer: W,
    records_written: usize,
    finished: bool,
    /// Scratch buffers, cleared and refilled per record so a bulk write does
    /// not allocate for every record.
    data_area: Vec<u8>,
    directory: Vec<u8>,
}

impl<W: Write> Iso2709Writer<W> {
    pub(crate) fn new(writer: W) -> Self {
        Self {
            writer,
            records_written: 0,
            finished: false,
            data_area: Vec::new(),
            directory: Vec::new(),
        }
    }

    /// Write one record from its leader and fields. The leader's lengths are
    /// computed and its position 09 set to `a`, since values are written as
    /// UTF-8.
    pub(crate) fn write(&mut self, leader: &crate::Leader, fields: &[VariableField]) -> Result<()> {
        if self.finished {
            return Err(writer_error(
                None,
                None,
                "Cannot write to a finished writer".to_string(),
            ));
        }
        let record_index = Some(self.records_written.saturating_add(1));
        let rcn = fields.iter().find_map(|field| match field {
            VariableField::Control(control) if control.tag.as_bytes() == b"001" => {
                Some(control.value.as_str())
            },
            _ => None,
        });

        self.data_area.clear();
        self.directory.clear();
        write_fields(
            fields,
            &mut self.directory,
            &mut self.data_area,
            record_index,
            rcn,
        )?;
        self.directory.push(FIELD_TERMINATOR);

        let base_address = LEADER_LEN + self.directory.len();
        let record_length = base_address + self.data_area.len() + 1;
        check_iso2709_size(record_length, base_address, record_index, rcn)?;

        let mut leader = leader.clone();
        // check_iso2709_size caps both at 99999, so the conversions are exact.
        #[allow(clippy::cast_possible_truncation)]
        {
            leader.record_length = record_length as u32;
            leader.data_base_address = base_address as u32;
        }
        leader.character_coding = MarcEncoding::Utf8.as_leader_char();

        let bytes = leader
            .iso2709_bytes()
            .map_err(|message| writer_error(record_index, rcn, message))?;
        self.writer.write_all(&bytes)?;
        self.writer.write_all(&self.directory)?;
        self.writer.write_all(&self.data_area)?;
        self.writer.write_all(&[RECORD_TERMINATOR])?;
        self.records_written += 1;
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Result<()> {
        self.writer.flush()?;
        self.finished = true;
        Ok(())
    }

    pub(crate) fn records_written(&self) -> usize {
        self.records_written
    }

    #[cfg(test)]
    pub(crate) fn get_ref(&self) -> &W {
        &self.writer
    }
}

/// How to handle a data field whose indicators are not exactly two bytes
/// before its first subfield delimiter, and a control field holding a
/// delimiter byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubfieldStructureMode {
    /// Raise [`crate::MarcError::InvalidField`] (E106). Selected by
    /// [`crate::ValidationLevel::StrictMarc`].
    Strict,
    /// Read the field as pymarc does: missing indicators are blanks, bytes
    /// after the first two are ignored, and a control field keeps every
    /// byte but its last. Selected by
    /// [`crate::ValidationLevel::Structural`].
    Permissive,
}

/// How to handle MARC-8 characters that don't decode (no mapping in the
/// active character set, or a sequence cut off by the end of the value).
/// Invalid UTF-8 is governed separately, by [`crate::Utf8Handling`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeMode {
    /// Replace each undecodable character with the Unicode replacement
    /// character. Selected by [`crate::ValidationLevel::Structural`].
    Lossy,
    /// Raise [`MarcError::Marc8Error`] (E302). Selected by
    /// [`crate::ValidationLevel::StrictMarc`].
    Strict,
}

/// Decode a field value's bytes in `config.encoding`. Invalid UTF-8 is
/// handled as `config.utf8` directs and undecodable MARC-8 as
/// `config.marc8` does. `what` names the value for error messages, such as
/// "subfield value" or "control field 001".
///
/// # Errors
///
/// Returns [`MarcError::EncodingError`] for invalid UTF-8 under
/// [`crate::Utf8Handling::Strict`], and [`MarcError::Marc8Error`] for
/// undecodable MARC-8 under [`DecodeMode::Strict`].
#[inline]
pub fn decode_field_value(
    bytes: &[u8],
    config: DataFieldParseConfig,
    ctx: &ParseContext,
    what: impl FnOnce() -> String,
) -> Result<String> {
    match config.encoding {
        MarcEncoding::Utf8 => match config.utf8 {
            Utf8Handling::Replace => Ok(String::from_utf8_lossy(bytes).into_owned()),
            Utf8Handling::Ignore => Ok(bytes.utf8_chunks().map(|chunk| chunk.valid()).collect()),
            Utf8Handling::Strict => std::str::from_utf8(bytes)
                .map(str::to_owned)
                .map_err(|e| ctx.err_encoding(format!("Invalid UTF-8 in {}: {e}", what()))),
        },
        MarcEncoding::Marc8 => {
            let decoded = crate::encoding::decode_marc8_lossy(bytes);
            if config.marc8 == DecodeMode::Strict && decoded.unmapped > 0 {
                let n = decoded.unmapped;
                let noun = if n == 1 { "character" } else { "characters" };
                return Err(ctx.err_marc8(format!(
                    "{n} MARC-8 {noun} could not be decoded in {}",
                    what()
                )));
            }
            Ok(decoded.text)
        },
    }
}

/// How to check indicator bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndicatorMode {
    /// Accept any ASCII byte as an indicator, as pymarc does. A byte that
    /// isn't ASCII raises [`crate::MarcError::InvalidIndicator`] (E201),
    /// as pymarc fails such a record. Selected by
    /// [`crate::ValidationLevel::Structural`].
    Lossy,
    /// Raise [`crate::MarcError::InvalidIndicator`] (E201) on any
    /// byte that isn't an ASCII digit or space. Selected by
    /// [`crate::ValidationLevel::StrictMarc`] for authority and holdings
    /// records.
    Bytes,
    /// As [`Self::Bytes`], and also raise E201 on a value the MARC 21
    /// Bibliographic format does not define for the field's tag (see
    /// [`IndicatorValidator`]). Selected by
    /// [`crate::ValidationLevel::StrictMarc`] for bibliographic records.
    Strict,
}

impl IndicatorMode {
    /// The mode for authority and holdings records: the per-tag rules are
    /// bibliographic, so they keep only the byte check.
    const fn without_tag_rules(self) -> Self {
        match self {
            Self::Strict => Self::Bytes,
            mode => mode,
        }
    }
}

/// How to handle subfield-code bytes that aren't printable ASCII
/// (`is_ascii_graphic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubfieldCodeMode {
    /// Accept any ASCII byte as a subfield code, as pymarc does. A code
    /// that isn't ASCII is read as pymarc reads it: the code is the first
    /// ASCII character of the subfield's text with diacritics removed
    /// (`é` becomes `e`), and [`crate::MarcError::BadSubfieldCode`] (E202)
    /// is raised when the text has none. Selected by
    /// [`crate::ValidationLevel::Structural`].
    Lossy,
    /// Raise [`crate::MarcError::BadSubfieldCode`] (E202) on any byte
    /// that isn't printable ASCII. Selected by
    /// [`crate::ValidationLevel::StrictMarc`].
    Strict,
}

/// Configuration for [`parse_data_field`].
///
/// Every mode flows from [`crate::ValidationLevel`] and behaves the same way
/// in every reader at each level, except that only the bibliographic reader
/// checks indicators against per-tag rules ([`IndicatorMode::Strict`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataFieldParseConfig {
    /// How to handle indicators that aren't exactly two bytes, and
    /// delimiter bytes in a control field.
    pub structure: SubfieldStructureMode,
    /// How to handle MARC-8 characters that don't decode.
    pub marc8: DecodeMode,
    /// How to handle invalid UTF-8. The per-reader constructors default to
    /// [`Utf8Handling::Strict`]; the parser sets the reader's choice with
    /// [`Self::with_utf8_handling`].
    pub utf8: Utf8Handling,
    /// The encoding field values are decoded in: the record's, as resolved
    /// from leader position 09 and the reader's [`crate::CharacterCoding`].
    /// The per-reader constructors default to UTF-8; the parser sets it per
    /// record with [`Self::with_encoding`].
    pub encoding: MarcEncoding,
    /// How to handle out-of-range indicator bytes.
    pub indicator: IndicatorMode,
    /// How to handle out-of-range subfield-code bytes.
    pub subfield_code: SubfieldCodeMode,
}

impl DataFieldParseConfig {
    /// Translate a [`crate::ValidationLevel`] into the
    /// validation-level-driven mode triple (`marc8`, `indicator`,
    /// `subfield_code`). The `structure` mode is owned by the per-reader
    /// constructor below.
    const fn modes_for(
        level: crate::ValidationLevel,
    ) -> (
        SubfieldStructureMode,
        DecodeMode,
        IndicatorMode,
        SubfieldCodeMode,
    ) {
        match level {
            crate::ValidationLevel::Structural => (
                SubfieldStructureMode::Permissive,
                DecodeMode::Lossy,
                IndicatorMode::Lossy,
                SubfieldCodeMode::Lossy,
            ),
            crate::ValidationLevel::StrictMarc => (
                SubfieldStructureMode::Strict,
                DecodeMode::Strict,
                IndicatorMode::Strict,
                SubfieldCodeMode::Strict,
            ),
        }
    }

    /// Bibliographic reader config: indicators are checked against the
    /// MARC 21 Bibliographic per-tag rules at
    /// [`crate::ValidationLevel::StrictMarc`].
    #[must_use]
    pub const fn bibliographic(level: crate::ValidationLevel) -> Self {
        let (structure, marc8, indicator, subfield_code) = Self::modes_for(level);
        Self {
            structure,
            marc8,
            utf8: Utf8Handling::Strict,
            encoding: MarcEncoding::Utf8,
            indicator,
            subfield_code,
        }
    }

    /// Authority reader config (no per-tag indicator rules).
    #[must_use]
    pub const fn authority(level: crate::ValidationLevel) -> Self {
        let (structure, marc8, indicator, subfield_code) = Self::modes_for(level);
        Self {
            structure,
            marc8,
            utf8: Utf8Handling::Strict,
            encoding: MarcEncoding::Utf8,
            indicator: indicator.without_tag_rules(),
            subfield_code,
        }
    }

    /// Holdings reader config (no per-tag indicator rules).
    #[must_use]
    pub const fn holdings(level: crate::ValidationLevel) -> Self {
        let (structure, marc8, indicator, subfield_code) = Self::modes_for(level);
        Self {
            structure,
            marc8,
            utf8: Utf8Handling::Strict,
            encoding: MarcEncoding::Utf8,
            indicator: indicator.without_tag_rules(),
            subfield_code,
        }
    }

    /// The same config, decoding field values in `encoding`.
    #[must_use]
    pub const fn with_encoding(self, encoding: MarcEncoding) -> Self {
        Self { encoding, ..self }
    }

    /// The same config, handling invalid UTF-8 as `utf8` directs.
    #[must_use]
    pub const fn with_utf8_handling(self, utf8: Utf8Handling) -> Self {
        Self { utf8, ..self }
    }
}

/// Parse a data field's indicator bytes followed by its subfields, producing
/// a [`Field`].
///
/// `field_data` is the field's bytes as its directory entry gives them. As in
/// pymarc, the last byte, where the field terminator belongs, is dropped and
/// every other byte is kept: a terminator byte inside the field is part of a
/// subfield value, not the end of the field. Under
/// [`SubfieldStructureMode::Strict`] a terminator byte (0x1D or 0x1E) inside
/// the field raises an error instead.
///
/// The bytes before the first subfield delimiter are the indicators. As in
/// pymarc, a missing indicator is a blank and bytes after the first two are
/// ignored, unless `config.structure` is [`SubfieldStructureMode::Strict`],
/// where anything but exactly two indicator bytes raises an error.
///
/// The `config` argument selects between the historical per-reader behaviors
/// for handling unrecognized bytes and decoding subfield values; see
/// [`DataFieldParseConfig`].
///
/// The `ctx` is used to attach positional metadata to any error raised; the
/// caller is responsible for setting `ctx.current_field_tag` to `tag` before
/// the call so subfield-level errors include the field context.
///
/// # Errors
///
/// Returns [`MarcError::InvalidField`] if the indicators are not exactly two
/// bytes, or the field holds a terminator byte before its end, under
/// [`SubfieldStructureMode::Strict`],
/// [`MarcError::InvalidIndicator`] or [`MarcError::BadSubfieldCode`] for
/// bytes `config` rejects, or the error [`decode_field_value`] returns for a
/// subfield value that doesn't decode.
// Forced inline: removing this regresses read-hot-path throughput
// ~15% (see CHANGELOG v0.8 perf restoration entry). Pairs with the
// compact `current_field_tag: Option<[u8; 3]>` in `ParseContext`.
#[allow(clippy::inline_always)]
#[inline(always)]
pub fn parse_data_field(
    field_data: &[u8],
    tag: Tag,
    config: DataFieldParseConfig,
    ctx: &ParseContext,
) -> Result<Field> {
    // As in pymarc, drop the last byte, where the terminator belongs.
    let body = &field_data[..field_data.len().saturating_sub(1)];
    // The indicators are the bytes before the first delimiter (or the end
    // of the field).
    let head_end = body
        .iter()
        .position(|&b| b == SUBFIELD_DELIMITER)
        .unwrap_or(body.len());
    if config.structure == SubfieldStructureMode::Strict {
        match head_end {
            2 => {},
            0 | 1 => return Err(ctx.err_invalid_field("Data field too short (needs indicators)")),
            _ => return Err(ctx.err_invalid_field("Expected subfield delimiter")),
        }
    }
    let (i1, i2) = match &body[..head_end] {
        [] => (b' ', b' '),
        [i1] => (*i1, b' '),
        [i1, i2, ..] => (*i1, *i2),
    };
    // Per MARC 21, indicator bytes are ASCII digit (b'0'..=b'9') or
    // space (b' '); any other byte fires `InvalidIndicator` (E201) at
    // `IndicatorMode::Bytes` and `IndicatorMode::Strict`. Under
    // `IndicatorMode::Lossy` any ASCII byte is accepted, and a byte that
    // isn't ASCII fires E201, as pymarc, decoding the indicators as ASCII,
    // fails the record.
    if config.indicator == IndicatorMode::Lossy {
        if !i1.is_ascii() {
            return Err(ctx.err_invalid_indicator(1, &[i1], "an ASCII character"));
        }
        if !i2.is_ascii() {
            return Err(ctx.err_invalid_indicator(2, &[i2], "an ASCII character"));
        }
    } else {
        if !is_valid_indicator(i1) {
            return Err(ctx.err_invalid_indicator(1, &[i1], "ASCII digit (0-9) or space"));
        }
        if !is_valid_indicator(i2) {
            return Err(ctx.err_invalid_indicator(2, &[i2], "ASCII digit (0-9) or space"));
        }
        // Per-tag MARC 21 Bibliographic indicator semantics (e.g., 245 ind1
        // must be 0/1). Tags without rules are accepted as-is.
        if config.indicator == IndicatorMode::Strict
            && let Some(rules) = marc21_indicator_validator().get_rules(&tag)
        {
            if !rules.indicator1.is_valid(i1 as char) {
                return Err(ctx.err_invalid_indicator(1, &[i1], rules.indicator1.expected_human()));
            }
            if !rules.indicator2.is_valid(i2 as char) {
                return Err(ctx.err_invalid_indicator(2, &[i2], rules.indicator2.expected_human()));
            }
        }
    }
    let mut field = Field::new(tag, i1 as char, i2 as char);
    let subfields = parse_subfields(&body[head_end..], config, ctx)?;
    field.subfields = subfields;
    Ok(field)
}

#[inline]
fn is_valid_indicator(b: u8) -> bool {
    b.is_ascii_digit() || b == b' '
}

/// Walk the subfield bytes of a data field (everything after the two
/// indicator bytes, without the field terminator) and produce a vector of
/// [`Subfield`]s. Every byte up to the next delimiter belongs to the value,
/// as in pymarc, including a stray terminator byte.
///
/// A delimiter followed by another delimiter or by the end of the field is
/// skipped, as pymarc skips empty subfields, except under
/// [`SubfieldCodeMode::Strict`], where it raises E202.
///
/// `bytes` should start at the first subfield delimiter; a byte before it
/// raises an error under [`SubfieldStructureMode::Strict`] and is skipped
/// otherwise. Subfield values are decoded by [`decode_field_value`] under
/// `config`.
///
/// # Errors
///
/// Returns [`MarcError::InvalidField`] if `config.structure` is
/// [`SubfieldStructureMode::Strict`] and `bytes` does not start with a
/// subfield delimiter, or the error
/// [`decode_field_value`] returns for a subfield value that doesn't decode.
pub fn parse_subfields(
    bytes: &[u8],
    config: DataFieldParseConfig,
    ctx: &ParseContext,
) -> Result<SmallVec<[Subfield; 4]>> {
    let mut subfields: SmallVec<[Subfield; 4]> = SmallVec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let byte = bytes[pos];
        if byte != SUBFIELD_DELIMITER {
            match config.structure {
                SubfieldStructureMode::Strict => {
                    return Err(ctx.err_invalid_field("Expected subfield delimiter"));
                },
                SubfieldStructureMode::Permissive => {
                    pos += 1;
                    continue;
                },
            }
        }
        // We're on a delimiter; the next byte (if any) is the code. A
        // delimiter that ends the field has no code: skipped as pymarc skips
        // it, and E202 (naming the terminator that follows it) when codes are
        // checked.
        pos += 1;
        if pos >= bytes.len() {
            if config.subfield_code == SubfieldCodeMode::Strict {
                return Err(ctx.err_bad_subfield_code(FIELD_TERMINATOR));
            }
            break;
        }
        let code_byte = bytes[pos];
        // Subfield codes must be printable, non-space ASCII per MARC 21
        // (`is_ascii_graphic` covers a-z / 0-9 plus punctuation; rejects
        // NUL, control bytes, space, and high bytes). At
        // `SubfieldCodeMode::Strict` a violation raises E202; under
        // `SubfieldCodeMode::Lossy` the byte is accepted as the code.
        if config.subfield_code == SubfieldCodeMode::Strict && !code_byte.is_ascii_graphic() {
            return Err(ctx.err_bad_subfield_code(code_byte));
        }
        // A delimiter followed by another delimiter or by the end of the
        // field starts no subfield; pymarc skips these empty subfields too.
        if code_byte == SUBFIELD_DELIMITER {
            continue;
        }
        let mut end = pos + 1;
        while end < bytes.len() && bytes[end] != SUBFIELD_DELIMITER {
            end += 1;
        }
        // A code that isn't ASCII (reached only under
        // `SubfieldCodeMode::Lossy`) is read as pymarc reads it.
        let (code, code_len) = if code_byte.is_ascii() {
            (code_byte as char, 1)
        } else {
            normalize_subfield_code(&bytes[pos..end])
                .ok_or_else(|| ctx.err_bad_subfield_code(code_byte))?
        };
        pos += code_len;
        let value_bytes = &bytes[pos..end];
        // A terminator byte in a value is kept, as pymarc keeps it, unless
        // the structure is checked. (One in an indicator or code position
        // gets the more specific E201 or E202 above.)
        if config.structure == SubfieldStructureMode::Strict
            && value_bytes
                .iter()
                .any(|&b| b == FIELD_TERMINATOR || b == RECORD_TERMINATOR)
        {
            return Err(
                ctx.err_invalid_field("Data field contains a terminator byte before its end")
            );
        }
        let value = decode_field_value(value_bytes, config, ctx, || "subfield value".to_string())?;
        subfields.push(Subfield { code, value });
        pos = end;
    }
    Ok(subfields)
}

/// pymarc's `normalize_subfield_code`, for a subfield whose code byte
/// isn't ASCII. `subfield` is the subfield's bytes after its delimiter, code
/// included. Its text is those bytes as UTF-8 if they decode, else as
/// Latin-1; the code is the first ASCII character of that text with
/// diacritics removed (NFKD), and the first character of the text (one
/// UTF-8 character, or one byte) is left out of the value. Returns the code
/// and the number of bytes the first character takes, or `None` when the
/// text has no ASCII character, where pymarc fails the record.
fn normalize_subfield_code(subfield: &[u8]) -> Option<(char, usize)> {
    use unicode_normalization::UnicodeNormalization;
    if let Ok(text) = std::str::from_utf8(subfield) {
        let first = text.chars().next()?;
        let code = text.nfkd().find(char::is_ascii)?;
        Some((code, first.len_utf8()))
    } else {
        let code = subfield
            .iter()
            .map(|&b| char::from(b))
            .nfkd()
            .find(char::is_ascii)?;
        Some((code, 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_non_ascii_indicator_fails_the_field_as_in_pymarc() {
        let ctx = ParseContext::new();
        for level in [
            crate::ValidationLevel::Structural,
            crate::ValidationLevel::StrictMarc,
        ] {
            for config in [
                DataFieldParseConfig::bibliographic(level),
                DataFieldParseConfig::authority(level),
                DataFieldParseConfig::holdings(level),
            ] {
                for (bytes, position) in [
                    (&b"\xc3\xa9\x1faX\x1e"[..], 1),
                    (&b"1\xe9\x1faX\x1e"[..], 2),
                ] {
                    let err = parse_data_field(bytes, Tag::from("245"), config, &ctx).unwrap_err();
                    match err {
                        MarcError::InvalidIndicator {
                            indicator_position, ..
                        } => assert_eq!(indicator_position, Some(position)),
                        other => panic!("expected InvalidIndicator, got {other:?}"),
                    }
                }
            }
        }
        // Any ASCII byte is still accepted at the structural level.
        let config = DataFieldParseConfig::bibliographic(crate::ValidationLevel::Structural);
        let field = parse_data_field(b"a|\x1faX\x1e", Tag::from("245"), config, &ctx).unwrap();
        assert_eq!((field.indicator1, field.indicator2), ('a', '|'));
    }

    #[test]
    fn a_non_ascii_subfield_code_is_read_as_pymarc_reads_it() {
        let ctx = ParseContext::new();
        let level = crate::ValidationLevel::Structural;
        let cases: [(&[u8], &[(char, &str)]); 4] = [
            // Latin-1 byte: the text is Latin-1, one byte is the code.
            (b"10\x1f\xe9X\x1fbY\x1e", &[('e', "X"), ('b', "Y")]),
            // UTF-8 character: its two bytes are the code.
            (b"10\x1f\xc3\xa9X\x1e", &[('e', "X")]),
            // No ASCII decomposition: the next ASCII character is the
            // code, and the first character is still left out.
            (b"10\x1f\xc3\x9fX\x1e", &[('X', "X")]),
            // Ligature: NFKD gives ASCII letters.
            (b"10\x1f\xef\xac\x81X\x1e", &[('f', "X")]),
        ];
        for config in [
            DataFieldParseConfig::bibliographic(level),
            DataFieldParseConfig::authority(level),
            DataFieldParseConfig::holdings(level),
        ] {
            for (bytes, expected) in cases {
                let field = parse_data_field(bytes, Tag::from("245"), config, &ctx).unwrap();
                let got: Vec<(char, &str)> = field
                    .subfields
                    .iter()
                    .map(|s| (s.code, s.value.as_str()))
                    .collect();
                assert_eq!(got, expected, "{bytes:?}");
            }
            // No ASCII character at all: E202, where pymarc fails the record.
            let err = parse_data_field(b"10\x1f\xc3\x9f\x1e", Tag::from("245"), config, &ctx)
                .unwrap_err();
            assert!(matches!(err, MarcError::BadSubfieldCode { .. }), "{err:?}");
        }
        // Under strict_marc a code that isn't ASCII is E202.
        let strict = DataFieldParseConfig::bibliographic(crate::ValidationLevel::StrictMarc);
        let err = parse_data_field(b"10\x1f\xe9X\x1e", Tag::from("245"), strict, &ctx).unwrap_err();
        assert!(matches!(err, MarcError::BadSubfieldCode { .. }), "{err:?}");
    }

    #[test]
    fn empty_subfields_are_skipped_as_pymarc_skips_them() {
        let ctx = ParseContext::new();
        let level = crate::ValidationLevel::Structural;
        for config in [
            DataFieldParseConfig::bibliographic(level),
            DataFieldParseConfig::authority(level),
            DataFieldParseConfig::holdings(level),
        ] {
            for bytes in [
                &b"10\x1f\x1faT\x1e"[..],
                &b"10\x1faT\x1f\x1e"[..],
                &b"10\x1faT\x1f"[..],
                &b"10\x1f\x1faT\x1f\x1f\x1e"[..],
            ] {
                let field = parse_data_field(bytes, Tag::from("245"), config, &ctx).unwrap();
                let subfields: Vec<(char, &str)> = field
                    .subfields
                    .iter()
                    .map(|s| (s.code, s.value.as_str()))
                    .collect();
                assert_eq!(subfields, [('a', "T")], "{bytes:?}");
            }
        }
    }

    #[test]
    fn invalid_indicator_errors_number_indicators_from_one() {
        let ctx = ParseContext::new();
        let config = DataFieldParseConfig::bibliographic(crate::ValidationLevel::StrictMarc);
        for (bytes, position) in [(&b":0\x1faT"[..], 1), (&b"1:\x1faT"[..], 2)] {
            let err = parse_data_field(bytes, Tag::from("245"), config, &ctx).unwrap_err();
            assert_eq!(err.metadata().indicator_position, Some(position), "{err}");
            assert!(err.to_string().contains(&format!("ind{position}")), "{err}");
            assert!(
                err.detailed().contains(&format!("indicator {position}:")),
                "{}",
                err.detailed()
            );
        }
        // A valid first indicator and an invalid second one under 100's rules.
        let err = parse_data_field(b"10\x1faT", Tag::from("100"), config, &ctx).unwrap_err();
        assert_eq!(err.metadata().indicator_position, Some(2), "{err}");
    }

    #[test]
    fn empty_subfields_are_errors_under_strict_marc() {
        let ctx = ParseContext::new();
        let config = DataFieldParseConfig::bibliographic(crate::ValidationLevel::StrictMarc);
        for bytes in [&b"10\x1f\x1faT\x1e"[..], &b"10\x1faT\x1f\x1e"[..]] {
            let err = parse_data_field(bytes, Tag::from("245"), config, &ctx).unwrap_err();
            assert!(matches!(err, MarcError::BadSubfieldCode { .. }), "{err:?}");
        }
    }

    #[test]
    fn a_terminator_byte_inside_a_data_field_stays_in_the_value() {
        let ctx = ParseContext::new();
        let field_bytes = &b"10\x1faX\x1eY\x1fbZ\x1e"[..];
        let level = crate::ValidationLevel::Structural;
        for config in [
            DataFieldParseConfig::bibliographic(level),
            DataFieldParseConfig::authority(level),
            DataFieldParseConfig::holdings(level),
        ] {
            let field = parse_data_field(field_bytes, Tag::from("245"), config, &ctx).unwrap();
            let subfields: Vec<(char, &str)> = field
                .subfields
                .iter()
                .map(|s| (s.code, s.value.as_str()))
                .collect();
            assert_eq!(subfields, [('a', "X\u{1e}Y"), ('b', "Z")]);
        }
        let strict = DataFieldParseConfig::bibliographic(crate::ValidationLevel::StrictMarc);
        let err = parse_data_field(field_bytes, Tag::from("245"), strict, &ctx).unwrap_err();
        assert!(matches!(err, MarcError::InvalidField { .. }), "{err:?}");
    }

    #[test]
    fn set_parse_buffer_shares_the_allocation() {
        // The context must take the record bytes by refcount bump, not by
        // copy — every record passes through set_parse_buffer, and the
        // per-record alloc+memcpy this guards against was the read path's
        // largest avoidable cost (PERF-2).
        let data = std::sync::Arc::new(b"00100nam a2200049 i 4500".to_vec());
        let mut ctx = ParseContext::new();
        ctx.set_parse_buffer(std::sync::Arc::clone(&data), 0);
        assert!(std::sync::Arc::ptr_eq(
            ctx.current_buffer.as_ref().expect("buffer was set"),
            &data
        ));
    }

    #[test]
    fn errors_capture_bytes_near_from_shared_buffer() {
        let data = std::sync::Arc::new(b"00100nam a2200049 i 4500".to_vec());
        let mut ctx = ParseContext::new();
        ctx.set_parse_buffer(std::sync::Arc::clone(&data), 0);
        ctx.stream_byte_offset = 5;
        let err = ctx.err_invalid_field("test");
        let window = err.bytes_near().expect("bytes_near captured");
        assert!(
            window.bytes.windows(3).any(|w| w == b"nam"),
            "bytes_near window missing leader bytes: {:?}",
            window.bytes
        );
    }

    #[test]
    fn read_leader_bytes_eof_returns_end() {
        let mut reader = Cursor::new(Vec::<u8>::new());
        assert!(matches!(
            read_leader_bytes(&mut reader),
            Ok((0, LeaderRead::End))
        ));
    }

    #[test]
    fn read_leader_bytes_full_returns_bytes() {
        let leader = b"00100nam a2200049 i 4500".to_vec();
        let mut reader = Cursor::new(leader.clone());
        let (0, LeaderRead::Leader(bytes)) = read_leader_bytes(&mut reader).unwrap() else {
            panic!("expected a full leader");
        };
        assert_eq!(&bytes[..], &leader[..]);
    }

    #[test]
    fn read_leader_bytes_partial_is_reported() {
        let mut reader = Cursor::new(vec![b'0'; 10]);
        assert!(matches!(
            read_leader_bytes(&mut reader),
            Ok((0, LeaderRead::Partial { len: 10, .. }))
        ));
    }

    #[test]
    fn read_leader_bytes_whitespace_tail_is_end() {
        let mut reader = Cursor::new(b"\r\n".to_vec());
        assert!(matches!(
            read_leader_bytes(&mut reader),
            Ok((2, LeaderRead::End))
        ));
    }

    #[test]
    fn read_leader_bytes_skips_whitespace_before_the_leader() {
        // More whitespace than one leader's worth, then a leader, then a
        // byte that must stay unread.
        let mut data = vec![b' '; 30];
        data.extend_from_slice(b"\r\n\t00100nam a2200049 i 4500X");
        let mut reader = Cursor::new(data);
        let (skipped, LeaderRead::Leader(bytes)) = read_leader_bytes(&mut reader).unwrap() else {
            panic!("expected a full leader");
        };
        assert_eq!(skipped, 33);
        assert_eq!(&bytes, b"00100nam a2200049 i 4500");
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"X");
    }

    #[test]
    fn frame_record_cases() {
        let record = b"00030nam a2200025   4500\x1e     ";
        assert_eq!(frame_record(record, false), Frame::Record(30));
        assert_eq!(frame_record(&record[..10], false), Frame::NeedMore(24));
        assert_eq!(frame_record(&record[..26], false), Frame::NeedMore(30));
        assert_eq!(
            frame_record(&record[..26], true),
            Frame::Truncated {
                len: 26,
                declared: 30
            }
        );
        assert_eq!(frame_record(&record[..10], true), Frame::PartialLeader(10));
        assert_eq!(frame_record(b" \r\n00030", false), Frame::Gap(3));
        assert_eq!(frame_record(b"", true), Frame::End);
        assert_eq!(frame_record(b"", false), Frame::NeedMore(24));
        assert_eq!(
            frame_record(b"0003Xnam a2200025   4500", false),
            Frame::BadLength("5 ASCII digits")
        );
    }

    #[test]
    fn leader_record_length_rejects_unusable_lengths() {
        let mut leader = *b"00100nam a2200049 i 4500";
        assert_eq!(leader_record_length(&leader), Ok(100));
        leader[0] = b'X';
        assert_eq!(leader_record_length(&leader), Err("5 ASCII digits"));
        leader[..5].copy_from_slice(b"00010");
        assert_eq!(leader_record_length(&leader), Err("at least 24"));
    }

    #[test]
    fn record_stream_skip_record_resumes_after_terminator() {
        let mut data = b"X0100nam a2200049 i 4500".to_vec();
        data.extend_from_slice(b"body\x1dNEXT");
        let mut stream = RecordStream::new(Cursor::new(data));
        let mut leader = [0u8; LEADER_LEN];
        stream.read_exact(&mut leader).unwrap();
        assert_eq!(stream.skip_record(&leader), 29);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"NEXT");
    }

    #[test]
    fn record_stream_skip_record_returns_bytes_after_terminator_in_leader() {
        let data = b"tail\x1d00100nam a2200049 i 4500".to_vec();
        let mut stream = RecordStream::new(Cursor::new(data));
        let mut leader = [0u8; LEADER_LEN];
        stream.read_exact(&mut leader).unwrap();
        assert_eq!(stream.skip_record(&leader), 5);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"00100nam a2200049 i 4500");
    }

    #[test]
    fn record_stream_skip_record_without_terminator_consumes_input() {
        let mut stream = RecordStream::new(Cursor::new(vec![b'X'; 5000]));
        let mut leader = [0u8; LEADER_LEN];
        stream.read_exact(&mut leader).unwrap();
        assert_eq!(stream.skip_record(&leader), 5000);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    }

    /// Returns `data`, then fails every read.
    struct FailAfter {
        data: Cursor<Vec<u8>>,
    }

    impl Read for FailAfter {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self.data.read(buf)? {
                0 => Err(std::io::Error::other("device error")),
                n => Ok(n),
            }
        }
    }

    #[test]
    fn record_stream_ends_after_a_read_error() {
        let mut stream = RecordStream::new(FailAfter {
            data: Cursor::new(b"abc".to_vec()),
        });
        let mut buf = [0u8; 8];
        assert_eq!(stream.read(&mut buf).unwrap(), 3);
        assert!(stream.read(&mut buf).is_err());
        assert_eq!(stream.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn record_stream_holds_back_a_read_error_met_while_skipping() {
        let mut data = b"X0100nam a2200049 i 4500".to_vec();
        data.extend_from_slice(b"body without a terminator");
        let mut stream = RecordStream::new(FailAfter {
            data: Cursor::new(data),
        });
        let mut leader = [0u8; LEADER_LEN];
        stream.read_exact(&mut leader).unwrap();
        assert_eq!(stream.skip_record(&leader), 49);
        let mut buf = [0u8; 8];
        assert!(stream.read(&mut buf).is_err());
        assert_eq!(stream.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn read_record_data_full_read() {
        let mut reader = Cursor::new(vec![b'x'; 76]);
        let ctx = ParseContext::new();
        let (data, bytes_read) =
            read_record_data(&mut reader, 100, RecoveryMode::Strict, &ctx).unwrap();
        assert_eq!(data.len(), 76);
        assert_eq!(bytes_read, 76);
    }

    #[test]
    fn read_record_data_strict_mode_errors_on_truncation() {
        let mut reader = Cursor::new(vec![b'x'; 50]);
        let mut ctx = ParseContext::new().with_source_name("test.mrc");
        ctx.begin_record();
        let err = read_record_data(&mut reader, 100, RecoveryMode::Strict, &ctx)
            .expect_err("strict mode should error on truncation");
        match err {
            MarcError::TruncatedRecord {
                record_index,
                source_name,
                expected_length,
                actual_length,
                ..
            } => {
                assert_eq!(record_index, Some(1));
                assert_eq!(source_name.as_deref(), Some("test.mrc"));
                assert_eq!(expected_length, Some(76));
                assert_eq!(actual_length, Some(50));
            },
            other => panic!("expected TruncatedRecord, got {other:?}"),
        }
    }

    #[test]
    fn read_record_data_lenient_mode_returns_truncated_count() {
        let mut reader = Cursor::new(vec![b'x'; 50]);
        let ctx = ParseContext::new();
        let (data, bytes_read) =
            read_record_data(&mut reader, 100, RecoveryMode::Lenient, &ctx).unwrap();
        assert_eq!(
            data.len(),
            50,
            "buffer holds exactly the bytes the stream delivered"
        );
        assert_eq!(bytes_read, 50, "actual bytes read short of expected_len");
    }

    #[test]
    fn read_record_data_allocation_bounded_by_available_bytes() {
        // A 25-byte stub whose leader claims the ISO 2709 maximum must not
        // allocate the claimed 99975-byte body; the buffer is bounded by
        // the bytes actually available plus one growth chunk.
        let available = 1usize;
        let mut reader = Cursor::new(vec![b'x'; available]);
        let ctx = ParseContext::new();
        let (data, bytes_read) =
            read_record_data(&mut reader, 99_999, RecoveryMode::Lenient, &ctx).unwrap();
        assert_eq!(bytes_read, available);
        assert_eq!(data.len(), available);
        assert!(
            data.capacity() <= available + READ_CHUNK_LEN,
            "capacity {} exceeds available {} + chunk {}",
            data.capacity(),
            available,
            READ_CHUNK_LEN
        );
    }

    #[test]
    fn parse_4digits_valid() {
        assert_eq!(parse_4digits(b"0042").unwrap(), 42);
        assert_eq!(parse_4digits(b"9999").unwrap(), 9999);
    }

    #[test]
    fn parse_4digits_wrong_length() {
        assert!(parse_4digits(b"42").is_err());
        assert!(parse_4digits(b"00042").is_err());
    }

    #[test]
    fn parse_4digits_non_digit() {
        assert!(parse_4digits(b"00X2").is_err());
    }

    #[test]
    fn parse_5digits_valid() {
        assert_eq!(parse_5digits(b"00042").unwrap(), 42);
        assert_eq!(parse_5digits(b"99999").unwrap(), 99999);
    }

    #[test]
    fn parse_5digits_wrong_length() {
        assert!(parse_5digits(b"0042").is_err());
        assert!(parse_5digits(b"000042").is_err());
    }

    #[test]
    fn parse_directory_entry_valid() {
        let entry = b"245001500042";
        let parsed = parse_directory_entry(entry).unwrap();
        assert_eq!(parsed.tag, "245");
        assert_eq!(parsed.length, 15);
        assert_eq!(parsed.start, 42);
    }

    #[test]
    fn parse_directory_entry_too_short() {
        assert!(parse_directory_entry(b"24500").is_err());
    }

    #[test]
    fn parse_directory_entry_invalid_length() {
        let entry = b"245XX1500042";
        assert!(parse_directory_entry(entry).is_err());
    }

    #[test]
    fn check_directory_field_length_accepts_up_to_9999() {
        assert!(check_directory_field_length(&Tag::from("245"), 9_999, None, None).is_ok());
        assert!(check_directory_field_length(&Tag::from("245"), 1, None, None).is_ok());
    }

    #[test]
    fn check_directory_field_length_rejects_over_9999() {
        let err = check_directory_field_length(&Tag::from("245"), 10_000, Some(2), Some("ctrl-1"))
            .expect_err("a field over 9999 bytes must be rejected");
        match err {
            MarcError::WriterError {
                record_index,
                record_control_number,
                message,
            } => {
                assert_eq!(record_index, Some(2));
                assert_eq!(record_control_number.as_deref(), Some("ctrl-1"));
                assert!(message.contains("245"), "message names the tag: {message}");
                assert!(
                    message.contains("10000"),
                    "message names the length: {message}"
                );
            },
            other => panic!("expected WriterError, got {other:?}"),
        }
    }

    #[test]
    fn is_control_field_tag_recognizes_control_tags() {
        assert!(is_control_field_tag("001"));
        assert!(is_control_field_tag("008"));
        assert!(is_control_field_tag("009"));
    }

    #[test]
    fn is_control_field_tag_rejects_data_tags() {
        assert!(!is_control_field_tag("010"));
        assert!(!is_control_field_tag("245"));
        assert!(!is_control_field_tag("999"));
    }

    #[test]
    fn is_control_field_tag_rejects_non_numeric() {
        assert!(!is_control_field_tag("LDR"));
        assert!(!is_control_field_tag("00A"));
    }

    #[test]
    fn is_control_field_tag_rejects_wrong_length() {
        assert!(!is_control_field_tag("01"));
        assert!(!is_control_field_tag("0010"));
    }
}
