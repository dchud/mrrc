//! MARC-in-JSON serialization and deserialization of MARC records.
//!
//! MARC-in-JSON is the JSON form of a MARC record proposed by Ross Singer
//! ([A proposal to serialize MARC in JSON](https://web.archive.org/web/20151112001548/http://dilettantes.code4lib.org/blog/2010/09/a-proposal-to-serialize-marc-in-json)),
//! and the form pymarc, ruby-marc, marc4j, and Perl's `MARC::File::MiJ` read
//! and write. A record is an object holding the leader and a list of fields
//! in record order:
//!
//! ```text
//! {"leader":"00000nam a2200000 a 4500","fields":[{"001":"12345"},
//!  {"245":{"ind1":"1","ind2":"0","subfields":[{"a":"Title"},{"c":"Author"}]}}]}
//! ```
//!
//! A control field is an object mapping its tag to its value. A data field
//! is an object mapping its tag to its indicators and its subfields; the
//! subfields are a list of one-key objects in field order, so the order of
//! subfields and every repeated subfield code are kept.
//!
//! [`record_to_json`] writes a record as pymarc's `JSONWriter` writes each
//! record: without whitespace, and with every character outside printable
//! ASCII written as a `\uXXXX` escape. [`json_to_record`] reads one record;
//! [`json_to_records`] reads a list of records, or one record, as pymarc's
//! `JSONReader` does.
//!
//! With serde, [`Record`], [`AuthorityRecord`], and [`HoldingsRecord`]
//! serialize and deserialize as MARC-in-JSON, and so do their parts: a
//! [`VariableField`], [`Field`], or [`ControlField`] as the field's object
//! above (`{"001":"12345"}`), a [`Subfield`] as its one-key object
//! (`{"a":"Title"}`), and a [`Leader`] as its 24-character string.
//! [`record_to_json`] and [`json_to_record`] use the same implementation.
//!
//! # Examples
//!
//! ```
//! use mrrc::{Record, Field, Leader, json};
//!
//! let mut record = Record::new(Leader::default());
//! record.add_control_field("001", "12345");
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! field.add_subfield('a', "Second title".to_string());
//! record.add_field(field);
//!
//! let text = json::record_to_json(&record)?;
//! assert!(text.starts_with(r#"{"leader":"00000nam a2200000   4500","fields":[{"001":"12345"}"#));
//!
//! let restored = json::json_to_record(&text)?;
//! assert_eq!(restored.fields(), record.fields());
//! # Ok::<(), mrrc::MarcError>(())
//! ```

use crate::authority_record::AuthorityRecord;
use crate::error::{MarcError, Result};
use crate::holdings_record::HoldingsRecord;
use crate::iso2709::ParseContext;
use crate::leader::Leader;
use crate::marc_record::{MarcRecord, sealed::FieldStorage};
use crate::record::{ControlField, Field, Record, Subfield, VariableField};
use crate::tag::Tag;
use serde::Deserialize;
use serde::de::{
    self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Unexpected, Visitor,
};
use serde::ser::{self, Serialize, SerializeMap, Serializer};
use smallvec::SmallVec;
use std::cell::Cell;
use std::fmt;

/// Write a record as MARC-in-JSON.
///
/// Takes any record type: a bibliographic [`Record`], an
/// [`AuthorityRecord`], or a [`HoldingsRecord`]. The text is what pymarc's
/// `JSONWriter` writes for the record, and what Python's
/// `json.dumps(record.as_dict(), separators=(",", ":"))` returns: no
/// whitespace, and every character outside printable ASCII written as a
/// `\uXXXX` escape (a pair of them for a character outside the Basic
/// Multilingual Plane).
///
/// It is the record's [`Serialize`] output, written with that escaping:
/// `serde_json::to_string(&record)` gives the same JSON, with characters
/// outside ASCII written as UTF-8 instead of escaped.
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, json};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "Café".to_string());
/// record.add_field(field);
///
/// assert_eq!(
///     json::record_to_json(&record)?,
///     r#"{"leader":"00000nam a2200000   4500","fields":[{"245":{"ind1":"1","ind2":"0","subfields":[{"a":"Caf\u00e9"}]}}]}"#
/// );
/// # Ok::<(), mrrc::MarcError>(())
/// ```
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) for a leader that cannot be
/// written: a character that is not ASCII, or a length or count too large
/// for its digits. [`json_to_record`] would refuse it.
pub fn record_to_json<R: MarcRecord>(record: &R) -> Result<String> {
    record_to_json_with_separators(record, ",", ":")
}

/// Write a record as MARC-in-JSON with `item_separator` between the items
/// of every list and object and `key_separator` between each key and its
/// value, as Python's `json.dumps(record.as_dict(), separators=(item_separator,
/// key_separator))` does.
///
/// The Python bindings use this for `as_json()`, whose default separators
/// are `", "` and `": "`.
///
/// # Errors
///
/// As [`record_to_json`].
#[doc(hidden)]
pub fn record_to_json_with_separators<R: MarcRecord>(
    record: &R,
    item_separator: &str,
    key_separator: &str,
) -> Result<String> {
    // A leader the JSON reader would reject is refused, as the other
    // writers refuse it.
    record.leader().writer_bytes()?;
    Ok(match (item_separator, key_separator) {
        (",", ":") => write_record(record, Compact),
        (", ", ": ") => write_record(record, Spaced),
        (item, key) => write_record(record, OtherSeparators { item, key }),
    })
}

/// Write a record with an [`AsciiJsonWriter`] that uses `separators`.
fn write_record<R: MarcRecord, S: Separators>(record: &R, separators: S) -> String {
    let mut writer = AsciiJsonWriter {
        out: String::with_capacity(64 + 64 * record.fields().len()),
        separators,
    };
    // A record serializes to maps with string keys, lists, and strings,
    // which the writer supports, so writing it does not return an error.
    serialize_record(record, &mut writer).unwrap_or_default();
    writer.out
}

/// The separators a JSON writer puts between items and between a key and
/// its value. The two pairs the writer is used with most are types of their
/// own, so their separators are constants in the compiled writer.
trait Separators {
    /// The separator between the items of a list or object.
    fn item(&self) -> &str;
    /// The separator between a key and its value.
    fn key(&self) -> &str;
}

/// `","` and `":"`, as pymarc's `JSONWriter` writes.
struct Compact;

impl Separators for Compact {
    #[inline]
    fn item(&self) -> &'static str {
        ","
    }

    #[inline]
    fn key(&self) -> &'static str {
        ":"
    }
}

/// `", "` and `": "`, as Python's `json.dumps` writes by default.
struct Spaced;

impl Separators for Spaced {
    #[inline]
    fn item(&self) -> &'static str {
        ", "
    }

    #[inline]
    fn key(&self) -> &'static str {
        ": "
    }
}

/// Any other separators.
struct OtherSeparators<'a> {
    item: &'a str,
    key: &'a str,
}

impl Separators for OtherSeparators<'_> {
    #[inline]
    fn item(&self) -> &str {
        self.item
    }

    #[inline]
    fn key(&self) -> &str {
        self.key
    }
}

/// A serde serializer that writes JSON as Python's `json.dumps` does with
/// `ensure_ascii=True` and the given separators. It writes the maps with
/// string keys, lists, and strings that a record serializes to; any other
/// value is an [`UnsupportedValue`] error.
struct AsciiJsonWriter<S> {
    out: String,
    separators: S,
}

/// The error for a value that is not part of MARC-in-JSON.
#[derive(Debug)]
struct UnsupportedValue(String);

impl fmt::Display for UnsupportedValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UnsupportedValue {}

impl ser::Error for UnsupportedValue {
    fn custom<T: fmt::Display>(message: T) -> Self {
        UnsupportedValue(message.to_string())
    }
}

/// An [`UnsupportedValue`] error for a value of `kind`.
fn unsupported<T>(kind: &str) -> std::result::Result<T, UnsupportedValue> {
    Err(UnsupportedValue(format!(
        "{kind} is not part of MARC-in-JSON"
    )))
}

impl<'w, S: Separators> Serializer for &'w mut AsciiJsonWriter<S> {
    type Ok = ();
    type Error = UnsupportedValue;
    type SerializeSeq = Compound<'w, S>;
    type SerializeTuple = ser::Impossible<(), UnsupportedValue>;
    type SerializeTupleStruct = ser::Impossible<(), UnsupportedValue>;
    type SerializeTupleVariant = ser::Impossible<(), UnsupportedValue>;
    type SerializeMap = Compound<'w, S>;
    type SerializeStruct = ser::Impossible<(), UnsupportedValue>;
    type SerializeStructVariant = ser::Impossible<(), UnsupportedValue>;

    #[inline]
    fn serialize_str(self, value: &str) -> std::result::Result<(), UnsupportedValue> {
        write_string(&mut self.out, value);
        Ok(())
    }

    #[inline]
    fn serialize_char(self, value: char) -> std::result::Result<(), UnsupportedValue> {
        let mut buf = [0u8; 4];
        self.serialize_str(value.encode_utf8(&mut buf))
    }

    #[inline]
    fn serialize_seq(
        self,
        _len: Option<usize>,
    ) -> std::result::Result<Compound<'w, S>, UnsupportedValue> {
        self.out.push('[');
        Ok(Compound {
            writer: self,
            first: true,
        })
    }

    #[inline]
    fn serialize_map(
        self,
        _len: Option<usize>,
    ) -> std::result::Result<Compound<'w, S>, UnsupportedValue> {
        self.out.push('{');
        Ok(Compound {
            writer: self,
            first: true,
        })
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        value.serialize(self)
    }

    fn serialize_bool(self, _value: bool) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a boolean")
    }

    fn serialize_i8(self, _value: i8) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_i16(self, _value: i16) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_i32(self, _value: i32) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_i64(self, _value: i64) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_u8(self, _value: u8) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_u16(self, _value: u16) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_u32(self, _value: u32) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_u64(self, _value: u64) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_f32(self, _value: f32) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_f64(self, _value: f64) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a number")
    }

    fn serialize_bytes(self, _value: &[u8]) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a byte string")
    }

    fn serialize_none(self) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a missing value")
    }

    fn serialize_some<T: ?Sized + Serialize>(
        self,
        _value: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        unsupported("an optional value")
    }

    fn serialize_unit(self) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a unit value")
    }

    fn serialize_unit_struct(
        self,
        _name: &'static str,
    ) -> std::result::Result<(), UnsupportedValue> {
        unsupported("a unit struct")
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
    ) -> std::result::Result<(), UnsupportedValue> {
        unsupported("an enum value")
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        unsupported("an enum value")
    }

    fn serialize_tuple(
        self,
        _len: usize,
    ) -> std::result::Result<Self::SerializeTuple, UnsupportedValue> {
        unsupported("a tuple")
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> std::result::Result<Self::SerializeTupleStruct, UnsupportedValue> {
        unsupported("a tuple struct")
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> std::result::Result<Self::SerializeTupleVariant, UnsupportedValue> {
        unsupported("an enum value")
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> std::result::Result<Self::SerializeStruct, UnsupportedValue> {
        unsupported("a struct")
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> std::result::Result<Self::SerializeStructVariant, UnsupportedValue> {
        unsupported("an enum value")
    }
}

/// A list or map being written by an [`AsciiJsonWriter`].
struct Compound<'w, S> {
    writer: &'w mut AsciiJsonWriter<S>,
    first: bool,
}

impl<S: Separators> Compound<'_, S> {
    /// Write the item separator before every item but the first.
    #[inline]
    fn separate(&mut self) {
        if self.first {
            self.first = false;
        } else {
            self.writer.out.push_str(self.writer.separators.item());
        }
    }
}

impl<S: Separators> ser::SerializeSeq for Compound<'_, S> {
    type Ok = ();
    type Error = UnsupportedValue;

    #[inline]
    fn serialize_element<T: ?Sized + Serialize>(
        &mut self,
        value: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        self.separate();
        value.serialize(&mut *self.writer)
    }

    #[inline]
    fn end(self) -> std::result::Result<(), UnsupportedValue> {
        self.writer.out.push(']');
        Ok(())
    }
}

impl<S: Separators> ser::SerializeMap for Compound<'_, S> {
    type Ok = ();
    type Error = UnsupportedValue;

    #[inline]
    fn serialize_key<T: ?Sized + Serialize>(
        &mut self,
        key: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        self.separate();
        key.serialize(&mut *self.writer)
    }

    #[inline]
    fn serialize_value<T: ?Sized + Serialize>(
        &mut self,
        value: &T,
    ) -> std::result::Result<(), UnsupportedValue> {
        self.writer.out.push_str(self.writer.separators.key());
        value.serialize(&mut *self.writer)
    }

    #[inline]
    fn end(self) -> std::result::Result<(), UnsupportedValue> {
        self.writer.out.push('}');
        Ok(())
    }
}

/// Write `text` as a JSON string, escaped as Python's `json.dumps` escapes
/// it by default (`ensure_ascii=True`): printable ASCII other than `"` and
/// `\` is written as is; `"`, `\`, backspace, form feed, newline, carriage
/// return, and tab get their two-character escapes; every other character
/// is written as `\u` and four lowercase hexadecimal digits, or as two such
/// escapes (a UTF-16 surrogate pair) for a character above U+FFFF.
#[inline]
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    let bytes = text.as_bytes();
    // Most strings need no escapes. Counting the bytes that do, rather
    // than stopping at the first one, lets the count run on several bytes at
    // a time.
    if bytes
        .iter()
        .map(|&byte| usize::from(needs_escape(byte)))
        .sum::<usize>()
        == 0
    {
        out.push_str(text);
        out.push('"');
        return;
    }
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if !needs_escape(bytes[index]) {
            index += 1;
            continue;
        }
        // `index` is on a character boundary: everything before it is
        // ASCII or a whole character.
        out.push_str(&text[start..index]);
        let Some(c) = text[index..].chars().next() else {
            break;
        };
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.extend(unicode_escape(*unit).map(char::from));
                }
            },
        }
        index += c.len_utf8();
        start = index;
    }
    out.push_str(&text[start..]);
    out.push('"');
}

/// Whether `write_string` writes `byte` as an escape rather than as itself:
/// `"`, `\`, and bytes outside printable ASCII.
#[inline]
fn needs_escape(byte: u8) -> bool {
    !(0x20..0x7f).contains(&byte) || byte == b'"' || byte == b'\\'
}

/// `\u` and the four lowercase hexadecimal digits of `unit`.
fn unicode_escape(unit: u16) -> [u8; 6] {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |shift: u16| HEX_DIGITS[usize::from((unit >> shift) & 0xf)];
    [b'\\', b'u', digit(12), digit(8), digit(4), digit(0)]
}

/// Serialize a record as a MARC-in-JSON object: its leader and its fields,
/// in record order.
#[inline]
fn serialize_record<R: MarcRecord, S: Serializer>(
    record: &R,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(2))?;
    map.serialize_entry("leader", record.leader())?;
    map.serialize_entry("fields", record.fields())?;
    map.end()
}

/// A record serializes as MARC-in-JSON, as [`record_to_json`] writes it.
impl Serialize for Record {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serialize_record(self, serializer)
    }
}

/// An authority record serializes as MARC-in-JSON, as [`record_to_json`]
/// writes it.
impl Serialize for AuthorityRecord {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serialize_record(self, serializer)
    }
}

/// A holdings record serializes as MARC-in-JSON, as [`record_to_json`]
/// writes it.
impl Serialize for HoldingsRecord {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serialize_record(self, serializer)
    }
}

/// A leader serializes as its 24-character string. A leader with a
/// character that is not ASCII, or a length or count too large for its
/// digits, is an error, as [`record_to_json`] refuses it.
impl Serialize for Leader {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self.iso2709_bytes() {
            // The bytes are ASCII, so they are UTF-8.
            Ok(text) => serializer.serialize_str(std::str::from_utf8(&text).unwrap_or_default()),
            Err(message) => Err(serde::ser::Error::custom(message)),
        }
    }
}

/// A field serializes as a MARC-in-JSON field object: `{"001": "value"}`
/// for a control field, `{"245": {"ind1": ..., "ind2": ..., "subfields":
/// [...]}}` for a data field.
impl Serialize for VariableField {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            VariableField::Control(field) => field.serialize(serializer),
            VariableField::Data(field) => field.serialize(serializer),
        }
    }
}

/// A control field serializes as a MARC-in-JSON field object, `{"001":
/// "value"}`.
impl Serialize for ControlField {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(self.tag.as_str(), &self.value)?;
        map.end()
    }
}

/// A data field serializes as a MARC-in-JSON field object, `{"245":
/// {"ind1": "1", "ind2": "0", "subfields": [{"a": "Title"}]}}`.
impl Serialize for Field {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(self.tag.as_str(), &DataFieldBody(self))?;
        map.end()
    }
}

/// A data field's indicators and subfields: the value of its field object.
struct DataFieldBody<'a>(&'a Field);

impl Serialize for DataFieldBody<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("ind1", &self.0.indicator1)?;
        map.serialize_entry("ind2", &self.0.indicator2)?;
        map.serialize_entry("subfields", self.0.subfields.as_slice())?;
        map.end()
    }
}

/// A subfield serializes as a MARC-in-JSON subfield object, `{"a":
/// "value"}`.
impl Serialize for Subfield {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut code = [0u8; 4];
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(self.code.encode_utf8(&mut code), &self.value)?;
        map.end()
    }
}

/// Read one MARC-in-JSON record.
///
/// `json` is a single record object, such as [`record_to_json`] or pymarc's
/// `Record.as_json()` writes, with any whitespace or indentation. The
/// record's fields keep their order, and each data field keeps its
/// subfields in order, repeated codes included. A field written as a string
/// is read as a control field, and a field written as an object as a data
/// field.
///
/// As pymarc's `JSONReader` does, the reader accepts control characters
/// inside strings, ignores keys other than `leader` and `fields` in the
/// record object and other than `ind1`, `ind2`, and `subfields` in a data
/// field, and keeps the last value of a key that appears twice.
///
/// # Examples
///
/// ```
/// use mrrc::json;
///
/// let record = json::json_to_record(
///     r#"{"leader": "00000nam a2200000   4500",
///         "fields": [{"001": "12345"},
///                    {"650": {"ind1": " ", "ind2": "0",
///                             "subfields": [{"a": "Cats"}, {"x": "History"}, {"x": "Folklore"}]}}]}"#,
/// )?;
/// assert_eq!(record.get_control_field("001"), Some("12345"));
/// let subject = record.get_field("650").unwrap();
/// assert_eq!(subject.get_subfield_values('x'), ["History", "Folklore"]);
/// # Ok::<(), mrrc::MarcError>(())
/// ```
///
/// # Errors
///
/// Returns [`MarcError::JsonError`] if `json` is not JSON, or is not a
/// MARC-in-JSON record object: a missing `leader` or `fields`, a field
/// object without exactly one key, a value of the wrong JSON type, an
/// indicator or subfield code that is not exactly one character, or a
/// subfield object without exactly one key. Returns
/// [`MarcError::InvalidLeader`] (or another leader error) if the leader is
/// not 24 characters or does not parse.
pub fn json_to_record(json: &str) -> Result<Record> {
    let progress = Progress::default();
    let raw = parse_lenient(json, &progress, |deserializer, progress| {
        deserializer.deserialize_map(RecordVisitor { progress })
    })?;
    let mut ctx = ParseContext::new();
    raw.into_record(&mut ctx)
}

/// Read a list of MARC-in-JSON records, or a single record.
///
/// `json` is a JSON array of record objects, such as pymarc's `JSONWriter`
/// writes, or one record object, which is read as a list of one record, as
/// pymarc's `JSONReader` reads it. Each record is read as
/// [`json_to_record`] reads it.
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Leader, json};
///
/// let mut first = Record::new(Leader::default());
/// first.add_control_field("001", "1");
/// let mut second = Record::new(Leader::default());
/// second.add_control_field("001", "2");
/// let text = format!("[{},{}]", json::record_to_json(&first)?, json::record_to_json(&second)?);
///
/// let records = json::json_to_records(&text)?;
/// assert_eq!(records.len(), 2);
/// assert_eq!(records[1].get_control_field("001"), Some("2"));
/// # Ok::<(), mrrc::MarcError>(())
/// ```
///
/// # Errors
///
/// Returns [`MarcError::JsonError`] if `json` is not JSON, is neither an
/// array nor an object, or holds an element that is not a MARC-in-JSON
/// record, and the errors of [`json_to_record`] for a record's leader. The
/// error's `record_index` is the 1-based position of the record in the
/// array.
pub fn json_to_records(json: &str) -> Result<Vec<Record>> {
    let progress = Progress::default();
    let raws = parse_lenient(json, &progress, |deserializer, progress| {
        deserializer.deserialize_any(DocumentVisitor { progress })
    })?;
    let mut ctx = ParseContext::new();
    raws.into_iter()
        .map(|raw| raw.into_record(&mut ctx))
        .collect()
}

/// Parse `json` with `parse`, accepting control characters inside strings
/// as Python's `json.loads(strict=False)` does.
///
/// A JSON parser rejects a control character (U+0000 to U+001F) inside a
/// string. When the first parse fails with a syntax error and `json` has
/// such characters inside strings, they are replaced with `\u00XX` escapes
/// and the text is parsed again; the position in an error from that second
/// parse is given in terms of the original text.
fn parse_lenient<'p, T>(
    json: &str,
    progress: &'p Progress,
    parse: impl Fn(
        &mut serde_json::Deserializer<serde_json::de::StrRead<'_>>,
        &'p Progress,
    ) -> std::result::Result<T, serde_json::Error>,
) -> Result<T> {
    let run = |text: &str| {
        progress.reset();
        let mut deserializer = serde_json::Deserializer::from_str(text);
        let value = parse(&mut deserializer, progress)?;
        deserializer.end()?;
        Ok::<T, serde_json::Error>(value)
    };
    let error = match run(json) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    if error.is_syntax()
        && let Some(escaped) = EscapedText::new(json)
    {
        return run(&escaped.text).map_err(|error| progress.error(escaped.relocate(&error, json)));
    }
    Err(progress.error(error))
}

/// `json` with the control characters inside its strings replaced by
/// `\u00XX` escapes.
struct EscapedText {
    text: String,
    /// The offset in `text` of each inserted escape, in order.
    escapes: Vec<usize>,
}

/// The number of bytes an escape adds: one control character becomes the
/// six characters `\u00XX`.
const ESCAPE_GROWTH: usize = 5;

impl EscapedText {
    /// Escape the control characters inside the strings of `json`, or
    /// return `None` if it has none.
    fn new(json: &str) -> Option<Self> {
        let mut text = String::new();
        let mut escapes = Vec::new();
        let mut copied = 0;
        let mut in_string = false;
        let mut after_backslash = false;
        for (index, byte) in json.bytes().enumerate() {
            if !in_string {
                in_string = byte == b'"';
            } else if after_backslash {
                after_backslash = false;
            } else if byte == b'\\' {
                after_backslash = true;
            } else if byte == b'"' {
                in_string = false;
            } else if byte < 0x20 {
                text.push_str(&json[copied..index]);
                escapes.push(text.len());
                text.extend(unicode_escape(u16::from(byte)).map(char::from));
                copied = index + 1;
            }
        }
        if escapes.is_empty() {
            return None;
        }
        text.push_str(&json[copied..]);
        Some(EscapedText { text, escapes })
    }

    /// `error`, from parsing the escaped text, with its line and column
    /// moved to the same place in `original`.
    fn relocate(&self, error: &serde_json::Error, original: &str) -> serde_json::Error {
        if error.line() == 0 {
            return de::Error::custom(error.to_string());
        }
        let escaped_offset = offset_of(&self.text, error.line(), error.column());
        let (line, column) = line_and_column(original, self.original_offset(escaped_offset));
        let message = error.to_string();
        let suffix = format!(" at line {} column {}", error.line(), error.column());
        let message = message.strip_suffix(&suffix).unwrap_or(&message);
        de::Error::custom(format!("{message} at line {line} column {column}"))
    }

    /// The offset in the original text of `escaped_offset` in the escaped
    /// text. An offset inside an escape maps to its control character.
    fn original_offset(&self, escaped_offset: usize) -> usize {
        let mut shift = 0;
        for &escape in &self.escapes {
            if escaped_offset < escape {
                break;
            }
            if escaped_offset <= escape + ESCAPE_GROWTH {
                return escape - shift;
            }
            shift += ESCAPE_GROWTH;
        }
        escaped_offset - shift
    }
}

/// The byte offset of `line` (1-based) and `column` in `text`, as
/// `serde_json` counts them: the column is the number of bytes from the
/// start of the line.
fn offset_of(text: &str, line: usize, column: usize) -> usize {
    let line_start = if line <= 1 {
        0
    } else {
        text.bytes()
            .enumerate()
            .filter(|&(_, byte)| byte == b'\n')
            .nth(line - 2)
            .map_or(text.len(), |(index, _)| index + 1)
    };
    (line_start + column).min(text.len())
}

/// The line (1-based) and column of byte `offset` in `text`, as
/// `serde_json` counts them.
fn line_and_column(text: &str, offset: usize) -> (usize, usize) {
    let before = &text.as_bytes()[..offset.min(text.len())];
    let line_start = before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1);
    let line = before.split(|&byte| byte == b'\n').count();
    (line, before.len() - line_start)
}

/// Which record the parser is in, for the `record_index` of an error.
#[derive(Default)]
struct Progress {
    /// The number of record objects started.
    started: Cell<usize>,
    /// Whether the parser is inside a record object.
    open: Cell<bool>,
}

impl Progress {
    fn reset(&self) {
        self.started.set(0);
        self.open.set(false);
    }

    fn begin(&self) {
        self.started.set(self.started.get() + 1);
        self.open.set(true);
    }

    fn end(&self) {
        self.open.set(false);
    }

    /// A [`MarcError::JsonError`] for `cause`, carrying the 1-based index
    /// of the record being read when it occurred.
    fn error(&self, cause: serde_json::Error) -> MarcError {
        MarcError::JsonError {
            cause,
            record_index: self.open.get().then(|| self.started.get()),
            byte_offset: None,
            source_name: None,
        }
    }
}

/// A record as read, before its leader is parsed.
struct RawRecord {
    leader: String,
    fields: Vec<VariableField>,
}

impl RawRecord {
    /// The record, with its leader parsed. `ctx` counts the records for the
    /// `record_index` of a leader error.
    fn into_record(self, ctx: &mut ParseContext) -> Result<Record> {
        self.into_marc_record(ctx, Record::new)
    }

    /// The record, of the type `new` makes from a leader, with its leader
    /// parsed.
    fn into_marc_record<R: FieldStorage>(
        self,
        ctx: &mut ParseContext,
        new: impl FnOnce(Leader) -> R,
    ) -> Result<R> {
        ctx.begin_record();
        let leader = parse_leader(&self.leader).map_err(|e| e.with_position(ctx))?;
        let mut record = new(leader);
        *record.storage_mut() = self.fields;
        Ok(record)
    }
}

/// Parse a MARC-in-JSON leader: 24 ASCII characters.
fn parse_leader(text: &str) -> Result<Leader> {
    if text.len() != 24 || !text.is_ascii() {
        return Err(MarcError::leader_msg(format!(
            "leader must be 24 ASCII characters, got {text:?}"
        )));
    }
    Leader::from_text(text)
}

/// Read one record object with `deserializer`, as a record of the type
/// `new` makes from a leader.
fn deserialize_record<'de, D: Deserializer<'de>, R: FieldStorage>(
    deserializer: D,
    new: impl FnOnce(Leader) -> R,
) -> std::result::Result<R, D::Error> {
    let progress = Progress::default();
    deserializer
        .deserialize_map(RecordVisitor {
            progress: &progress,
        })?
        .into_marc_record(&mut ParseContext::new(), new)
        .map_err(de::Error::custom)
}

/// A record deserializes from a MARC-in-JSON record object, as
/// [`json_to_record`] reads it. A leader that is not 24 characters or does
/// not parse is an error with the [`MarcError`] message.
impl<'de> Deserialize<'de> for Record {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserialize_record(deserializer, Record::new)
    }
}

/// An authority record deserializes from a MARC-in-JSON record object, as a
/// [`Record`] does.
impl<'de> Deserialize<'de> for AuthorityRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserialize_record(deserializer, AuthorityRecord::new)
    }
}

/// A holdings record deserializes from a MARC-in-JSON record object, as a
/// [`Record`] does.
impl<'de> Deserialize<'de> for HoldingsRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserialize_record(deserializer, HoldingsRecord::new)
    }
}

/// A leader deserializes from its 24-character string.
impl<'de> Deserialize<'de> for Leader {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct LeaderVisitor;
        impl Visitor<'_> for LeaderVisitor {
            type Value = Leader;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a 24-character leader")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> std::result::Result<Leader, E> {
                parse_leader(text).map_err(E::custom)
            }
        }
        deserializer.deserialize_str(LeaderVisitor)
    }
}

/// A field deserializes from a MARC-in-JSON field object: a string value
/// makes a control field and an object value a data field.
impl<'de> Deserialize<'de> for VariableField {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        FieldSeed.deserialize(deserializer)
    }
}

/// A control field deserializes from a MARC-in-JSON field object whose
/// value is a string, `{"001": "value"}`.
impl<'de> Deserialize<'de> for ControlField {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        match FieldSeed.deserialize(deserializer)? {
            VariableField::Control(field) => Ok(field),
            VariableField::Data(_) => Err(de::Error::invalid_type(
                Unexpected::Map,
                &"a control field value (a string)",
            )),
        }
    }
}

/// A data field deserializes from a MARC-in-JSON field object whose value
/// is an object, `{"245": {"ind1": ..., "ind2": ..., "subfields": [...]}}`.
impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        match FieldSeed.deserialize(deserializer)? {
            VariableField::Data(field) => Ok(field),
            VariableField::Control(field) => Err(de::Error::invalid_type(
                Unexpected::Str(&field.value),
                &"a data field object",
            )),
        }
    }
}

/// A subfield deserializes from a MARC-in-JSON subfield object, `{"a":
/// "value"}`.
impl<'de> Deserialize<'de> for Subfield {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        SubfieldSeed.deserialize(deserializer)
    }
}

/// Reads a JSON array of record objects, or a single record object.
struct DocumentVisitor<'p> {
    progress: &'p Progress,
}

impl<'de> Visitor<'de> for DocumentVisitor<'_> {
    type Value = Vec<RawRecord>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of MARC-in-JSON record objects, or one record object")
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut records = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(record) = seq.next_element_seed(RecordSeed {
            progress: self.progress,
        })? {
            records.push(record);
        }
        Ok(records)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> std::result::Result<Self::Value, A::Error> {
        RecordVisitor {
            progress: self.progress,
        }
        .visit_map(map)
        .map(|record| vec![record])
    }
}

/// Reads one record object, as an element of an array.
struct RecordSeed<'p> {
    progress: &'p Progress,
}

impl<'de> DeserializeSeed<'de> for RecordSeed<'_> {
    type Value = RawRecord;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_map(RecordVisitor {
            progress: self.progress,
        })
    }
}

/// Reads a record object: `{"leader": ..., "fields": [...]}`.
struct RecordVisitor<'p> {
    progress: &'p Progress,
}

impl<'de> Visitor<'de> for RecordVisitor<'_> {
    type Value = RawRecord;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a MARC-in-JSON record object")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        self.progress.begin();
        let mut leader = None;
        let mut fields = None;
        while let Some(key) = map.next_key::<RecordKey>()? {
            match key {
                RecordKey::Leader => leader = Some(map.next_value::<String>()?),
                RecordKey::Fields => fields = Some(map.next_value_seed(FieldsSeed)?),
                RecordKey::Other => {
                    map.next_value::<IgnoredAny>()?;
                },
            }
        }
        let leader = leader.ok_or_else(|| de::Error::missing_field("leader"))?;
        let fields = fields.ok_or_else(|| de::Error::missing_field("fields"))?;
        self.progress.end();
        Ok(RawRecord { leader, fields })
    }
}

/// A key of a record object.
enum RecordKey {
    Leader,
    Fields,
    Other,
}

impl<'de> de::Deserialize<'de> for RecordKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = RecordKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a record key")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> std::result::Result<RecordKey, E> {
                Ok(match key {
                    "leader" => RecordKey::Leader,
                    "fields" => RecordKey::Fields,
                    _ => RecordKey::Other,
                })
            }
        }
        deserializer.deserialize_identifier(KeyVisitor)
    }
}

/// Reads a record's `fields` list.
struct FieldsSeed;

impl<'de> DeserializeSeed<'de> for FieldsSeed {
    type Value = Vec<VariableField>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for FieldsSeed {
    type Value = Vec<VariableField>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of field objects")
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut fields = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(field) = seq.next_element_seed(FieldSeed)? {
            fields.push(field);
        }
        Ok(fields)
    }
}

/// Reads a field object: `{"001": "value"}` or `{"245": {...}}`.
struct FieldSeed;

impl<'de> DeserializeSeed<'de> for FieldSeed {
    type Value = VariableField;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for FieldSeed {
    type Value = VariableField;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a field object with one key, the tag")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let Some(tag) = map.next_key::<TagKey>()? else {
            return Err(de::Error::invalid_length(0, &self));
        };
        let field = map.next_value_seed(FieldValueSeed { tag: tag.0 })?;
        if map.next_key::<IgnoredAny>()?.is_some() {
            return Err(de::Error::invalid_length(2, &self));
        }
        Ok(field)
    }
}

/// A field tag, read from a field object's key.
struct TagKey(Tag);

impl<'de> de::Deserialize<'de> for TagKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct TagVisitor;
        impl Visitor<'_> for TagVisitor {
            type Value = TagKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a tag")
            }

            fn visit_str<E: de::Error>(self, tag: &str) -> std::result::Result<TagKey, E> {
                Ok(TagKey(Tag::from(tag)))
            }
        }
        deserializer.deserialize_str(TagVisitor)
    }
}

/// Reads a field's value: a string for a control field, an object for a
/// data field.
struct FieldValueSeed {
    tag: Tag,
}

impl<'de> DeserializeSeed<'de> for FieldValueSeed {
    type Value = VariableField;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for FieldValueSeed {
    type Value = VariableField;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a control field value (a string) or a data field object")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Self::Value, E> {
        self.visit_string(value.to_owned())
    }

    fn visit_string<E: de::Error>(self, value: String) -> std::result::Result<Self::Value, E> {
        Ok(VariableField::Control(ControlField::new(self.tag, value)))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut indicator1 = None;
        let mut indicator2 = None;
        let mut subfields = None;
        while let Some(key) = map.next_key::<DataFieldKey>()? {
            match key {
                DataFieldKey::Indicator1 => indicator1 = Some(map.next_value::<OneChar>()?.0),
                DataFieldKey::Indicator2 => indicator2 = Some(map.next_value::<OneChar>()?.0),
                DataFieldKey::Subfields => subfields = Some(map.next_value_seed(SubfieldsSeed)?),
                DataFieldKey::Other => {
                    map.next_value::<IgnoredAny>()?;
                },
            }
        }
        Ok(VariableField::Data(Field {
            tag: self.tag,
            indicator1: indicator1.ok_or_else(|| de::Error::missing_field("ind1"))?,
            indicator2: indicator2.ok_or_else(|| de::Error::missing_field("ind2"))?,
            subfields: subfields.ok_or_else(|| de::Error::missing_field("subfields"))?,
        }))
    }
}

/// A key of a data field object.
enum DataFieldKey {
    Indicator1,
    Indicator2,
    Subfields,
    Other,
}

impl<'de> de::Deserialize<'de> for DataFieldKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = DataFieldKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a data field key")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> std::result::Result<DataFieldKey, E> {
                Ok(match key {
                    "ind1" => DataFieldKey::Indicator1,
                    "ind2" => DataFieldKey::Indicator2,
                    "subfields" => DataFieldKey::Subfields,
                    _ => DataFieldKey::Other,
                })
            }
        }
        deserializer.deserialize_identifier(KeyVisitor)
    }
}

/// A string of exactly one character: an indicator or a subfield code.
struct OneChar(char);

impl<'de> de::Deserialize<'de> for OneChar {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct OneCharVisitor;
        impl Visitor<'_> for OneCharVisitor {
            type Value = OneChar;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string of one character")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<OneChar, E> {
                let mut chars = value.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Ok(OneChar(c)),
                    _ => Err(de::Error::invalid_value(Unexpected::Str(value), &self)),
                }
            }
        }
        deserializer.deserialize_str(OneCharVisitor)
    }
}

/// Reads a data field's `subfields` list.
struct SubfieldsSeed;

impl<'de> DeserializeSeed<'de> for SubfieldsSeed {
    type Value = SmallVec<[Subfield; 4]>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for SubfieldsSeed {
    type Value = SmallVec<[Subfield; 4]>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of subfield objects")
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut subfields = SmallVec::new();
        while let Some(subfield) = seq.next_element_seed(SubfieldSeed)? {
            subfields.push(subfield);
        }
        Ok(subfields)
    }
}

/// Reads a subfield object: `{"a": "value"}`.
struct SubfieldSeed;

impl<'de> DeserializeSeed<'de> for SubfieldSeed {
    type Value = Subfield;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for SubfieldSeed {
    type Value = Subfield;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a subfield object with one key, the code")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let Some(OneChar(code)) = map.next_key::<OneChar>()? else {
            return Err(de::Error::invalid_length(0, &self));
        };
        let value = map.next_value::<String>()?;
        if map.next_key::<IgnoredAny>()?.is_some() {
            return Err(de::Error::invalid_length(2, &self));
        }
        Ok(Subfield { code, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthorityRecord, HoldingsRecord};

    fn make_test_leader() -> Leader {
        Leader {
            record_length: 1000,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: ' ',
            character_coding: 'a',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 100,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        }
    }

    fn sample_record() -> Record {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");
        let mut title = Field::new("245", '1', '0');
        title.add_subfield('a', "Title".to_string());
        title.add_subfield('c', "Author".to_string());
        record.add_field(title);
        record
    }

    #[test]
    fn writes_marc_in_json() {
        assert_eq!(
            record_to_json(&sample_record()).unwrap(),
            concat!(
                r#"{"leader":"01000nam a2200100   4500","fields":[{"001":"12345"},"#,
                r#"{"245":{"ind1":"1","ind2":"0","subfields":[{"a":"Title"},{"c":"Author"}]}}]}"#
            )
        );
    }

    #[test]
    fn writes_with_separators() {
        assert_eq!(
            record_to_json_with_separators(&sample_record(), ", ", ": ").unwrap(),
            concat!(
                r#"{"leader": "01000nam a2200100   4500", "fields": [{"001": "12345"}, "#,
                r#"{"245": {"ind1": "1", "ind2": "0", "subfields": [{"a": "Title"}, {"c": "Author"}]}}]}"#
            )
        );
    }

    #[test]
    fn keeps_subfield_order_and_repeated_codes() {
        let mut record = Record::new(make_test_leader());
        let mut field = Field::new("650", ' ', '0');
        for (code, value) in [('z', "Last"), ('a', "First"), ('x', "One"), ('x', "Two")] {
            field.add_subfield(code, value.to_string());
        }
        record.add_field(field);
        let text = record_to_json(&record).unwrap();
        assert!(text.contains(r#"[{"z":"Last"},{"a":"First"},{"x":"One"},{"x":"Two"}]"#));
        let restored = json_to_record(&text).unwrap();
        assert_eq!(restored.fields(), record.fields());
    }

    #[test]
    fn keeps_field_order() {
        let mut record = Record::new(make_test_leader());
        for tag in ["650", "001", "245", "008", "650"] {
            if tag < "010" {
                record.add_control_field(tag, tag);
            } else {
                record.add_field(Field::new(tag, ' ', ' '));
            }
        }
        let restored = json_to_record(&record_to_json(&record).unwrap()).unwrap();
        let tags: Vec<&str> = restored.fields().iter().map(|f| f.tag().as_str()).collect();
        assert_eq!(tags, ["650", "001", "245", "008", "650"]);
        assert_eq!(restored.fields(), record.fields());
    }

    #[test]
    fn escapes_as_python_json_dumps() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "q\"b\\s/\u{8}\u{c}\n\r\t\u{1}\u{1f}\u{7f}é€😀");
        let text = record_to_json(&record).unwrap();
        assert!(
            text.contains(
                r#"{"001":"q\"b\\s/\b\f\n\r\t\u0001\u001f\u007f\u00e9\u20ac\ud83d\ude00"}"#
            )
        );
        assert!(text.is_ascii());
        assert_eq!(json_to_record(&text).unwrap().fields(), record.fields());
    }

    #[test]
    fn authority_and_holdings_records_serialize_like_a_record() {
        let mut heading = Field::new("100", '1', ' ');
        heading.add_subfield('a', "Smith, John".to_string());
        let mut leader = make_test_leader();
        leader.record_type = 'z';
        let mut authority = AuthorityRecord::new(leader.clone());
        authority.add_control_field("001", "n123");
        authority.add_field(heading.clone());
        let mut record = Record::new(leader);
        record.add_control_field("001", "n123");
        record.add_field(heading);
        let text = record_to_json(&authority).unwrap();
        assert_eq!(text, record_to_json(&record).unwrap());
        assert_eq!(json_to_record(&text).unwrap().fields(), authority.fields());

        let mut location = Field::new("852", '0', ' ');
        location.add_subfield('b', "Main".to_string());
        let mut leader = make_test_leader();
        leader.record_type = 'x';
        let mut holdings = HoldingsRecord::new(leader.clone());
        holdings.add_control_field("001", "h1");
        holdings.add_field(location.clone());
        let mut record = Record::new(leader);
        record.add_control_field("001", "h1");
        record.add_field(location);
        let text = record_to_json(&holdings).unwrap();
        assert_eq!(text, record_to_json(&record).unwrap());
        assert_eq!(json_to_record(&text).unwrap().fields(), holdings.fields());
    }

    #[test]
    fn reads_indented_json() {
        let text = "{\n  \"leader\": \"00000nam a2200000   4500\",\n  \"fields\": [\n    {\n      \"001\": \"1\"\n    },\n    {\n      \"245\": {\n        \"ind1\": \"0\",\n        \"ind2\": \"0\",\n        \"subfields\": [\n          {\n            \"a\": \"T\"\n          }\n        ]\n      }\n    }\n  ]\n}";
        let record = json_to_record(text).unwrap();
        assert_eq!(record.get_control_field("001"), Some("1"));
        assert_eq!(
            record.get_field("245").unwrap().get_subfield('a'),
            Some("T")
        );
    }

    #[test]
    fn reads_the_field_kind_from_the_value() {
        let record = json_to_record(
            r#"{"leader":"00000nam a2200000   4500","fields":[{"ABC":"text"},{"001":{"ind1":" ","ind2":" ","subfields":[]}}]}"#,
        )
        .unwrap();
        assert!(record.fields()[0].is_control());
        assert!(!record.fields()[1].is_control());
        assert_eq!(
            json_to_record(&record_to_json(&record).unwrap())
                .unwrap()
                .fields(),
            record.fields()
        );
    }

    #[test]
    fn ignores_unknown_keys_and_keeps_the_last_of_a_repeated_key() {
        let record = json_to_record(
            r#"{"type":"x","leader":"xxxxxxxxxxxxxxxxxxxxxxxx","leader":"00000nam a2200000   4500",
                "fields":[{"245":{"ind1":"1","ind2":"0","extra":[1,{"a":null}],"subfields":[{"a":"T"}]}}]}"#,
        )
        .unwrap();
        assert_eq!(record.leader.record_type, 'a');
        assert_eq!(
            record.get_field("245").unwrap().get_subfield('a'),
            Some("T")
        );
    }

    #[test]
    fn reads_control_characters_inside_strings() {
        let text = "{\"leader\":\"00000nam a2200000   4500\",\n\"fields\":[{\"500\":{\"ind1\":\" \",\"ind2\":\" \",\"subfields\":[{\"a\":\"one\ntwo\u{1f}\"}]}}]}";
        let record = json_to_record(text).unwrap();
        assert_eq!(
            record.get_field("500").unwrap().get_subfield('a'),
            Some("one\ntwo\u{1f}")
        );
    }

    #[test]
    fn error_after_control_characters_gives_the_original_position() {
        // A raw newline inside the first value, then a number where the
        // second record's leader belongs, on line 3 of the text. The error
        // gives the position parsing the same line 3 without the earlier
        // control character gives.
        let text = "[{\"leader\":\"00000nam a2200000   4500\",\"fields\":[{\"001\":\"a\nb\"}]},\n{\"leader\":5}]";
        let reference = json_error("[\n\n{\"leader\":5}]");
        let position = &reference[reference.rfind(" at line ").unwrap()..];
        assert!(position.starts_with(" at line 3 column "), "{reference}");
        match json_to_records(text).unwrap_err() {
            MarcError::JsonError {
                cause,
                record_index,
                ..
            } => {
                let message = cause.to_string();
                assert!(
                    message.starts_with("invalid type: integer `5`"),
                    "{message}"
                );
                assert!(message.ends_with(position), "{message} / {reference}");
                assert_eq!(record_index, Some(2));
            },
            other => panic!("expected JsonError, got {other:?}"),
        }
    }

    #[test]
    fn json_to_records_reads_an_array_or_one_record() {
        let one = record_to_json(&sample_record()).unwrap();
        assert_eq!(json_to_records(&one).unwrap().len(), 1);
        let many = format!("[{one}, {one}, {one}]");
        let records = json_to_records(&many).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[2].fields(), sample_record().fields());
        assert!(json_to_records("[]").unwrap().is_empty());
    }

    fn json_error(text: &str) -> String {
        match json_to_records(text) {
            Err(MarcError::JsonError { cause, .. }) => cause.to_string(),
            other => panic!("expected JsonError for {text}, got {other:?}"),
        }
    }

    #[test]
    fn rejects_malformed_input() {
        let leader = r#""leader":"00000nam a2200000   4500""#;
        let cases = [
            ("not json".to_string(), "expected ident"),
            (
                "\"text\"".to_string(),
                "expected an array of MARC-in-JSON record objects",
            ),
            ("[5]".to_string(), "expected a MARC-in-JSON record object"),
            (r#"{"fields":[]}"#.to_string(), "missing field `leader`"),
            (format!("{{{leader}}}"), "missing field `fields`"),
            (
                format!("{{{leader},\"fields\":{{}}}}"),
                "expected a list of field objects",
            ),
            (
                format!("{{{leader},\"fields\":[{{}}]}}"),
                "invalid length 0",
            ),
            (
                format!("{{{leader},\"fields\":[{{\"001\":\"a\",\"002\":\"b\"}}]}}"),
                "invalid length 2",
            ),
            (
                format!("{{{leader},\"fields\":[{{\"001\":5}}]}}"),
                "invalid type: integer",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind2\":\" \",\"subfields\":[]}}}}]}}"
                ),
                "missing field `ind1`",
            ),
            (
                format!("{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\" \",\"ind2\":\" \"}}}}]}}"),
                "missing field `subfields`",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\"10\",\"ind2\":\" \",\"subfields\":[]}}}}]}}"
                ),
                "invalid value: string \"10\", expected a string of one character",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\"\",\"ind2\":\" \",\"subfields\":[]}}}}]}}"
                ),
                "invalid value: string \"\"",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\" \",\"ind2\":\" \",\"subfields\":[{{\"ab\":\"x\"}}]}}}}]}}"
                ),
                "invalid value: string \"ab\"",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\" \",\"ind2\":\" \",\"subfields\":[{{\"a\":\"x\",\"b\":\"y\"}}]}}}}]}}"
                ),
                "invalid length 2",
            ),
            (
                format!(
                    "{{{leader},\"fields\":[{{\"245\":{{\"ind1\":\" \",\"ind2\":\" \",\"subfields\":[{{\"a\":null}}]}}}}]}}"
                ),
                "invalid type: null",
            ),
            (
                format!("{{{leader},\"fields\":[]}} extra"),
                "trailing characters",
            ),
        ];
        for (text, expected) in cases {
            let message = json_error(&text);
            assert!(message.contains(expected), "{text}: {message}");
        }
    }

    #[test]
    fn json_error_carries_the_record_index() {
        let good = record_to_json(&sample_record()).unwrap();
        let text = format!("[{good},{good},{{\"leader\":5}}]");
        match json_to_records(&text).unwrap_err() {
            MarcError::JsonError { record_index, .. } => assert_eq!(record_index, Some(3)),
            other => panic!("expected JsonError, got {other:?}"),
        }
        match json_to_records(&format!("[{good}")).unwrap_err() {
            MarcError::JsonError { record_index, .. } => assert_eq!(record_index, None),
            other => panic!("expected JsonError, got {other:?}"),
        }
    }

    #[test]
    fn json_to_record_rejects_an_array() {
        let text = format!("[{}]", record_to_json(&sample_record()).unwrap());
        assert!(matches!(
            json_to_record(&text),
            Err(MarcError::JsonError { .. })
        ));
    }

    #[test]
    fn json_to_record_reads_a_leader_with_blank_lengths() {
        let record = json_to_record(
            r#"{"leader":"     cam a22      c 4500","fields":[{"001":"001-value"}]}"#,
        )
        .unwrap();
        assert_eq!(
            record.leader.as_bytes().unwrap(),
            b"00000cam a2200000 c 4500"
        );
        assert_eq!(record.get_control_field("001"), Some("001-value"));
    }

    #[test]
    fn serde_writes_each_part_as_its_marc_in_json_fragment() {
        let record = sample_record();
        let leader = &record.leader;
        assert_eq!(
            serde_json::to_string(leader).unwrap(),
            r#""01000nam a2200100   4500""#
        );
        let control = &record.fields()[0];
        assert_eq!(
            serde_json::to_string(control).unwrap(),
            r#"{"001":"12345"}"#
        );
        let data = &record.fields()[1];
        let data_text =
            r#"{"245":{"ind1":"1","ind2":"0","subfields":[{"a":"Title"},{"c":"Author"}]}}"#;
        assert_eq!(serde_json::to_string(data).unwrap(), data_text);
        let VariableField::Control(control_field) = control else {
            panic!("expected a control field");
        };
        let VariableField::Data(data_field) = data else {
            panic!("expected a data field");
        };
        assert_eq!(
            serde_json::to_string(control_field).unwrap(),
            r#"{"001":"12345"}"#
        );
        assert_eq!(serde_json::to_string(data_field).unwrap(), data_text);
        let subfield = &data_field.subfields[0];
        assert_eq!(serde_json::to_string(subfield).unwrap(), r#"{"a":"Title"}"#);

        assert_eq!(
            &serde_json::from_str::<Leader>(r#""01000nam a2200100   4500""#).unwrap(),
            leader
        );
        assert_eq!(
            &serde_json::from_str::<VariableField>(r#"{"001":"12345"}"#).unwrap(),
            control
        );
        assert_eq!(
            &serde_json::from_str::<VariableField>(data_text).unwrap(),
            data
        );
        assert_eq!(
            &serde_json::from_str::<ControlField>(r#"{"001":"12345"}"#).unwrap(),
            control_field
        );
        assert_eq!(
            &serde_json::from_str::<Field>(data_text).unwrap(),
            data_field
        );
        assert_eq!(
            &serde_json::from_str::<Subfield>(r#"{"a":"Title"}"#).unwrap(),
            subfield
        );
        assert_eq!(
            serde_json::to_string(&record).unwrap(),
            record_to_json(&record).unwrap()
        );
    }

    #[test]
    fn serde_rejects_the_wrong_kind_of_value() {
        let error = serde_json::from_str::<ControlField>(
            r#"{"245":{"ind1":"1","ind2":"0","subfields":[]}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("a control field value"), "{error}");
        let error = serde_json::from_str::<Field>(r#"{"001":"12345"}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("a data field object"), "{error}");
        let error = serde_json::from_str::<Leader>(r#""01000nam""#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("24 ASCII characters"), "{error}");
        let error = serde_json::from_str::<Record>(r#"{"leader":"01000nam","fields":[]}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("24 ASCII characters"), "{error}");
        let error = serde_json::from_str::<Subfield>(r#"{"ab":"Title"}"#)
            .unwrap_err()
            .to_string();
        assert!(!error.is_empty());
    }

    #[test]
    fn json_writer_reports_values_outside_marc_in_json() {
        let mut writer = AsciiJsonWriter {
            out: String::new(),
            separators: Compact,
        };
        let error = 5u8.serialize(&mut writer).unwrap_err().to_string();
        assert_eq!(error, "a number is not part of MARC-in-JSON");
        let error = true.serialize(&mut writer).unwrap_err().to_string();
        assert_eq!(error, "a boolean is not part of MARC-in-JSON");
    }

    #[test]
    fn writes_with_any_separators() {
        assert_eq!(
            record_to_json_with_separators(&sample_record(), ";", "=").unwrap(),
            concat!(
                r#"{"leader"="01000nam a2200100   4500";"fields"=[{"001"="12345"};"#,
                r#"{"245"={"ind1"="1";"ind2"="0";"subfields"=[{"a"="Title"};{"c"="Author"}]}}]}"#
            )
        );
    }

    #[test]
    fn leader_errors_carry_the_record_index() {
        // Leader byte 10 (indicator count, normally '2') of 'X' trips
        // `MarcError::InvalidLeader` (E002).
        let bad = r#"{"leader":"00150nam aX2200061   4500","fields":[]}"#;
        match json_to_record(bad).unwrap_err() {
            MarcError::InvalidLeader { record_index, .. } => assert_eq!(record_index, Some(1)),
            other => panic!("expected InvalidLeader, got {other:?}"),
        }
        let good = record_to_json(&sample_record()).unwrap();
        for leader in ["00150nam a2200061   450", "00150nam a2200061   45000"] {
            let text = format!("[{good},{{\"leader\":\"{leader}\",\"fields\":[]}}]");
            match json_to_records(&text).unwrap_err() {
                MarcError::InvalidLeader {
                    record_index,
                    message,
                    ..
                } => {
                    assert_eq!(record_index, Some(2));
                    assert!(message.contains("24 ASCII characters"), "{message}");
                },
                other => panic!("expected InvalidLeader, got {other:?}"),
            }
        }
    }
}
