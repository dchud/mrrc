//! Python wrapper for the Rust `RecordBoundaryScanner`.
//!
//! The scanner cuts a buffer of ISO 2709 records into records as
//! `MARCReader` cuts a file, for `parse_batch_parallel`.

use mrrc::boundary_scanner::RecordBoundaryScanner as RustBoundaryScanner;
use pyo3::prelude::*;

/// Python wrapper for `RecordBoundaryScanner`.
///
/// Cuts a buffer of ISO 2709 records into records as `MARCReader` cuts a
/// file: each record is as long as its leader says, whitespace between
/// records is skipped, a leader whose record length cannot be used runs to
/// the next record terminator (0x1D), and bytes at the end too short for
/// their record still form one. Returns an (offset, length) tuple for each
/// record; `parse_batch_parallel` parses them into the records, and raises
/// the errors, a strict `MARCReader` gives.
///
/// # Example
///
/// ```python
/// from mrrc import RecordBoundaryScanner
///
/// scanner = RecordBoundaryScanner()
/// with open("records.mrc", "rb") as f:
///     data = f.read()
/// boundaries = scanner.scan(data)
///
/// for offset, length in boundaries:
///     record_bytes = data[offset:offset+length]
///     # Process record_bytes...
/// ```
#[pyclass(module = "mrrc._mrrc", name = "RecordBoundaryScanner")]
#[derive(Debug)]
pub struct PyRecordBoundaryScanner {
    inner: RustBoundaryScanner,
}

#[pymethods]
impl PyRecordBoundaryScanner {
    /// Create a new `RecordBoundaryScanner`.
    #[new]
    fn new() -> Self {
        PyRecordBoundaryScanner {
            inner: RustBoundaryScanner::new(),
        }
    }

    /// Cut a buffer into records.
    ///
    /// Returns a list of (offset, length) tuples, one per record in buffer
    /// order: the offset of its first byte and its length, record
    /// terminator included. A tuple can hold a record `MARCReader` would
    /// raise an error for, such as a truncated last record; parsing it
    /// raises that error.
    ///
    /// # Raises
    ///
    /// `ValueError` if the buffer holds no record: it is empty or holds only
    /// the whitespace that may separate records.
    fn scan(&mut self, data: &[u8]) -> PyResult<Vec<(usize, usize)>> {
        self.inner
            .scan(data)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))
    }

    /// Cut a buffer into records, and return the first `limit` of them.
    ///
    /// # Raises
    ///
    /// `ValueError` as `scan` does.
    fn scan_limited(&mut self, data: &[u8], limit: usize) -> PyResult<Vec<(usize, usize)>> {
        self.inner
            .scan_limited(data, limit)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))
    }

    /// Count the records `scan` would return, without parsing them; 0 for a
    /// buffer that holds no record.
    fn count_records(&self, data: &[u8]) -> usize {
        self.inner.count_records(data)
    }

    /// Clear the scanner's internal state.
    ///
    /// This resets any caches, though the scanner is typically reused across
    /// multiple scan operations without explicit clearing.
    fn clear(&mut self) {
        self.inner.clear();
    }

    /// Get the current capacity of the scanner's internal buffer.
    ///
    /// This is useful for capacity planning in high-throughput scenarios.
    ///
    /// # Returns
    ///
    /// The capacity in number of records the internal buffer can hold.
    fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    fn __repr__(&self) -> String {
        format!("RecordBoundaryScanner(capacity={})", self.capacity())
    }
}
