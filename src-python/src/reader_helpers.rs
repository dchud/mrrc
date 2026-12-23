//! Shared helpers for the MARC reader classes: option parsing, source file
//! opening, and the byte source the authority and holdings readers read
//! through.

use mrrc::recovery::{RecoveryMode, ValidationLevel};
use mrrc::{CharacterCoding, Utf8Handling};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBytes, PyString, PyType};
use std::fs::File;
use std::io::{BufReader, Cursor, Read};

/// Parse a `recovery_mode` string into a `RecoveryMode` enum.
///
/// Returns `PyValueError` for invalid values.
pub fn parse_recovery_mode(mode: &str) -> PyResult<RecoveryMode> {
    match mode {
        "lenient" => Ok(RecoveryMode::Lenient),
        "permissive" => Ok(RecoveryMode::Permissive),
        "strict" => Ok(RecoveryMode::Strict),
        _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "Invalid recovery_mode '{mode}': must be 'strict', 'lenient', or 'permissive'"
        ))),
    }
}

/// Parse a `validation_level` string into a `ValidationLevel` enum.
///
/// Returns `PyValueError` for invalid values.
pub fn parse_validation_level(level: &str) -> PyResult<ValidationLevel> {
    match level {
        "structural" => Ok(ValidationLevel::Structural),
        "strict_marc" => Ok(ValidationLevel::StrictMarc),
        _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "Invalid validation_level '{level}': must be 'structural' or 'strict_marc'"
        ))),
    }
}

/// Parse a `utf8_handling` string (pymarc's option) into a `Utf8Handling`.
///
/// Returns `PyValueError` for invalid values.
pub fn parse_utf8_handling(handling: &str) -> PyResult<Utf8Handling> {
    match handling {
        "strict" => Ok(Utf8Handling::Strict),
        "replace" => Ok(Utf8Handling::Replace),
        "ignore" => Ok(Utf8Handling::Ignore),
        _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "Invalid utf8_handling '{handling}': must be 'strict', 'replace', or 'ignore'"
        ))),
    }
}

/// Resolve the `character_coding` and `force_utf8` reader options into a
/// `CharacterCoding`. `force_utf8=True` is pymarc's spelling of
/// `character_coding="utf-8"`; combining it with another coding is an error.
///
/// Returns `PyValueError` for an unknown coding or a conflicting pair.
pub fn parse_character_coding(
    character_coding: Option<&str>,
    force_utf8: bool,
) -> PyResult<CharacterCoding> {
    let coding = match character_coding {
        None => None,
        Some("leader") => Some(CharacterCoding::Leader),
        Some("utf-8") => Some(CharacterCoding::Utf8),
        Some("detect") => Some(CharacterCoding::Detect),
        Some(other) => {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid character_coding '{other}': must be 'leader', 'utf-8', or 'detect'"
            )));
        },
    };
    match (coding, force_utf8) {
        (None, false) => Ok(CharacterCoding::Leader),
        (None | Some(CharacterCoding::Utf8), true) => Ok(CharacterCoding::Utf8),
        (Some(coding), false) => Ok(coding),
        (Some(_), true) => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "force_utf8=True conflicts with character_coding='{}'; \
             force_utf8=True means character_coding='utf-8'",
            character_coding.unwrap_or_default()
        ))),
    }
}

/// Try to open a source as a file path (str or pathlib.Path).
///
/// Returns `Ok(Some(file))` if the source is a path, `Ok(None)` if it's not
/// a path type, or `Err` for file I/O errors.
pub fn try_open_as_path(source: &Bound<'_, PyAny>) -> PyResult<Option<File>> {
    // Try str path first
    if let Ok(path_str) = source.extract::<String>() {
        return open_file_path(&path_str).map(Some);
    }

    // Try pathlib.Path via __fspath__
    if let Ok(method) = source.getattr("__fspath__")
        && method.is_callable()
        && let Ok(path_obj) = method.call0()
        && let Ok(path_str) = path_obj.extract::<String>()
    {
        return open_file_path(&path_str).map(Some);
    }

    Ok(None)
}

/// Open a file path with proper Python error mapping.
pub fn open_file_path(path: impl AsRef<std::path::Path>) -> PyResult<File> {
    let path = path.as_ref();
    let shown = path.display();
    match File::open(path) {
        Ok(file) => Ok(file),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(pyo3::exceptions::PyFileNotFoundError::new_err(format!(
                "No such file or directory: '{shown}'"
            )))
        },
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(
            pyo3::exceptions::PyPermissionError::new_err(format!("Permission denied: '{shown}'")),
        ),
        Err(e) => Err(pyo3::exceptions::PyIOError::new_err(format!(
            "Failed to open file '{shown}': {e}"
        ))),
    }
}

/// Buffer capacity for the authority and holdings readers' sources. The core
/// streaming reader issues at least two small reads per record (leader, then
/// body); 64 KiB amortizes them to roughly one file read or Python `read()`
/// call per buffer fill.
const READ_BUF_CAPACITY: usize = 64 * 1024;

/// A byte source for the authority and holdings readers, which read through
/// the core streaming readers.
pub type ReadSource = Box<dyn Read + Send + Sync>;

/// Open `source` as a [`ReadSource`], and name its backend for `__repr__`:
/// a str or pathlib.Path opens the file (`"RustFile"`), bytes or bytearray
/// is copied into memory (`"CursorBackend"`), and an object with a callable
/// `read()` is read through it (`"PythonFile"`).
///
/// # Errors
///
/// `FileNotFoundError`, `PermissionError`, or `OSError` when a path cannot
/// be opened; `TypeError` for any other kind of source.
pub fn open_read_source(source: &Bound<'_, PyAny>) -> PyResult<(ReadSource, &'static str)> {
    if let Some(file) = try_open_as_path(source)? {
        let reader = BufReader::with_capacity(READ_BUF_CAPACITY, file);
        return Ok((Box::new(reader), "RustFile"));
    }
    if let Ok(bytes) = source.extract::<Vec<u8>>() {
        return Ok((Box::new(Cursor::new(bytes)), "CursorBackend"));
    }
    if let Ok(method) = source.getattr("read")
        && method.is_callable()
    {
        reject_text_stream(source)?;
        let reader = BufReader::with_capacity(READ_BUF_CAPACITY, PyFileRead(method.unbind()));
        return Ok((Box::new(reader), "PythonFile"));
    }
    let type_name = source.get_type().name()?;
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "Unsupported input type: {type_name}. Supported types: str (file path), pathlib.Path, \
         bytes, bytearray, or file-like object (with .read() method)"
    )))
}

/// The message of the `TypeError` raised for a file object that reads text;
/// `detail` says how that was found.
pub fn text_mode_message(detail: &str) -> String {
    format!("MARC data must be read from a file opened in binary mode ('rb'): {detail}")
}

/// The message of the `TypeError` raised when a file object's `read()`
/// returns `result`, which is neither bytes nor str.
pub fn non_bytes_read_message(result: &Bound<'_, PyAny>) -> String {
    let type_name = result
        .get_type()
        .name()
        .map_or_else(|_| "unknown".to_string(), |name| name.to_string());
    format!("read() must return bytes, not {type_name}")
}

/// Raise `TypeError` for a text-mode file object (an `io.TextIOBase`), whose
/// `read()` returns str: MARC records are bytes.
///
/// # Errors
///
/// `TypeError` when `source` is an `io.TextIOBase`.
pub fn reject_text_stream(source: &Bound<'_, PyAny>) -> PyResult<()> {
    // Looked up once: a reader is created per source, and importing `io` on
    // each creation showed up in per-record reader benchmarks.
    static TEXT_IO_BASE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
    let text_io = TEXT_IO_BASE.import(source.py(), "io", "TextIOBase")?;
    if source.is_instance(text_io)? {
        return Err(pyo3::exceptions::PyTypeError::new_err(text_mode_message(
            "the file object reads text",
        )));
    }
    Ok(())
}

/// [`std::io::Read`] over a Python file-like object's `read` method. Each
/// read calls `read(n)` with the GIL held. When `read()` raises, the
/// `io::Error` wraps that exception, and the error conversion
/// (`From<io::Error> for PyErr`) unwraps it, so the caller gets it
/// unchanged; a `read()` that returns something other than bytes fails the
/// same way with the `TypeError` to raise.
struct PyFileRead(Py<PyAny>);

impl Read for PyFileRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        Python::attach(|py| {
            // `ErrorKind::Other`, never `Interrupted`: the readers retry an
            // `Interrupted` read, which would call `read()` again.
            let result = self
                .0
                .bind(py)
                .call1((buf.len(),))
                .map_err(std::io::Error::other)?;
            let type_error = |message: String| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    pyo3::exceptions::PyTypeError::new_err(message),
                )
            };
            let owned;
            let bytes: &[u8] = if let Ok(py_bytes) = result.cast::<PyBytes>() {
                py_bytes.as_bytes()
            } else if result.is_instance_of::<PyString>() {
                return Err(type_error(text_mode_message("read() returned str")));
            } else {
                owned = result
                    .extract::<Vec<u8>>()
                    .map_err(|_| type_error(non_bytes_read_message(&result)))?;
                &owned
            };
            if bytes.len() > buf.len() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("read({}) returned {} bytes", buf.len(), bytes.len()),
                ));
            }
            buf[..bytes.len()].copy_from_slice(bytes);
            Ok(bytes.len())
        })
    }
}
