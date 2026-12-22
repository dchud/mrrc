// Python wrapper for AuthorityMarcReader with multi-backend support
//
// Every source is read through the core `AuthorityMarcReader`, so records,
// errors, and stream positions are the same for a path, bytes, or a Python
// file object. Source detection lives in `reader_helpers.rs`.

use crate::reader_helpers::{self, ReadSource};
use crate::wrappers::PyAuthorityRecord;
use mrrc::authority_reader::AuthorityMarcReader;
use pyo3::prelude::*;

/// Python wrapper for `AuthorityMarcReader`
///
/// Reads MARC Authority records (Type Z) from different sources with automatic
/// backend selection:
/// - File paths → `RustFile`
/// - Bytes/bytearray → `CursorBackend`
/// - Python file objects → `PythonFile` (reads through `.read()`, GIL held)
#[pyclass(name = "AuthorityMARCReader")]
// wraps a boxed `Read` source, which does not implement Debug
#[allow(missing_debug_implementations)]
pub struct PyAuthorityMARCReader {
    /// The reader, or `None` once the input is exhausted or the reader is
    /// closed.
    reader: Option<AuthorityMarcReader<ReadSource>>,
    /// Backend name for `__repr__`.
    backend: &'static str,
}

#[pymethods]
impl PyAuthorityMARCReader {
    /// Create a new `AuthorityMARCReader`
    ///
    /// # Arguments
    /// * `source` - File path (str), pathlib.Path, bytes, or file-like object
    /// * `recovery_mode` - Error handling mode: 'permissive' (default),
    ///   'lenient', 'strict'. The Python user surface defaults to
    ///   permissive for pymarc-shape parity; the Rust core defaults
    ///   to strict for explicit-error-handling parity with Rust idiom.
    /// * `validation_level` - What counts as an error during parsing:
    ///   'structural' (default) or '`strict_marc`'.
    /// * `character_coding` - How each record's encoding is chosen:
    ///   'leader' (the default: leader position 09, as pymarc does),
    ///   'utf-8', or 'detect'.
    /// * `force_utf8` - pymarc's spelling of `character_coding='utf-8'`.
    /// * `utf8_handling` - pymarc's option for invalid UTF-8: 'strict'
    ///   (the default: an E301 error, handled by `recovery_mode`),
    ///   'replace' (U+FFFD), or 'ignore' (drop the bytes).
    #[new]
    #[pyo3(signature = (
        source,
        *,
        recovery_mode = "permissive",
        validation_level = "structural",
        character_coding = None,
        force_utf8 = false,
        utf8_handling = "strict",
    ))]
    pub fn new(
        source: &Bound<'_, PyAny>,
        recovery_mode: &str,
        validation_level: &str,
        character_coding: Option<&str>,
        force_utf8: bool,
        utf8_handling: &str,
    ) -> PyResult<Self> {
        let rec_mode = reader_helpers::parse_recovery_mode(recovery_mode)?;
        let val_level = reader_helpers::parse_validation_level(validation_level)?;
        let coding = reader_helpers::parse_character_coding(character_coding, force_utf8)?;
        let utf8 = reader_helpers::parse_utf8_handling(utf8_handling)?;
        let (input, backend) = reader_helpers::open_read_source(source)?;
        let reader = AuthorityMarcReader::new(input)
            .with_recovery_mode(rec_mode)
            .with_validation_level(val_level)
            .with_character_coding(coding)
            .with_utf8_handling(utf8);
        Ok(PyAuthorityMARCReader {
            reader: Some(reader),
            backend,
        })
    }

    /// Read the next Authority record. Returns `None` at the end of the input.
    /// A record that cannot be read raises its error, and the next call
    /// reads the record after it.
    pub fn read_record(&mut self) -> PyResult<Option<PyAuthorityRecord>> {
        let Some(reader) = self.reader.as_mut() else {
            return Err(pyo3::exceptions::PyStopIteration::new_err(
                "Reader is exhausted",
            ));
        };
        match reader.read_record() {
            Ok(Some(record)) => Ok(Some(PyAuthorityRecord::from(record))),
            Ok(None) => {
                self.reader = None;
                Ok(None)
            },
            Err(e) => Err(crate::error::marc_error_to_py_err(e)),
        }
    }

    pub fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    pub fn __next__(mut slf: PyRefMut<'_, Self>) -> PyResult<PyAuthorityRecord> {
        match slf.read_record()? {
            Some(record) => Ok(record),
            None => Err(pyo3::exceptions::PyStopIteration::new_err(())),
        }
    }

    pub fn __enter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    pub fn __exit__(
        mut slf: PyRefMut<'_, Self>,
        _exc_type: &Bound<'_, PyAny>,
        _exc_val: &Bound<'_, PyAny>,
        _exc_tb: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        slf.reader = None;
        Ok(false)
    }

    pub fn __repr__(&self) -> String {
        match &self.reader {
            None => "AuthorityMARCReader(closed)".to_string(),
            Some(_) => format!("AuthorityMARCReader({})", self.backend),
        }
    }
}
