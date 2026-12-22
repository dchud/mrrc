// Python bindings for MARC format conversion functions
//
// This module exposes the format conversion capabilities of mrrc to Python:
// - MARC-in-JSON deserialization (serialization is `as_json` / `as_dict` on
//   the record classes)
// - XML serialization/deserialization
// - Dublin Core conversion
// - MODS XML conversion

use crate::error::marc_error_to_py_err;
use crate::wrappers::{PyAuthorityRecord, PyHoldingsRecord, PyRecord};
use mrrc::{Leader, Record, VariableField, dublin_core, json, marcxml, mods};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

/// Extract a Rust `Record` from either a raw `PyRecord` or a wrapped Python `Record`
/// (which stores the inner `PyRecord` as `self._inner`).
fn extract_record(record: &pyo3::Bound<'_, pyo3::PyAny>) -> PyResult<Record> {
    // Try to extract as PyRecord directly
    if let Ok(py_record) = record.extract::<pyo3::PyRef<'_, PyRecord>>() {
        return Ok(py_record.inner.clone());
    }

    // Otherwise, try to get the _inner attribute (wrapped Record)
    if let Ok(inner) = record.getattr("_inner")
        && let Ok(py_record) = inner.extract::<pyo3::PyRef<'_, PyRecord>>()
    {
        return Ok(py_record.inner.clone());
    }

    Err(PyTypeError::new_err(
        "argument 'record': expected a Record instance",
    ))
}

/// Read one MARC-in-JSON record object.
///
/// # Arguments
/// * `json_str` - A MARC-in-JSON record object, such as `Record.as_json()`
///   returns
///
/// # Returns
/// A `PyRecord` instance
///
/// # Example
/// ```python
/// import mrrc
/// record = mrrc.json_to_record(other_record.as_json())
/// ```
#[pyfunction]
pub fn json_to_record(py: Python<'_>, json_str: &str) -> PyResult<PyRecord> {
    py.detach(|| json::json_to_record(json_str).map_err(Box::new))
        .map(PyRecord::from)
        .map_err(|e| marc_error_to_py_err(*e))
}

/// Read a JSON array of MARC-in-JSON records, or one record object, as a
/// list of records.
///
/// # Arguments
/// * `json_str` - A JSON array of record objects, such as pymarc's
///   `JSONWriter` writes, or one record object
///
/// # Returns
/// A list of `PyRecord` instances
#[pyfunction]
pub fn json_to_records(py: Python<'_>, json_str: &str) -> PyResult<Vec<PyRecord>> {
    py.detach(|| json::json_to_records(json_str).map_err(Box::new))
        .map(|records| records.into_iter().map(PyRecord::from).collect())
        .map_err(|e| marc_error_to_py_err(*e))
}

/// A record as MARCXML bytes, as pymarc's `record_to_xml(record, quiet,
/// namespace)` returns them: a `<record>` element with no XML declaration,
/// carrying the MARCXML namespace and schema location only when
/// `namespace` is true; the leader, then the fields in record order;
/// characters outside ASCII written as `&#NNN;` references.
///
/// `quiet` has no effect: pymarc uses it when it converts MARC-8 bytes,
/// and a record's values are text.
#[pyfunction]
#[pyo3(signature = (record, quiet = false, namespace = false))]
pub fn record_to_xml<'py>(
    record: &Bound<'py, PyAny>,
    quiet: bool,
    namespace: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let _ = quiet;
    let xml = with_record_parts(record, |leader, fields| {
        pymarc_record_xml(leader, fields, namespace)
    })?;
    Ok(PyBytes::new(record.py(), xml.as_bytes()))
}

/// Call `f` with the leader and fields of a `Record` (raw or wrapped),
/// `AuthorityRecord`, or `HoldingsRecord`, without copying the record.
fn with_record_parts<T>(
    record: &Bound<'_, PyAny>,
    f: impl FnOnce(&Leader, &[VariableField]) -> T,
) -> PyResult<T> {
    let py = record.py();
    if let Ok(bib) = record.extract::<PyRef<'_, PyRecord>>() {
        return Ok(f(&bib.inner.leader, bib.inner.fields()));
    }
    if let Ok(authority) = record.extract::<PyRef<'_, PyAuthorityRecord>>() {
        return Ok(authority.with_leader(py, |leader| f(leader, authority.inner.fields())));
    }
    if let Ok(holdings) = record.extract::<PyRef<'_, PyHoldingsRecord>>() {
        return Ok(holdings.with_leader(py, |leader| f(leader, holdings.inner.fields())));
    }
    if let Ok(inner) = record.getattr("_inner")
        && let Ok(bib) = inner.extract::<PyRef<'_, PyRecord>>()
    {
        return Ok(f(&bib.inner.leader, bib.inner.fields()));
    }
    Err(PyTypeError::new_err(
        "argument 'record': expected a Record, AuthorityRecord, or HoldingsRecord",
    ))
}

/// The MARCXML namespace, schema-instance namespace, and schema location
/// attributes pymarc's `record_to_xml_node(record, namespace=True)` sets
/// on the `<record>` element, in its order.
const PYMARC_NAMESPACE_ATTRIBUTES: &str = concat!(
    r#" xmlns="http://www.loc.gov/MARC21/slim""#,
    r#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
    r#" xsi:schemaLocation="http://www.loc.gov/MARC21/slim"#,
    r#" http://www.loc.gov/standards/marcxml/schema/MARC21slim.xsd""#,
);

/// A record as `xml.etree.ElementTree.tostring` writes the element
/// pymarc's `record_to_xml_node` builds: attributes in the order pymarc
/// sets them, an element with no text and no children written as
/// `<name attributes />`, and the escaping of `tostring`'s default ASCII
/// output.
fn pymarc_record_xml(leader: &Leader, fields: &[VariableField], namespace: bool) -> String {
    let mut xml = String::with_capacity(128 + 96 * fields.len());
    xml.push_str("<record");
    if namespace {
        xml.push_str(PYMARC_NAMESPACE_ATTRIBUTES);
    }
    xml.push('>');
    push_xml_element(&mut xml, "leader", &[], &leader.to_string());
    let mut code = [0u8; 4];
    let mut indicators = [[0u8; 4]; 2];
    for field in fields {
        match field {
            VariableField::Control(control) => {
                push_xml_element(
                    &mut xml,
                    "controlfield",
                    &[("tag", &control.tag)],
                    &control.value,
                );
            },
            VariableField::Data(data) => {
                let [ind1, ind2] = &mut indicators;
                let attributes = [
                    ("ind1", &*data.indicator1.encode_utf8(ind1)),
                    ("ind2", &*data.indicator2.encode_utf8(ind2)),
                    ("tag", data.tag.as_str()),
                ];
                push_xml_start(&mut xml, "datafield", &attributes);
                if data.subfields.is_empty() {
                    xml.push_str(" />");
                    continue;
                }
                xml.push('>');
                for subfield in &data.subfields {
                    let code = &*subfield.code.encode_utf8(&mut code);
                    push_xml_element(&mut xml, "subfield", &[("code", code)], &subfield.value);
                }
                xml.push_str("</datafield>");
            },
        }
    }
    xml.push_str("</record>");
    xml
}

/// `<name` and the attributes, as `ElementTree` writes them.
fn push_xml_start(xml: &mut String, name: &str, attributes: &[(&str, &str)]) {
    xml.push('<');
    xml.push_str(name);
    for (key, value) in attributes {
        xml.push(' ');
        xml.push_str(key);
        xml.push_str("=\"");
        push_xml_escaped(xml, value, true);
        xml.push('"');
    }
}

/// An element holding only `text`, as `ElementTree` writes it: with an
/// end tag, or as `<name attributes />` when `text` is empty.
fn push_xml_element(xml: &mut String, name: &str, attributes: &[(&str, &str)], text: &str) {
    push_xml_start(xml, name, attributes);
    if text.is_empty() {
        xml.push_str(" />");
        return;
    }
    xml.push('>');
    push_xml_escaped(xml, text, false);
    xml.push_str("</");
    xml.push_str(name);
    xml.push('>');
}

/// `text` escaped as `ElementTree` escapes character data (`&`, `<`, `>`)
/// or, when `attribute` is true, an attribute value (also `"`, carriage
/// return, newline, and tab), with each character outside ASCII written
/// as a decimal character reference, as `tostring`'s ASCII encoding does.
fn push_xml_escaped(xml: &mut String, text: &str, attribute: bool) {
    let needs_escape = |c: char| match c {
        '&' | '<' | '>' => true,
        '"' | '\r' | '\n' | '\t' => attribute,
        _ => !c.is_ascii(),
    };
    let mut start = 0;
    for (index, c) in text.char_indices() {
        if !needs_escape(c) {
            continue;
        }
        xml.push_str(&text[start..index]);
        start = index + c.len_utf8();
        match c {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\r' => xml.push_str("&#13;"),
            '\n' => xml.push_str("&#10;"),
            '\t' => xml.push_str("&#09;"),
            _ => {
                use std::fmt::Write;
                let _ = write!(xml, "&#{};", u32::from(c));
            },
        }
    }
    xml.push_str(&text[start..]);
}

/// Convert MARCXML back to a MARC record.
///
/// # Arguments
/// * `xml_str` - A MARCXML string representing a MARC record
///
/// # Returns
/// A `PyRecord` instance
///
/// # Example
/// ```python
/// import mrrc
/// xml_str = '...'  # MARCXML representation of a record
/// record = mrrc.xml_to_record(xml_str)
/// ```
#[pyfunction]
pub fn xml_to_record(xml_str: &str) -> PyResult<PyRecord> {
    marcxml::marcxml_to_record(xml_str)
        .map(PyRecord::from)
        .map_err(marc_error_to_py_err)
}

/// Convert a MARCXML collection to multiple MARC records.
///
/// # Arguments
/// * `xml_str` - A MARCXML string containing a `<collection>` element
/// * `strict` - Read only elements in the MARCXML namespace, as pymarc's
///   `parse_xml_to_array(strict=True)` does
///
/// # Returns
/// A list of `PyRecord` instances
///
/// # Example
/// ```python
/// import mrrc
/// records = mrrc.xml_to_records(xml_collection_str)
/// ```
#[pyfunction]
#[pyo3(signature = (xml_str, strict = false))]
pub fn xml_to_records(xml_str: &str, strict: bool) -> PyResult<Vec<PyRecord>> {
    let records = if strict {
        marcxml::marcxml_to_records_strict(xml_str)
    } else {
        marcxml::marcxml_to_records(xml_str)
    };
    records
        .map(|records| records.into_iter().map(PyRecord::from).collect())
        .map_err(marc_error_to_py_err)
}

/// Convert a MARC record to Dublin Core metadata.
///
/// Returns a dictionary with Dublin Core elements extracted from the record.
///
/// # Arguments
/// * `record` - A `PyRecord` instance
///
/// # Returns
/// A dictionary mapping Dublin Core field names to values
///
/// # Example
/// ```python
/// import mrrc
/// record = mrrc.Record(mrrc.Leader())
/// dc = mrrc.record_to_dublin_core(record)
/// print(dc['title'])
/// ```
#[pyfunction]
pub fn record_to_dublin_core(
    record: &pyo3::Bound<'_, pyo3::PyAny>,
) -> PyResult<std::collections::HashMap<String, Vec<String>>> {
    let inner = extract_record(record)?;
    dublin_core::record_to_dublin_core(&inner)
        .map(|dc| {
            let mut map = std::collections::HashMap::new();
            map.insert("title".to_string(), dc.title);
            map.insert("creator".to_string(), dc.creator);
            map.insert("subject".to_string(), dc.subject);
            map.insert("description".to_string(), dc.description);
            map.insert("publisher".to_string(), dc.publisher);
            map.insert("contributor".to_string(), dc.contributor);
            map.insert("date".to_string(), dc.date);
            map.insert("type".to_string(), dc.dc_type);
            map.insert("format".to_string(), dc.format);
            map.insert("identifier".to_string(), dc.identifier);
            map.insert("source".to_string(), dc.source);
            map.insert("language".to_string(), dc.language);
            map.insert("relation".to_string(), dc.relation);
            map.insert("coverage".to_string(), dc.coverage);
            map.insert("rights".to_string(), dc.rights);
            map
        })
        .map_err(marc_error_to_py_err)
}

/// Convert a MARC record to MODS XML.
///
/// MODS (Metadata Object Description Schema) is a more detailed
/// XML representation than Dublin Core.
///
/// # Arguments
/// * `record` - A `PyRecord` instance
///
/// # Returns
/// An XML string in MODS format
///
/// # Example
/// ```python
/// import mrrc
/// record = mrrc.Record(mrrc.Leader())
/// mods_xml = mrrc.record_to_mods(record)
/// ```
#[pyfunction]
pub fn record_to_mods(record: &pyo3::Bound<'_, pyo3::PyAny>) -> PyResult<String> {
    let inner = extract_record(record)?;
    mods::record_to_mods_xml(&inner).map_err(marc_error_to_py_err)
}

/// Parse a MODS XML string into a MARC record.
///
/// # Arguments
/// * `xml_str` - A MODS XML string
///
/// # Returns
/// A `PyRecord` instance
///
/// # Example
/// ```python
/// import mrrc
/// record = mrrc.mods_to_record(mods_xml)
/// ```
#[pyfunction]
pub fn mods_to_record(xml_str: &str) -> PyResult<PyRecord> {
    mods::mods_xml_to_record(xml_str)
        .map(PyRecord::from)
        .map_err(marc_error_to_py_err)
}

/// Parse a MODS collection XML string into multiple MARC records.
///
/// # Arguments
/// * `xml_str` - A MODS collection XML string containing `<modsCollection>`
///
/// # Returns
/// A list of `PyRecord` instances
///
/// # Example
/// ```python
/// import mrrc
/// records = mrrc.mods_collection_to_records(mods_collection_xml)
/// ```
#[pyfunction]
pub fn mods_collection_to_records(xml_str: &str) -> PyResult<Vec<PyRecord>> {
    mods::mods_xml_to_records(xml_str)
        .map(|records| records.into_iter().map(PyRecord::from).collect())
        .map_err(marc_error_to_py_err)
}

/// Convert a MARC record directly to Dublin Core XML format.
///
/// Convenience function that combines `record_to_dublin_core()` and `dublin_core_to_xml()`
/// in a single call.
///
/// # Arguments
/// * `record` - A `PyRecord` instance
///
/// # Returns
/// An XML string in Dublin Core RDF/XML format
///
/// # Example
/// ```python
/// import mrrc
/// record = mrrc.Record(mrrc.Leader())
/// dc_xml = mrrc.record_to_dublin_core_xml(record)
/// print(dc_xml)
/// ```
#[pyfunction]
pub fn record_to_dublin_core_xml(record: &pyo3::Bound<'_, pyo3::PyAny>) -> PyResult<String> {
    let inner = extract_record(record)?;
    dublin_core::record_to_dublin_core_xml(&inner).map_err(marc_error_to_py_err)
}

/// Convert Dublin Core metadata to XML.
///
/// # Arguments
/// * `dublin_core` - A dictionary with Dublin Core elements
///
/// # Returns
/// An XML string in Dublin Core XML format
///
/// # Example
/// ```python
/// import mrrc
/// dc = {'title': ['Example'], 'creator': ['Author']}
/// dc_xml = mrrc.dublin_core_to_xml(dc)
/// ```
#[pyfunction]
pub fn dublin_core_to_xml(
    dublin_core: std::collections::HashMap<String, Vec<String>>,
) -> PyResult<String> {
    // Helper to extract list from map, defaulting to empty vec
    let get_string_list =
        |key: &str| -> Vec<String> { dublin_core.get(key).cloned().unwrap_or_default() };

    let dc_record = mrrc::dublin_core::DublinCoreRecord {
        title: get_string_list("title"),
        creator: get_string_list("creator"),
        subject: get_string_list("subject"),
        description: get_string_list("description"),
        publisher: get_string_list("publisher"),
        contributor: get_string_list("contributor"),
        date: get_string_list("date"),
        dc_type: get_string_list("type"),
        format: get_string_list("format"),
        identifier: get_string_list("identifier"),
        source: get_string_list("source"),
        language: get_string_list("language"),
        relation: get_string_list("relation"),
        coverage: get_string_list("coverage"),
        rights: get_string_list("rights"),
    };

    Ok(dublin_core::dublin_core_to_xml(&dc_record))
}
