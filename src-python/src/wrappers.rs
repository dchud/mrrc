// Python wrapper classes for core MARC data structures

use mrrc::{
    AuthorityRecord, ControlField, Field, HoldingsRecord, Leader, MarcRecord, Record,
    RecordHelpers, Subfield, Tag, VariableField,
};
use pyo3::intern;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyDict, PyList, PyString, PyTuple};

/// A record as pymarc's `Record.__str__` writes it: `=LDR  ` and the
/// leader, then each field on its own line as [`push_field_text`] writes
/// it, each line ending in a newline.
fn record_text(leader: &Leader, fields: &[VariableField]) -> String {
    let mut text = String::with_capacity(32 + 64 * fields.len());
    text.push_str("=LDR  ");
    text.push_str(&leader.to_string());
    for field in fields {
        text.push('\n');
        match field {
            VariableField::Control(control) => push_control_field_text(&mut text, control),
            VariableField::Data(data) => push_field_text(&mut text, data),
        }
    }
    text.push('\n');
    text
}

/// A control field as pymarc's `Field.__str__` writes it: `=`, the tag,
/// two spaces, and the value with each space written as a backslash.
fn push_control_field_text(text: &mut String, field: &ControlField) {
    text.push('=');
    text.push_str(&field.tag);
    text.push_str("  ");
    text.extend(field.value.chars().map(|c| if c == ' ' { '\\' } else { c }));
}

/// A data field as pymarc's `Field.__str__` writes it: `=`, the tag, two
/// spaces, the indicators with a blank one written as a backslash, and
/// `$`, the code, and the value of each subfield.
fn push_field_text(text: &mut String, field: &Field) {
    text.push('=');
    text.push_str(&field.tag);
    text.push_str("  ");
    for indicator in [field.indicator1, field.indicator2] {
        text.push(if indicator == ' ' { '\\' } else { indicator });
    }
    for subfield in &field.subfields {
        text.push('$');
        text.push(subfield.code);
        text.push_str(&subfield.value);
    }
}

/// pymarc's `Record.as_dict()` for any record type: the record's
/// MARC-in-JSON object as a dict, `{"leader": ..., "fields": [...]}`.
///
/// The dict has the structure, keys, and key order `as_json()` writes:
/// `{tag: value}` for a control field and `{tag: {"ind1": ..., "ind2": ...,
/// "subfields": [{code: value}, ...]}}` for a data field. It is built
/// directly rather than by parsing the JSON text.
fn record_as_dict<R: MarcRecord>(py: Python<'_>, record: &R) -> PyResult<Py<PyAny>> {
    let fields = PyList::empty(py);
    for field in record.fields() {
        let object = PyDict::new(py);
        match field {
            VariableField::Control(control) => {
                object.set_item(control.tag.as_str(), control.value.as_str())?;
            },
            VariableField::Data(data) => {
                let subfields = PyList::empty(py);
                for subfield in &data.subfields {
                    let item = PyDict::new(py);
                    item.set_item(subfield.code, subfield.value.as_str())?;
                    subfields.append(item)?;
                }
                let body = PyDict::new(py);
                body.set_item(intern!(py, "ind1"), data.indicator1)?;
                body.set_item(intern!(py, "ind2"), data.indicator2)?;
                body.set_item(intern!(py, "subfields"), subfields)?;
                object.set_item(data.tag.as_str(), body)?;
            },
        }
        fields.append(object)?;
    }
    let record_dict = PyDict::new(py);
    // The leader as the JSON writer writes it, refusing one it refuses.
    let leader = record
        .leader()
        .writer_text()
        .map_err(crate::error::marc_error_to_py_err)?;
    record_dict.set_item(intern!(py, "leader"), leader)?;
    record_dict.set_item(intern!(py, "fields"), fields)?;
    Ok(record_dict.into_any().unbind())
}

/// pymarc's `Record.as_json(**kwargs)` for any record type:
/// `json.dumps(record.as_dict(), **kwargs)`.
///
/// With no arguments, or only `separators`, the text is written directly;
/// it is the same text `json.dumps` returns. Any other argument goes to
/// `json.dumps`.
fn record_as_json<R: MarcRecord>(
    py: Python<'_>,
    record: &R,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<String> {
    static DUMPS: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
    if let Some((item, key)) = json_dumps_separators(kwargs)? {
        return mrrc::json::record_to_json_with_separators(record, &item, &key)
            .map_err(crate::error::marc_error_to_py_err);
    }
    DUMPS
        .import(py, "json", "dumps")?
        .call((record_as_dict(py, record)?,), kwargs)?
        .extract()
}

/// The item and key separators `json.dumps(obj, **kwargs)` would use, when
/// `kwargs` is empty or holds only `separators` (`None` or a tuple of two
/// strings); `None` for any other `kwargs`.
fn json_dumps_separators(kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Option<(String, String)>> {
    let default = || Some((", ".to_string(), ": ".to_string()));
    let Some(kwargs) = kwargs else {
        return Ok(default());
    };
    match kwargs.len() {
        0 => Ok(default()),
        1 => match kwargs.get_item("separators")? {
            Some(value) if value.is_none() => Ok(default()),
            Some(value) => Ok(value.extract::<(String, String)>().ok()),
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

/// Read a value assigned to one of the leader's numeric positions
/// (`record_length`, `indicator_count`, `subfield_code_count`,
/// `data_base_address`).
///
/// pymarc exposes these positions as strings of their full width, so the
/// value must be a `str` of exactly `width` characters. The leader stores
/// them as numbers, so the characters must also be ASCII digits.
fn leader_digits<T: std::str::FromStr>(
    value: &Bound<'_, PyAny>,
    name: &str,
    width: usize,
) -> PyResult<T> {
    let Ok(text) = value.extract::<String>() else {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "{name} must be a {width}-digit str, got {}",
            value.get_type().name()?
        )));
    };
    let parsed = if text.len() == width && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse::<T>().ok()
    } else {
        None
    };
    parsed.ok_or_else(|| {
        bad_leader_value(
            value.py(),
            format!("{name} must be a {width}-digit str, got '{text}'"),
        )
    })
}

/// Read a value assigned to one of the leader's one-character positions.
/// A string that is not exactly one character raises `BadLeaderValue`, as
/// in pymarc, and so does a character that is not ASCII: a leader is 24
/// ASCII bytes, and the readers reject any other byte.
fn leader_char(py: Python<'_>, value: &str, name: &str) -> PyResult<char> {
    single_char(value).filter(char::is_ascii).ok_or_else(|| {
        bad_leader_value(
            py,
            format!("{name} must be 1 ASCII character, got '{value}'"),
        )
    })
}

/// A `mrrc.BadLeaderValue` exception carrying `message`, or a `ValueError`
/// if `mrrc.exceptions` cannot be imported. `BadLeaderValue` is a subclass
/// of `ValueError`, so the two are caught the same way.
fn bad_leader_value(py: Python<'_>, message: String) -> PyErr {
    py.import("mrrc.exceptions")
        .and_then(|module| module.getattr("BadLeaderValue"))
        .and_then(|class| class.call1((message.clone(),)))
        .map_or_else(
            |_| pyo3::exceptions::PyValueError::new_err(message),
            PyErr::from_value,
        )
}

/// The character of a string that is exactly one character long, or
/// `None` for any other string.
fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// Python wrapper for a MARC Leader (24-byte record header)
///
/// The MARC leader is a 24-byte fixed-length field at the start of every MARC record.
/// It contains metadata describing the record's structure, content type, and encoding.
///
/// # Examples
///
/// ```python
/// import mrrc
/// leader = mrrc.Leader()
/// leader.record_type = 'a'  # Language material
/// leader.bibliographic_level = 'm'  # Monograph
/// ```
#[pyclass(module = "mrrc._mrrc", name = "Leader", from_py_object)]
#[derive(Clone, Debug)]
pub struct PyLeader {
    pub inner: Leader,
}

#[pymethods]
impl PyLeader {
    /// Create a new Leader with default values
    #[new]
    pub fn new() -> Self {
        PyLeader {
            inner: Leader::default(),
        }
    }

    /// Record length (positions 00-04), a 5-digit zero-padded string
    #[getter]
    pub fn record_length(&self) -> String {
        format!("{:05}", self.inner.record_length)
    }

    #[setter]
    pub fn set_record_length(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.record_length = leader_digits(value, "record_length", 5)?;
        Ok(())
    }

    /// Record status (1 char)
    #[getter]
    pub fn record_status(&self) -> String {
        self.inner.record_status.to_string()
    }

    #[setter]
    pub fn set_record_status(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.record_status = leader_char(py, value, "record_status")?;
        Ok(())
    }

    /// Type of record (1 char)
    #[getter]
    pub fn record_type(&self) -> String {
        self.inner.record_type.to_string()
    }

    #[setter]
    pub fn set_record_type(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.record_type = leader_char(py, value, "record_type")?;
        Ok(())
    }

    /// Bibliographic level (1 char)
    #[getter]
    pub fn bibliographic_level(&self) -> String {
        self.inner.bibliographic_level.to_string()
    }

    #[setter]
    pub fn set_bibliographic_level(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.bibliographic_level = leader_char(py, value, "bibliographic_level")?;
        Ok(())
    }

    /// Control record type (1 char)
    #[getter]
    pub fn control_record_type(&self) -> String {
        self.inner.control_record_type.to_string()
    }

    #[setter]
    pub fn set_control_record_type(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.control_record_type = leader_char(py, value, "control_record_type")?;
        Ok(())
    }

    /// Character coding scheme (1 char)
    #[getter]
    pub fn character_coding(&self) -> String {
        self.inner.character_coding.to_string()
    }

    #[setter]
    pub fn set_character_coding(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.character_coding = leader_char(py, value, "character_coding")?;
        Ok(())
    }

    /// Indicator count (position 10), a 1-digit string
    #[getter]
    pub fn indicator_count(&self) -> String {
        self.inner.indicator_count.to_string()
    }

    #[setter]
    pub fn set_indicator_count(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.indicator_count = leader_digits(value, "indicator_count", 1)?;
        Ok(())
    }

    /// Subfield code count (position 11), a 1-digit string
    #[getter]
    pub fn subfield_code_count(&self) -> String {
        self.inner.subfield_code_count.to_string()
    }

    #[setter]
    pub fn set_subfield_code_count(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.subfield_code_count = leader_digits(value, "subfield_code_count", 1)?;
        Ok(())
    }

    /// Base address of data (positions 12-16), a 5-digit zero-padded string
    #[getter]
    pub fn data_base_address(&self) -> String {
        format!("{:05}", self.inner.data_base_address)
    }

    #[setter]
    pub fn set_data_base_address(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.data_base_address = leader_digits(value, "data_base_address", 5)?;
        Ok(())
    }

    /// Encoding level (1 char)
    #[getter]
    pub fn encoding_level(&self) -> String {
        self.inner.encoding_level.to_string()
    }

    #[setter]
    pub fn set_encoding_level(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.encoding_level = leader_char(py, value, "encoding_level")?;
        Ok(())
    }

    /// Cataloging form (1 char)
    #[getter]
    pub fn cataloging_form(&self) -> String {
        self.inner.cataloging_form.to_string()
    }

    #[setter]
    pub fn set_cataloging_form(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.cataloging_form = leader_char(py, value, "cataloging_form")?;
        Ok(())
    }

    /// Multipart resource level (1 char)
    #[getter]
    pub fn multipart_level(&self) -> String {
        self.inner.multipart_level.to_string()
    }

    #[setter]
    pub fn set_multipart_level(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.inner.multipart_level = leader_char(py, value, "multipart_level")?;
        Ok(())
    }

    /// Reserved (4 chars)
    #[getter]
    pub fn reserved(&self) -> String {
        self.inner.reserved.clone()
    }

    #[setter]
    pub fn set_reserved(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        if value.len() != 4 || !value.is_ascii() {
            return Err(bad_leader_value(
                py,
                format!("reserved must be 4 ASCII characters, got '{value}'"),
            ));
        }
        self.inner.reserved = value.to_string();
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("Leader('{}')", self.inner)
    }

    /// The 24-character MARC 21 leader string, matching pymarc's
    /// str-shaped Leader.
    fn __str__(&self) -> String {
        self.inner.to_string()
    }

    fn __eq__(&self, other: &PyLeader) -> bool {
        self.inner == other.inner
    }

    /// Return an independent deep copy (supports Python's ``copy.deepcopy``).
    fn __deepcopy__(&self, _memo: Bound<'_, PyAny>) -> PyLeader {
        PyLeader {
            inner: self.inner.clone(),
        }
    }

    /// Get valid values for a specific leader position (MARC 21 spec reference).
    ///
    /// Returns a dictionary mapping valid character values to their descriptions
    /// for the given position.
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    ///
    /// # Returns
    ///
    /// A dictionary mapping values to descriptions, or empty dict for unknown positions
    ///
    /// # Example
    ///
    /// ```python
    /// leader = Leader()
    /// valid = leader.get_valid_values(5)
    /// # Returns: {'a': 'increase in encoding level', 'c': 'corrected or revised', ...}
    /// ```
    #[staticmethod]
    pub fn get_valid_values(position: usize, py: Python) -> Option<Py<pyo3::PyAny>> {
        use pyo3::types::PyDict;

        match Leader::valid_values_at_position(position) {
            Some(values) => {
                let dict = PyDict::new(py);
                for (code, desc) in values {
                    dict.set_item(code, desc).expect("Failed to set dict item");
                }
                Some(dict.into())
            },
            None => None,
        }
    }

    /// Get description for a specific value at a leader position.
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    /// * `value` - The character value to look up
    ///
    /// # Returns
    ///
    /// The description if found, or None if the value is invalid for the position
    ///
    /// # Example
    ///
    /// ```python
    /// leader = Leader()
    /// desc = leader.describe_value(5, "a")
    /// # Returns: "increase in encoding level"
    /// ```
    #[staticmethod]
    pub fn describe_value(position: usize, value: &str) -> Option<String> {
        Leader::describe_value(position, value).map(std::string::ToString::to_string)
    }

    /// Check if a value is valid for a specific leader position.
    ///
    /// Positions without defined valid values accept any value.
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    /// * `value` - The character value to validate
    ///
    /// # Returns
    ///
    /// True if the value is valid for the position, false otherwise
    ///
    /// # Example
    ///
    /// ```python
    /// leader = Leader()
    /// is_valid = leader.is_valid_value(5, "a")
    /// # Returns: True
    /// ```
    #[staticmethod]
    pub fn is_valid_value(position: usize, value: &str) -> bool {
        Leader::is_valid_value(position, value)
    }

    /// Get description for a specific value at a leader position (alias for `describe_value`).
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    /// * `value` - The character value to look up
    ///
    /// # Returns
    ///
    /// The description if found, or None if the value is invalid for the position
    #[staticmethod]
    pub fn get_value_description(position: usize, value: &str) -> Option<String> {
        Leader::describe_value(position, value).map(std::string::ToString::to_string)
    }
}

impl Default for PyLeader {
    fn default() -> Self {
        Self::new()
    }
}

/// Python wrapper for a Subfield (code + value pair)
///
/// Subfields are named data elements within fields, consisting of a
/// single-character code and a value. For example, subfield 'a' in a
/// 245 field typically contains the main title.
///
/// A subfield behaves as pymarc's `Subfield` named tuple does: it unpacks
/// as `code, value`, indexes and compares as the tuple `(code, value)`,
/// hashes as that tuple, and cannot be changed after it is created.
///
/// # Examples
///
/// ```python
/// import mrrc
/// sf = mrrc.Subfield('a', 'The Great Gatsby')
/// print(f"Code: {sf.code}, Value: {sf.value}")
/// code, value = sf
/// ```
#[pyclass(module = "mrrc._mrrc", name = "Subfield", frozen, from_py_object)]
#[derive(Clone, Debug)]
pub struct PySubfield {
    pub inner: Subfield,
}

impl PySubfield {
    /// The tuple `(code, value)` this subfield behaves as.
    fn as_tuple<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, [self.inner.code.to_string(), self.inner.value.clone()])
    }
}

#[pymethods]
impl PySubfield {
    /// Create a new Subfield. Raises `ValueError` if `code` is not
    /// exactly one character.
    #[new]
    pub fn new(code: &str, value: &str) -> PyResult<Self> {
        Ok(PySubfield {
            inner: Subfield {
                code: stored_subfield_code(code)?,
                value: value.to_string(),
            },
        })
    }

    /// Subfield code (single character)
    #[getter]
    pub fn code(&self) -> String {
        self.inner.code.to_string()
    }

    /// Subfield value
    #[getter]
    pub fn value(&self) -> String {
        self.inner.value.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "<Subfield code={} value={}>",
            self.inner.code, self.inner.value
        )
    }

    fn __str__(&self) -> String {
        format!("${}{}", self.inner.code, self.inner.value)
    }

    /// 2, the length of `(code, value)`.
    // Python's `len()` calls this on an instance, so it takes `&self`.
    #[allow(clippy::unused_self)]
    fn __len__(&self) -> usize {
        2
    }

    /// Index or slice `(code, value)`: `sf[0]` is the code, `sf[1]` the
    /// value.
    fn __getitem__<'py>(
        &self,
        py: Python<'py>,
        index: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.as_tuple(py)?.as_any().get_item(index)
    }

    /// Iterate over `(code, value)`, so `code, value = sf` unpacks.
    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyIterator>> {
        self.as_tuple(py)?.as_any().try_iter()
    }

    /// The hash of the tuple `(code, value)`, so a subfield and the equal
    /// tuple hash the same.
    fn __hash__(&self, py: Python<'_>) -> PyResult<isize> {
        self.as_tuple(py)?.hash()
    }

    /// Compare as the tuple `(code, value)` with another subfield or a
    /// tuple. Any other type is not equal and has no order.
    fn __richcmp__<'py>(
        &self,
        py: Python<'py>,
        other: &Bound<'py, PyAny>,
        op: pyo3::pyclass::CompareOp,
    ) -> PyResult<Bound<'py, PyAny>> {
        let other = if let Ok(subfield) = other.cast::<PySubfield>() {
            subfield.get().as_tuple(py)?.into_any()
        } else if other.is_instance_of::<PyTuple>() {
            other.clone()
        } else {
            return Ok(py.NotImplemented().into_bound(py));
        };
        self.as_tuple(py)?.rich_compare(other, op)
    }
}

/// The subfield code a Python string names: its character if it is
/// exactly one character long, otherwise `None`. A subfield code is one
/// character, so a longer or empty string matches no subfield, as in
/// pymarc, which compares codes as strings.
fn subfield_code(code: &str) -> Option<char> {
    single_char(code)
}

/// The indicator to store for a Python string, or a `ValueError` if the
/// string is not exactly one character long. mrrc stores an indicator as
/// one character.
pub(crate) fn stored_indicator(value: &str) -> PyResult<char> {
    single_char(value).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!(
            "Indicator must be exactly one character, got '{value}'"
        ))
    })
}

/// An indicator to match: `None` matches any indicator, and a string must
/// be exactly one character (`ValueError` otherwise).
pub(crate) fn indicator_filter(value: Option<&str>) -> PyResult<Option<char>> {
    value.map(stored_indicator).transpose()
}

/// The subfield code to store for a Python string, or a `ValueError` if
/// the string is not exactly one character long. mrrc stores a subfield
/// code as one character, so it cannot keep a longer code (pymarc
/// stores any string), and it does not store an empty one.
pub(crate) fn stored_subfield_code(code: &str) -> PyResult<char> {
    subfield_code(code).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!(
            "Subfield code must be exactly one character, got '{code}'"
        ))
    })
}

/// Python wrapper for a Field
///
/// A MARC field consists of a 3-character tag, two indicators, and one or more subfields.
/// Fields can represent bibliographic data (like 245 for title) or subject headings (like 650).
///
/// # Examples
///
/// ```python
/// import mrrc
/// field = mrrc.Field('245', '1', '0')
/// field.add_subfield('a', 'The Great Gatsby')
/// field.add_subfield('c', 'F. Scott Fitzgerald')
/// ```
#[pyclass(module = "mrrc._mrrc", name = "Field", from_py_object)]
#[derive(Clone, Debug)]
pub struct PyField {
    pub inner: Field,
}

#[pymethods]
impl PyField {
    /// Create a new Field
    ///
    /// # Arguments
    /// * `tag` - 3-character field tag (e.g., '245')
    /// * `indicator1` - First indicator (default: '0')
    /// * `indicator2` - Second indicator (default: '0')
    /// * `subfields` - Optional list of Subfield objects to initialize
    /// * `indicators` - Optional list [ind1, ind2] (alternative to positional args)
    #[new]
    #[pyo3(signature = (tag, indicator1=None, indicator2=None, *, subfields=None, indicators=None))]
    pub fn new(
        py: Python,
        tag: &str,
        indicator1: Option<&str>,
        indicator2: Option<&str>,
        subfields: Option<Vec<PySubfield>>,
        indicators: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        if tag.len() != 3 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "Tag must be exactly 3 characters",
            ));
        }

        // Determine indicators: prefer explicit indicators list, then positional args
        let (ind1, ind2) = if let Some(inds) = indicators {
            // Try to extract [ind1, ind2] from Python list
            if let Ok(list) = inds.extract::<Vec<String>>(py) {
                if list.len() != 2 {
                    return Err(pyo3::exceptions::PyValueError::new_err(format!(
                        "indicators must have exactly 2 elements, got {}",
                        list.len()
                    )));
                }
                (stored_indicator(&list[0])?, stored_indicator(&list[1])?)
            } else {
                return Err(pyo3::exceptions::PyTypeError::new_err(
                    "indicators must be a list of strings",
                ));
            }
        } else {
            (
                indicator1.map_or(Ok('0'), stored_indicator)?,
                indicator2.map_or(Ok('0'), stored_indicator)?,
            )
        };

        // Convert PySubfield objects to inner Subfield objects
        let sfs: smallvec::SmallVec<[_; 4]> = if let Some(sfs) = subfields {
            sfs.iter().map(|psf| psf.inner.clone()).collect()
        } else {
            smallvec::SmallVec::new()
        };

        Ok(PyField {
            inner: Field {
                tag: tag.into(),
                indicator1: ind1,
                indicator2: ind2,
                subfields: sfs,
            },
        })
    }

    /// Field tag (3 digits)
    #[getter]
    pub fn tag(&self) -> &str {
        &self.inner.tag
    }

    /// Change the tag. The field stays a data field, as in pymarc. Raises
    /// `ValueError` for a tag that is not 3 characters.
    #[setter]
    pub fn set_tag(&mut self, tag: &str) -> PyResult<()> {
        self.inner.tag = Tag::from(stored_tag(tag)?);
        Ok(())
    }

    /// Whether the field has a subfield with `code`, as `mrrc.Field` and
    /// pymarc's `Field` answer `code in field`. False for a code that is
    /// not exactly one character, or not a string.
    fn __contains__(&self, code: &Bound<'_, PyAny>) -> bool {
        code.cast::<PyString>()
            .ok()
            .and_then(|code| code.to_str().ok().and_then(subfield_code))
            .is_some_and(|code| self.inner.get_subfield(code).is_some())
    }

    /// First indicator
    #[getter]
    pub fn indicator1(&self) -> String {
        self.inner.indicator1.to_string()
    }

    /// Raises `ValueError` if `value` is not exactly one character.
    #[setter]
    pub fn set_indicator1(&mut self, value: &str) -> PyResult<()> {
        self.inner.indicator1 = stored_indicator(value)?;
        Ok(())
    }

    /// Second indicator
    #[getter]
    pub fn indicator2(&self) -> String {
        self.inner.indicator2.to_string()
    }

    /// Raises `ValueError` if `value` is not exactly one character.
    #[setter]
    pub fn set_indicator2(&mut self, value: &str) -> PyResult<()> {
        self.inner.indicator2 = stored_indicator(value)?;
        Ok(())
    }

    /// Add a subfield. Raises `ValueError` if `code` is not exactly one
    /// character.
    pub fn add_subfield(&mut self, code: &str, value: &str) -> PyResult<()> {
        self.inner.subfields.push(Subfield {
            code: stored_subfield_code(code)?,
            value: value.to_string(),
        });
        Ok(())
    }

    /// Get all subfields
    pub fn subfields(&self) -> Vec<PySubfield> {
        self.inner
            .subfields
            .iter()
            .map(|sf| PySubfield { inner: sf.clone() })
            .collect()
    }

    /// Iterate over the subfields, in field order (pymarc's
    /// `for subfield in field`).
    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, pyo3::types::PyIterator>> {
        self.subfields().into_pyobject(py)?.as_any().try_iter()
    }

    /// Get the values of the subfields with a given code, in field order.
    /// A code that is not exactly one character matches nothing.
    pub fn subfields_by_code(&self, code: &str) -> Vec<String> {
        let Some(code) = subfield_code(code) else {
            return Vec::new();
        };
        self.inner
            .subfields_by_code(code)
            .map(str::to_string)
            .collect()
    }

    /// Get the value of the first subfield with a given code, or `default`
    /// if there is none (pymarc's `Field.get()`). A code that is not
    /// exactly one character, or is not a string, matches nothing.
    #[pyo3(signature = (code, default=None))]
    pub fn get<'py>(
        &self,
        py: Python<'py>,
        code: &Bound<'py, PyAny>,
        default: Option<Bound<'py, PyAny>>,
    ) -> Bound<'py, PyAny> {
        let value = code
            .cast::<PyString>()
            .ok()
            .and_then(|code| code.to_str().ok().and_then(subfield_code))
            .and_then(|code| self.inner.get_subfield(code));
        match (value, default) {
            (Some(value), _) => PyString::new(py, value).into_any(),
            (None, Some(default)) => default,
            (None, None) => py.None().into_bound(py),
        }
    }

    /// Delete the first subfield with a given code, returning its value
    /// (pymarc's `Field.delete_subfield()`). Returns `None`, deleting
    /// nothing, if no subfield has the code; a code that is not exactly
    /// one character matches nothing.
    pub fn delete_subfield(&mut self, code: &str) -> Option<String> {
        self.inner.delete_subfield(subfield_code(code)?)
    }

    /// Get the values of the subfields whose code is one of `codes`, in
    /// field order (pymarc's `Field.get_subfields()`). A code that is not
    /// exactly one character matches nothing.
    #[pyo3(signature = (*codes))]
    pub fn get_subfields(&self, codes: Vec<String>) -> Vec<String> {
        let chars: Vec<char> = codes
            .iter()
            .filter_map(|code| subfield_code(code))
            .collect();
        self.inner
            .get_subfields(&chars)
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Get the subfield values joined with spaces, each value stripped of
    /// surrounding whitespace (pymarc's `Field.value()`).
    pub fn value(&self) -> String {
        self.inner.value()
    }

    /// Get the subfield values as display text (pymarc's
    /// `Field.format_field()`): `$6` is skipped, and in 6XX fields `$v`,
    /// `$x`, `$y`, and `$z` are preceded by " -- " instead of a space.
    pub fn format_field(&self) -> String {
        self.inner.format_field()
    }

    fn __repr__(&self) -> String {
        format!(
            "<Field tag={} ind1={} ind2={} subfields={}>",
            self.inner.tag,
            self.inner.indicator1,
            self.inner.indicator2,
            self.inner.subfields.len()
        )
    }

    /// The field as pymarc's `Field.__str__` writes it,
    /// `=245  10$aTitle`.
    fn __str__(&self) -> String {
        let mut text = String::new();
        push_field_text(&mut text, &self.inner);
        text
    }

    fn __eq__(&self, other: &PyField) -> bool {
        self.inner == other.inner
    }

    /// Return an independent deep copy (supports Python's ``copy.deepcopy``).
    fn __deepcopy__(&self, _memo: Bound<'_, PyAny>) -> PyField {
        PyField {
            inner: self.inner.clone(),
        }
    }

    /// Serialize field to ISO 2709 binary format.
    pub fn to_marc21(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.push(self.inner.indicator1 as u8);
        buf.push(self.inner.indicator2 as u8);
        for sf in &self.inner.subfields {
            buf.push(0x1F); // subfield delimiter
            buf.push(sf.code as u8);
            buf.extend_from_slice(sf.value.as_bytes());
        }
        buf.push(0x1E); // field terminator
        buf
    }
}

/// A set of numeric tags (000-999), stored as a 1,000-bit bitmap.
struct TagSet([u64; 16]);

impl TagSet {
    const fn new(tags: &[u16]) -> Self {
        let mut bits = [0u64; 16];
        let mut i = 0;
        while i < tags.len() {
            let tag = tags[i] as usize;
            bits[tag / 64] |= 1 << (tag % 64);
            i += 1;
        }
        TagSet(bits)
    }

    /// Whether `tag` is three ASCII digits naming a tag in the set.
    fn contains(&self, tag: &[u8]) -> bool {
        match tag {
            [a, b, c] if a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit() => {
                let n = usize::from(a - b'0') * 100
                    + usize::from(b - b'0') * 10
                    + usize::from(c - b'0');
                self.0[n / 64] & (1 << (n % 64)) != 0
            },
            _ => false,
        }
    }
}

/// Tags pymarc's `Record.subjects` collects.
static SUBJECT_TAGS: TagSet = TagSet::new(&[
    600, 610, 611, 630, 648, 650, 651, 653, 654, 655, 656, 657, 658, 662, 690, 691, 696, 697, 698,
    699,
]);

/// Tags pymarc's `Record.addedentries` collects.
static ADDED_ENTRY_TAGS: TagSet = TagSet::new(&[
    700, 710, 711, 720, 730, 740, 752, 753, 754, 790, 791, 792, 793, 796, 797, 798, 799,
]);

/// Tags pymarc's `Record.series` collects.
static SERIES_TAGS: TagSet = TagSet::new(&[440, 490, 800, 810, 811, 830]);

/// Tags pymarc's `Record.notes` collects: the 5XX tags it lists, which
/// leave out 503, 509, 512, 517, 519, and others.
static NOTE_TAGS: TagSet = TagSet::new(&[
    500, 501, 502, 504, 505, 506, 507, 508, 510, 511, 513, 514, 515, 516, 518, 520, 521, 522, 524,
    525, 526, 530, 533, 534, 535, 536, 538, 540, 541, 544, 545, 546, 547, 550, 552, 555, 556, 561,
    562, 563, 565, 567, 580, 581, 583, 584, 585, 586, 590, 591, 592, 593, 594, 595, 596, 597, 598,
    599,
]);

/// Python wrapper for a Record
///
/// A MARC bibliographic record is the fundamental unit of MARC data.
/// It consists of a leader (24-byte header), control fields (000-009),
/// and data fields (010 and above).
///
/// # Examples
///
/// ```python
/// import mrrc
/// leader = mrrc.Leader()
/// leader.record_type = 'a'
/// leader.bibliographic_level = 'm'
///
/// record = mrrc.Record(leader)
/// record.add_control_field('001', '12345')
///
/// field = mrrc.Field('245', '1', '0')
/// field.add_subfield('a', 'Example Title')
/// record.add_field(field)
///
/// print(f"Title: {record.title()}")
/// ```
#[pyclass(module = "mrrc._mrrc", name = "Record")]
#[derive(Debug)]
pub struct PyRecord {
    pub inner: Record,
    /// Bumped by every change to the record's fields: additions, removals,
    /// and in-place replacements. A Python-side field handle records the
    /// version at which it last read or wrote its field, and re-reads the
    /// field only when the version has changed since.
    pub version: u64,
    /// The `version` of the most recent change that shifted field indices:
    /// a removal, or an insertion before the end. A handle that last synced
    /// before it follows the changes in `shifts` to its field's current
    /// position, through `resolve_index`.
    pub removed_at: u64,
    /// The changes that shifted field indices, oldest first, each tagged
    /// with the `version` it produced. Holds the changes after
    /// `shifts_since`: older ones are dropped once the log is full.
    shifts: Vec<Shift>,
    /// Handles that last synced before this version cannot follow their
    /// field: the changes since then are no longer in `shifts`.
    shifts_since: u64,
}

/// A change that shifted field indices: a field removed from `index`, or
/// a field inserted at `index`.
#[derive(Debug, Clone, Copy)]
struct Shift {
    version: u64,
    index: usize,
    inserted: bool,
}

/// The most index-shifting changes a record remembers. When the log is
/// full the older half is dropped, so a handle always finds its field
/// after up to `MAX_SHIFTS / 2` insertions and removals: more than the
/// fields an ISO 2709 record can hold (its 99999 bytes fit at most 8331
/// directory entries). A handle held across more raises
/// `StaleFieldError`.
const MAX_SHIFTS: usize = 16384;

impl From<Record> for PyRecord {
    fn from(inner: Record) -> Self {
        PyRecord {
            inner,
            version: 0,
            removed_at: 0,
            shifts: Vec::new(),
            shifts_since: 0,
        }
    }
}

impl PyRecord {
    /// Start a change that shifts field indices (removals, or an insertion
    /// before the end). Record each removal or insertion it makes with
    /// `log_shift`.
    fn begin_shift(&mut self) {
        self.mark_edited();
        self.removed_at = self.version;
    }

    /// Record that the change begun by `begin_shift` removed the field at
    /// `index` (`inserted` false) or inserted one there (`inserted` true).
    /// Several shifts of one change are logged in the order they were made.
    fn log_shift(&mut self, index: usize, inserted: bool) {
        if self.shifts.len() >= MAX_SHIFTS {
            let dropped = MAX_SHIFTS / 2;
            self.shifts_since = self.shifts[dropped - 1].version;
            self.shifts.drain(..dropped);
        }
        self.shifts.push(Shift {
            version: self.version,
            index,
            inserted,
        });
    }

    /// Remove the field at `index`, as one index-shifting change.
    fn remove_index(&mut self, index: usize) -> VariableField {
        let removed = self.inner.remove_field(index);
        self.begin_shift();
        self.log_shift(index, false);
        removed
    }

    /// Record a change to the record's fields that leaves outstanding
    /// handles valid.
    fn mark_edited(&mut self) {
        self.version = self.version.wrapping_add(1);
    }
}

impl PyRecord {
    /// The first of `tags` present in the record, as `format_field()` text.
    fn first_field_text(&self, tags: &[&str]) -> Option<String> {
        tags.iter()
            .find_map(|tag| self.inner.get_field(tag))
            .map(Field::format_field)
    }

    /// `$code` of the first field, in record order, that is a 260 or a 264
    /// with second indicator `1`: the field pymarc reads the publisher and
    /// publication date from.
    fn publication_subfield(&self, code: char) -> Option<String> {
        self.inner
            .data_fields()
            .find(|f| f.tag == "260" || (f.tag == "264" && f.indicator2 == '1'))
            .and_then(|f| f.get_subfield(code))
            .map(str::to_string)
    }

    /// Index in the record of the `occurrence`-th field with `tag` among
    /// control fields (`control` true) or data fields (`control` false).
    fn index_of(&self, tag: &str, occurrence: usize, control: bool) -> Option<usize> {
        let tag = Tag::from(tag);
        self.inner
            .fields()
            .iter()
            .enumerate()
            .filter(|(_, field)| field.is_control() == control && *field.tag() == tag)
            .nth(occurrence)
            .map(|(index, _)| index)
    }

    /// Place `field` with `place`, which returns the index it inserted at,
    /// and update the handle counters: an insertion before the end shifts
    /// the indices of later fields and is logged for `resolve_index`; an
    /// append shifts nothing.
    fn insert_placed(
        &mut self,
        field: VariableField,
        place: fn(&mut Record, VariableField) -> usize,
    ) -> usize {
        let len = self.inner.fields().len();
        let index = place(&mut self.inner, field);
        if index < len {
            self.begin_shift();
            self.log_shift(index, true);
        } else {
            self.mark_edited();
        }
        index
    }
}

/// A Python object for a record field: the value string for a control
/// field, a `Field` for a data field.
fn field_item(py: Python<'_>, field: &VariableField) -> PyResult<Py<PyAny>> {
    match field {
        VariableField::Control(control) => Ok(control
            .value
            .as_str()
            .into_pyobject(py)?
            .into_any()
            .unbind()),
        VariableField::Data(data) => Ok(Py::new(
            py,
            PyField {
                inner: data.clone(),
            },
        )?
        .into_any()),
    }
}

/// A control field from Python arguments, rejecting tags that are not 3
/// characters.
fn control_field_from(tag: &str, value: &str) -> PyResult<ControlField> {
    Ok(ControlField::new(stored_tag(tag)?, value))
}

/// A tag to store: one of 3 bytes, or a `ValueError`.
fn stored_tag(tag: &str) -> PyResult<&str> {
    if tag.len() != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "Tag must be exactly 3 characters",
        ));
    }
    Ok(tag)
}

/// pymarc's title text for a 245 or 222 field: `$a`, followed by a space
/// and `$b` when both are non-empty.
fn title_text(field: &Field) -> Option<String> {
    let title = field.get_subfield('a')?;
    match field.get_subfield('b') {
        Some(rest) if !title.is_empty() && !rest.is_empty() => {
            let mut text = String::with_capacity(title.len() + 1 + rest.len());
            text.push_str(title);
            text.push(' ');
            text.push_str(rest);
            Some(text)
        },
        _ => Some(title.to_string()),
    }
}

/// pymarc's ISBN text: the first run of digits, hyphens, `x`, and `X` in
/// `value`, with the hyphens removed.
fn isbn_text(value: &str) -> Option<String> {
    let is_isbn_char = |c: char| c.is_ascii_digit() || matches!(c, '-' | 'x' | 'X');
    let start = value.find(is_isbn_char)?;
    let run = &value[start..];
    let end = run.find(|c: char| !is_isbn_char(c)).unwrap_or(run.len());
    Some(run[..end].replace('-', ""))
}

#[pymethods]
impl PyRecord {
    /// Create a new Record with a given Leader
    #[new]
    pub fn new(leader: &PyLeader) -> Self {
        PyRecord::from(Record::new(leader.inner.clone()))
    }

    /// The record leader (attribute, matching pymarc's record.leader)
    #[getter]
    pub fn leader(&self) -> PyLeader {
        PyLeader {
            inner: self.inner.leader.clone(),
        }
    }

    /// Set the leader (for record modification)
    pub fn set_leader(&mut self, leader: &PyLeader) {
        self.inner.leader = leader.inner.clone();
    }

    /// Non-fatal errors accumulated while parsing this record. Always
    /// empty in `recovery_mode="strict"`. Populated in `lenient` /
    /// `permissive` with one typed exception per recovered defect.
    #[getter]
    fn errors(&self, py: Python<'_>) -> Vec<Py<PyAny>> {
        self.inner
            .errors
            .iter()
            .map(|e| crate::error::marc_error_to_py_object(py, e))
            .collect()
    }

    /// Add a control field (000-009) at the end of the record. Returns the
    /// index it was added at.
    pub fn add_control_field(&mut self, tag: &str, value: &str) -> PyResult<usize> {
        let field = control_field_from(tag, value)?;
        self.inner.add_control_field(field.tag, field.value);
        self.mark_edited();
        Ok(self.inner.fields().len() - 1)
    }

    /// Get a control field value
    pub fn control_field(&self, tag: &str) -> Option<String> {
        self.inner
            .get_control_field(tag)
            .map(std::string::ToString::to_string)
    }

    /// Add a data field at the end of the record. Returns the index it was
    /// added at.
    pub fn add_field(&mut self, field: &PyField) -> usize {
        self.inner.add_field(field.inner.clone());
        self.mark_edited();
        self.inner.fields().len() - 1
    }

    /// Insert a data field before the first field whose tag sorts after
    /// it, as pymarc's `add_ordered_field` does. Returns the index the
    /// field was inserted at.
    pub fn add_ordered_field(&mut self, field: &PyField) -> usize {
        self.insert_placed(field.inner.clone().into(), |record, field| {
            record.add_ordered_field(field)
        })
    }

    /// Insert a data field before the first field whose tag's first digit
    /// sorts after it, as pymarc's `add_grouped_field` does. Returns the
    /// index the field was inserted at.
    pub fn add_grouped_field(&mut self, field: &PyField) -> usize {
        self.insert_placed(field.inner.clone().into(), |record, field| {
            record.add_grouped_field(field)
        })
    }

    /// Insert a control field where `add_ordered_field` places a field.
    /// Returns the index the field was inserted at.
    pub fn add_ordered_control_field(&mut self, tag: &str, value: &str) -> PyResult<usize> {
        let field = control_field_from(tag, value)?;
        Ok(self.insert_placed(field.into(), |record, field| {
            record.add_ordered_field(field)
        }))
    }

    /// Insert a control field where `add_grouped_field` places a field.
    /// Returns the index the field was inserted at.
    pub fn add_grouped_control_field(&mut self, tag: &str, value: &str) -> PyResult<usize> {
        let field = control_field_from(tag, value)?;
        Ok(self.insert_placed(field.into(), |record, field| {
            record.add_grouped_field(field)
        }))
    }

    /// Get the first data field with a given tag (pymarc compatibility)
    pub fn get_field(&self, tag: &str) -> Option<PyField> {
        self.inner
            .get_field(tag)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Get the first data field with a given tag, raising
    /// `mrrc.FieldNotFound` (E105) when the tag is not present.
    pub fn get_field_or_err(&self, tag: &str) -> PyResult<PyField> {
        self.inner
            .get_field_or_err(tag)
            .map(|f| PyField { inner: f.clone() })
            .map_err(crate::error::marc_error_to_py_err)
    }

    /// Get all data fields with a given tag, in record order (pymarc
    /// compatibility)
    pub fn get_fields(&self, tag: &str) -> Vec<PyField> {
        self.inner
            .get_fields(tag)
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// The first field with `tag`, control or data, as an `(index, item)`
    /// pair, or `None`. `index` is the field's position in the record;
    /// `item` is the value for a control field and a `Field` for a data
    /// field.
    pub fn first_entry(&self, py: Python<'_>, tag: &str) -> PyResult<Option<(usize, Py<PyAny>)>> {
        let tag = Tag::from(tag);
        self.inner
            .fields()
            .iter()
            .enumerate()
            .find(|(_, field)| *field.tag() == tag)
            .map(|(index, field)| Ok((index, field_item(py, field)?)))
            .transpose()
    }

    /// The first data field with `tag` as an `(index, field)` pair, or
    /// `None`. `index` is the field's position in the record.
    pub fn first_field_entry(&self, tag: &str) -> Option<(usize, PyField)> {
        let tag = Tag::from(tag);
        self.inner
            .fields()
            .iter()
            .enumerate()
            .find_map(|(index, field)| match field.as_data() {
                Some(data) if data.tag == tag => Some((
                    index,
                    PyField {
                        inner: data.clone(),
                    },
                )),
                _ => None,
            })
    }

    /// Fields with any of `tags`, control or data, in record order, as
    /// `(tag, index, item)` tuples. `index` is the field's position in the
    /// record; `item` is the value for a control field and a `Field` for a
    /// data field. With no tags, every field in the record. Reads the
    /// record once.
    #[pyo3(signature = (*tags))]
    pub fn field_entries(
        &self,
        tags: &Bound<'_, PyTuple>,
    ) -> PyResult<Vec<(Py<PyAny>, usize, Py<PyAny>)>> {
        let py = tags.py();
        let mut entries = Vec::new();
        if tags.is_empty() {
            entries.reserve(self.inner.fields().len());
            for (index, field) in self.inner.fields().iter().enumerate() {
                let tag = field.tag().as_str().into_pyobject(py)?.into_any().unbind();
                entries.push((tag, index, field_item(py, field)?));
            }
            return Ok(entries);
        }
        let mut wanted: smallvec::SmallVec<[(Tag, Bound<'_, PyAny>); 4]> =
            smallvec::SmallVec::new();
        for tag_obj in tags.iter() {
            wanted.push((Tag::from(tag_obj.extract::<&str>()?), tag_obj));
        }
        for (index, field) in self.inner.fields().iter().enumerate() {
            if let Some((_, tag_obj)) = wanted.iter().find(|(tag, _)| tag == field.tag()) {
                entries.push((tag_obj.clone().unbind(), index, field_item(py, field)?));
            }
        }
        Ok(entries)
    }

    /// Data fields in one of pymarc's Record property tag groups
    /// (`"subjects"`, `"addedentries"`, `"series"`, or `"notes"`), as
    /// `(index, field)` pairs in record order. `index` is the field's
    /// position in the record. Reads the record once.
    pub fn tag_group_entries(&self, group: &str) -> PyResult<Vec<(usize, PyField)>> {
        let tags = match group {
            "subjects" => &SUBJECT_TAGS,
            "addedentries" => &ADDED_ENTRY_TAGS,
            "series" => &SERIES_TAGS,
            "notes" => &NOTE_TAGS,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "unknown tag group: {group:?}"
                )));
            },
        };
        Ok(self
            .inner
            .fields()
            .iter()
            .enumerate()
            .filter_map(|(index, field)| match field.as_data() {
                Some(data) if tags.contains(data.tag.as_bytes()) => Some((
                    index,
                    PyField {
                        inner: data.clone(),
                    },
                )),
                _ => None,
            })
            .collect())
    }

    /// Get all data fields, in record order
    pub fn fields(&self) -> Vec<PyField> {
        self.inner
            .data_fields()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all control fields as a list of (tag, value) tuples, in record
    /// order
    ///
    /// Repeated tags (e.g., multiple 007 fields) produce multiple entries.
    pub fn control_fields(&self) -> Vec<(String, String)> {
        self.inner
            .control_fields()
            .map(|field| (field.tag.to_string(), field.value.clone()))
            .collect()
    }

    /// Get all values for a control field tag, in record order
    ///
    /// Returns all values for tags that may be repeated (e.g., 006, 007).
    pub fn control_field_values(&self, tag: &str) -> Vec<String> {
        self.inner
            .get_control_fields(tag)
            .map(str::to_string)
            .collect()
    }

    /// Remove all data fields with a given tag
    ///
    /// Returns the removed fields, in record order. Outstanding handles to
    /// them go stale; handles to other fields follow them.
    pub fn remove_field(&mut self, tag: &str) -> Vec<PyField> {
        let tag = Tag::from(tag);
        let indices: Vec<usize> = self
            .inner
            .fields()
            .iter()
            .enumerate()
            .filter(|(_, field)| field.as_data().is_some_and(|data| data.tag == tag))
            .map(|(index, _)| index)
            .collect();
        if indices.is_empty() {
            return Vec::new();
        }
        let removed: Vec<PyField> = self
            .inner
            .remove_fields_where(|field| field.tag == tag)
            .into_iter()
            .map(|f| PyField { inner: f })
            .collect();
        self.begin_shift();
        // Logged from the end first, each removal is at the index it had
        // when the fields after it were already gone, which is how
        // `resolve_index` replays them.
        for &index in indices.iter().rev() {
            self.log_shift(index, false);
        }
        removed
    }

    /// Remove the single data field at (tag, occurrence), where
    /// occurrence is the zero-based index among data fields with that tag.
    ///
    /// Returns the removed field, or `None` if no field exists at that
    /// position. A handle to the removed field goes stale; handles to other
    /// fields follow them.
    pub fn remove_field_at(&mut self, tag: &str, occurrence: usize) -> Option<PyField> {
        let index = self.index_of(tag, occurrence, false)?;
        let removed = self.remove_index(index).into_data()?;
        Some(PyField { inner: removed })
    }

    /// Remove all values for a control field tag
    ///
    /// Returns the removed values. Handles to the removed fields go stale;
    /// handles to other fields follow them.
    pub fn remove_control_field(&mut self, tag: &str) -> Vec<String> {
        let mut removed = Vec::new();
        while let Some(index) = self.index_of(tag, 0, true) {
            if removed.is_empty() {
                self.begin_shift();
            }
            if let Some(field) = self.inner.remove_field(index).into_control() {
                removed.push(field.value);
            }
            self.log_shift(index, false);
        }
        removed
    }

    /// Remove the control field value at (tag, occurrence), where
    /// occurrence is the zero-based index among values with that tag.
    ///
    /// Returns the removed value, or `None` if no value exists at that
    /// position. A handle to the removed field goes stale; handles to other
    /// fields follow them.
    pub fn remove_control_field_at(&mut self, tag: &str, occurrence: usize) -> Option<String> {
        let index = self.index_of(tag, occurrence, true)?;
        let removed = self.remove_index(index).into_control()?;
        Some(removed.value)
    }

    /// Remove the field at `index`, the field's position in the record.
    /// Returns its value for a control field, a `Field` for a data field,
    /// or `None` if `index` is out of range. A handle to the removed field
    /// goes stale; handles to other fields follow them.
    pub fn remove_at(&mut self, py: Python<'_>, index: usize) -> PyResult<Option<Py<PyAny>>> {
        if index >= self.inner.fields().len() {
            return Ok(None);
        }
        let removed = self.remove_index(index);
        field_item(py, &removed).map(Some)
    }

    /// Change counter used by Python-side field handles: bumped by every
    /// change to the record's fields.
    #[getter]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The `version` of the most recent change that shifted field indices:
    /// a removal or an insertion before the end. Python-side field handles
    /// that last synced before it find their field with `resolve_index`.
    #[getter]
    pub fn removed_at(&self) -> u64 {
        self.removed_at
    }

    /// The current index of the field that was at `index` when the record's
    /// `version` was `since`, following every removal and insertion made
    /// since. `None` if that field was removed. Raises `LookupError` if the
    /// record no longer remembers the changes made since `since`.
    pub fn resolve_index(&self, index: usize, since: u64) -> PyResult<Option<usize>> {
        if since < self.shifts_since {
            return Err(pyo3::exceptions::PyLookupError::new_err(
                "too many fields were added or removed since the field was read",
            ));
        }
        let start = self.shifts.partition_point(|shift| shift.version <= since);
        let mut index = index;
        for shift in &self.shifts[start..] {
            if shift.inserted {
                if index >= shift.index {
                    index += 1;
                }
            } else if index == shift.index {
                return Ok(None);
            } else if index > shift.index {
                index -= 1;
            }
        }
        Ok(Some(index))
    }

    /// Get a fresh copy of the data field at `index`, the field's position
    /// in the record. `None` if `index` is out of range or holds a control
    /// field.
    pub fn field_at(&self, index: usize) -> Option<PyField> {
        self.inner
            .fields()
            .get(index)
            .and_then(VariableField::as_data)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Replace the data field at `index`. Returns `false` if `index` is
    /// out of range or holds a control field. Bumps `version`; outstanding
    /// handles stay valid, since in-place replacement shifts no indices.
    pub fn replace_field_at(&mut self, index: usize, field: &PyField) -> bool {
        match self
            .inner
            .fields_mut()
            .get_mut(index)
            .and_then(VariableField::as_data_mut)
        {
            Some(slot) => {
                *slot = field.inner.clone();
                self.mark_edited();
                true
            },
            None => false,
        }
    }

    /// The tag of the field at `index`, control or data. `None` if `index`
    /// is out of range.
    pub fn tag_at(&self, index: usize) -> Option<String> {
        self.inner
            .fields()
            .get(index)
            .map(|field| field.tag().as_str().to_owned())
    }

    /// Change the tag of the field at `index`, keeping its kind: a control
    /// field stays a control field and a data field a data field, as in
    /// pymarc. Returns `false` if `index` is out of range. Raises
    /// `ValueError` for a tag that is not 3 characters. Bumps `version`.
    pub fn set_tag_at(&mut self, index: usize, tag: &str) -> PyResult<bool> {
        let tag = Tag::from(stored_tag(tag)?);
        let Some(field) = self.inner.fields_mut().get_mut(index) else {
            return Ok(false);
        };
        match field {
            VariableField::Control(control) => control.tag = tag,
            VariableField::Data(data) => data.tag = tag,
        }
        self.mark_edited();
        Ok(true)
    }

    /// Get the value of the control field at `index`. `None` if `index` is
    /// out of range or holds a data field.
    pub fn control_field_value_at(&self, index: usize) -> Option<String> {
        self.inner
            .fields()
            .get(index)
            .and_then(VariableField::as_control)
            .map(|field| field.value.clone())
    }

    /// Replace the value of the control field at `index`. Returns `false`
    /// if `index` is out of range or holds a data field. Bumps `version`.
    pub fn set_control_field_value_at(&mut self, index: usize, value: &str) -> bool {
        match self
            .inner
            .fields_mut()
            .get_mut(index)
            .and_then(VariableField::as_control_mut)
        {
            Some(slot) => {
                value.clone_into(&mut slot.value);
                self.mark_edited();
                true
            },
            None => false,
        }
    }

    /// Get the title: 245 `$a`, followed by a space and `$b` when both are
    /// non-empty (pymarc's `Record.title`)
    pub fn title(&self) -> Option<String> {
        self.inner.get_field("245").and_then(title_text)
    }

    /// Get the author: the first 100, 110, or 111 field, checked in that
    /// order, as `format_field()` text (pymarc's `Record.author`)
    pub fn author(&self) -> Option<String> {
        self.first_field_text(&["100", "110", "111"])
    }

    /// Get the ISBN: the first run of digits, hyphens, `x`, and `X` in the
    /// first 020 `$a`, with the hyphens removed (pymarc's `Record.isbn`)
    pub fn isbn(&self) -> Option<String> {
        self.inner
            .get_field("020")
            .and_then(|f| f.get_subfield('a'))
            .and_then(isbn_text)
    }

    /// Get the ISSN: the first 022 `$a` (pymarc's `Record.issn`)
    pub fn issn(&self) -> Option<String> {
        self.inner.issn().map(std::string::ToString::to_string)
    }

    /// Get the ISSN-L: the first 022 `$l` (pymarc's `Record.issnl`)
    pub fn issnl(&self) -> Option<String> {
        self.inner
            .get_field("022")
            .and_then(|f| f.get_subfield('l'))
            .map(str::to_string)
    }

    /// Get the key title: 222 `$a`, followed by a space and `$b` when both
    /// are non-empty (pymarc's `Record.issn_title`)
    pub fn issn_title(&self) -> Option<String> {
        self.inner.get_field("222").and_then(title_text)
    }

    /// Get the `SuDoc` classification: the first 086 field as
    /// `format_field()` text (pymarc's `Record.sudoc`)
    pub fn sudoc(&self) -> Option<String> {
        self.first_field_text(&["086"])
    }

    /// Get the uniform title: the first 130 or 240 field, checked in that
    /// order, as `format_field()` text (pymarc's `Record.uniformtitle`)
    pub fn uniform_title(&self) -> Option<String> {
        self.first_field_text(&["130", "240"])
    }

    /// Get the publisher: `$b` of the first field, in record order, that is
    /// a 260 or a 264 with second indicator `1` (pymarc's `Record.publisher`)
    pub fn publisher(&self) -> Option<String> {
        self.publication_subfield('b')
    }

    /// Get the publication date as cataloged: `$c` of the field `publisher`
    /// reads (pymarc's `Record.pubyear`)
    pub fn pubyear(&self) -> Option<String> {
        self.publication_subfield('c')
    }

    /// Check if this record is a book (record type 'a' + bibliographic level 'm')
    pub fn is_book(&self) -> bool {
        self.inner.is_book()
    }

    /// Check if this record is a serial (bibliographic level 's')
    pub fn is_serial(&self) -> bool {
        self.inner.is_serial()
    }

    /// Check if this record is music (record type 'c' or 'd')
    pub fn is_music(&self) -> bool {
        self.inner.is_music()
    }

    /// Check if this record is audiovisual material (record type 'g')
    pub fn is_audiovisual(&self) -> bool {
        self.inner.is_audiovisual()
    }

    // =========================================================================
    // Query DSL Methods - Advanced field searching beyond pymarc's get_fields()
    // =========================================================================

    /// Get fields matching indicator values.
    ///
    /// This is a convenience method for the common case of filtering by indicators.
    /// For more complex queries, use `fields_matching()` with a `FieldQuery`.
    ///
    /// Args:
    ///     tag: The 3-character field tag to search.
    ///     indicator1: Optional first indicator value (None = match any).
    ///     indicator2: Optional second indicator value (None = match any).
    ///
    /// Returns:
    ///     List of Field objects matching the criteria.
    ///
    /// Example:
    ///     >>> # Find all 650 fields with indicator2='0' (Library of Congress Subject Headings)
    ///     >>> `lcsh_subjects` = `record.fields_by_indicator("650`", indicator2="0")
    ///     >>> for field in `lcsh_subjects`:
    ///     ...     `print(field.get_subfield("a`"))
    #[pyo3(signature = (tag, *, indicator1=None, indicator2=None))]
    pub fn fields_by_indicator(
        &self,
        tag: &str,
        indicator1: Option<&str>,
        indicator2: Option<&str>,
    ) -> PyResult<Vec<PyField>> {
        let ind1 = indicator_filter(indicator1)?;
        let ind2 = indicator_filter(indicator2)?;
        Ok(self
            .inner
            .fields_by_indicator(tag, ind1, ind2)
            .map(|f| PyField { inner: f.clone() })
            .collect())
    }

    /// Get fields within a tag range (inclusive).
    ///
    /// Useful for querying groups of related fields, such as all subject fields
    /// (600-699) or all added entry fields (700-799).
    ///
    /// Args:
    ///     `start_tag`: Start of range (inclusive), e.g., "600".
    ///     `end_tag`: End of range (inclusive), e.g., "699".
    ///
    /// Returns:
    ///     List of Field objects within the tag range.
    ///
    /// Example:
    ///     >>> # Find all subject fields (600-699)
    ///     >>> subjects = `record.fields_in_range("600`", "699")
    ///     >>> for field in subjects:
    ///     ...     print(f"{field.tag}: {`field.get_subfield`('a')}")
    pub fn fields_in_range(&self, start_tag: &str, end_tag: &str) -> Vec<PyField> {
        self.inner
            .fields_in_range(start_tag, end_tag)
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    // =========================================================================
    // Linked field navigation (880 alternate graphic representation)
    // =========================================================================

    /// Find all 880 fields linked to a given field via subfield $6.
    ///
    /// Given a non-880 field that has a $6 linkage subfield, returns all 880
    /// fields whose $6 occurrence number matches. This is the pymarc-compatible
    /// API for navigating alternate graphic representations (Hebrew, Arabic,
    /// CJK, Cyrillic, etc.).
    ///
    /// Args:
    ///     field: A Field object with a $6 linkage subfield.
    ///
    /// Returns:
    ///     List of linked 880 Field objects (empty if no linkage or no match).
    ///
    /// Example:
    ///     >>> f245 = `record.get_fields`('245')\[0\]
    ///     >>> linked = `record.get_linked_fields(f245)`
    ///     >>> if linked:
    ///     ...     print(linked\[0\]\['a'\])
    pub fn get_linked_fields(&self, field: &PyField) -> Vec<PyField> {
        self.inner
            .get_linked_fields(&field.inner)
            .into_iter()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Find the single 880 field linked to a given field via subfield $6.
    ///
    /// Like `get_linked_fields()` but returns only the first match. Use this
    /// when you expect exactly one linked 880 (the common case).
    ///
    /// Args:
    ///     field: A Field object with a $6 linkage subfield.
    ///
    /// Returns:
    ///     The linked 880 Field, or None if no linkage or no match.
    pub fn get_linked_field(&self, field: &PyField) -> Option<PyField> {
        self.inner
            .get_linked_field(&field.inner)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Find the original field linked from a given 880 field.
    ///
    /// Given an 880 field, finds its linked original field by parsing the
    /// tag and occurrence from its $6 subfield.
    ///
    /// Args:
    ///     `field_880`: An 880 Field object.
    ///
    /// Returns:
    ///     The linked original Field, or None.
    pub fn get_original_field(&self, field_880: &PyField) -> Option<PyField> {
        self.inner
            .get_original_field(&field_880.inner)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Get field pairs of original fields with their linked 880 counterparts.
    ///
    /// For a given tag, returns tuples of (`original_field`, `linked_880_or_None`).
    ///
    /// Args:
    ///     tag: The field tag to pair (e.g., '245', '100').
    ///
    /// Returns:
    ///     List of (Field, Optional[Field]) tuples.
    ///
    /// Example:
    ///     >>> for orig, linked in `record.get_field_pairs`('245'):
    ///     ...     print(orig\['a'\])
    ///     ...     if linked:
    ///     ...         print(linked\['a'\])
    pub fn get_field_pairs(&self, tag: &str) -> Vec<(PyField, Option<PyField>)> {
        self.inner
            .get_field_pairs(tag)
            .into_iter()
            .map(|(orig, linked)| {
                (
                    PyField {
                        inner: orig.clone(),
                    },
                    linked.map(|f| PyField { inner: f.clone() }),
                )
            })
            .collect()
    }

    /// Get fields matching a `FieldQuery`.
    ///
    /// This method enables complex field matching using the Query DSL.
    /// A `FieldQuery` can combine tag, indicator, and subfield requirements.
    ///
    /// Args:
    ///     query: A `FieldQuery` object with the matching criteria.
    ///
    /// Returns:
    ///     List of Field objects matching all query criteria.
    ///
    /// Example:
    ///     >>> query = `mrrc.FieldQuery().tag("650").indicator2("0").has_subfield("a`")
    ///     >>> lcsh = `record.fields_matching(query)`
    ///     >>> for field in lcsh:
    ///     ...     `print(field.get_subfield("a`"))
    pub fn fields_matching(&self, query: &crate::query::PyFieldQuery) -> Vec<PyField> {
        self.inner
            .fields_matching(&query.inner)
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get fields matching a `TagRangeQuery`.
    ///
    /// This method finds fields within a tag range that also match indicator
    /// and subfield requirements.
    ///
    /// Args:
    ///     query: A `TagRangeQuery` object with range and filter criteria.
    ///
    /// Returns:
    ///     List of Field objects matching all query criteria.
    ///
    /// Example:
    ///     >>> # Find all 6XX subjects with indicator2='0' (LCSH) that have subfield 'a'
    ///     >>> query = `mrrc.TagRangeQuery("600", "699", indicator2="0", required_subfields=["a"])`
    ///     >>> subjects = `record.fields_matching_range(query)`
    pub fn fields_matching_range(&self, query: &crate::query::PyTagRangeQuery) -> Vec<PyField> {
        self.inner
            .fields_matching_range(&query.inner)
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get fields matching a `SubfieldPatternQuery` (regex matching).
    ///
    /// This method finds fields where a specific subfield's value matches
    /// a regular expression pattern.
    ///
    /// Args:
    ///     query: A `SubfieldPatternQuery` object with tag, subfield, and regex.
    ///
    /// Returns:
    ///     List of Field objects where the subfield matches the pattern.
    ///
    /// Example:
    ///     >>> # Find all ISBN-13s (start with 978 or 979)
    ///     >>> query = mrrc.SubfieldPatternQuery("020", "a", r"^97\[89\]-")
    ///     >>> `isbn13_fields` = `record.fields_matching_pattern(query)`
    pub fn fields_matching_pattern(
        &self,
        query: &crate::query::PySubfieldPatternQuery,
    ) -> Vec<PyField> {
        self.inner
            .fields_matching_pattern(&query.inner)
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get fields matching a `SubfieldValueQuery` (exact or partial string matching).
    ///
    /// This method finds fields where a specific subfield's value matches
    /// a string exactly or as a substring.
    ///
    /// Args:
    ///     query: A `SubfieldValueQuery` object with tag, subfield, value, and match type.
    ///
    /// Returns:
    ///     List of Field objects where the subfield matches the value.
    ///
    /// Example:
    ///     >>> # Find exact subject heading "History"
    ///     >>> query = mrrc.SubfieldValueQuery("650", "a", "History")
    ///     >>> `history_fields` = `record.fields_matching_value(query)`
    ///
    ///     >>> # Find subjects containing "History" anywhere
    ///     >>> query = mrrc.SubfieldValueQuery("650", "a", "History", partial=True)
    ///     >>> related_fields = record.fields_matching_value(query)
    pub fn fields_matching_value(
        &self,
        query: &crate::query::PySubfieldValueQuery,
    ) -> Vec<PyField> {
        self.inner
            .data_fields()
            .filter(|field| query.inner.matches(field))
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// The record as MARC-in-JSON text: `json.dumps(record.as_dict(),
    /// **kwargs)`, as pymarc's `Record.as_json` returns.
    ///
    /// # Example
    /// ```python
    /// json_str = record.as_json()
    /// ```
    #[pyo3(signature = (**kwargs))]
    pub fn as_json(&self, py: Python<'_>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
        record_as_json(py, &self.inner, kwargs)
    }

    /// The record as a MARC-in-JSON dict, `{"leader": ..., "fields":
    /// [...]}`, as pymarc's `Record.as_dict` returns.
    pub fn as_dict(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        record_as_dict(py, &self.inner)
    }

    /// Convert record to MARCXML string
    ///
    /// # Example
    /// ```python
    /// xml_str = record.to_xml()
    /// ```
    pub fn to_xml(&self) -> PyResult<String> {
        use mrrc::marcxml;
        marcxml::record_to_marcxml(&self.inner).map_err(crate::error::marc_error_to_py_err)
    }

    /// Convert record to Dublin Core metadata
    ///
    /// # Returns
    /// A dictionary that maps each of the 15 Dublin Core element names to a
    /// list of values, in the order of `DublinCoreRecord::ELEMENT_NAMES`
    ///
    /// # Example
    /// ```python
    /// dc = record.to_dublin_core()
    /// print(dc['title'])
    /// ```
    pub fn to_dublin_core<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
        let dc = mrrc::dublin_core::record_to_dublin_core(&self.inner)
            .map_err(crate::error::marc_error_to_py_err)?;
        crate::formats::dublin_core_dict(py, &dc)
    }

    /// Convert record to MODS XML format
    ///
    /// MODS (Metadata Object Description Schema) is a more detailed
    /// XML representation than Dublin Core.
    ///
    /// # Example
    /// ```python
    /// mods_xml = record.to_mods()
    /// ```
    pub fn to_mods(&self) -> PyResult<String> {
        use mrrc::mods;
        mods::record_to_mods_xml(&self.inner).map_err(crate::error::marc_error_to_py_err)
    }

    /// Convert record to MARC21 binary format (ISO 2709)
    ///
    /// Returns the record as bytes in MARC21 format following the ISO 2709 standard.
    /// This is the standard MARC binary interchange format used by libraries worldwide.
    ///
    /// # Returns
    /// Bytes object containing the MARC21-encoded record
    ///
    /// # Example
    /// ```python
    /// marc_bytes = record.to_marc21()
    /// with open('record.mrc', 'wb') as f:
    ///     f.write(marc_bytes)
    /// ```
    pub fn to_marc21(&self) -> PyResult<Vec<u8>> {
        use mrrc::MarcWriter;

        let mut buffer = Vec::new();
        let mut writer = MarcWriter::new(&mut buffer);
        writer
            .write_record(&self.inner)
            .map_err(crate::error::marc_error_to_py_err)?;

        Ok(buffer)
    }

    fn __repr__(&self) -> String {
        format!(
            "<Record type={} fields={}>",
            self.inner.leader.record_type,
            self.inner.fields().len()
        )
    }

    /// The record as pymarc's `Record.__str__` writes it: `=LDR  ` and
    /// the leader, then one line per field (`=008  ...`, `=245  10$a...`).
    fn __str__(&self) -> String {
        record_text(&self.inner.leader, self.inner.fields())
    }

    fn __eq__(&self, other: &PyRecord) -> bool {
        self.inner.leader == other.inner.leader && self.inner.fields() == other.inner.fields()
    }

    /// Return an independent deep copy (supports Python's ``copy.deepcopy``).
    /// Generation resets to 0; the clone owns its data with no live handles.
    fn __deepcopy__(&self, _memo: Bound<'_, PyAny>) -> PyRecord {
        PyRecord::from(self.inner.clone())
    }
}

/// Accept a leader assigned from Python: the extension's `Leader`, or the
/// `mrrc.Leader` wrapper, which holds one as `_rust_leader` (so later edits
/// through the wrapper also reach the record).
fn extract_leader(obj: &Bound<'_, PyAny>) -> PyResult<Py<PyLeader>> {
    if let Ok(leader) = obj.cast::<PyLeader>() {
        return Ok(leader.clone().unbind());
    }
    if let Ok(inner) = obj.getattr("_rust_leader")
        && let Ok(leader) = inner.cast::<PyLeader>()
    {
        return Ok(leader.clone().unbind());
    }
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "leader must be a Leader, got {}",
        obj.get_type().name()?
    )))
}

/// Python wrapper for a MARC Authority Record (Type Z)
///
/// Authority records are used to maintain authorized access points (names, subjects, etc.)
/// They use the same ISO 2709 binary format as bibliographic records but are organized
/// by functional role (heading, tracings, notes, etc.).
#[pyclass(module = "mrrc._mrrc", name = "AuthorityRecord")]
pub struct PyAuthorityRecord {
    pub inner: AuthorityRecord,
    /// The `Leader` object the `leader` attribute returns, created on first
    /// access and returned every time after, so edits made through it stay
    /// on the record. Once it exists it is the record's leader; until then
    /// `inner.leader` is. Threads reading `leader` at the same time get the
    /// same object, and reading it needs no mutable borrow of the record.
    leader: PyOnceLock<Py<PyLeader>>,
}

impl std::fmt::Debug for PyAuthorityRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PyAuthorityRecord")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl From<AuthorityRecord> for PyAuthorityRecord {
    fn from(inner: AuthorityRecord) -> Self {
        PyAuthorityRecord {
            inner,
            leader: PyOnceLock::new(),
        }
    }
}

impl PyAuthorityRecord {
    /// Read the record's current leader value. Raises `RuntimeError` if
    /// another thread is changing the `Leader` object at the same time.
    pub(crate) fn with_leader<R>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(&Leader) -> R,
    ) -> PyResult<R> {
        match self.leader.get(py) {
            Some(leader) => Ok(f(&leader.try_borrow(py)?.inner)),
            None => Ok(f(&self.inner.leader)),
        }
    }

    /// The record with its current leader: `inner`, or a copy of it
    /// holding the leader the `leader` attribute returns. Raises
    /// `RuntimeError` as `with_leader` does.
    pub(crate) fn current(
        &self,
        py: Python<'_>,
    ) -> PyResult<std::borrow::Cow<'_, AuthorityRecord>> {
        match self.leader.get(py) {
            Some(leader) => {
                let mut record = self.inner.clone();
                record.leader = leader.try_borrow(py)?.inner.clone();
                Ok(std::borrow::Cow::Owned(record))
            },
            None => Ok(std::borrow::Cow::Borrowed(&self.inner)),
        }
    }
}

#[pymethods]
impl PyAuthorityRecord {
    /// The record leader. The same object is returned on every access, so
    /// edits made through it stay on the record.
    #[getter]
    pub fn leader(&self, py: Python<'_>) -> PyResult<Py<PyLeader>> {
        self.leader
            .get_or_try_init(py, || {
                Py::new(
                    py,
                    PyLeader {
                        inner: self.inner.leader.clone(),
                    },
                )
            })
            .map(|leader| leader.clone_ref(py))
    }

    /// Replace the leader with a `Leader`, which becomes the object the
    /// `leader` attribute returns.
    #[setter]
    pub fn set_leader(&mut self, leader: &Bound<'_, PyAny>) -> PyResult<()> {
        let replacement = PyOnceLock::new();
        // A new lock is empty, so `set` stores the value.
        let _ = replacement.set(leader.py(), extract_leader(leader)?);
        self.leader = replacement;
        Ok(())
    }

    /// Non-fatal errors accumulated while parsing this record. Always
    /// empty in `recovery_mode="strict"`. Populated in `lenient` /
    /// `permissive` with one typed exception per recovered defect.
    #[getter]
    fn errors(&self, py: Python<'_>) -> Vec<Py<PyAny>> {
        self.inner
            .errors
            .iter()
            .map(|e| crate::error::marc_error_to_py_object(py, e))
            .collect()
    }

    /// Get record type (single character)
    pub fn record_type(&self, py: Python<'_>) -> PyResult<String> {
        self.with_leader(py, |leader| leader.record_type.to_string())
    }

    /// Get the main heading (1XX field)
    pub fn heading(&self) -> Option<PyField> {
        self.inner.heading().map(|f| PyField { inner: f.clone() })
    }

    /// Get the heading text (from the main heading field)
    pub fn heading_text(&self) -> Option<String> {
        self.inner
            .heading()
            .and_then(|f| f.get_subfield('a'))
            .map(std::string::ToString::to_string)
    }

    /// Get all see-from tracings (4XX fields)
    pub fn see_from_tracings(&self) -> Vec<PyField> {
        self.inner
            .see_from_tracings()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all see-also-from tracings (5XX fields)
    pub fn see_also_tracings(&self) -> Vec<PyField> {
        self.inner
            .see_also_tracings()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all notes (66X-68X fields)
    pub fn notes(&self) -> Vec<PyField> {
        self.inner
            .notes()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all heading linking entries (7XX fields)
    pub fn linking_entries(&self) -> Vec<PyField> {
        self.inner
            .linking_entries()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get data fields by tag, in record order, or `None` when none match
    pub fn get_fields(&self, tag: &str) -> Option<Vec<PyField>> {
        let fields: Vec<PyField> = self
            .inner
            .get_fields(tag)
            .map(|f| PyField { inner: f.clone() })
            .collect();
        (!fields.is_empty()).then_some(fields)
    }

    /// Get all data fields, in record order
    pub fn fields(&self) -> Vec<PyField> {
        self.inner
            .data_fields()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all control fields as a list of (tag, value) tuples, in record
    /// order
    pub fn control_fields(&self) -> Vec<(String, String)> {
        self.inner
            .control_fields()
            .map(|field| (field.tag.to_string(), field.value.clone()))
            .collect()
    }

    /// Get the first field with a given tag (pymarc compatibility).
    pub fn get_field(&self, tag: &str) -> Option<PyField> {
        self.inner
            .get_field(tag)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Get the first field with a given tag, raising
    /// `mrrc.FieldNotFound` (E105) when the tag is not present.
    pub fn get_field_or_err(&self, tag: &str) -> PyResult<PyField> {
        self.inner
            .get_field_or_err(tag)
            .map(|f| PyField { inner: f.clone() })
            .map_err(crate::error::marc_error_to_py_err)
    }

    /// Get control field by tag
    pub fn get_control_field(&self, tag: &str) -> Option<String> {
        self.inner
            .get_control_field(tag)
            .map(std::string::ToString::to_string)
    }

    /// The record as MARC-in-JSON text, as `Record.as_json(**kwargs)`
    /// returns it. `json_to_record()` reads it as a `Record`.
    #[pyo3(signature = (**kwargs))]
    pub fn as_json(&self, py: Python<'_>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
        record_as_json(py, self.current(py)?.as_ref(), kwargs)
    }

    /// The record as a MARC-in-JSON dict, as `Record.as_dict()` returns it.
    pub fn as_dict(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        record_as_dict(py, self.current(py)?.as_ref())
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "<AuthorityRecord type={} heading={}>",
            self.with_leader(py, |leader| leader.record_type)?,
            self.heading_text().unwrap_or_else(|| "Unknown".to_string())
        ))
    }

    /// The record as pymarc's `Record.__str__` writes it: `=LDR  ` and
    /// the leader, then one line per field (`=008  ...`, `=100  1\$a...`).
    fn __str__(&self, py: Python<'_>) -> PyResult<String> {
        self.with_leader(py, |leader| record_text(leader, self.inner.fields()))
    }
}

/// Python wrapper for a MARC Holdings Record (Type x/y/v/u)
///
/// Holdings records are used to maintain inventory and location information.
/// They use the same ISO 2709 binary format as bibliographic records but organize
/// fields by functional role (locations, enumeration, notes, etc.).
#[pyclass(module = "mrrc._mrrc", name = "HoldingsRecord")]
pub struct PyHoldingsRecord {
    pub inner: HoldingsRecord,
    /// The `Leader` object the `leader` attribute returns, created on first
    /// access and returned every time after, so edits made through it stay
    /// on the record. Once it exists it is the record's leader; until then
    /// `inner.leader` is. Threads reading `leader` at the same time get the
    /// same object, and reading it needs no mutable borrow of the record.
    leader: PyOnceLock<Py<PyLeader>>,
}

impl std::fmt::Debug for PyHoldingsRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PyHoldingsRecord")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl From<HoldingsRecord> for PyHoldingsRecord {
    fn from(inner: HoldingsRecord) -> Self {
        PyHoldingsRecord {
            inner,
            leader: PyOnceLock::new(),
        }
    }
}

impl PyHoldingsRecord {
    /// Read the record's current leader value. Raises `RuntimeError` if
    /// another thread is changing the `Leader` object at the same time.
    pub(crate) fn with_leader<R>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(&Leader) -> R,
    ) -> PyResult<R> {
        match self.leader.get(py) {
            Some(leader) => Ok(f(&leader.try_borrow(py)?.inner)),
            None => Ok(f(&self.inner.leader)),
        }
    }

    /// The record with its current leader: `inner`, or a copy of it
    /// holding the leader the `leader` attribute returns. Raises
    /// `RuntimeError` as `with_leader` does.
    pub(crate) fn current(&self, py: Python<'_>) -> PyResult<std::borrow::Cow<'_, HoldingsRecord>> {
        match self.leader.get(py) {
            Some(leader) => {
                let mut record = self.inner.clone();
                record.leader = leader.try_borrow(py)?.inner.clone();
                Ok(std::borrow::Cow::Owned(record))
            },
            None => Ok(std::borrow::Cow::Borrowed(&self.inner)),
        }
    }
}

#[pymethods]
impl PyHoldingsRecord {
    /// The record leader. The same object is returned on every access, so
    /// edits made through it stay on the record.
    #[getter]
    pub fn leader(&self, py: Python<'_>) -> PyResult<Py<PyLeader>> {
        self.leader
            .get_or_try_init(py, || {
                Py::new(
                    py,
                    PyLeader {
                        inner: self.inner.leader.clone(),
                    },
                )
            })
            .map(|leader| leader.clone_ref(py))
    }

    /// Replace the leader with a `Leader`, which becomes the object the
    /// `leader` attribute returns.
    #[setter]
    pub fn set_leader(&mut self, leader: &Bound<'_, PyAny>) -> PyResult<()> {
        let replacement = PyOnceLock::new();
        // A new lock is empty, so `set` stores the value.
        let _ = replacement.set(leader.py(), extract_leader(leader)?);
        self.leader = replacement;
        Ok(())
    }

    /// Non-fatal errors accumulated while parsing this record. Always
    /// empty in `recovery_mode="strict"`. Populated in `lenient` /
    /// `permissive` with one typed exception per recovered defect.
    #[getter]
    fn errors(&self, py: Python<'_>) -> Vec<Py<PyAny>> {
        self.inner
            .errors
            .iter()
            .map(|e| crate::error::marc_error_to_py_object(py, e))
            .collect()
    }

    /// Get record type (single character: x, y, v, or u)
    pub fn record_type(&self, py: Python<'_>) -> PyResult<String> {
        self.with_leader(py, |leader| leader.record_type.to_string())
    }

    /// Get all location fields (852)
    pub fn locations(&self) -> Vec<PyField> {
        self.inner
            .locations()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all basic captions (853)
    pub fn captions_basic(&self) -> Vec<PyField> {
        self.inner
            .captions_basic()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all supplement captions (854)
    pub fn captions_supplements(&self) -> Vec<PyField> {
        self.inner
            .captions_supplements()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all index captions (855)
    pub fn captions_indexes(&self) -> Vec<PyField> {
        self.inner
            .captions_indexes()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all basic enumeration (863)
    pub fn enumeration_basic(&self) -> Vec<PyField> {
        self.inner
            .enumeration_basic()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all supplement enumeration (864)
    pub fn enumeration_supplements(&self) -> Vec<PyField> {
        self.inner
            .enumeration_supplements()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all index enumeration (865)
    pub fn enumeration_indexes(&self) -> Vec<PyField> {
        self.inner
            .enumeration_indexes()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all basic textual holdings (866)
    pub fn textual_holdings_basic(&self) -> Vec<PyField> {
        self.inner
            .textual_holdings_basic()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all supplement textual holdings (867)
    pub fn textual_holdings_supplements(&self) -> Vec<PyField> {
        self.inner
            .textual_holdings_supplements()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all index textual holdings (868)
    pub fn textual_holdings_indexes(&self) -> Vec<PyField> {
        self.inner
            .textual_holdings_indexes()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get data fields by tag, in record order, or `None` when none match
    pub fn get_fields(&self, tag: &str) -> Option<Vec<PyField>> {
        let fields: Vec<PyField> = self
            .inner
            .get_fields(tag)
            .map(|f| PyField { inner: f.clone() })
            .collect();
        (!fields.is_empty()).then_some(fields)
    }

    /// Get all data fields, in record order
    pub fn fields(&self) -> Vec<PyField> {
        self.inner
            .data_fields()
            .map(|f| PyField { inner: f.clone() })
            .collect()
    }

    /// Get all control fields as a list of (tag, value) tuples, in record
    /// order
    pub fn control_fields(&self) -> Vec<(String, String)> {
        self.inner
            .control_fields()
            .map(|field| (field.tag.to_string(), field.value.clone()))
            .collect()
    }

    /// Get the first field with a given tag (pymarc compatibility).
    pub fn get_field(&self, tag: &str) -> Option<PyField> {
        self.inner
            .get_field(tag)
            .map(|f| PyField { inner: f.clone() })
    }

    /// Get the first field with a given tag, raising
    /// `mrrc.FieldNotFound` (E105) when the tag is not present.
    pub fn get_field_or_err(&self, tag: &str) -> PyResult<PyField> {
        self.inner
            .get_field_or_err(tag)
            .map(|f| PyField { inner: f.clone() })
            .map_err(crate::error::marc_error_to_py_err)
    }

    /// Get control field by tag
    pub fn get_control_field(&self, tag: &str) -> Option<String> {
        self.inner
            .get_control_field(tag)
            .map(std::string::ToString::to_string)
    }

    /// The record as MARC-in-JSON text, as `Record.as_json(**kwargs)`
    /// returns it. `json_to_record()` reads it as a `Record`.
    #[pyo3(signature = (**kwargs))]
    pub fn as_json(&self, py: Python<'_>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<String> {
        record_as_json(py, self.current(py)?.as_ref(), kwargs)
    }

    /// The record as a MARC-in-JSON dict, as `Record.as_dict()` returns it.
    pub fn as_dict(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        record_as_dict(py, self.current(py)?.as_ref())
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "<HoldingsRecord type={} locations={}>",
            self.with_leader(py, |leader| leader.record_type)?,
            self.locations().len()
        ))
    }

    /// The record as pymarc's `Record.__str__` writes it: `=LDR  ` and
    /// the leader, then one line per field (`=008  ...`, `=852  0\$a...`).
    fn __str__(&self, py: Python<'_>) -> PyResult<String> {
        self.with_leader(py, |leader| record_text(leader, self.inner.fields()))
    }
}
