//! `PyO3` bindings for the Producer-Consumer Pipeline
//!
//! Exposes [`ProducerConsumerPipeline`] as a Python class, enabling high-performance
//! batch reading with backpressure management from Python code. The
//! `mrrc.ProducerConsumerPipeline` wrapper in `mrrc/__init__.py` wraps each
//! record this class returns as an `mrrc.Record`.

use crate::wrappers::PyRecord;
use mrrc::producer_consumer_pipeline::{PipelineConfig, ProducerConsumerPipeline};
use pyo3::exceptions::PyStopIteration;
use pyo3::prelude::*;

/// A producer-consumer pipeline for high-performance MARC reading with backpressure.
///
/// Design:
/// - **Producer:** Background thread reading file chunks, cutting them into records, parsing in parallel
/// - **Consumer:** Main thread iterating over parsed records
/// - **Backpressure:** Channel holds a few parsed batches (each batch is one file chunk)
///
/// Records are cut from the file as `MARCReader` cuts them and parsed in
/// strict mode. A record that fails to parse raises the typed exception
/// `MARCReader` raises for it in strict mode, with the same position, when
/// the consumer reaches it, in input order, and the next call continues with
/// the record after it. An error reading the file raises `OSError` and ends
/// the stream.
#[pyclass(module = "mrrc._mrrc", name = "ProducerConsumerPipeline")]
#[derive(Debug)]
pub struct PyProducerConsumerPipeline {
    inner: ProducerConsumerPipeline,
}

#[pymethods]
impl PyProducerConsumerPipeline {
    /// Create a new pipeline from a file path.
    ///
    /// Spawns a background producer thread that reads the file, cuts it
    /// into records, and parses them in parallel. Consumer drains results via `next()`.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to MARC file, a `str` or `os.PathLike`
    /// * `buffer_size` - Optional: bytes read per chunk; the records that
    ///   end in one chunk are parsed together (default: 512 KB)
    /// * `channel_capacity` - Optional: Channel capacity in parsed batches, each
    ///   one file chunk (default: 4)
    /// * `character_coding` - How each record's encoding is chosen, as
    ///   `MARCReader` takes it: 'leader' (default), 'utf-8', or 'detect'
    /// * `utf8_handling` - What to do with invalid UTF-8, as `MARCReader`
    ///   takes it: 'strict' (default), 'replace', or 'ignore'
    ///
    /// # Raises
    ///
    /// `FileNotFoundError` if the file does not exist, `PermissionError` if
    /// it cannot be read, `OSError` if it cannot be opened for another
    /// reason, and `ValueError` if `buffer_size` is 0 or an encoding
    /// setting is not one of its values.
    #[staticmethod]
    #[pyo3(signature = (
        path,
        buffer_size=None,
        channel_capacity=None,
        *,
        character_coding=None,
        utf8_handling="strict",
    ))]
    pub fn from_file(
        path: std::path::PathBuf,
        buffer_size: Option<usize>,
        channel_capacity: Option<usize>,
        character_coding: Option<&str>,
        utf8_handling: &str,
    ) -> PyResult<Self> {
        let defaults = PipelineConfig::default();
        let config = PipelineConfig {
            buffer_size: buffer_size.unwrap_or(defaults.buffer_size),
            channel_capacity: channel_capacity.unwrap_or(defaults.channel_capacity),
            character_coding: crate::reader_helpers::parse_character_coding(
                character_coding,
                false,
            )?,
            utf8_handling: crate::reader_helpers::parse_utf8_handling(utf8_handling)?,
        };
        if config.buffer_size == 0 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "buffer_size must be at least 1",
            ));
        }
        let file = crate::reader_helpers::open_file_path(&path)?;
        Ok(PyProducerConsumerPipeline {
            inner: ProducerConsumerPipeline::from_reader(file, &config),
        })
    }

    /// Get the next record without blocking.
    ///
    /// Returns a record if one is ready, or `None` if none is ready yet or
    /// the file is exhausted. Raises the next record's error if it failed
    /// to parse.
    pub fn try_next(&mut self) -> PyResult<Option<PyRecord>> {
        match self.inner.try_next() {
            Ok(record) => Ok(record.map(PyRecord::from)),
            Err(e) => Err(crate::error::marc_error_to_py_err(e)),
        }
    }

    /// Get the next record, blocking if necessary.
    ///
    /// Blocks until a record is available from the producer, or until the
    /// end of the file, where it returns `None`. Raises the next record's
    /// error if it failed to parse.
    pub fn next(&mut self, py: Python<'_>) -> PyResult<Option<PyRecord>> {
        // Release the GIL while blocked on the channel recv — the producer runs
        // in a background OS thread, so holding the GIL here would starve every
        // other Python thread for the duration of the wait.
        match py.detach(|| self.inner.next().map_err(Box::new)) {
            Ok(record) => Ok(record.map(PyRecord::from)),
            Err(e) => Err(crate::error::marc_error_to_py_err(*e)),
        }
    }

    /// Return the pipeline itself as its iterator.
    pub fn __iter__(slf: PyRefMut<'_, Self>) -> PyRefMut<'_, Self> {
        slf
    }

    /// Get the next record in iteration, blocking if necessary. Raises
    /// `StopIteration` at the end of the file.
    pub fn __next__(&mut self, py: Python<'_>) -> PyResult<PyRecord> {
        match self.next(py)? {
            Some(record) => Ok(record),
            None => Err(PyErr::new::<PyStopIteration, _>(())),
        }
    }
}
