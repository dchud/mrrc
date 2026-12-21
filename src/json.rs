//! JSON serialization and deserialization of MARC records.
//!
//! This module provides conversion between MARC records and a generic JSON representation.
//! The JSON format is a simple, flat structure with fields as keys and values/subfields
//! as objects.
//!
//! # Examples
//!
//! ```
//! use mrrc::{Record, Field, Leader, json};
//!
//! let mut record = Record::new(Leader::default());
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! record.add_field(field);
//!
//! let json = json::record_to_json(&record)?;
//! println!("{}", json);
//!
//! let restored = json::json_to_record(&json)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use crate::error::Result;
use crate::marc_record::MarcRecord;
use crate::record::{Field, Record, VariableField};
use serde_json::{Value, json};

/// Convert a MARC record to JSON.
///
/// Takes any record type: a bibliographic [`Record`], an
/// [`AuthorityRecord`](crate::AuthorityRecord), or a
/// [`HoldingsRecord`](crate::HoldingsRecord). All three produce the same
/// form, which [`json_to_record`] reads as a [`Record`].
///
/// Produces a JSON array where:
/// - First element is the leader
/// - Subsequent elements are control and data fields
/// - Each field is an object with the tag as key
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, json};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "Test".to_string());
/// record.add_field(field);
///
/// let json_value = json::record_to_json(&record)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// Returns an error if the record cannot be converted to JSON.
pub fn record_to_json<R: MarcRecord>(record: &R) -> Result<Value> {
    let mut fields = Vec::new();

    // Add leader as first item
    fields.push(json!({
        "leader": String::from_utf8_lossy(&record.leader().as_bytes()?).to_string()
    }));

    // Add the fields, in record order
    for field in record.fields() {
        let field = match field {
            VariableField::Control(control) => json!({
                control.tag.as_str(): control.value
            }),
            VariableField::Data(field) => {
                let mut subfield_map = serde_json::Map::new();
                for subfield in &field.subfields {
                    subfield_map.insert(
                        subfield.code.to_string(),
                        Value::String(subfield.value.clone()),
                    );
                }

                let field_obj = json!({
                    "ind1": field.indicator1.to_string(),
                    "ind2": field.indicator2.to_string(),
                    "subfields": subfield_map
                });

                let mut tag_obj = serde_json::Map::new();
                tag_obj.insert(field.tag.to_string(), field_obj);
                Value::Object(tag_obj)
            },
        };
        fields.push(field);
    }

    Ok(Value::Array(fields))
}

/// Convert JSON back to a MARC record.
///
/// Reverses the transformation performed by [`record_to_json`].
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, json};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "Test".to_string());
/// record.add_field(field);
///
/// let json_value = json::record_to_json(&record)?;
/// let restored = json::json_to_record(&json_value)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// Returns an error if the JSON is invalid or missing required fields.
pub fn json_to_record(json: &Value) -> Result<Record> {
    use crate::error::MarcError;
    use crate::iso2709::ParseContext;
    use crate::leader::Leader;

    let mut ctx = ParseContext::new();
    ctx.begin_record();

    let array = json
        .as_array()
        .ok_or_else(|| MarcError::invalid_field_msg("Expected JSON array".to_string()))?;

    if array.is_empty() {
        return Err(MarcError::invalid_field_msg("Empty JSON array".to_string()));
    }

    // First item should be leader
    let leader_obj = array[0]
        .as_object()
        .ok_or_else(|| MarcError::invalid_field_msg("First item must be object".to_string()))?;

    let leader_str = leader_obj
        .get("leader")
        .and_then(|v| v.as_str())
        .ok_or_else(|| MarcError::invalid_field_msg("Missing leader field".to_string()))?;

    let leader = Leader::from_text(leader_str).map_err(|e| e.with_position(&ctx))?;
    let mut record = Record::with_capacity(leader, array.len() - 1);

    // Process remaining fields
    for item in &array[1..] {
        let obj = item
            .as_object()
            .ok_or_else(|| MarcError::invalid_field_msg("Field must be object".to_string()))?;

        for (tag, value) in obj {
            if tag.len() != 3 {
                continue; // Skip invalid tags
            }

            // Check if it's a control field (001-009)
            if tag.as_str() < "010" {
                if let Some(str_value) = value.as_str() {
                    record.add_control_field(tag.as_str(), str_value.to_string());
                }
            } else {
                // Data field
                let field_obj = value.as_object().ok_or_else(|| {
                    MarcError::invalid_field_msg(format!("Field {tag} must be object"))
                })?;

                let ind1 = field_obj
                    .get("ind1")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.chars().next())
                    .ok_or_else(|| MarcError::invalid_field_msg("Missing ind1".to_string()))?;

                let ind2 = field_obj
                    .get("ind2")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.chars().next())
                    .ok_or_else(|| MarcError::invalid_field_msg("Missing ind2".to_string()))?;

                let mut field = Field::new(tag.as_str(), ind1, ind2);

                if let Some(subfields_obj) = field_obj.get("subfields").and_then(|v| v.as_object())
                {
                    for (code, value) in subfields_obj {
                        if let Some(code_char) = code.chars().next()
                            && let Some(str_value) = value.as_str()
                        {
                            field.add_subfield(code_char, str_value.to_string());
                        }
                    }
                }

                record.add_field(field);
            }
        }
    }

    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leader::Leader;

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
    fn test_record_to_json() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");

        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', "Test title".to_string());
        record.add_field(field);

        let json = record_to_json(&record).unwrap();
        let array = json.as_array().unwrap();

        assert!(array.len() >= 3); // leader, 001, 245
        assert!(array[0].get("leader").is_some());
    }

    #[test]
    fn test_json_roundtrip() {
        let mut record = Record::new(make_test_leader());
        record.add_control_field("001", "12345");

        let mut field = Field::new("245", '1', '0');
        field.add_subfield('a', "Test title".to_string());
        field.add_subfield('c', "Author".to_string());
        record.add_field(field);

        let json = record_to_json(&record).unwrap();
        let restored = json_to_record(&json).unwrap();

        assert_eq!(restored.get_control_field("001"), Some("12345"));
        let fields = restored.get_fields("245").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Test title"));
        assert_eq!(fields[0].get_subfield('c'), Some("Author"));
    }

    #[test]
    fn test_json_with_multiple_subfields() {
        let mut record = Record::new(make_test_leader());

        let mut field = Field::new("650", ' ', '0');
        field.add_subfield('a', "Subject".to_string());
        field.add_subfield('v', "Subdivision".to_string());
        field.add_subfield('x', "General subdivision".to_string());
        record.add_field(field);

        let json = record_to_json(&record).unwrap();
        let restored = json_to_record(&json).unwrap();

        let fields = restored.get_fields("650").collect::<Vec<_>>();
        assert_eq!(fields[0].get_subfield('a'), Some("Subject"));
        assert_eq!(fields[0].get_subfield('v'), Some("Subdivision"));
        assert_eq!(fields[0].get_subfield('x'), Some("General subdivision"));
    }

    #[test]
    fn test_json_with_multiple_fields_same_tag() {
        let mut record = Record::new(make_test_leader());

        for i in 1..=3 {
            let mut field = Field::new("650", ' ', '0');
            field.add_subfield('a', format!("Subject {i}"));
            record.add_field(field);
        }

        let json = record_to_json(&record).unwrap();
        let restored = json_to_record(&json).unwrap();

        let fields = restored.get_fields("650").collect::<Vec<_>>();
        assert_eq!(fields.len(), 3);
    }

    #[test]
    fn authority_and_holdings_records_serialize_like_a_record() {
        use crate::{AuthorityRecord, HoldingsRecord};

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
        let json = record_to_json(&authority).unwrap();
        assert_eq!(json, record_to_json(&record).unwrap());
        assert_eq!(json_to_record(&json).unwrap().fields(), authority.fields());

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
        let json = record_to_json(&holdings).unwrap();
        assert_eq!(json, record_to_json(&record).unwrap());
        assert_eq!(json_to_record(&json).unwrap().fields(), holdings.fields());
    }

    #[test]
    fn json_to_record_reads_a_leader_with_blank_lengths() {
        let json = serde_json::json!([
            { "leader": "     cam a22      c 4500" },
            { "001": "001-value" }
        ]);
        let record = json_to_record(&json).unwrap();
        assert_eq!(
            record.leader.as_bytes().unwrap(),
            b"00000cam a2200000 c 4500"
        );
        assert_eq!(record.get_control_field("001"), Some("001-value"));
    }

    #[test]
    fn json_to_record_leader_error_carries_record_index() {
        // Leader byte 10 (indicator count, normally '2') of 'X' trips
        // `MarcError::InvalidLeader` (E002).
        let bad = serde_json::json!([
            { "leader": "00150nam aX2200061   4500" },
            { "001": "001-value" }
        ]);
        let err = json_to_record(&bad).unwrap_err();
        match err {
            crate::error::MarcError::InvalidLeader { record_index, .. } => {
                assert_eq!(record_index, Some(1));
            },
            other => panic!("expected InvalidLeader, got {other:?}"),
        }
    }
}
