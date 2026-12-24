//! MARCXML serialization and deserialization of MARC records.
//!
//! This module provides conversion between MARC records and standard MARCXML format,
//! as defined by the Library of Congress (<https://www.loc.gov/standards/marcxml/>).
//!
//! The output conforms to LOC's MARCXML schema: `tag`, `ind1`, `ind2`, and `code`
//! are serialized as XML **attributes**, and the root `<record>` element includes the
//! `xmlns="http://www.loc.gov/MARC21/slim"` namespace declaration.
//!
//! For deserialization, both default-namespace (`<record xmlns="...">`) and
//! prefix-namespace (`<marc:record xmlns:marc="...">`) forms are accepted.
//!
//! # Examples
//!
//! ```
//! use mrrc::{Record, Field, Leader, marcxml};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut record = Record::new(Leader::default());
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! record.add_field(field);
//!
//! let xml_str = marcxml::record_to_marcxml(&record)?;
//! let restored = marcxml::marcxml_to_record(&xml_str)?;
//! # Ok(())
//! # }
//! ```

use crate::error::{MarcError, Result};
use crate::iso2709::ParseContext;
use crate::leader::Leader;
use crate::record::{Field, Record};
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;

/// The MARCXML namespace URI.
const MARCXML_NS: &str = "http://www.loc.gov/MARC21/slim";

/// A control field read from a MARCXML `<controlfield>`.
#[derive(Debug)]
pub(crate) struct MarcxmlControlField {
    /// The `tag` attribute.
    pub(crate) tag: String,
    /// The element's text.
    pub(crate) value: String,
}

/// A data field read from a MARCXML `<datafield>`.
#[derive(Debug)]
pub(crate) struct MarcxmlDataField {
    /// The `tag` attribute.
    pub(crate) tag: String,
    /// The `ind1` attribute.
    pub(crate) ind1: String,
    /// The `ind2` attribute.
    pub(crate) ind2: String,
    /// The `<subfield>` elements.
    pub(crate) subfield: Vec<MarcxmlSubfield>,
}

/// A subfield read from a MARCXML `<subfield>`.
#[derive(Debug)]
pub(crate) struct MarcxmlSubfield {
    /// The `code` attribute.
    pub(crate) code: String,
    /// The element's text.
    pub(crate) value: String,
}

/// A field read from a MARCXML `<record>`, before conversion. The reader
/// keeps control and data fields in one list so their document order
/// survives.
enum ParsedField {
    Control(MarcxmlControlField),
    Data(MarcxmlDataField),
}

/// A MARCXML `<record>` as read, with its fields in document order.
struct ParsedRecord {
    leader: String,
    fields: Vec<ParsedField>,
}

// ---------------------------------------------------------------------------
// Event-driven MARCXML reader
// ---------------------------------------------------------------------------
//
// `quick-xml`'s serde deserializer trims text content at an internal layer
// regardless of `trim_text` config, so `<controlfield tag="008">   </…>`
// raises "missing field `$value`". MARC values are often padded with
// meaningful whitespace (an all-spaces 008 is common on minimal records),
// so the reader walks the event stream directly and captures text + CDATA
// payloads verbatim. Elements are matched by local name, so any namespace
// prefix is accepted and field text is never rewritten.

/// Drive the event reader, filling a `ParsedRecord` from the start-tag of
/// the `<record>` element (inclusive) through its end tag (exclusive of
/// anything after). Fields are kept in document order.
fn read_marcxml_record<B: std::io::BufRead>(
    reader: &mut quick_xml::reader::Reader<B>,
    ctx: &ParseContext,
) -> Result<ParsedRecord> {
    let mut buf = Vec::new();
    let mut record = ParsedRecord {
        leader: String::new(),
        fields: Vec::new(),
    };
    let mut current_df: Option<MarcxmlDataField> = None;

    loop {
        buf.clear();
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| ctx.err_xml(e))?
        {
            Event::Start(ref e) => {
                let name = e.local_name().into_inner();
                match name {
                    "leader" => {
                        record.leader = read_leaf_text(reader, name, ctx)?;
                    },
                    "controlfield" => {
                        let tag = attr_value(e, "tag").unwrap_or_default();
                        let value = read_leaf_text(reader, name, ctx)?;
                        record
                            .fields
                            .push(ParsedField::Control(MarcxmlControlField { tag, value }));
                    },
                    "datafield" => {
                        current_df = Some(MarcxmlDataField {
                            tag: attr_value(e, "tag").unwrap_or_default(),
                            ind1: attr_value(e, "ind1").unwrap_or_default(),
                            ind2: attr_value(e, "ind2").unwrap_or_default(),
                            subfield: Vec::new(),
                        });
                    },
                    "subfield" => {
                        let code = attr_value(e, "code").unwrap_or_default();
                        let value = read_leaf_text(reader, name, ctx)?;
                        if let Some(df) = current_df.as_mut() {
                            df.subfield.push(MarcxmlSubfield { code, value });
                        }
                    },
                    _ => {},
                }
            },
            Event::End(ref e) => {
                let name = e.local_name().into_inner();
                if name == "datafield" {
                    if let Some(df) = current_df.take() {
                        record.fields.push(ParsedField::Data(df));
                    }
                } else if name == "record" {
                    return Ok(record);
                }
            },
            Event::Empty(ref e) => {
                // Self-closing element: <controlfield tag="001"/> etc. Treat
                // as empty string value so callers see the field at all.
                let name = e.local_name().into_inner();
                match name {
                    "controlfield" => {
                        record
                            .fields
                            .push(ParsedField::Control(MarcxmlControlField {
                                tag: attr_value(e, "tag").unwrap_or_default(),
                                value: String::new(),
                            }));
                    },
                    "subfield" => {
                        if let Some(df) = current_df.as_mut() {
                            df.subfield.push(MarcxmlSubfield {
                                code: attr_value(e, "code").unwrap_or_default(),
                                value: String::new(),
                            });
                        }
                    },
                    "datafield" => {
                        record.fields.push(ParsedField::Data(MarcxmlDataField {
                            tag: attr_value(e, "tag").unwrap_or_default(),
                            ind1: attr_value(e, "ind1").unwrap_or_default(),
                            ind2: attr_value(e, "ind2").unwrap_or_default(),
                            subfield: Vec::new(),
                        }));
                    },
                    _ => {},
                }
            },
            Event::Eof => {
                return Err(ctx.err_xml(quick_xml::DeError::Custom(
                    "unexpected EOF before </record>".to_string(),
                )));
            },
            _ => {},
        }
    }
}

/// Read all Text/CData events until the end tag matching `name`. Returns
/// the concatenated, unescaped payload verbatim (whitespace preserved).
fn read_leaf_text<B: std::io::BufRead>(
    reader: &mut quick_xml::reader::Reader<B>,
    name: &str,
    ctx: &ParseContext,
) -> Result<String> {
    let mut out = String::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| ctx.err_xml(e))?
        {
            Event::Text(t) => {
                // xml_content() applies XML §2.11 end-of-line normalization
                // (CR, CRLF → LF for XML 1.0) per spec, which the raw text
                // skips. MARCXML is XML 1.0; the version is assumed per spec
                // when no declaration states otherwise.
                out.push_str(&t.xml_content(XmlVersion::Implicit1_0));
            },
            Event::CData(c) => {
                // CDATA section content is part of the document entity and is
                // also subject to XML §2.11 EOL normalization.
                out.push_str(&c.xml_content(XmlVersion::Implicit1_0));
            },
            Event::GeneralRef(r) => {
                // `&#NN;` / `&#xHH;` numeric character references, plus the
                // five XML built-in named entities. Any other named entity
                // would need a DTD, which MARCXML does not use.
                if let Some(ch) = r.resolve_char_ref().map_err(|e| ctx.err_xml(e))? {
                    out.push(ch);
                } else {
                    let ch = match &*r {
                        "lt" => '<',
                        "gt" => '>',
                        "amp" => '&',
                        "apos" => '\'',
                        "quot" => '"',
                        other => {
                            return Err(MarcError::invalid_field_msg(format!(
                                "Unknown entity reference: &{other};"
                            )));
                        },
                    };
                    out.push(ch);
                }
            },
            Event::End(ref e) if e.local_name().into_inner() == name => return Ok(out),
            Event::Eof => {
                return Err(ctx.err_xml(quick_xml::DeError::Custom(format!(
                    "unexpected EOF inside <{name}>"
                ))));
            },
            // Ignore comments, PIs, nested starts (MARCXML leaf elements
            // have text-only content per schema).
            _ => {},
        }
    }
}

/// Extract an attribute value as an owned `String`, decoding XML escapes
/// and applying XML 1.0 attribute-value normalization.
fn attr_value(start: &quick_xml::events::BytesStart, name: &str) -> Option<String> {
    start
        .attributes()
        .with_checks(false)
        .filter_map(std::result::Result::ok)
        .find(|a| a.key.into_inner() == name)
        .and_then(|a| {
            a.normalized_value(XmlVersion::Implicit1_0)
                .ok()
                .map(std::borrow::Cow::into_owned)
        })
}

// ---------------------------------------------------------------------------
// Serialization: Record → MARCXML
// ---------------------------------------------------------------------------

/// Convert a MARC record to a standard MARCXML string.
///
/// The output includes an XML declaration and the
/// `xmlns="http://www.loc.gov/MARC21/slim"` namespace on the root `<record>` element.
/// All `tag`, `ind1`, `ind2`, and `code` values are serialized as XML attributes,
/// conforming to the LOC MARCXML schema.
///
/// # Arguments
///
/// * `record` - The MARC record to convert
///
/// # Returns
///
/// A string containing the MARCXML representation, or an error if serialization fails.
///
/// # Example
///
/// ```
/// # use mrrc::{Record, Field, Leader, marcxml};
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "Test Title".to_string());
/// record.add_field(field);
/// let xml = marcxml::record_to_marcxml(&record)?;
/// assert!(xml.contains(r#"xmlns="http://www.loc.gov/MARC21/slim""#));
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns [`MarcError::WriterError`] (E404) for a leader that cannot be
/// written (a character that is not ASCII, or a length or count too large
/// for its digits) and for a value holding a character XML 1.0 does not
/// allow.
pub fn record_to_marcxml(record: &Record) -> Result<String> {
    use crate::xml_escape::{escape_attribute, escape_text};

    let leader_bytes = record.leader.writer_bytes()?;
    let mut xml = String::with_capacity(128 + 96 * record.fields().len());
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str("<record xmlns=\"");
    xml.push_str(MARCXML_NS);
    xml.push_str("\"><leader>");
    escape_text(&mut xml, &String::from_utf8_lossy(&leader_bytes))?;
    xml.push_str("</leader>");

    // An element holding `text`, written `<name attributes/>` when empty.
    let element =
        |xml: &mut String, name: &str, attributes: &[(&str, &str)], text: &str| -> Result<()> {
            xml.push('<');
            xml.push_str(name);
            for (key, value) in attributes {
                xml.push(' ');
                xml.push_str(key);
                xml.push_str("=\"");
                escape_attribute(xml, value)?;
                xml.push('"');
            }
            if text.is_empty() {
                xml.push_str("/>");
            } else {
                xml.push('>');
                escape_text(xml, text)?;
                xml.push_str("</");
                xml.push_str(name);
                xml.push('>');
            }
            Ok(())
        };

    // The MARCXML schema puts every control field before the data fields,
    // so each kind is written in record order, control fields first.
    for field in record.control_fields() {
        element(
            &mut xml,
            "controlfield",
            &[("tag", field.tag.as_str())],
            &field.value,
        )?;
    }
    let mut buffers = [[0u8; 4]; 3];
    for field in record.data_fields() {
        let [ind1, ind2, code] = &mut buffers;
        let attributes = [
            ("tag", field.tag.as_str()),
            ("ind1", &*field.indicator1.encode_utf8(ind1)),
            ("ind2", &*field.indicator2.encode_utf8(ind2)),
        ];
        if field.subfields.is_empty() {
            element(&mut xml, "datafield", &attributes, "")?;
            continue;
        }
        xml.push_str("<datafield");
        for (key, value) in attributes {
            xml.push(' ');
            xml.push_str(key);
            xml.push_str("=\"");
            escape_attribute(&mut xml, value)?;
            xml.push('"');
        }
        xml.push('>');
        for subfield in &field.subfields {
            let code = &*subfield.code.encode_utf8(code);
            element(&mut xml, "subfield", &[("code", code)], &subfield.value)?;
        }
        xml.push_str("</datafield>");
    }
    xml.push_str("</record>");
    Ok(xml)
}

// ---------------------------------------------------------------------------
// Deserialization: MARCXML → Record
// ---------------------------------------------------------------------------

/// Convert a MARCXML string to a MARC record.
///
/// Accepts standard MARCXML in any of these forms:
/// - `<record xmlns="http://www.loc.gov/MARC21/slim">` (default namespace)
/// - `<marc:record xmlns:marc="...">` (prefixed namespace)
/// - `<record>` (no namespace)
///
/// # Arguments
///
/// * `xml` - The MARCXML string to parse
///
/// # Returns
///
/// A MARC Record, or an error if parsing or deserialization fails.
///
/// # Example
///
/// ```
/// # use mrrc::marcxml;
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let xml_str = r#"<record><leader>01234nam a2200289 a 4500</leader></record>"#;
/// let record = marcxml::marcxml_to_record(xml_str)?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error if the XML is invalid or missing required elements.
pub fn marcxml_to_record(xml: &str) -> Result<Record> {
    let mut ctx = ParseContext::new();
    let mut reader = quick_xml::reader::Reader::from_str(xml);

    // Walk to the first <record> Start event.
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| ctx.err_xml(e))?
        {
            Event::Start(ref e) if e.local_name().into_inner() == "record" => break,
            Event::Eof => {
                return Err(ctx.err_xml(quick_xml::DeError::Custom(
                    "no <record> element found".to_string(),
                )));
            },
            _ => {},
        }
    }

    ctx.begin_record();
    let xml_record = read_marcxml_record(&mut reader, &ctx)?;
    marcxml_record_to_record(xml_record, &ctx).map_err(|e| e.with_position(&ctx))
}

/// Convert a MARCXML `<collection>` string to multiple MARC records.
///
/// Accepts a `<collection>` wrapper (with or without namespace prefixes)
/// containing one or more `<record>` elements.
///
/// # Arguments
///
/// * `xml` - The MARCXML collection string to parse
///
/// # Returns
///
/// A vector of MARC Records, or an error if parsing fails.
///
/// # Errors
///
/// Returns an error if the XML is invalid or cannot be parsed.
pub fn marcxml_to_records(xml: &str) -> Result<Vec<Record>> {
    let mut ctx = ParseContext::new();
    let mut reader = quick_xml::reader::Reader::from_str(xml);

    let mut records = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| ctx.err_xml(e))?
        {
            Event::Start(ref e) if e.local_name().into_inner() == "record" => {
                ctx.begin_record();
                let xml_record = read_marcxml_record(&mut reader, &ctx)?;
                records.push(
                    marcxml_record_to_record(xml_record, &ctx)
                        .map_err(|e| e.with_position(&ctx))?,
                );
            },
            Event::Eof => return Ok(records),
            _ => {},
        }
    }
}

/// Convert a MARCXML document to MARC records, reading only the elements in
/// the MARCXML namespace (`http://www.loc.gov/MARC21/slim`), as pymarc's
/// `parse_xml_to_array(strict=True)` does.
///
/// Elements in no namespace or another namespace are skipped, so a document
/// without the MARCXML namespace holds no records. Text inside a skipped
/// element is part of the text of the MARCXML element around it.
///
/// # Examples
///
/// ```
/// # use mrrc::marcxml;
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let leader = "<leader>00000nam a2200000   4500</leader>";
/// let marc = format!(r#"<collection xmlns="http://www.loc.gov/MARC21/slim"><record>{leader}</record></collection>"#);
/// assert_eq!(marcxml::marcxml_to_records_strict(&marc)?.len(), 1);
/// let plain = format!("<collection><record>{leader}</record></collection>");
/// assert!(marcxml::marcxml_to_records_strict(&plain)?.is_empty());
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error if the XML is invalid or cannot be parsed.
pub fn marcxml_to_records_strict(xml: &str) -> Result<Vec<Record>> {
    marcxml_to_records(&marcxml_namespace_elements(xml)?)
}

/// The document with only its elements in the MARCXML namespace, named
/// without a prefix and without namespace declarations; the text of every
/// element, character references included, is kept as written.
fn marcxml_namespace_elements(xml: &str) -> Result<String> {
    let ctx = ParseContext::new();
    let mut reader = NsReader::from_str(xml);
    let mut out = String::with_capacity(xml.len());
    loop {
        let (namespace, event) = reader.read_resolved_event().map_err(|e| ctx.err_xml(e))?;
        let in_marcxml = matches!(
            namespace,
            ResolveResult::Bound(Namespace(ns)) if ns == MARCXML_NS
        );
        match event {
            Event::Start(ref e) if in_marcxml => push_start_tag(&mut out, e, ">"),
            Event::Empty(ref e) if in_marcxml => push_start_tag(&mut out, e, "/>"),
            Event::End(ref e) if in_marcxml => {
                out.push_str("</");
                out.push_str(e.local_name().into_inner());
                out.push('>');
            },
            Event::Text(ref t) => out.push_str(t),
            Event::CData(ref c) => {
                out.push_str("<![CDATA[");
                out.push_str(c);
                out.push_str("]]>");
            },
            Event::GeneralRef(ref r) => {
                out.push('&');
                out.push_str(r);
                out.push(';');
            },
            Event::Eof => return Ok(out),
            _ => {},
        }
    }
}

/// A start tag named by the element's local name, with its attributes
/// other than namespace declarations, closed with `close`.
fn push_start_tag(out: &mut String, start: &quick_xml::events::BytesStart, close: &str) {
    out.push('<');
    out.push_str(start.local_name().into_inner());
    for attribute in start.attributes().with_checks(false).flatten() {
        let key = attribute.key.into_inner();
        if key == "xmlns" || key.starts_with("xmlns:") {
            continue;
        }
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        // The value as written, which a single-quoted attribute may write
        // with a double quote.
        out.push_str(&attribute.value.replace('"', "&quot;"));
        out.push('"');
    }
    out.push_str(close);
}

/// Internal helper: convert a parsed MARCXML record into a `Record`, keeping
/// its fields in document order.
///
/// An indicator or subfield code is one character. An empty or missing
/// indicator is read as a blank; a longer indicator, and a subfield code
/// that is not exactly one character, is an error, so no part of either is
/// dropped.
fn marcxml_record_to_record(xml_record: ParsedRecord, ctx: &ParseContext) -> Result<Record> {
    let leader = Leader::from_text(&xml_record.leader)?;
    let mut record = Record::with_capacity(leader, xml_record.fields.len());

    for xml_field in xml_record.fields {
        match xml_field {
            ParsedField::Control(cf) => record.add_control_field(cf.tag, cf.value),
            ParsedField::Data(df) => {
                let ind1 = indicator(&df.ind1, "ind1", &df.tag, ctx)?;
                let ind2 = indicator(&df.ind2, "ind2", &df.tag, ctx)?;

                let mut field = Field::new(df.tag, ind1, ind2);

                for sf in df.subfield {
                    let code = single_char(&sf.code).ok_or_else(|| {
                        not_one_character("subfield code", &sf.code, field.tag.as_str(), ctx)
                    })?;
                    field.add_subfield(code, sf.value);
                }

                record.add_field(field);
            },
        }
    }

    Ok(record)
}

/// The value's only character, if it has exactly one.
fn single_char(value: &str) -> Option<char> {
    let mut chars = value.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// An indicator attribute's character: a blank when the attribute is empty
/// or missing.
fn indicator(value: &str, name: &str, tag: &str, ctx: &ParseContext) -> Result<char> {
    if value.is_empty() {
        return Ok(' ');
    }
    single_char(value).ok_or_else(|| not_one_character(name, value, tag, ctx))
}

/// The E401 error for an indicator or subfield code attribute that is not
/// one character.
fn not_one_character(what: &str, value: &str, tag: &str, ctx: &ParseContext) -> MarcError {
    ctx.err_xml(quick_xml::DeError::Custom(format!(
        "datafield {tag}: {what} {value:?} is not one character"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn test_record_to_marcxml_output_format() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");

        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', "Test title".to_string());
        record.add_field(field);

        let xml = record_to_marcxml(&record).unwrap();

        // Verify XML declaration
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        // Verify xmlns attribute
        assert!(xml.contains(&format!("xmlns=\"{MARCXML_NS}\"")));
        // Verify attributes (not child elements)
        assert!(xml.contains("<controlfield tag=\"001\">12345</controlfield>"));
        assert!(xml.contains("<datafield tag=\"245\" ind1=\"1\" ind2=\"0\">"));
        assert!(xml.contains("<subfield code=\"a\">Test title</subfield>"));
        assert!(xml.contains("<leader>"));
    }

    #[test]
    fn test_marcxml_roundtrip() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");

        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', "Test title".to_string());
        field.add_subfield('c', "Author".to_string());
        record.add_field(field);

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        assert_eq!(restored.get_control_field("001"), Some("12345"));
        let fields = restored.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Test title"));
        assert_eq!(fields[0].get_subfield('c'), Some("Author"));
    }

    #[test]
    fn test_parse_standard_marcxml_no_namespace() {
        let xml = r#"<record>
            <leader>01234nam a2200289 a 4500</leader>
            <controlfield tag="001">12345</controlfield>
            <datafield tag="245" ind1="1" ind2="0">
                <subfield code="a">Test title</subfield>
            </datafield>
        </record>"#;

        let record = marcxml_to_record(xml).unwrap();
        assert_eq!(record.get_control_field("001"), Some("12345"));
        let fields = record.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Test title"));
    }

    #[test]
    fn test_parse_marcxml_with_default_namespace() {
        let xml = r#"<record xmlns="http://www.loc.gov/MARC21/slim">
            <leader>01234nam a2200289 a 4500</leader>
            <controlfield tag="001">99999</controlfield>
            <datafield tag="245" ind1="0" ind2="0">
                <subfield code="a">Namespaced title</subfield>
            </datafield>
        </record>"#;

        let record = marcxml_to_record(xml).unwrap();
        assert_eq!(record.get_control_field("001"), Some("99999"));
        let fields = record.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Namespaced title"));
    }

    #[test]
    fn test_parse_marcxml_with_prefix_namespace() {
        let xml = r#"<marc:record xmlns:marc="http://www.loc.gov/MARC21/slim">
            <marc:leader>01234nam a2200289 a 4500</marc:leader>
            <marc:controlfield tag="001">88888</marc:controlfield>
            <marc:datafield tag="245" ind1="1" ind2="0">
                <marc:subfield code="a">Prefixed title</marc:subfield>
            </marc:datafield>
        </marc:record>"#;

        let record = marcxml_to_record(xml).unwrap();
        assert_eq!(record.get_control_field("001"), Some("88888"));
        let fields = record.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Prefixed title"));
    }

    #[test]
    fn test_parse_marcxml_collection() {
        let xml = r#"<collection xmlns="http://www.loc.gov/MARC21/slim">
            <record>
                <leader>01234nam a2200289 a 4500</leader>
                <controlfield tag="001">rec1</controlfield>
            </record>
            <record>
                <leader>01234nam a2200289 a 4500</leader>
                <controlfield tag="001">rec2</controlfield>
            </record>
        </collection>"#;

        let records = marcxml_to_records(xml).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].get_control_field("001"), Some("rec1"));
        assert_eq!(records[1].get_control_field("001"), Some("rec2"));
    }

    #[test]
    fn test_parse_marcxml_collection_with_prefix() {
        let xml = r#"<marc:collection xmlns:marc="http://www.loc.gov/MARC21/slim">
            <marc:record>
                <marc:leader>01234nam a2200289 a 4500</marc:leader>
                <marc:controlfield tag="001">pfx1</marc:controlfield>
            </marc:record>
            <marc:record>
                <marc:leader>01234nam a2200289 a 4500</marc:leader>
                <marc:controlfield tag="001">pfx2</marc:controlfield>
            </marc:record>
        </marc:collection>"#;

        let records = marcxml_to_records(xml).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].get_control_field("001"), Some("pfx1"));
        assert_eq!(records[1].get_control_field("001"), Some("pfx2"));
    }

    #[test]
    fn test_marcxml_with_multiple_subfields() {
        let mut record = Record::new(make_test_leader());

        let mut field = Field::new("650", ' ', '0');
        field.add_subfield('a', "Subject".to_string());
        field.add_subfield('v', "Subdivision".to_string());
        field.add_subfield('x', "General subdivision".to_string());
        record.add_field(field);

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        let fields = restored.get_fields("650").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Subject"));
        assert_eq!(fields[0].get_subfield('v'), Some("Subdivision"));
        assert_eq!(fields[0].get_subfield('x'), Some("General subdivision"));
    }

    #[test]
    fn test_marcxml_with_multiple_fields_same_tag() {
        let mut record = Record::new(make_test_leader());

        for i in 1..=3 {
            let mut field = Field::new("650", ' ', '0');
            field.add_subfield('a', format!("Subject {i}"));
            record.add_field(field);
        }

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        let fields = restored.get_fields("650").collect::<Vec<_>>();
        assert_eq!(fields.len(), 3);
    }

    /// MARCXML must round-trip whitespace-only control-field values without
    /// stripping them. `008` (fixed-length 40-char control field) in
    /// particular is often all spaces on minimal records; losing that
    /// content silently changes the record's semantics.
    #[test]
    fn test_marcxml_roundtrip_whitespace_only_control_field() {
        let mut record = Record::new(make_test_leader());
        // 3 spaces — a whitespace-only control value
        record.add_control_field("008", "   ");

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        assert_eq!(restored.get_control_field("008"), Some("   "));
    }

    /// MARCXML must round-trip a subfield whose text content is a single
    /// space.
    #[test]
    fn test_marcxml_roundtrip_whitespace_only_subfield() {
        let mut record = Record::new(make_test_leader());
        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', " ".to_string());
        record.add_field(field);

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        let fields = restored.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some(" "));
    }

    /// XML 1.1 §2.11 requires CR, CRLF, NEL, and LSEP to normalize to LF
    /// in both raw text and CDATA content (CDATA is part of the document
    /// entity per the same section).
    #[test]
    fn test_marcxml_normalizes_eols_per_xml11_2_11() {
        fn assert_subfield_a(payload: &str, expected: &str) {
            let xml = format!(
                "<record>\
                    <leader>01234nam a2200289 a 4500</leader>\
                    <controlfield tag=\"001\">x</controlfield>\
                    <datafield tag=\"500\" ind1=\" \" ind2=\" \">\
                        <subfield code=\"a\">{payload}</subfield>\
                    </datafield>\
                </record>"
            );
            let record = marcxml_to_record(&xml).unwrap();
            let fields = record.get_fields("500").collect::<Vec<_>>();
            assert_eq!(fields[0].get_subfield('a'), Some(expected));
        }

        // Raw text: CR / CRLF / lone CR all collapse to LF.
        assert_subfield_a("line1\r\nline2\rline3", "line1\nline2\nline3");
        // CDATA: same normalization applies inside <![CDATA[...]]>.
        assert_subfield_a("<![CDATA[a\r\nb\rc]]>", "a\nb\nc");
    }

    /// Round-trip a subfield carrying a literal LF: the writer preserves
    /// the byte and the reader's normalization leaves LF unchanged.
    #[test]
    fn test_marcxml_roundtrip_subfield_with_newline() {
        let mut record = Record::new(make_test_leader());
        let mut field = Field::new("500", ' ', ' ');
        field.add_subfield('a', "first\nsecond".to_string());
        record.add_field(field);

        let xml = record_to_marcxml(&record).unwrap();
        let restored = marcxml_to_record(&xml).unwrap();

        let fields = restored.get_fields("500").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("first\nsecond"));
    }

    #[test]
    fn test_parse_full_marcxml_record() {
        // A complete MARCXML record (standard namespace, control and data fields)
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <record xmlns="http://www.loc.gov/MARC21/slim">
            <leader>01142cam  2200301 a 4500</leader>
            <controlfield tag="001">92005291</controlfield>
            <controlfield tag="008">920219s1990    mau           001 0 eng  </controlfield>
            <datafield tag="020" ind1=" " ind2=" ">
                <subfield code="a">0262031418</subfield>
            </datafield>
            <datafield tag="245" ind1="1" ind2="0">
                <subfield code="a">Introduction to algorithms /</subfield>
                <subfield code="c">Thomas H. Cormen ... [et al.].</subfield>
            </datafield>
            <datafield tag="650" ind1=" " ind2="0">
                <subfield code="a">Computer programming.</subfield>
            </datafield>
            <datafield tag="650" ind1=" " ind2="0">
                <subfield code="a">Computer algorithms.</subfield>
            </datafield>
        </record>"#;

        let record = marcxml_to_record(xml).unwrap();
        assert_eq!(record.get_control_field("001"), Some("92005291"));

        let title_fields = record.get_fields("245").collect::<Vec<_>>();
        assert_eq!(
            title_fields[0].get_subfield('a'),
            Some("Introduction to algorithms /")
        );
        assert_eq!(
            title_fields[0].get_subfield('c'),
            Some("Thomas H. Cormen ... [et al.].")
        );

        let subjects = record.get_fields("650").collect::<Vec<_>>();
        assert_eq!(subjects.len(), 2);
        assert_eq!(subjects[0].get_subfield('a'), Some("Computer programming."));
        assert_eq!(subjects[1].get_subfield('a'), Some("Computer algorithms."));
    }

    // A leader byte 10 (indicator count, normally '2') of 'X' trips
    // `MarcError::InvalidLeader` (E002) at `Leader::from_bytes`.
    fn xml_record_with_bad_leader(seq: u32) -> String {
        format!(
            r#"<record>
                <leader>00150nam aX2200061   4500</leader>
                <controlfield tag="001">bad-{seq:03}</controlfield>
            </record>"#
        )
    }

    fn xml_record_ok(seq: u32) -> String {
        format!(
            r#"<record>
                <leader>00150nam a2200061   4500</leader>
                <controlfield tag="001">ok-{seq:03}</controlfield>
            </record>"#
        )
    }

    #[test]
    fn marcxml_reader_keeps_field_text_that_looks_like_markup() {
        let mut record = Record::new(Leader::default());
        let mut field = crate::record::Field::new("245", '1', '0');
        field.add_subfield('a', r#"see xmlns="http://x" here"#.to_string());
        field.add_subfield('b', "a <b:c> tag".to_string());
        record.add_field(field);
        let xml = record_to_marcxml(&record).unwrap();
        let back = marcxml_to_record(&xml).unwrap();
        let f = back.get_fields("245").next().unwrap();
        assert_eq!(f.get_subfield('a'), Some(r#"see xmlns="http://x" here"#));
        assert_eq!(f.get_subfield('b'), Some("a <b:c> tag"));

        let cdata = r#"<record><leader>00000nam a2200000   4500</leader>
            <datafield tag="500" ind1=" " ind2=" "><subfield code="a"><![CDATA[x <b:c> xmlns:q="u" y]]></subfield></datafield>
            </record>"#;
        let back = marcxml_to_record(cdata).unwrap();
        assert_eq!(
            back.get_fields("500").next().unwrap().get_subfield('a'),
            Some(r#"x <b:c> xmlns:q="u" y"#)
        );
    }

    #[test]
    fn marcxml_writer_refuses_characters_xml_does_not_allow() {
        let mut values = Record::new(Leader::default());
        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', "Title\u{0}".to_string());
        values.add_field(field);
        let mut control = Record::new(Leader::default());
        control.add_control_field("001", "id\u{ffff}");
        let mut indicator = Record::new(Leader::default());
        indicator.add_field(Field::new("245", '\u{1f}', '0'));
        for record in [values, control, indicator] {
            let err = record_to_marcxml(&record).unwrap_err();
            assert!(matches!(err, MarcError::WriterError { .. }), "{err:?}");
        }
    }

    #[test]
    fn marcxml_writer_keeps_whitespace_and_reads_it_back() {
        let mut record = Record::new(Leader::default());
        record.add_control_field("001", "a\r\nb");
        let mut field = Field::new("245", '\t', '\n');
        field.add_subfield('a', "x\ty\r".to_string());
        record.add_field(field);
        let xml = record_to_marcxml(&record).unwrap();
        assert!(xml.contains(r#"ind1="&#9;" ind2="&#10;""#), "{xml}");
        let back = marcxml_to_record(&xml).unwrap();
        assert_eq!(back.get_control_field("001"), Some("a\r\nb"));
        let field = back.get_field("245").unwrap();
        assert_eq!((field.indicator1, field.indicator2), ('\t', '\n'));
        assert_eq!(field.get_subfield('a'), Some("x\ty\r"));
    }

    #[test]
    fn non_ascii_leader_is_an_invalid_leader_in_marcxml_and_json() {
        for leader in [
            "00000nam a2200000   45\u{e9}",
            "00000n\u{e9}m a2200000   4500",
        ] {
            let xml = format!("<record><leader>{leader}</leader></record>");
            let err = marcxml_to_record(&xml).unwrap_err();
            assert_eq!(err.code(), "E002", "{leader}: {err}");
            let json = format!(r#"{{"leader":"{leader}","fields":[]}}"#);
            let err = crate::json::json_to_record(&json).unwrap_err();
            assert_eq!(err.code(), "E002", "{leader}: {err}");
        }
    }

    #[test]
    fn marcxml_reader_accepts_any_element_prefix() {
        for prefix in ["marc:", "m-x:", "m.x:", ""] {
            let xml = format!(
                r#"<{prefix}collection xmlns="http://www.loc.gov/MARC21/slim" xmlns:m-x="http://www.loc.gov/MARC21/slim" xmlns:m.x="http://www.loc.gov/MARC21/slim" xmlns:marc="http://www.loc.gov/MARC21/slim">
                  <{prefix}record><{prefix}leader>00000nam a2200000   4500</{prefix}leader>
                    <{prefix}controlfield tag="001">id-1</{prefix}controlfield>
                    <{prefix}datafield tag="245" ind1="1" ind2="0"><{prefix}subfield code="a">T</{prefix}subfield></{prefix}datafield>
                  </{prefix}record></{prefix}collection>"#
            );
            let records = marcxml_to_records(&xml).unwrap();
            assert_eq!(records.len(), 1, "{prefix}");
            assert_eq!(
                records[0].get_control_field("001"),
                Some("id-1"),
                "{prefix}"
            );
            assert_eq!(
                records[0]
                    .get_fields("245")
                    .next()
                    .unwrap()
                    .get_subfield('a'),
                Some("T"),
                "{prefix}"
            );
            assert_eq!(
                marcxml_to_records_strict(&xml).unwrap().len(),
                1,
                "{prefix}"
            );
        }
    }

    #[test]
    fn marcxml_to_records_reads_leaders_with_blank_lengths() {
        // The form K10plus sends over SRU: both lengths blank.
        let blank = r#"<record>
                <leader>     cam a22      c 4500</leader>
                <controlfield tag="001">blank-002</controlfield>
                <datafield tag="245" ind1="0" ind2="0"><subfield code="a">Title</subfield></datafield>
            </record>"#;
        let xml = format!(
            "<collection>{}{blank}{}</collection>",
            xml_record_ok(1),
            xml_record_ok(3),
        );
        let records = marcxml_to_records(&xml).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[1].get_control_field("001"), Some("blank-002"));
        assert_eq!(records[1].leader.cataloging_form, 'c');
        assert!(
            record_to_marcxml(&records[1])
                .unwrap()
                .contains("<leader>00000cam a2200000 c 4500</leader>")
        );

        // Written as ISO 2709, the record gets its real lengths.
        let mut bytes = Vec::new();
        crate::writer::MarcWriter::new(&mut bytes)
            .write_record(&records[1])
            .unwrap();
        assert_eq!(&bytes[..5], format!("{:05}", bytes.len()).as_bytes());
        assert_ne!(&bytes[12..17], b"00000");
    }

    #[test]
    fn marcxml_to_record_leader_error_carries_record_index() {
        let xml = xml_record_with_bad_leader(1);
        let err = marcxml_to_record(&xml).unwrap_err();
        match err {
            MarcError::InvalidLeader { record_index, .. } => {
                assert_eq!(record_index, Some(1));
            },
            other => panic!("expected InvalidLeader, got {other:?}"),
        }
    }

    #[test]
    fn marcxml_to_records_leader_error_identifies_failing_record() {
        let xml = format!(
            "<collection>{}{}{}</collection>",
            xml_record_ok(1),
            xml_record_ok(2),
            xml_record_with_bad_leader(3),
        );
        let err = marcxml_to_records(&xml).unwrap_err();
        match err {
            MarcError::InvalidLeader { record_index, .. } => {
                assert_eq!(record_index, Some(3));
            },
            other => panic!("expected InvalidLeader, got {other:?}"),
        }
    }

    fn record_with_datafield(datafield: &str) -> String {
        format!("<record><leader>00000nam a2200000   4500</leader>{datafield}</record>")
    }

    /// The E401 message and record index for a record that fails to read.
    fn xml_error(xml: &str) -> (String, Option<usize>) {
        match marcxml_to_record(xml).unwrap_err() {
            MarcError::XmlError {
                cause,
                record_index,
                ..
            } => (cause.to_string(), record_index),
            other => panic!("expected XmlError, got {other:?}"),
        }
    }

    #[test]
    fn marcxml_indicator_longer_than_one_character_is_an_error() {
        let ind1 = record_with_datafield(
            r#"<datafield tag="245" ind1="10" ind2="0"><subfield code="a">T</subfield></datafield>"#,
        );
        let (message, record_index) = xml_error(&ind1);
        assert!(
            message.contains(r#"datafield 245: ind1 "10" is not one character"#),
            "{message}"
        );
        assert_eq!(record_index, Some(1));

        let ind2 = record_with_datafield(r#"<datafield tag="650" ind1=" " ind2="07"/>"#);
        let (message, _) = xml_error(&ind2);
        assert!(
            message.contains(r#"datafield 650: ind2 "07" is not one character"#),
            "{message}"
        );
    }

    #[test]
    fn marcxml_subfield_code_not_one_character_is_an_error() {
        let long = record_with_datafield(
            r#"<datafield tag="245" ind1="1" ind2="0"><subfield code="ab">T</subfield></datafield>"#,
        );
        let (message, _) = xml_error(&long);
        assert!(
            message.contains(r#"datafield 245: subfield code "ab" is not one character"#),
            "{message}"
        );

        for subfield in [
            r#"<subfield code="">T</subfield>"#,
            "<subfield>T</subfield>",
            r#"<subfield code=""/>"#,
        ] {
            let xml = record_with_datafield(&format!(
                r#"<datafield tag="245" ind1="1" ind2="0">{subfield}</datafield>"#
            ));
            let (message, _) = xml_error(&xml);
            assert!(
                message.contains(r#"datafield 245: subfield code "" is not one character"#),
                "{subfield}: {message}"
            );
        }
    }

    #[test]
    fn marcxml_empty_or_missing_indicator_reads_as_blank() {
        let xml = record_with_datafield(
            r#"<datafield tag="245" ind1=""><subfield code="a">T</subfield></datafield>"#,
        );
        let record = marcxml_to_record(&xml).unwrap();
        let field = record.get_field("245").unwrap();
        assert_eq!((field.indicator1, field.indicator2), (' ', ' '));
        assert_eq!(field.get_subfield('a'), Some("T"));
    }

    #[test]
    fn marcxml_to_records_code_error_identifies_failing_record() {
        let bad = record_with_datafield(
            r#"<datafield tag="245" ind1="1" ind2="0"><subfield code="ab">T</subfield></datafield>"#,
        );
        let xml = format!(
            "<collection>{}{}{bad}</collection>",
            xml_record_ok(1),
            xml_record_ok(2)
        );
        match marcxml_to_records(&xml).unwrap_err() {
            MarcError::XmlError { record_index, .. } => assert_eq!(record_index, Some(3)),
            other => panic!("expected XmlError, got {other:?}"),
        }
        match marcxml_to_records_strict(&xml.replace(
            "<collection>",
            r#"<collection xmlns="http://www.loc.gov/MARC21/slim">"#,
        ))
        .unwrap_err()
        {
            MarcError::XmlError { record_index, .. } => assert_eq!(record_index, Some(3)),
            other => panic!("expected XmlError, got {other:?}"),
        }
    }

    const STRICT_LEADER: &str = "<leader>00000nam a2200000   4500</leader>";

    fn strict_titles(xml: &str) -> Vec<String> {
        marcxml_to_records_strict(xml)
            .unwrap()
            .iter()
            .map(|record| {
                record
                    .get_field("245")
                    .and_then(|f| f.get_subfield('a'))
                    .unwrap_or("")
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn strict_reads_marcxml_namespace_elements() {
        let body = format!(
            r#"{STRICT_LEADER}<datafield tag="245" ind1="1" ind2="0"><subfield code="a">Caf&#233; &amp; tea</subfield></datafield>"#
        );
        let default_ns = format!(
            r#"<collection xmlns="http://www.loc.gov/MARC21/slim"><record>{body}</record></collection>"#
        );
        assert_eq!(strict_titles(&default_ns), ["Caf\u{e9} & tea"]);
        let prefixed = format!(
            r#"<marc:collection xmlns:marc="http://www.loc.gov/MARC21/slim"><marc:record>{}</marc:record></marc:collection>"#,
            body.replace('<', "<marc:").replace("<marc:/", "</marc:")
        );
        assert_eq!(strict_titles(&prefixed), ["Caf\u{e9} & tea"]);
        let bare = format!(r#"<record xmlns="http://www.loc.gov/MARC21/slim">{body}</record>"#);
        assert_eq!(strict_titles(&bare), ["Caf\u{e9} & tea"]);
    }

    #[test]
    fn strict_skips_elements_outside_the_marcxml_namespace() {
        let body = format!(
            r#"{STRICT_LEADER}<datafield tag="245" ind1="1" ind2="0"><subfield code="a">T</subfield></datafield>"#
        );
        let no_ns = format!("<collection><record>{body}</record></collection>");
        assert!(marcxml_to_records_strict(&no_ns).unwrap().is_empty());
        let other_ns = format!(
            r#"<collection xmlns="http://example.org/x"><record>{body}</record></collection>"#
        );
        assert!(marcxml_to_records_strict(&other_ns).unwrap().is_empty());
        // The text of a skipped element is part of the text around it.
        let mixed = format!(
            r#"<collection xmlns="http://www.loc.gov/MARC21/slim" xmlns:x="http://example.org/x"><x:note>skipped</x:note><record>{STRICT_LEADER}<datafield tag="245" ind1="1" ind2="0" x:extra="1"><subfield code='a' x:q='say "hi"'>one <x:i>two</x:i> three</subfield></datafield></record></collection>"#
        );
        assert_eq!(strict_titles(&mixed), ["one two three"]);
    }
}
