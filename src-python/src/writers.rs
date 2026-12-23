// Python wrapper for MARCWriter with efficient GIL release support
//
// This module implements efficient GIL management for concurrent file I/O:
// 1. Extract record data from Python PyRecord object (GIL held)
// 2. Serialize record to MARC bytes (GIL released, CPU-intensive)
// 3. Write serialized bytes to appropriate backend (GIL re-acquired if needed)

use crate::wrappers::{PyAuthorityRecord, PyHoldingsRecord, PyRecord};
use mrrc::{
    AuthorityMarcWriter, AuthorityRecord, HoldingsMarcWriter, HoldingsRecord, MarcWriter, Record,
};
use pyo3::prelude::*;
use std::fs::File;
use std::io::BufWriter;

/// A copy of a record to serialize with the GIL released: a bibliographic,
/// authority, or holdings record.
enum OwnedRecord {
    Bibliographic(Record),
    Authority(AuthorityRecord),
    Holdings(HoldingsRecord),
}

impl OwnedRecord {
    /// Copy the record held by a Python `Record`, `AuthorityRecord`, or
    /// `HoldingsRecord`. Raises `TypeError` for any other object.
    fn copy_from(record: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = record.py();
        if let Ok(record) = record.cast::<PyRecord>() {
            return Ok(Self::Bibliographic(record.borrow().inner.clone()));
        }
        if let Ok(record) = record.cast::<PyAuthorityRecord>() {
            return Ok(Self::Authority(record.borrow().current(py).into_owned()));
        }
        if let Ok(record) = record.cast::<PyHoldingsRecord>() {
            return Ok(Self::Holdings(record.borrow().current(py).into_owned()));
        }
        Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "MARCWriter writes a Record, AuthorityRecord, or HoldingsRecord, got {}",
            record.get_type().name()?
        )))
    }

    /// Serialize the record as ISO 2709.
    fn to_iso2709(&self) -> Result<Vec<u8>, Box<mrrc::MarcError>> {
        let mut buffer = Vec::new();
        match self {
            Self::Bibliographic(record) => MarcWriter::new(&mut buffer).write_record(record),
            Self::Authority(record) => AuthorityMarcWriter::new(&mut buffer).write_record(record),
            Self::Holdings(record) => HoldingsMarcWriter::new(&mut buffer).write_record(record),
        }
        .map_err(Box::new)?;
        Ok(buffer)
    }
}

/// Internal enum for different writer backends
#[allow(clippy::large_enum_variant)]
enum WriterBackend {
    /// Python file-like object (e.g., `BytesIO`, open file in 'wb' mode)
    /// Requires GIL for I/O operations
    PythonFile { file_obj: Py<PyAny> },
    /// Pure Rust file I/O via `std::fs::File`: no Python calls, though the
    /// GIL is held while writing
    /// Used when writer initialized with file path string
    RustFile { writer: BufWriter<File> },
}

/// Python wrapper for `MarcWriter` with efficient GIL release pattern
///
/// Enables GIL release during CPU-intensive serialization:
/// - Extract record data from Python `PyRecord` (GIL held)
/// - Serialize record to bytes (GIL released)
/// - Write bytes to backend (GIL management varies by backend)
///
/// ## Backends
///
/// **`PythonFile`:** File-like Python objects (`BytesIO`, file handles from `open()`)
/// - Phase 3 uses GIL (calls Python .`write()` method)
/// - Allows concurrent writes to different file objects
/// - Limited concurrency due to GIL contention
///
/// **`RustFile`:** Rust file paths (str, pathlib.Path)
/// - Phase 3 writes with Rust I/O and calls no Python method (the GIL is
///   still held)
///
/// This allows multiple threads to write different files concurrently.
#[pyclass(module = "mrrc._mrrc", name = "MARCWriter")]
// wraps WriterBackend which does not implement Debug
#[allow(missing_debug_implementations)]
pub struct PyMARCWriter {
    backend: Option<WriterBackend>,
    closed: bool,
}

#[pymethods]
impl PyMARCWriter {
    /// Create a new `MARCWriter` from any supported source
    ///
    /// Accepts:
    /// - str path (e.g., 'output.mrc') → `RustFile` backend (Rust I/O)
    /// - pathlib.Path → `RustFile` backend (Rust I/O)
    /// - Python file object → `PythonFile` backend (its `write()` method)
    ///
    /// # Arguments
    /// * `source` - File path (str), pathlib.Path, or file-like object
    #[new]
    pub fn new(source: &Bound<'_, PyAny>) -> PyResult<Self> {
        // Try to detect if it's a string path first (fast path for RustFile)
        if let Ok(path_str) = source.extract::<String>() {
            // String path → open with Rust for zero-GIL I/O
            let file = File::create(&path_str).map_err(|e| {
                pyo3::exceptions::PyIOError::new_err(format!(
                    "Failed to open file '{path_str}' for writing: {e}"
                ))
            })?;

            let writer = BufWriter::new(file);
            return Ok(PyMARCWriter {
                backend: Some(WriterBackend::RustFile { writer }),
                closed: false,
            });
        }

        // Check for pathlib.Path objects by looking for __fspath__ or __str__ methods
        // and trying to create a file with the path
        if let Ok(path_method) = source.getattr("__fspath__")
            && path_method.is_callable()
            && let Ok(path_obj) = path_method.call0()
            && let Ok(path_str) = path_obj.extract::<String>()
        {
            let file = File::create(&path_str).map_err(|e| {
                pyo3::exceptions::PyIOError::new_err(format!(
                    "Failed to open file '{path_str}' for writing: {e}"
                ))
            })?;

            let writer = BufWriter::new(file);
            return Ok(PyMARCWriter {
                backend: Some(WriterBackend::RustFile { writer }),
                closed: false,
            });
        }

        // Fallback: treat as Python file-like object
        // Check if it has .write() method
        if let Ok(write_method) = source.getattr("write")
            && write_method.is_callable()
        {
            let file_obj = source.clone().unbind();
            return Ok(PyMARCWriter {
                backend: Some(WriterBackend::PythonFile { file_obj }),
                closed: false,
            });
        }

        // Not a supported type
        Err(pyo3::exceptions::PyTypeError::new_err(
            "MARCWriter() argument must be a file path (str/Path) or file-like object with .write() method",
        ))
    }

    /// Write a record to the file with efficient GIL management
    ///
    /// `record` is a `Record`, `AuthorityRecord`, or `HoldingsRecord`, each
    /// written as ISO 2709; any other object raises `TypeError`.
    ///
    /// Implements efficient GIL release for concurrent performance:
    /// - **Phase 1 (GIL held):** Copy the record out of the Python object
    /// - **Phase 2 (GIL released):** Serialize record to MARC bytes (CPU-intensive)
    /// - **Phase 3 (GIL held):** Write serialized bytes to backend
    ///
    /// This pattern allows multiple threads to write different files concurrently:
    /// - Each thread releases the GIL during Phase 2 (serialization)
    /// - Only acquires GIL for Phase 1 (data extraction) and Phase 3 (I/O)
    /// - `RustFile` backend (Phase 3) writes with Rust I/O, calling no Python method
    /// - `PythonFile` backend (Phase 3) requires GIL for calling Python .`write()` method
    ///
    /// # Errors
    /// - Returns error if writer has been closed
    /// - Returns error if backend initialization failed
    /// - Returns error if serialization fails (corrupted record data)
    /// - Returns error if file I/O fails (disk full, permissions, etc.)
    pub fn write_record(&mut self, record: &Bound<'_, PyAny>) -> PyResult<()> {
        if self.closed {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "Writer has been closed",
            ));
        }

        // ✅ CORRECT: Get Python handle assuming GIL is already held
        // PyO3 0.27: use assume_attached() which assumes GIL is attached to current thread
        // Methods in #[pymethods] always have GIL held by the Python interpreter
        let py = unsafe { Python::assume_attached() };

        // ===== PHASE 1: Extract record data (GIL held) =====
        // We receive a PyRecord, PyAuthorityRecord, or PyHoldingsRecord.
        // Clone the inner Rust record for Phase 2
        // This must happen with GIL held to safely extract Python object references
        let record_copy = OwnedRecord::copy_from(record)?;

        // ===== PHASE 2: Serialize to bytes (GIL released) =====
        // Serialize the record to MARC bytes without holding the GIL
        // This is CPU-intensive and benefits from parallel execution
        // CRITICAL: Use Python::detach() which properly releases the GIL.
        // Python::detach() takes a closure and runs it without the GIL.
        //
        // Carry the typed MarcError back across the detach boundary as
        // Box<MarcError> so the GIL-reacquired conversion to PyErr
        // (via marc_error_to_py_err) preserves the variant — same pattern
        // the readers use. Wrapping in std::io::Error here would collapse
        // E404 WriterError to OSError.
        let serialize_result: Result<Vec<u8>, Box<mrrc::MarcError>> = py.detach(|| {
            // This closure runs WITHOUT the GIL held
            // Safe: record_copy is pure Rust, doesn't reference Python objects
            record_copy.to_iso2709()
        });
        let record_bytes: Vec<u8> =
            serialize_result.map_err(|e| crate::error::marc_error_to_py_err(*e))?;

        // ===== PHASE 3: Write bytes to backend (GIL re-acquired) =====
        // GIL is automatically re-acquired when exiting detach() block
        // Dispatch to the appropriate backend for I/O
        match &mut self.backend {
            Some(WriterBackend::PythonFile { file_obj }) => {
                // PythonFile backend: requires GIL (calls Python .write() method)
                // GIL is held here, safe to call Python methods
                let file_ref = file_obj.bind(py);
                let write_method = file_ref.getattr("write").map_err(|e| {
                    pyo3::exceptions::PyRuntimeError::new_err(format!(
                        "File object has no write method: {e}"
                    ))
                })?;

                write_method.call1((record_bytes,)).map_err(|e| {
                    pyo3::exceptions::PyRuntimeError::new_err(format!(
                        "Failed to write record bytes: {e}"
                    ))
                })?;
            },
            Some(WriterBackend::RustFile { writer }) => {
                // RustFile backend: no GIL needed (pure Rust I/O)
                // GIL is held but not used - could be released further if needed
                use std::io::Write;
                writer.write_all(&record_bytes).map_err(|e| {
                    pyo3::exceptions::PyIOError::new_err(format!(
                        "Failed to write record bytes: {e}"
                    ))
                })?;
            },
            None => {
                return Err(pyo3::exceptions::PyRuntimeError::new_err(
                    "Writer backend not initialized",
                ));
            },
        }

        Ok(())
    }

    /// Alias for `write_record` (for pymarc compatibility)
    pub fn write(&mut self, record: &Bound<'_, PyAny>) -> PyResult<()> {
        self.write_record(record)
    }

    /// Close the writer and flush the buffer
    ///
    /// Flushes any buffered data to disk and closes the writer.
    /// Safe to call multiple times (idempotent).
    ///
    /// ## GIL Management
    /// - **`PythonFile`:** GIL is held while calling Python `flush()` method
    /// - **`RustFile`:** Rust I/O, calling no Python method
    pub fn close(&mut self) -> PyResult<()> {
        if !self.closed {
            match &mut self.backend {
                Some(WriterBackend::PythonFile { file_obj }) => {
                    // PythonFile backend: flush via Python method (GIL required)
                    let py = unsafe { Python::assume_attached() };
                    let file_ref = file_obj.bind(py);
                    if let Ok(flush_method) = file_ref.getattr("flush") {
                        let _ = flush_method.call0();
                    }
                },
                Some(WriterBackend::RustFile { writer }) => {
                    // RustFile backend: flush via Rust I/O
                    use std::io::Write;
                    let _ = writer.flush();
                },
                None => {
                    // Already closed, nothing to do
                },
            }
            // Dropping the backend closes a file opened from a path and
            // releases a file object passed in.
            self.backend = None;
            self.closed = true;
        }
        Ok(())
    }

    /// Context manager support: enter
    fn __enter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    /// Context manager support: exit
    #[pyo3(signature = (_exc_type=None, _exc_val=None, _exc_tb=None))]
    fn __exit__(
        &mut self,
        _exc_type: Option<Py<PyAny>>,
        _exc_val: Option<Py<PyAny>>,
        _exc_tb: Option<Py<PyAny>>,
    ) -> PyResult<bool> {
        self.close()?;
        Ok(false)
    }

    fn __repr__(&self) -> String {
        if self.closed {
            "<MARCWriter closed>".to_string()
        } else {
            "<MARCWriter active>".to_string()
        }
    }
}
