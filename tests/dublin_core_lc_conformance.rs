//! Dublin Core conformance with the Library of Congress stylesheet
//! `MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core).
//!
//! `tests/data/dublin-core/marc-input/` holds MARCXML records and
//! `tests/data/dublin-core/oai-dc-output/` the stylesheet's output for them;
//! the README there says how both were made. `tests/data/lc-books-2016/`
//! and `tests/data/lc-materials-2016/` hold Library of Congress catalog
//! records and the stylesheet's output for them, described in their READMEs. For each record, these tests
//! compare the values of each Dublin Core element, in order, between mrrc's
//! conversion and the stylesheet's output, with three adjustments:
//!
//! - mrrc converts the record without the fields and subfields that only
//!   LC's crosswalk maps (the stylesheet does not read them), so its output
//!   holds only values the stylesheet also writes.
//! - Runs of whitespace in each value become one space, and leading and
//!   trailing whitespace is dropped, on both sides. The stylesheet copies a
//!   whole field as its MARCXML text, so its separators are the input's
//!   indentation; mrrc joins subfields with one space.
//! - The stylesheet's output is adjusted for the differences the
//!   `mrrc::dublin_core` module documents: empty values and a bare
//!   `URN:ISBN:` are dropped, the leader type is split into its values, and
//!   the first copy of each 520 and 521 description is dropped.
//!
//! The tests also check that the stylesheet writes each element's values
//! together, in the order of `DublinCoreRecord::ELEMENT_NAMES`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mrrc::Record;
use mrrc::dublin_core::{DublinCoreRecord, record_to_dublin_core};
use mrrc::marcxml::marcxml_to_records;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

/// The fields only LC's crosswalk maps. The stylesheet does not read them.
const CROSSWALK_ONLY_TAGS: [&str; 14] = [
    "022", "024", "041", "050", "060", "080", "082", "246", "264", "340", "546", "651", "662",
    "751",
];

/// The subfields only LC's crosswalk maps, by tag. The stylesheet does not
/// read them.
const CROSSWALK_ONLY_SUBFIELDS: [(&str, char); 2] = [("260", 'g'), ("534", 't')];

/// The 008 positions only LC's crosswalk maps (Date 1, for dc:date).
const CROSSWALK_ONLY_008_POSITIONS: std::ops::Range<usize> = 7..11;

/// Each element's values for one record, by element name.
type Elements = BTreeMap<String, Vec<String>>;

fn data_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(relative)
}

/// Collapse runs of whitespace to one space and drop leading and trailing
/// whitespace, as the `normalize-space()` function of `XPath` does.
fn normalize(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// The `dc:` elements of each `oai_dc:dc` record in the stylesheet's output,
/// in document order, as (element name, text) pairs.
fn read_lc_output(xml: &str) -> Vec<Vec<(String, String)>> {
    let mut reader = Reader::from_str(xml);
    let mut records: Vec<Vec<(String, String)>> = Vec::new();
    let mut open: Option<(String, String)> = None;
    loop {
        match reader.read_event().expect("the stylesheet output is XML") {
            Event::Start(start) => {
                let name = start.name().as_ref().to_string();
                if name == "oai_dc:dc" {
                    records.push(Vec::new());
                } else if let Some(element) = name.strip_prefix("dc:") {
                    open = Some((element.to_string(), String::new()));
                }
            },
            Event::Empty(empty) => {
                let name = empty.name().as_ref().to_string();
                if let Some(element) = name.strip_prefix("dc:") {
                    let record = records.last_mut().expect("dc element inside oai_dc:dc");
                    record.push((element.to_string(), String::new()));
                }
            },
            Event::Text(text) => {
                if let Some((_, value)) = open.as_mut() {
                    value.push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            },
            Event::GeneralRef(reference) => {
                if let Some((_, value)) = open.as_mut() {
                    let character = match reference.resolve_char_ref().unwrap() {
                        Some(character) => character,
                        None => match &*reference {
                            "lt" => '<',
                            "gt" => '>',
                            "amp" => '&',
                            "apos" => '\'',
                            "quot" => '"',
                            other => panic!("unexpected entity &{other};"),
                        },
                    };
                    value.push(character);
                }
            },
            Event::End(end) => {
                if end.name().as_ref().starts_with("dc:")
                    && let Some(element) = open.take()
                {
                    let record = records.last_mut().expect("dc element inside oai_dc:dc");
                    record.push(element);
                }
            },
            Event::Eof => break,
            _ => {},
        }
    }
    records
}

/// The stylesheet's values for `record`, adjusted for the differences the
/// `mrrc::dublin_core` module documents.
fn expected_elements(lc: &[(String, String)], record: &Record) -> Elements {
    let mut elements = Elements::new();
    let mut descriptions = Vec::new();
    let mut leader_type_seen = false;
    for (name, text) in lc {
        let values = elements.entry(name.clone()).or_default();
        if name == "type" && !leader_type_seen {
            // The first dc:type is the leader's, its values run together.
            leader_type_seen = true;
            let mut rest = text.as_str();
            for word in ["collection", "manuscript"] {
                if let Some(after) = rest.strip_prefix(word) {
                    values.push(word.to_string());
                    rest = after;
                }
            }
            if !normalize(rest).is_empty() {
                values.push(normalize(rest));
            }
        } else if name == "description" {
            descriptions.push(normalize(text));
        } else {
            let value = normalize(text);
            let bare_isbn = name == "identifier" && value == "URN:ISBN:";
            if !value.is_empty() && !bare_isbn {
                values.push(value);
            }
        }
    }
    // The stylesheet writes each 520 and then each 521 before the 500-599
    // run, which repeats them.
    let repeated = record
        .data_fields()
        .filter(|field| field.tag == "520" || field.tag == "521")
        .count();
    let descriptions: Vec<String> = descriptions
        .into_iter()
        .skip(repeated)
        .filter(|value| !value.is_empty())
        .collect();
    elements.insert("description".to_string(), descriptions);
    elements.retain(|_, values| !values.is_empty());
    elements
}

/// mrrc's values, with whitespace normalized.
fn actual_elements(dc: &DublinCoreRecord) -> Elements {
    dc.elements()
        .into_iter()
        .filter(|(_, values)| !values.is_empty())
        .map(|(name, values)| {
            let values = values.iter().map(|value| normalize(value)).collect();
            (name.to_string(), values)
        })
        .collect()
}

/// `record` without the fields, subfields, and 008 positions that only
/// LC's crosswalk maps.
fn without_crosswalk_only_data(record: &Record) -> Record {
    let mut record = record.clone();
    record.remove_fields_where(|field| CROSSWALK_ONLY_TAGS.contains(&field.tag.as_str()));
    for field in record.data_fields_mut() {
        for (tag, code) in CROSSWALK_ONLY_SUBFIELDS {
            if field.tag == tag {
                field.remove_subfields(code);
            }
        }
    }
    for field in record.fields_mut() {
        if let Some(control) = field.as_control_mut()
            && control.tag == "008"
        {
            control.value = control
                .value
                .chars()
                .enumerate()
                .map(|(position, character)| {
                    if CROSSWALK_ONLY_008_POSITIONS.contains(&position) {
                        ' '
                    } else {
                        character
                    }
                })
                .collect();
        }
    }
    record
}

/// Compare every record of `dublin-core/marc-input/{name}.xml` with the
/// stylesheet's output in `dublin-core/oai-dc-output/{name}.xml`, and return
/// the stylesheet's adjusted values for each record.
fn assert_matches_lc(name: &str) -> Vec<Elements> {
    assert_files_match_lc(
        &format!("dublin-core/marc-input/{name}.xml"),
        &format!("dublin-core/oai-dc-output/{name}.xml"),
    )
}

/// Compare every record of the MARCXML file `input` with the stylesheet's
/// output for it in `output` (both under `tests/data`), and return the
/// stylesheet's adjusted values for each record.
fn assert_files_match_lc(input: &str, output: &str) -> Vec<Elements> {
    let name = input;
    let input = std::fs::read_to_string(data_path(input)).unwrap();
    let output = std::fs::read_to_string(data_path(output)).unwrap();
    let records = marcxml_to_records(&input).expect("the MARCXML input parses");
    let lc_records = read_lc_output(&output);
    assert!(!records.is_empty(), "{name}: no records");
    assert_eq!(
        records.len(),
        lc_records.len(),
        "{name}: record count differs from the stylesheet output"
    );

    let mut differences = Vec::new();
    let mut all_expected = Vec::new();
    for (index, (record, lc)) in records.iter().zip(&lc_records).enumerate() {
        // The stylesheet writes each element's values together, in the
        // order mrrc writes its elements.
        let mut lc_order: Vec<&str> = lc.iter().map(|(name, _)| name.as_str()).collect();
        lc_order.dedup();
        let mrrc_order: Vec<&str> = DublinCoreRecord::ELEMENT_NAMES
            .into_iter()
            .filter(|name| lc_order.contains(name))
            .collect();
        assert_eq!(
            lc_order,
            mrrc_order,
            "{name} record {}: element order",
            index + 1
        );

        let expected = expected_elements(lc, record);
        let dc = record_to_dublin_core(&without_crosswalk_only_data(record)).unwrap();
        let actual = actual_elements(&dc);
        if expected != actual {
            differences.push(format!(
                "record {}:\n  stylesheet: {expected:?}\n  mrrc:       {actual:?}",
                index + 1
            ));
        }
        all_expected.push(expected);
    }
    assert!(
        differences.is_empty(),
        "{name}: {} of {} records differ from the stylesheet\n{}",
        differences.len(),
        records.len(),
        differences.join("\n")
    );
    all_expected
}

#[test]
fn test_hand_built_records_match_lc_stylesheet() {
    let expected = assert_matches_lc("hand-built");

    // The hand-built records give a value for every element the stylesheet
    // writes, so the comparison covers each of them.
    let mut covered: Vec<&str> = expected
        .iter()
        .flat_map(|elements| elements.keys().map(String::as_str))
        .collect();
    covered.sort_unstable();
    covered.dedup();
    assert_eq!(
        covered,
        [
            "coverage",
            "creator",
            "date",
            "description",
            "format",
            "identifier",
            "language",
            "publisher",
            "relation",
            "rights",
            "subject",
            "title",
            "type",
        ]
    );
}

#[test]
fn test_lc_records_match_lc_stylesheet() {
    assert_matches_lc("lc-records");
}

#[test]
fn test_fixture_records_match_lc_stylesheet() {
    assert_matches_lc("fixtures");
}

#[test]
fn test_lc_books_2016_records_match_lc_stylesheet() {
    let expected = assert_files_match_lc("lc-books-2016/records.xml", "lc-books-2016/oai-dc.xml");
    assert_eq!(expected.len(), 50);
}

#[test]
fn test_lc_materials_2016_records_match_lc_stylesheet() {
    let expected = assert_files_match_lc(
        "lc-materials-2016/records.xml",
        "lc-materials-2016/oai-dc.xml",
    );
    assert_eq!(expected.len(), 62);
}
