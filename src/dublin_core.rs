//! Dublin Core serialization of MARC records.
//!
//! This module converts a MARC bibliographic record to the 15 elements of the
//! Dublin Core Metadata Element Set (simple, unqualified Dublin Core):
//! title, creator, subject, description, publisher, contributor, date, type,
//! format, identifier, source, language, relation, coverage, and rights.
//!
//! # Mapping
//!
//! The conversion follows the Library of Congress stylesheet
//! `MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core) for every field the
//! stylesheet reads: the same fields, the same subfields, and the same order
//! of values. It also maps the fields that LC's
//! [MARC to Dublin Core crosswalk](https://www.loc.gov/marc/marc2dc.html)
//! lists and the stylesheet does not read, plus 264 as the counterpart of
//! 260; in each element their values follow the stylesheet's values. Where
//! the crosswalk and the stylesheet map a field differently, the conversion
//! follows the stylesheet: the name fields go to creator, so contributor is
//! always empty, and 786 goes to relation only.
//!
//! | Element | MARC fields |
//! |---------|-------------|
//! | title | 245 `$a $b $f $g $h $k`; 246, the same subfields |
//! | creator | 100, 110, 111, 700, 710, 711, 720, all subfields |
//! | type | Leader/06 and Leader/07; 655, all subfields |
//! | publisher | 260 `$a $b`; 264 with second indicator 1, `$a $b` |
//! | date | 260, each `$c`; 008/07-10 when it is a four-digit year; 260 `$g`; 264 with second indicator 1, `$c` |
//! | language | 008/35-37; the codes in 041 `$a $b $d $e $f $g $h $j` not already listed; 546, the lettered subfields |
//! | format | 856, each `$q`; 340, the lettered subfields |
//! | description | 500-599 except 506, 530, 540, 546, first `$a` |
//! | subject | 600, 610, 611, 630, 650, 653 `$a $b $c $d $q`; 050, 060, 080, 082, each `$a` |
//! | coverage | 752 `$a $b $c $d`; 651 `$a`; 662 `$a`-`$h`; 751 `$a` |
//! | relation | 530 `$a $b $c $d $u`; 760-787 `$o $t` |
//! | identifier | 856, first `$u`; 020 first `$a` as `URN:ISBN:`; 022 first `$a` as `URN:ISSN:`; 024 first `$a` |
//! | rights | 506, 540, first `$a` |
//! | source | 534, first `$t` |
//!
//! The elements are written in the order of LC's stylesheet, as in the
//! table, followed by contributor and source, which the stylesheet does not
//! write; see [`DublinCoreRecord::ELEMENT_NAMES`].
//!
//! A field gives one value unless the table says "each": the subfields it
//! names, in field order, joined by single spaces, with the cataloging
//! punctuation kept. The leader gives up to three type values: `collection`
//! for Leader/07 `c`; `manuscript` for Leader/06 `d`, `f`, `p`, or `t`; and
//! the resource type for Leader/06 (`text`, `cartographic`,
//! `notated music`, `sound recording`, `still image`, `moving image`,
//! `three dimensional object`, `software, multimedia`, or `mixed material`).
//!
//! The output differs from the stylesheet's in four ways:
//!
//! - No element is written without a value. The stylesheet writes an empty
//!   `dc:type` or `dc:language` when the leader or the 008 gives none, and a
//!   bare `URN:ISBN:` for an 020 without `$a`.
//! - Each leader type is its own value. The stylesheet writes them into one
//!   `dc:type` with no separator, such as `collectionmanuscripttext`.
//! - A 520 or 521 gives one description. The stylesheet writes each twice.
//! - The subfields of a creator or 655 are joined by single spaces. The
//!   stylesheet copies the field's MARCXML text, so its separators are the
//!   whitespace between the subfield elements of its input.
//!
//! # API Patterns
//!
//! Two conversion approaches are provided:
//! - **Intermediate struct**: [`record_to_dublin_core()`] returns a `DublinCoreRecord` struct
//!   for programmatic access to the 15 elements
//! - **Direct XML**: [`record_to_dublin_core_xml()`] directly converts to XML format in one call
//!
//! # Examples
//!
//! Direct XML conversion (convenience function):
//! ```
//! use mrrc::{Record, Field, Leader, dublin_core};
//!
//! let mut record = Record::new(Leader::default());
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! record.add_field(field);
//!
//! let xml = dublin_core::record_to_dublin_core_xml(&record)?;
//! println!("{}", xml);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Intermediate struct (for programmatic access):
//! ```
//! use mrrc::{Record, Field, Leader, dublin_core};
//!
//! let mut record = Record::new(Leader::default());
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! record.add_field(field);
//!
//! let dc = dublin_core::record_to_dublin_core(&record)?;
//! println!("Title: {:?}", dc.title);
//! println!("Creator: {:?}", dc.creator);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use crate::error::Result;
use crate::record::{Field, Record, Subfield};

/// Dublin Core metadata record
///
/// Each element holds its values in output order, and the fields are in
/// element output order; [`DublinCoreRecord::elements`] gives them with
/// their element names. See the [module documentation](self) for the MARC
/// fields each element reads.
#[derive(Debug, Clone, Default)]
pub struct DublinCoreRecord {
    /// dc:title - Title of the resource (245, 246)
    pub title: Vec<String>,
    /// dc:creator - Entity responsible for the resource (100, 110, 111,
    /// 700, 710, 711, 720)
    pub creator: Vec<String>,
    /// dc:type - Nature or genre of the resource (Leader/06, Leader/07, 655)
    pub dc_type: Vec<String>,
    /// dc:publisher - Entity responsible for making the resource available
    /// (260, 264)
    pub publisher: Vec<String>,
    /// dc:date - Point or period of time associated with the resource
    /// (260, 264, 008/07-10)
    pub date: Vec<String>,
    /// dc:language - Language of the resource (008/35-37, 041, 546)
    pub language: Vec<String>,
    /// dc:format - File format, physical medium, or dimensions of the
    /// resource (856 `$q`, 340)
    pub format: Vec<String>,
    /// dc:description - Account of the resource (5XX notes)
    pub description: Vec<String>,
    /// dc:subject - Topic of the resource (600, 610, 611, 630, 650, 653,
    /// and the 050, 060, 080, 082 classification numbers)
    pub subject: Vec<String>,
    /// dc:coverage - Spatial or temporal topic of the resource (752, 651,
    /// 662, 751)
    pub coverage: Vec<String>,
    /// dc:relation - Related resource (530, 760-787)
    pub relation: Vec<String>,
    /// dc:identifier - Unambiguous reference to the resource (856 `$u`,
    /// 020, 022, 024)
    pub identifier: Vec<String>,
    /// dc:rights - Information about rights held in and over the resource
    /// (506, 540)
    pub rights: Vec<String>,
    /// dc:contributor - Entity responsible for making contributions to the
    /// resource. The conversion writes every name field to `creator`, as
    /// LC's stylesheet does, and leaves this empty.
    pub contributor: Vec<String>,
    /// dc:source - Related resource from which the resource is derived
    /// (534 `$t`)
    pub source: Vec<String>,
}

impl DublinCoreRecord {
    /// The element names in output order: the order of LC's stylesheet,
    /// then `contributor` and `source`, which the stylesheet does not write.
    pub const ELEMENT_NAMES: [&'static str; 15] = [
        "title",
        "creator",
        "type",
        "publisher",
        "date",
        "language",
        "format",
        "description",
        "subject",
        "coverage",
        "relation",
        "identifier",
        "rights",
        "contributor",
        "source",
    ];

    /// Each element's name and values, in the order of
    /// [`ELEMENT_NAMES`](Self::ELEMENT_NAMES).
    ///
    /// ```
    /// use mrrc::dublin_core::DublinCoreRecord;
    ///
    /// let dc = DublinCoreRecord {
    ///     title: vec!["Walden".to_string()],
    ///     ..DublinCoreRecord::default()
    /// };
    /// assert_eq!(dc.elements()[0], ("title", &["Walden".to_string()][..]));
    /// ```
    #[must_use]
    pub fn elements(&self) -> [(&'static str, &[String]); 15] {
        [
            ("title", &self.title),
            ("creator", &self.creator),
            ("type", &self.dc_type),
            ("publisher", &self.publisher),
            ("date", &self.date),
            ("language", &self.language),
            ("format", &self.format),
            ("description", &self.description),
            ("subject", &self.subject),
            ("coverage", &self.coverage),
            ("relation", &self.relation),
            ("identifier", &self.identifier),
            ("rights", &self.rights),
            ("contributor", &self.contributor),
            ("source", &self.source),
        ]
    }
}

/// The subfields LC's stylesheet takes from 245, also used for 246.
const TITLE_CODES: &str = "abfghk";

/// The subfields LC's stylesheet takes from each subject heading field.
const SUBJECT_CODES: &str = "abcdq";

/// The subject heading fields, in the order LC's stylesheet writes them.
const SUBJECT_TAGS: [&str; 6] = ["600", "610", "611", "630", "650", "653"];

/// The name fields LC's stylesheet writes as creators.
const CREATOR_TAGS: [&str; 7] = ["100", "110", "111", "700", "710", "711", "720"];

/// The linking entry fields LC's stylesheet writes as relations.
const LINKING_TAGS: [&str; 15] = [
    "760", "762", "765", "767", "770", "772", "773", "774", "775", "776", "777", "780", "785",
    "786", "787",
];

/// The classification number fields the crosswalk maps to subject.
const CLASSIFICATION_TAGS: [&str; 4] = ["050", "060", "080", "082"];

/// The 041 subfields that hold language codes the crosswalk maps.
const LANGUAGE_CODE_SUBFIELDS: &str = "abdefghj";

/// Convert a MARC record to Dublin Core metadata.
///
/// Maps MARC fields to Dublin Core elements as described in the
/// [module documentation](self): LC's `MARC21slim2OAIDC.xsl` stylesheet,
/// plus the fields LC's MARC to Dublin Core crosswalk maps and the
/// stylesheet does not read.
/// This function returns an intermediate `DublinCoreRecord` struct that can be
/// serialized to XML using [`dublin_core_to_xml()`] or used directly for programmatic
/// access to the 15 Dublin Core elements.
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, dublin_core};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "My Book :".to_string());
/// field.add_subfield('b', "a story /".to_string());
/// field.add_subfield('c', "by Jane Doe.".to_string());
/// record.add_field(field);
///
/// let dc = dublin_core::record_to_dublin_core(&record)?;
/// assert_eq!(dc.title, ["My Book : a story /"]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # See also
///
/// - [`record_to_dublin_core_xml()`] - Convenience function combining this with XML serialization
///
/// # Errors
///
/// Returns an error if the record cannot be converted.
pub fn record_to_dublin_core(record: &Record) -> Result<DublinCoreRecord> {
    let fields: Vec<&Field> = record.data_fields().collect();
    let fixed = record.get_control_field("008").unwrap_or("");
    let mut dc = DublinCoreRecord::default();

    extract_titles(&fields, &mut dc);
    extract_creators(&fields, &mut dc);
    extract_types(record, &fields, &mut dc);
    extract_publishers(&fields, &mut dc);
    extract_dates(&fields, fixed, &mut dc);
    extract_languages(&fields, fixed, &mut dc);
    extract_formats(&fields, &mut dc);
    extract_descriptions(&fields, &mut dc);
    extract_subjects(&fields, &mut dc);
    extract_coverage(&fields, &mut dc);
    extract_relations(&fields, &mut dc);
    extract_identifiers(&fields, &mut dc);
    extract_rights(&fields, &mut dc);
    extract_sources(&fields, &mut dc);

    Ok(dc)
}

/// Convert a MARC record directly to Dublin Core XML format.
///
/// Convenience function that combines [`record_to_dublin_core()`] and [`dublin_core_to_xml()`]
/// in a single call for simplified API when XML output is desired.
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, dublin_core};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "My Book".to_string());
/// record.add_field(field);
///
/// let xml = dublin_core::record_to_dublin_core_xml(&record)?;
/// println!("{xml}");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # See also
///
/// - [`record_to_dublin_core()`] - If you need the intermediate `DublinCoreRecord` struct
/// - [`dublin_core_to_xml()`] - For serializing an existing `DublinCoreRecord`
///
/// # Errors
///
/// Returns [`crate::MarcError::WriterError`] for a value holding a character
/// XML 1.0 does not allow.
pub fn record_to_dublin_core_xml(record: &Record) -> Result<String> {
    let dc = record_to_dublin_core(record)?;
    dublin_core_to_xml(&dc)
}

/// The fields of `fields` with a tag in `tags`, in record order.
fn tagged<'a>(fields: &'a [&'a Field], tags: &'a [&str]) -> impl Iterator<Item = &'a Field> {
    fields
        .iter()
        .copied()
        .filter(move |field| tags.iter().any(|tag| field.tag == *tag))
}

/// The values of the subfields of `field` whose codes are in `codes`, in
/// field order, joined by single spaces.
fn select(field: &Field, codes: &str) -> String {
    join(
        field
            .subfields
            .iter()
            .filter(|subfield| codes.contains(subfield.code)),
    )
}

/// The values of all the subfields of `field`, joined by single spaces.
fn whole(field: &Field) -> String {
    join(field.subfields.iter())
}

/// The values of the lettered subfields of `field`, joined by single spaces.
fn lettered(field: &Field) -> String {
    join(
        field
            .subfields
            .iter()
            .filter(|subfield| subfield.code.is_ascii_lowercase()),
    )
}

/// The values of `subfields`, joined by single spaces.
fn join<'a>(subfields: impl Iterator<Item = &'a Subfield>) -> String {
    let mut value = String::new();
    for (index, subfield) in subfields.enumerate() {
        if index > 0 {
            value.push(' ');
        }
        value.push_str(&subfield.value);
    }
    value
}

/// The value of the first subfield of `field` with `code`, or an empty
/// string.
fn first(field: &Field, code: char) -> String {
    field.get_subfield(code).unwrap_or_default().to_string()
}

/// The values of each subfield of `field` with `code`, in field order.
fn each(field: &Field, code: char) -> impl Iterator<Item = String> + '_ {
    field.subfields_by_code(code).map(str::to_string)
}

/// The characters of `value` at the zero-based positions `start` up to
/// `start + len`, as many as it has.
fn positions(value: &str, start: usize, len: usize) -> String {
    value.chars().skip(start).take(len).collect()
}

/// Add `value` to `values` unless it is empty or only whitespace.
fn push(values: &mut Vec<String>, value: String) {
    if !value.trim().is_empty() {
        values.push(value);
    }
}

fn extract_titles(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["245"]) {
        push(&mut dc.title, select(field, TITLE_CODES));
    }
    for field in tagged(fields, &["246"]) {
        push(&mut dc.title, select(field, TITLE_CODES));
    }
}

fn extract_creators(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &CREATOR_TAGS) {
        push(&mut dc.creator, whole(field));
    }
}

/// The resource type LC's stylesheet gives a Leader/06 value.
fn resource_type(record_type: char) -> Option<&'static str> {
    match record_type {
        'a' | 't' => Some("text"),
        'e' | 'f' => Some("cartographic"),
        'c' | 'd' => Some("notated music"),
        'i' | 'j' => Some("sound recording"),
        'k' => Some("still image"),
        'g' => Some("moving image"),
        'r' => Some("three dimensional object"),
        'm' => Some("software, multimedia"),
        'p' => Some("mixed material"),
        _ => None,
    }
}

fn extract_types(record: &Record, fields: &[&Field], dc: &mut DublinCoreRecord) {
    let leader = &record.leader;
    if leader.bibliographic_level == 'c' {
        dc.dc_type.push("collection".to_string());
    }
    if matches!(leader.record_type, 'd' | 'f' | 'p' | 't') {
        dc.dc_type.push("manuscript".to_string());
    }
    if let Some(resource_type) = resource_type(leader.record_type) {
        dc.dc_type.push(resource_type.to_string());
    }
    for field in tagged(fields, &["655"]) {
        push(&mut dc.dc_type, whole(field));
    }
}

fn extract_publishers(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["260"]) {
        push(&mut dc.publisher, select(field, "ab"));
    }
    for field in tagged(fields, &["264"]).filter(|field| field.indicator2 == '1') {
        push(&mut dc.publisher, select(field, "ab"));
    }
}

fn extract_dates(fields: &[&Field], fixed: &str, dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["260"]) {
        for date in each(field, 'c') {
            push(&mut dc.date, date);
        }
    }
    let date1 = positions(fixed, 7, 4);
    if date1.len() == 4 && date1.bytes().all(|byte| byte.is_ascii_digit()) {
        dc.date.push(date1);
    }
    for field in tagged(fields, &["260", "264"]) {
        let code = match (field.tag.as_str(), field.indicator2) {
            ("260", _) => 'g',
            (_, '1') => 'c',
            _ => continue,
        };
        for date in each(field, code) {
            push(&mut dc.date, date);
        }
    }
}

/// The language codes in a 041 subfield: its whitespace-separated words,
/// with a word of several three-letter codes written together split into
/// them.
fn language_codes(value: &str) -> Vec<&str> {
    let mut codes = Vec::new();
    for word in value.split_whitespace() {
        if word.len() > 3 && word.len() % 3 == 0 && word.bytes().all(|b| b.is_ascii_alphabetic()) {
            codes.extend(
                (0..word.len())
                    .step_by(3)
                    .map(|start| &word[start..start + 3]),
            );
        } else {
            codes.push(word);
        }
    }
    codes
}

fn extract_languages(fields: &[&Field], fixed: &str, dc: &mut DublinCoreRecord) {
    push(&mut dc.language, positions(fixed, 35, 3));
    for field in tagged(fields, &["041", "546"]) {
        if field.tag == "546" {
            push(&mut dc.language, lettered(field));
            continue;
        }
        let subfields = field
            .subfields
            .iter()
            .filter(|subfield| LANGUAGE_CODE_SUBFIELDS.contains(subfield.code));
        for subfield in subfields {
            for code in language_codes(&subfield.value) {
                if !dc.language.iter().any(|language| language == code) {
                    dc.language.push(code.to_string());
                }
            }
        }
    }
}

fn extract_formats(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["856"]) {
        for format in each(field, 'q') {
            push(&mut dc.format, format);
        }
    }
    for field in tagged(fields, &["340"]) {
        push(&mut dc.format, lettered(field));
    }
}

/// Whether LC's stylesheet writes the `$a` of a field with `tag` as a
/// description: 500-599, except the fields the crosswalk maps elsewhere.
fn is_description_tag(tag: &str) -> bool {
    let bytes = tag.as_bytes();
    bytes.len() == 3
        && bytes[0] == b'5'
        && bytes[1].is_ascii_digit()
        && bytes[2].is_ascii_digit()
        && !matches!(tag, "506" | "530" | "540" | "546")
}

fn extract_descriptions(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in fields.iter().filter(|field| is_description_tag(&field.tag)) {
        push(&mut dc.description, first(field, 'a'));
    }
}

fn extract_subjects(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for tag in SUBJECT_TAGS {
        for field in tagged(fields, &[tag]) {
            push(&mut dc.subject, select(field, SUBJECT_CODES));
        }
    }
    for field in tagged(fields, &CLASSIFICATION_TAGS) {
        for number in each(field, 'a') {
            push(&mut dc.subject, number);
        }
    }
}

fn extract_coverage(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["752"]) {
        push(&mut dc.coverage, select(field, "abcd"));
    }
    for field in tagged(fields, &["651", "662", "751"]) {
        let codes = if field.tag == "662" { "abcdefgh" } else { "a" };
        push(&mut dc.coverage, select(field, codes));
    }
}

fn extract_relations(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["530"]) {
        push(&mut dc.relation, select(field, "abcdu"));
    }
    for field in tagged(fields, &LINKING_TAGS) {
        push(&mut dc.relation, select(field, "ot"));
    }
}

fn extract_identifiers(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["856"]) {
        push(&mut dc.identifier, first(field, 'u'));
    }
    for field in tagged(fields, &["020"]) {
        let isbn = first(field, 'a');
        if !isbn.trim().is_empty() {
            dc.identifier.push(format!("URN:ISBN:{isbn}"));
        }
    }
    for field in tagged(fields, &["022", "024"]) {
        let number = first(field, 'a');
        if number.trim().is_empty() {
            continue;
        }
        if field.tag == "022" {
            dc.identifier.push(format!("URN:ISSN:{number}"));
        } else {
            dc.identifier.push(number);
        }
    }
}

fn extract_rights(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["506"]) {
        push(&mut dc.rights, first(field, 'a'));
    }
    for field in tagged(fields, &["540"]) {
        push(&mut dc.rights, first(field, 'a'));
    }
}

fn extract_sources(fields: &[&Field], dc: &mut DublinCoreRecord) {
    for field in tagged(fields, &["534"]) {
        push(&mut dc.source, first(field, 't'));
    }
}

/// Serialize Dublin Core record to XML format.
///
/// Produces RDF/XML: an `rdf:RDF` element holding one `rdf:Description`
/// with a `dc:` element for each value, in the order of
/// [`DublinCoreRecord::elements`].
///
/// # Errors
///
/// Returns [`crate::MarcError::WriterError`] for a value holding a character
/// XML 1.0 does not allow.
pub fn dublin_core_to_xml(dc: &DublinCoreRecord) -> Result<String> {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" ");
    xml.push_str("xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    xml.push_str("  <rdf:Description>\n");

    for (name, values) in dc.elements() {
        for value in values {
            xml.push_str("    <dc:");
            xml.push_str(name);
            xml.push('>');
            crate::xml_escape::escape_text(&mut xml, value)?;
            xml.push_str("</dc:");
            xml.push_str(name);
            xml.push_str(">\n");
        }
    }

    xml.push_str("  </rdf:Description>\n");
    xml.push_str("</rdf:RDF>\n");

    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Leader;
    use crate::record::{Field, Record};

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
            cataloging_form: 'a',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        }
    }

    fn field(tag: &str, ind1: char, ind2: char, subfields: &[(char, &str)]) -> Field {
        let mut field = Field::new(tag, ind1, ind2);
        for (code, value) in subfields {
            field.add_subfield_str(*code, value);
        }
        field
    }

    fn record_with(fields: Vec<Field>) -> Record {
        let mut record = Record::new(make_test_leader());
        for field in fields {
            record.add_field(field);
        }
        record
    }

    fn convert(record: &Record) -> DublinCoreRecord {
        record_to_dublin_core(record).expect("Failed to convert")
    }

    #[test]
    fn test_title_extraction() {
        let record = record_with(vec![field("245", '1', '0', &[('a', "Test Title")])]);
        assert_eq!(convert(&record).title, ["Test Title"]);
    }

    #[test]
    fn test_title_with_subtitle() {
        let record = record_with(vec![field(
            "245",
            '1',
            '0',
            &[('a', "Main Title :"), ('b', "Subtitle")],
        )]);
        assert_eq!(convert(&record).title, ["Main Title : Subtitle"]);
    }

    #[test]
    fn test_title_takes_lc_subfields_only() {
        // $c (statement of responsibility) and $n/$p (part) are not in the
        // stylesheet's 245 selection; $f, $g, $h, $k are.
        let record = record_with(vec![field(
            "245",
            '1',
            '0',
            &[
                ('a', "Papers,"),
                ('f', "1900-1950"),
                ('g', "bulk 1920-1930"),
                ('h', "[manuscript] /"),
                ('k', "Correspondence."),
                ('n', "Part 1,"),
                ('p', "Letters."),
                ('c', "compiled by Jane Doe."),
            ],
        )]);
        assert_eq!(
            convert(&record).title,
            ["Papers, 1900-1950 bulk 1920-1930 [manuscript] / Correspondence."]
        );
    }

    #[test]
    fn test_varying_title_follows_main_title() {
        let record = record_with(vec![
            field(
                "246",
                '3',
                '0',
                &[('i', "Cover title:"), ('a', "Other title"), ('6', "880-01")],
            ),
            field("245", '1', '0', &[('a', "Main title")]),
        ]);
        assert_eq!(convert(&record).title, ["Main title", "Other title"]);
    }

    #[test]
    fn test_creator_extraction() {
        let record = record_with(vec![field("100", '1', ' ', &[('a', "Smith, John")])]);
        assert_eq!(convert(&record).creator, ["Smith, John"]);
    }

    #[test]
    fn test_creators_take_all_subfields_in_record_order() {
        let record = record_with(vec![
            field("700", '1', ' ', &[('a', "Roe, Richard,"), ('e', "editor.")]),
            field(
                "100",
                '1',
                ' ',
                &[('a', "Doe, Jane,"), ('d', "1950-"), ('4', "aut")],
            ),
            field(
                "111",
                '2',
                ' ',
                &[('a', "Conference on Things"), ('d', "(2001)")],
            ),
            field("710", '2', ' ', &[('a', "Example Society.")]),
            field("711", '2', ' ', &[('a', "Annual Meeting")]),
            field("720", ' ', ' ', &[('a', "Uncontrolled Name")]),
            field("110", '2', ' ', &[('a', "Example Corporation.")]),
        ]);
        let dc = convert(&record);
        assert_eq!(
            dc.creator,
            [
                "Roe, Richard, editor.",
                "Doe, Jane, 1950- aut",
                "Conference on Things (2001)",
                "Example Society.",
                "Annual Meeting",
                "Uncontrolled Name",
                "Example Corporation.",
            ]
        );
        assert!(dc.contributor.is_empty());
    }

    #[test]
    fn test_subject_extraction() {
        let record = record_with(vec![field("650", ' ', '0', &[('a', "Science Fiction")])]);
        assert_eq!(convert(&record).subject, ["Science Fiction"]);
    }

    #[test]
    fn test_subjects_grouped_by_tag_with_lc_subfields() {
        let record = record_with(vec![
            field(
                "650",
                ' ',
                '0',
                &[('a', "Science"), ('x', "History"), ('z', "France.")],
            ),
            field("653", ' ', ' ', &[('a', "keyword")]),
            field(
                "600",
                '1',
                '0',
                &[
                    ('a', "Lincoln, Abraham,"),
                    ('d', "1809-1865"),
                    ('x', "Assassination."),
                ],
            ),
            field("630", '0', '0', &[('a', "Bible."), ('p', "Genesis")]),
            field("611", '2', '0', &[('a', "Expo"), ('c', "(Paris)")]),
            field(
                "610",
                '2',
                '0',
                &[('a', "United Nations."), ('b', "Council")],
            ),
            field("082", '0', '4', &[('a', "530.1"), ('2', "23")]),
            field("050", '0', '0', &[('a', "QC6"), ('b', ".E5 1990")]),
        ]);
        assert_eq!(
            convert(&record).subject,
            [
                "Lincoln, Abraham, 1809-1865",
                "United Nations. Council",
                "Expo (Paris)",
                "Bible.",
                "Science",
                "keyword",
                "530.1",
                "QC6",
            ]
        );
    }

    #[test]
    fn test_descriptions_from_notes_once_each() {
        let record = record_with(vec![
            field("500", ' ', ' ', &[('a', "General note.")]),
            field("520", ' ', ' ', &[('a', "This is a summary")]),
            field("521", ' ', ' ', &[('a', "Adults.")]),
            field("504", ' ', ' ', &[('a', "Includes index.")]),
            field("505", '0', '0', &[('t', "Enhanced contents only")]),
            field("506", ' ', ' ', &[('a', "Open access.")]),
            field("530", ' ', ' ', &[('a', "Also online.")]),
            field("540", ' ', ' ', &[('a', "Public domain.")]),
            field("546", ' ', ' ', &[('a', "In English.")]),
            field("534", ' ', ' ', &[('p', "Reprint of:"), ('t', "Old title")]),
        ]);
        assert_eq!(
            convert(&record).description,
            [
                "General note.",
                "This is a summary",
                "Adults.",
                "Includes index.",
            ]
        );
    }

    #[test]
    fn test_description_from_summary() {
        let record = record_with(vec![field("520", ' ', ' ', &[('a', "This is a summary")])]);
        assert_eq!(convert(&record).description, ["This is a summary"]);
    }

    #[test]
    fn test_publishers_and_dates() {
        let record = record_with(vec![
            field(
                "260",
                ' ',
                ' ',
                &[
                    ('a', "New York :"),
                    ('b', "Wiley,"),
                    ('c', "c1995."),
                    ('g', "(1997 printing)"),
                ],
            ),
            field(
                "264",
                ' ',
                '1',
                &[('a', "Boston :"), ('b', "Beacon,"), ('c', "[2015]")],
            ),
            field("264", ' ', '4', &[('c', "©2014")]),
        ]);
        let dc = convert(&record);
        assert_eq!(dc.publisher, ["New York : Wiley,", "Boston : Beacon,"]);
        assert_eq!(dc.date, ["c1995.", "(1997 printing)", "[2015]"]);
    }

    #[test]
    fn test_date_from_008_when_four_digits() {
        let mut record = record_with(vec![field("260", ' ', ' ', &[('c', "1995.")])]);
        record.add_control_field("008", "950101s1995    nyu           000 0 eng d");
        assert_eq!(convert(&record).date, ["1995.", "1995"]);

        let mut record = Record::new(make_test_leader());
        record.add_control_field("008", "950101n19uu    nyu           000 0 eng d");
        assert!(convert(&record).date.is_empty());
    }

    #[test]
    fn test_leader_types() {
        let cases = [
            ('a', 'm', vec!["text"]),
            ('t', 'm', vec!["manuscript", "text"]),
            ('p', 'c', vec!["collection", "manuscript", "mixed material"]),
            ('e', 'm', vec!["cartographic"]),
            ('f', 'm', vec!["manuscript", "cartographic"]),
            ('c', 'm', vec!["notated music"]),
            ('d', 'm', vec!["manuscript", "notated music"]),
            ('i', 'm', vec!["sound recording"]),
            ('j', 'm', vec!["sound recording"]),
            ('k', 'm', vec!["still image"]),
            ('g', 'm', vec!["moving image"]),
            ('r', 'm', vec!["three dimensional object"]),
            ('m', 'm', vec!["software, multimedia"]),
            ('o', 'm', vec![]),
            ('a', 'c', vec!["collection", "text"]),
        ];
        for (record_type, level, expected) in cases {
            let mut leader = make_test_leader();
            leader.record_type = record_type;
            leader.bibliographic_level = level;
            let record = Record::new(leader);
            assert_eq!(
                convert(&record).dc_type,
                expected,
                "Leader/06 {record_type}, Leader/07 {level}"
            );
        }
    }

    #[test]
    fn test_genre_form_types_follow_leader_type() {
        let record = record_with(vec![field(
            "655",
            ' ',
            '7',
            &[('a', "Detective fiction."), ('2', "lcgft")],
        )]);
        assert_eq!(
            convert(&record).dc_type,
            ["text", "Detective fiction. lcgft"]
        );
    }

    #[test]
    fn test_isbn_identifier() {
        let record = record_with(vec![field("020", ' ', ' ', &[('a', "1234567890")])]);
        assert_eq!(convert(&record).identifier, ["URN:ISBN:1234567890"]);
    }

    #[test]
    fn test_identifiers() {
        let record = record_with(vec![
            field("020", ' ', ' ', &[('z', "0000000000")]),
            field("020", ' ', ' ', &[('a', "0471958697 (cloth)")]),
            field("022", '0', ' ', &[('a', "1234-5679")]),
            field("024", '1', ' ', &[('a', "012345678905")]),
            field(
                "856",
                '4',
                '0',
                &[('u', "http://example.org/a"), ('q', "text/html")],
            ),
            field("856", '4', '1', &[('3', "Table of contents")]),
        ]);
        let dc = convert(&record);
        assert_eq!(
            dc.identifier,
            [
                "http://example.org/a",
                "URN:ISBN:0471958697 (cloth)",
                "URN:ISSN:1234-5679",
                "012345678905",
            ]
        );
        assert_eq!(dc.format, ["text/html"]);
    }

    #[test]
    fn test_control_number_is_not_an_identifier() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");
        assert!(convert(&record).identifier.is_empty());
    }

    #[test]
    fn test_language_from_008() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("008", "950101s1995    nyu           000 0 fre d");
        assert_eq!(convert(&record).language, ["fre"]);

        let mut record = Record::new(make_test_leader());
        record.add_control_field("008", "950101s1995    nyu           000 0     ");
        assert!(convert(&record).language.is_empty());
    }

    #[test]
    fn test_language_extraction() {
        let mut record = record_with(vec![
            field(
                "041",
                '1',
                ' ',
                &[('a', "eng fre"), ('h', "gerrus"), ('2', "iso639-2")],
            ),
            field("546", ' ', ' ', &[('a', "Text in English and French.")]),
        ]);
        record.add_control_field("008", "950101s1995    nyu           000 0 eng d");
        assert_eq!(
            convert(&record).language,
            ["eng", "fre", "ger", "rus", "Text in English and French."]
        );
    }

    #[test]
    fn test_formats() {
        let record = record_with(vec![
            field("856", '4', '0', &[('q', "application/pdf"), ('q', "PDF")]),
            field(
                "340",
                ' ',
                ' ',
                &[('a', "parchment"), ('b', "20 cm"), ('2', "rdamat")],
            ),
        ]);
        assert_eq!(
            convert(&record).format,
            ["application/pdf", "PDF", "parchment 20 cm"]
        );
    }

    #[test]
    fn test_coverage() {
        let record = record_with(vec![
            field(
                "651",
                ' ',
                '0',
                &[('a', "Paris (France)"), ('x', "History.")],
            ),
            field(
                "752",
                ' ',
                ' ',
                &[('a', "United States"), ('b', "Ohio"), ('d', "Columbus.")],
            ),
            field(
                "662",
                ' ',
                ' ',
                &[('a', "Canada"), ('b', "Ontario"), ('d', "Toronto.")],
            ),
            field("751", ' ', ' ', &[('a', "Rome (Italy)"), ('e', "place.")]),
        ]);
        assert_eq!(
            convert(&record).coverage,
            [
                "United States Ohio Columbus.",
                "Paris (France)",
                "Canada Ontario Toronto.",
                "Rome (Italy)",
            ]
        );
    }

    #[test]
    fn test_relations_and_source() {
        let record = record_with(vec![
            field(
                "773",
                '0',
                ' ',
                &[('t', "Host journal."), ('g', "Vol. 1"), ('o', "ID1")],
            ),
            field(
                "530",
                ' ',
                ' ',
                &[('a', "Also available online."), ('u', "http://example.org")],
            ),
            field("786", '0', ' ', &[('t', "Data source")]),
            field(
                "534",
                ' ',
                ' ',
                &[('p', "Originally issued:"), ('t', "Old title.")],
            ),
        ]);
        let dc = convert(&record);
        assert_eq!(
            dc.relation,
            [
                "Also available online. http://example.org",
                "Host journal. ID1",
                "Data source",
            ]
        );
        assert_eq!(dc.source, ["Old title."]);
    }

    #[test]
    fn test_rights() {
        let record = record_with(vec![
            field("540", ' ', ' ', &[('a', "Public domain.")]),
            field(
                "506",
                ' ',
                ' ',
                &[('a', "Open access."), ('a', "Second $a")],
            ),
        ]);
        assert_eq!(convert(&record).rights, ["Open access.", "Public domain."]);
    }

    #[test]
    fn test_no_empty_values() {
        let record = record_with(vec![
            field(
                "245",
                '1',
                '0',
                &[('c', "Only a statement of responsibility.")],
            ),
            field("260", ' ', ' ', &[('c', "1999.")]),
            field("500", ' ', ' ', &[('5', "DLC")]),
            field("856", '4', '0', &[('z', "Public note")]),
        ]);
        let dc = convert(&record);
        assert!(dc.title.is_empty());
        assert!(dc.publisher.is_empty());
        assert!(dc.description.is_empty());
        assert!(dc.identifier.is_empty());
        assert_eq!(dc.date, ["1999."]);
    }

    #[test]
    fn test_dublin_core_to_xml() {
        let record = record_with(vec![field("245", '1', '0', &[('a', "Test")])]);
        let xml = dublin_core_to_xml(&convert(&record)).unwrap();

        assert!(xml.contains("<?xml"));
        assert!(xml.contains("rdf:RDF"));
        assert!(xml.contains("<dc:title>Test</dc:title>"));
        assert!(xml.contains("<dc:type>text</dc:type>"));
    }

    #[test]
    fn test_elements_follow_element_names() {
        let names = DublinCoreRecord::default().elements().map(|(name, _)| name);
        assert_eq!(names, DublinCoreRecord::ELEMENT_NAMES);
    }

    #[test]
    fn test_dublin_core_to_xml_writes_elements_in_order() {
        let dc = DublinCoreRecord {
            title: vec!["T".to_string()],
            creator: vec!["C".to_string()],
            dc_type: vec!["text".to_string()],
            publisher: vec!["P".to_string()],
            date: vec!["1999".to_string()],
            language: vec!["eng".to_string()],
            format: vec!["F".to_string()],
            description: vec!["D".to_string()],
            subject: vec!["S".to_string()],
            coverage: vec!["Cov".to_string()],
            relation: vec!["R".to_string()],
            identifier: vec!["I".to_string()],
            rights: vec!["Rights".to_string()],
            contributor: vec!["Con".to_string()],
            source: vec!["Src".to_string()],
        };
        let xml = dublin_core_to_xml(&dc).unwrap();
        let written: Vec<&str> = xml
            .lines()
            .filter_map(|line| line.trim().strip_prefix("<dc:"))
            .filter_map(|rest| rest.split('>').next())
            .collect();
        assert_eq!(written, DublinCoreRecord::ELEMENT_NAMES);
    }

    #[test]
    fn test_xml_escaping() {
        let record = record_with(vec![field(
            "245",
            '1',
            '0',
            &[('a', "Title with <brackets> & ampersand")],
        )]);
        let xml = dublin_core_to_xml(&convert(&record)).unwrap();

        assert!(xml.contains("&lt;"));
        assert!(xml.contains("&gt;"));
        assert!(xml.contains("&amp;"));
    }

    #[test]
    fn test_xml_writer_refuses_characters_xml_does_not_allow() {
        let record = record_with(vec![field("245", '1', '0', &[('a', "Title\u{1}")])]);
        let err = record_to_dublin_core_xml(&record).unwrap_err();
        assert!(
            matches!(err, crate::MarcError::WriterError { .. }),
            "{err:?}"
        );
        assert!(err.to_string().contains("U+0001"), "{err}");
    }
}
