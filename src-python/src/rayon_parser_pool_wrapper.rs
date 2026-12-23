//! `PyO3` bindings for the Rayon parser pool.
//!
//! Exposes [`parse_batch_parallel`] as a Python function, allowing
//! parallel MARC record parsing from Python code.

use crate::wrappers::PyRecord;
use mrrc::ParseOptions;
use mrrc::rayon_parser_pool;
use pyo3::prelude::*;

/// The strict-mode parse settings for the given encoding arguments, which
/// take the values `MARCReader` takes.
fn parse_options(character_coding: Option<&str>, utf8_handling: &str) -> PyResult<ParseOptions> {
    Ok(ParseOptions::default()
        .with_character_coding(crate::reader_helpers::parse_character_coding(
            character_coding,
            false,
        )?)
        .with_utf8_handling(crate::reader_helpers::parse_utf8_handling(utf8_handling)?))
}

/// Raise `ValueError` for a boundary that does not lie within `buffer`.
fn check_boundaries(boundaries: &[(usize, usize)], buffer: &[u8]) -> PyResult<()> {
    for (offset, length) in boundaries {
        if offset
            .checked_add(*length)
            .is_none_or(|end| end > buffer.len())
        {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "Record boundary ({offset}, {length}) exceeds buffer size {}",
                buffer.len()
            )));
        }
    }
    Ok(())
}

/// Parse the given boundaries with the GIL released, and raise the first
/// record's error as `MARCReader` raises it.
fn parse(
    py: Python<'_>,
    boundaries: &[(usize, usize)],
    buffer: &[u8],
    options: ParseOptions,
) -> PyResult<Vec<PyRecord>> {
    check_boundaries(boundaries, buffer)?;
    // Release the GIL for the Rayon parallel parse so other Python threads can
    // run — otherwise the whole point (parallelism) is defeated. `buffer` is an
    // owned `Vec<u8>` (copied at extraction), not a borrow into Python memory:
    // a borrowed `&[u8]` into a `bytearray` could be mutated or freed by another
    // thread while the GIL is released, which would be unsound here.
    let records = py
        .detach(|| {
            rayon_parser_pool::parse_batch_parallel_with_options(boundaries, buffer, options)
                .map_err(Box::new)
        })
        .map_err(|e| crate::error::marc_error_to_py_err(*e))?;
    // Convert Rust records to PyRecord wrappers (GIL re-acquired after detach)
    Ok(records.into_iter().map(PyRecord::from).collect())
}

/// Parse a batch of MARC record boundaries in parallel using Rayon.
///
/// # Arguments
///
/// * `boundaries` - List of (offset, length) tuples identifying record boundaries
/// * `buffer` - The complete binary buffer containing all records (bytes or bytearray)
/// * `character_coding` - How each record's encoding is chosen, as
///   `MARCReader` takes it: 'leader' (default), 'utf-8', or 'detect'
/// * `utf8_handling` - What to do with invalid UTF-8, as `MARCReader` takes
///   it: 'strict' (default), 'replace', or 'ignore'
///
/// # Returns
///
/// A list of `PyRecord` instances, one for each boundary.
///
/// # Raises
///
/// `ValueError` if a boundary exceeds the buffer size or an encoding
/// setting is not one of its values. A record that fails to parse raises
/// the exception a strict `MARCReader` raises for it, with the same
/// position: the first such record in boundary order.
///
/// # Examples
///
/// ```python
/// from mrrc import RecordBoundaryScanner
/// from mrrc.rayon_parser_pool import parse_batch_parallel
///
/// # Read a MARC file
/// with open('records.mrc', 'rb') as f:
///     buffer = f.read()
///
/// # Scan for record boundaries
/// scanner = RecordBoundaryScanner()
/// boundaries = scanner.scan(buffer)
///
/// # Parse records in parallel
/// records = parse_batch_parallel(boundaries, buffer)
/// print(f"Parsed {len(records)} records in parallel")
/// ```
#[pyfunction]
#[pyo3(signature = (boundaries, buffer, *, character_coding=None, utf8_handling="strict"))]
pub fn parse_batch_parallel(
    py: Python<'_>,
    boundaries: Vec<(usize, usize)>,
    buffer: Vec<u8>,
    character_coding: Option<&str>,
    utf8_handling: &str,
) -> PyResult<Vec<PyRecord>> {
    let options = parse_options(character_coding, utf8_handling)?;
    parse(py, &boundaries, &buffer, options)
}

/// Parse a limited batch of MARC records in parallel.
///
/// Like [`parse_batch_parallel`], but parses only the first `limit`
/// boundaries.
///
/// # Arguments
///
/// * `boundaries` - List of (offset, length) tuples
/// * `buffer` - The complete binary buffer
/// * `limit` - Maximum number of records to parse
/// * `character_coding`, `utf8_handling` - As for [`parse_batch_parallel`]
///
/// # Returns
///
/// A list of up to `limit` `PyRecord` instances.
///
/// # Example
///
/// ```python
/// from mrrc import RecordBoundaryScanner
/// from mrrc.rayon_parser_pool import parse_batch_parallel_limited
///
/// with open('records.mrc', 'rb') as f:
///     buffer = f.read()
///
/// scanner = RecordBoundaryScanner()
/// boundaries = scanner.scan(buffer)
///
/// # Parse only first 10 records in parallel
/// records = parse_batch_parallel_limited(boundaries, buffer, 10)
/// ```
#[pyfunction]
#[pyo3(signature = (
    boundaries,
    buffer,
    limit,
    *,
    character_coding=None,
    utf8_handling="strict",
))]
pub fn parse_batch_parallel_limited(
    py: Python<'_>,
    boundaries: Vec<(usize, usize)>,
    buffer: Vec<u8>,
    limit: usize,
    character_coding: Option<&str>,
    utf8_handling: &str,
) -> PyResult<Vec<PyRecord>> {
    let options = parse_options(character_coding, utf8_handling)?;
    let limited = &boundaries[..limit.min(boundaries.len())];
    parse(py, limited, &buffer, options)
}
