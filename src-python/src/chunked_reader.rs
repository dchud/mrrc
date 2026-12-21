//! Chunked record reader for file paths and Python file-like objects.
//!
//! `ChunkedReader` reads large fixed-size chunks from its source into an
//! internal buffer and slices complete ISO 2709 records out of the buffer in
//! Rust. Record boundaries come from [`crate::backend::next_step`], the same
//! rule the in-memory backends use, so records that span a chunk boundary
//! are reassembled and every backend treats damaged input alike.
//!
//! A Python file object is read through its `read` method, bound once at
//! construction; each `bytes` chunk is borrowed through `PyBytes::as_bytes`
//! rather than extracted into an owned `Vec`. A path is read as a
//! `std::fs::File`.

use crate::backend::{Step, next_step};
use crate::parse_error::ParseError;
use mrrc::RecoveryMode;
use mrrc::iso2709::find_record_terminator;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyString};
use std::fs::File;
use std::io::Read;

/// A source of bytes read in chunks.
pub trait ChunkSource: std::fmt::Debug {
    /// Bytes requested per read.
    const CHUNK_SIZE: usize;

    /// Append up to `max` bytes to `buf`. Returns how many were appended:
    /// `0` only at the end of the input.
    fn read_chunk(
        &mut self,
        py: Python<'_>,
        buf: &mut Vec<u8>,
        max: usize,
    ) -> Result<usize, ParseError>;
}

impl ChunkSource for File {
    const CHUNK_SIZE: usize = 64 * 1024;

    fn read_chunk(
        &mut self,
        _py: Python<'_>,
        buf: &mut Vec<u8>,
        max: usize,
    ) -> Result<usize, ParseError> {
        // `take` + `read_to_end` grows the buffer as bytes arrive (no
        // zero-fill) and retries on `Interrupted`.
        self.take(max as u64)
            .read_to_end(buf)
            .map_err(|e| ParseError::io_error(format!("Failed to read file: {e}")))
    }
}

/// A Python file-like object's `read` method.
#[derive(Debug)]
pub struct PyReadMethod(Py<PyAny>);

impl PyReadMethod {
    /// Bind `file_obj.read` once, so each chunk is a direct call rather
    /// than a per-call attribute lookup.
    pub fn new(file_obj: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(PyReadMethod(file_obj.getattr("read")?.unbind()))
    }
}

impl ChunkSource for PyReadMethod {
    /// One chunk holds roughly 150 average MARC records, so a stream is
    /// drained in one Python `read()` call per chunk rather than two per
    /// record.
    const CHUNK_SIZE: usize = 256 * 1024;

    fn read_chunk(
        &mut self,
        py: Python<'_>,
        buf: &mut Vec<u8>,
        max: usize,
    ) -> Result<usize, ParseError> {
        let result = self.0.bind(py).call1((max,)).map_err(ParseError::python)?;
        // Fast path: a `bytes` return is borrowed and copied once into the
        // buffer. `bytearray`/other buffer types fall back to an owned
        // extract so custom file-likes keep working.
        if let Ok(py_bytes) = result.cast::<PyBytes>() {
            let slice = py_bytes.as_bytes();
            buf.extend_from_slice(slice);
            return Ok(slice.len());
        }
        if result.is_instance_of::<PyString>() {
            return Err(ParseError::type_error(
                crate::reader_helpers::text_mode_message("read() returned str"),
            ));
        }
        let owned: Vec<u8> = result.extract().map_err(|_| {
            ParseError::type_error(crate::reader_helpers::non_bytes_read_message(&result))
        })?;
        buf.extend_from_slice(&owned);
        Ok(owned.len())
    }
}

/// Buffered reader that serves complete ISO 2709 records while reading
/// from its source in large chunks.
#[derive(Debug)]
pub struct ChunkedReader<S: ChunkSource> {
    source: S,
    /// Bytes read from the source but not yet served as records.
    buffer: Vec<u8>,
    /// Offset of the first unconsumed byte in `buffer`.
    pos: usize,
    /// Set once the source reports the end of its input, or fails; no
    /// further reads are made.
    eof: bool,
    /// Stream offset of `buffer[pos]`: the bytes consumed so far.
    consumed: usize,
    /// Stream offset of the first byte of the record last served or
    /// reported.
    record_start: usize,
    /// A read error met while skipping a record, reported by the next call.
    held_error: Option<ParseError>,
    recovery_mode: RecoveryMode,
}

impl<S: ChunkSource> ChunkedReader<S> {
    /// Wrap a chunk source.
    pub fn new(source: S, recovery_mode: RecoveryMode) -> Self {
        ChunkedReader {
            source,
            buffer: Vec::new(),
            pos: 0,
            eof: false,
            consumed: 0,
            record_start: 0,
            held_error: None,
            recovery_mode,
        }
    }

    /// Bytes consumed from the source so far: the stream offset of the next
    /// read.
    pub fn position(&self) -> usize {
        self.consumed
    }

    /// Stream offset of the first byte of the record last served or
    /// reported, after any whitespace before it.
    pub fn record_start(&self) -> usize {
        self.record_start
    }

    /// Unconsumed bytes currently buffered.
    fn available(&self) -> usize {
        self.buffer.len() - self.pos
    }

    fn consume(&mut self, n: usize) {
        self.pos += n;
        self.consumed += n;
    }

    /// Read chunks until at least `needed` unconsumed bytes are buffered or
    /// the source is exhausted. Compacts the consumed prefix first so the
    /// buffer does not grow without bound; this runs at most once per chunk
    /// (callers only fill when a record is not already fully buffered).
    ///
    /// A read error leaves the source at an unknown point, so it ends the
    /// input: the buffered bytes are dropped and no further reads are made.
    fn fill_to(&mut self, py: Python<'_>, needed: usize) -> Result<(), ParseError> {
        if self.pos > 0 {
            self.buffer.drain(..self.pos);
            self.pos = 0;
        }
        while !self.eof && self.buffer.len() < needed {
            match self.source.read_chunk(py, &mut self.buffer, S::CHUNK_SIZE) {
                Ok(0) => self.eof = true,
                Ok(_) => {},
                Err(e) => {
                    self.eof = true;
                    self.buffer.clear();
                    return Err(e);
                },
            }
        }
        Ok(())
    }

    /// Read the next record's bytes from the buffered source.
    ///
    /// Returns `Ok(None)` at the end of the input, `Ok(Some(bytes))` for a
    /// record, and `Err` for a record that cannot be read, after consuming
    /// it (see [`next_step`]), or for a read error, which ends the input.
    pub fn read_next_record_bytes(
        &mut self,
        py: Python<'_>,
    ) -> Result<Option<Vec<u8>>, ParseError> {
        self.record_start = self.consumed;
        if let Some(error) = self.held_error.take() {
            return Err(error);
        }
        loop {
            match next_step(&self.buffer[self.pos..], self.eof, self.recovery_mode) {
                Step::NeedMore(needed) => self.fill_to(py, needed)?,
                Step::Gap(len) => {
                    self.consume(len);
                    self.record_start = self.consumed;
                },
                Step::Record(len) => {
                    let record = self.buffer[self.pos..self.pos + len].to_vec();
                    self.consume(len);
                    return Ok(Some(record));
                },
                Step::End => return Ok(None),
                Step::Bad { error, len } => {
                    self.consume(len);
                    return Err(error);
                },
                Step::Skip(error) => {
                    self.skip_record(py);
                    return Err(error);
                },
            }
        }
    }

    /// Consume input from the current record's first byte through the next
    /// record terminator, or to the end of the input when there is none. A
    /// read error ends the skip and the input; the next call reports it.
    fn skip_record(&mut self, py: Python<'_>) {
        loop {
            if let Some(i) = find_record_terminator(&self.buffer[self.pos..]) {
                self.consume(i + 1);
                return;
            }
            self.consume(self.available());
            if self.eof {
                return;
            }
            if let Err(error) = self.fill_to(py, 1) {
                self.held_error = Some(error);
                return;
            }
        }
    }
}
