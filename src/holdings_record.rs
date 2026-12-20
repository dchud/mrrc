//! MARC Holdings Record structures and utilities.
//!
//! Holdings records describe the specific holdings information for bibliographic items,
//! including location, call numbers, and enumeration/chronology information for serials.
//! They are linked to bibliographic records but maintain separate MARC records.

use crate::leader::Leader;
use crate::marc_record::{MarcRecord, sealed::FieldStorage};
use crate::record::{Field, VariableField};
use crate::record_helpers::control_field_char_at;
use crate::tag::Tag;
use serde::{Deserialize, Serialize};

/// A MARC Holdings record (Type x/y/v/u, Leader/06)
///
/// Like [`Record`](crate::Record), a holdings record holds one list of
/// fields, control fields and data fields together, in record order. The role
/// accessors, such as [`locations`](Self::locations), select fields from that
/// list by tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HoldingsRecord {
    /// Record leader (24 bytes)
    pub leader: Leader,
    /// Every field, in record order.
    fields: Vec<VariableField>,
    /// Non-fatal errors accumulated while parsing this record. Always
    /// empty in `RecoveryMode::Strict`. Wrapped in `Arc` so cloning is
    /// cheap. Skipped during serialization.
    #[serde(skip)]
    pub errors: std::sync::Arc<Vec<crate::error::MarcError>>,
}

impl FieldStorage for HoldingsRecord {
    #[inline]
    fn storage(&self) -> &Vec<VariableField> {
        &self.fields
    }

    #[inline]
    fn storage_mut(&mut self) -> &mut Vec<VariableField> {
        &mut self.fields
    }
}

/// Type of holdings record (Leader/06)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldingsType {
    /// x - Single-part item holdings (monographs)
    SinglePartItem,
    /// y - Serial item holdings
    SerialItem,
    /// v - Multipart item holdings (sets and multivolume monographs)
    MultipartItem,
    /// u - Unknown
    Unknown,
}

/// Acquisition status (008/06)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcquisitionStatus {
    /// 0 - Other
    Other,
    /// 1 - Received and complete
    ReceivedAndComplete,
    /// 2 - On order
    OnOrder,
    /// 3 - Received and incomplete
    ReceivedAndIncomplete,
}

/// Method of acquisition (008/07)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MethodOfAcquisition {
    /// u - Unknown
    Unknown,
    /// f - Free
    Free,
    /// g - Gift
    Gift,
    /// l - Legal deposit
    LegalDeposit,
    /// m - Membership
    Membership,
    /// p - Purchase
    Purchase,
    /// e - Exchange
    Exchange,
}

/// Completeness of holdings (008/16)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Completeness {
    /// 1 - Complete
    Complete,
    /// 2 - Incomplete
    Incomplete,
    /// 3 - Scattered
    Scattered,
    /// 4 - Not applicable
    NotApplicable,
}

impl HoldingsRecord {
    /// Create a new holdings record with the given leader
    #[must_use]
    pub fn new(leader: Leader) -> Self {
        HoldingsRecord::with_capacity(leader, 0)
    }

    /// Create a new holdings record with room for `capacity` fields before
    /// its field list reallocates.
    #[must_use]
    pub fn with_capacity(leader: Leader, capacity: usize) -> Self {
        HoldingsRecord {
            leader,
            fields: Vec::with_capacity(capacity),
            errors: crate::error::empty_errors_arc(),
        }
    }

    /// Create a builder for fluently constructing holdings records
    #[must_use]
    pub fn builder(leader: Leader) -> HoldingsRecordBuilder {
        HoldingsRecordBuilder {
            record: HoldingsRecord::new(leader),
        }
    }

    crate::marc_record::record_field_methods!();

    /// Iterate over the location fields (852), in record order
    #[must_use]
    pub fn locations(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("852")
    }

    /// Iterate over the captions and pattern fields for basic units (853), in record order
    #[must_use]
    pub fn captions_basic(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("853")
    }

    /// Iterate over the captions and pattern fields for supplements (854), in record order
    #[must_use]
    pub fn captions_supplements(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("854")
    }

    /// Iterate over the captions and pattern fields for indexes (855), in record order
    #[must_use]
    pub fn captions_indexes(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("855")
    }

    /// Iterate over the enumeration and chronology fields for basic units (863), in record order
    #[must_use]
    pub fn enumeration_basic(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("863")
    }

    /// Iterate over the enumeration and chronology fields for supplements (864), in record order
    #[must_use]
    pub fn enumeration_supplements(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("864")
    }

    /// Iterate over the enumeration and chronology fields for indexes (865), in record order
    #[must_use]
    pub fn enumeration_indexes(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("865")
    }

    /// Iterate over the textual holdings fields for basic units (866), in record order
    #[must_use]
    pub fn textual_holdings_basic(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("866")
    }

    /// Iterate over the textual holdings fields for supplements (867), in record order
    #[must_use]
    pub fn textual_holdings_supplements(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("867")
    }

    /// Iterate over the textual holdings fields for indexes (868), in record order
    #[must_use]
    pub fn textual_holdings_indexes(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.get_fields("868")
    }

    /// Iterate over the item information fields (876-878) with a given
    /// tag, in record order
    #[must_use]
    pub fn get_item_information<'a>(
        &'a self,
        tag: &str,
    ) -> impl DoubleEndedIterator<Item = &'a Field> + Clone + use<'a> {
        self.get_fields(tag)
    }

    /// Get holdings type from leader
    #[must_use]
    pub fn holdings_type(&self) -> HoldingsType {
        match self.leader.record_type {
            'x' => HoldingsType::SinglePartItem,
            'y' => HoldingsType::SerialItem,
            'v' => HoldingsType::MultipartItem,
            _ => HoldingsType::Unknown,
        }
    }

    /// Get acquisition status from 008/06
    #[must_use]
    pub fn acquisition_status(&self) -> Option<AcquisitionStatus> {
        match control_field_char_at(self, "008", 6)? {
            '0' => Some(AcquisitionStatus::Other),
            '1' => Some(AcquisitionStatus::ReceivedAndComplete),
            '2' => Some(AcquisitionStatus::OnOrder),
            '3' => Some(AcquisitionStatus::ReceivedAndIncomplete),
            _ => None,
        }
    }

    /// Get method of acquisition from 008/07
    #[must_use]
    pub fn method_of_acquisition(&self) -> Option<MethodOfAcquisition> {
        match control_field_char_at(self, "008", 7)? {
            'u' => Some(MethodOfAcquisition::Unknown),
            'f' => Some(MethodOfAcquisition::Free),
            'g' => Some(MethodOfAcquisition::Gift),
            'l' => Some(MethodOfAcquisition::LegalDeposit),
            'm' => Some(MethodOfAcquisition::Membership),
            'p' => Some(MethodOfAcquisition::Purchase),
            'e' => Some(MethodOfAcquisition::Exchange),
            _ => None,
        }
    }

    /// Get completeness of holdings from 008/16
    #[must_use]
    pub fn completeness(&self) -> Option<Completeness> {
        match control_field_char_at(self, "008", 16)? {
            '1' => Some(Completeness::Complete),
            '2' => Some(Completeness::Incomplete),
            '3' => Some(Completeness::Scattered),
            '4' => Some(Completeness::NotApplicable),
            _ => None,
        }
    }

    /// Check if this is a serial holdings record
    #[must_use]
    pub fn is_serial(&self) -> bool {
        self.holdings_type() == HoldingsType::SerialItem
    }

    /// Check if this is a multipart item holdings record
    #[must_use]
    pub fn is_multipart(&self) -> bool {
        self.holdings_type() == HoldingsType::MultipartItem
    }
}

impl MarcRecord for HoldingsRecord {
    fn leader(&self) -> &Leader {
        &self.leader
    }

    fn leader_mut(&mut self) -> &mut Leader {
        &mut self.leader
    }
}

/// Builder for fluently constructing holdings records
#[derive(Debug)]
pub struct HoldingsRecordBuilder {
    record: HoldingsRecord,
}

impl HoldingsRecordBuilder {
    /// Add a control field
    #[must_use]
    pub fn control_field(mut self, tag: impl Into<Tag>, value: impl Into<String>) -> Self {
        self.record.add_control_field(tag, value);
        self
    }

    /// Add a data field
    #[must_use]
    pub fn add_field(mut self, field: Field) -> Self {
        self.record.add_field(field);
        self
    }

    /// Build the holdings record
    #[must_use]
    pub fn build(self) -> HoldingsRecord {
        self.record
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Subfield;

    fn create_test_leader() -> Leader {
        Leader {
            record_length: 1024,
            record_status: 'n',
            record_type: 'y',
            bibliographic_level: '|',
            control_record_type: ' ',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 300,
            encoding_level: '1',
            cataloging_form: 'a',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        }
    }

    #[test]
    fn test_create_holdings_record() {
        let leader = create_test_leader();
        let record = HoldingsRecord::new(leader);
        assert!(record.locations().next().is_none());
        assert!(record.textual_holdings_basic().next().is_none());
    }

    #[test]
    fn test_holdings_record_builder() {
        let leader = create_test_leader();
        let record = HoldingsRecord::builder(leader)
            .control_field(
                "008",
                "000101n| a azannaabn          |a aaa      ".to_string(),
            )
            .build();

        assert_eq!(
            record.get_control_field("008"),
            Some("000101n| a azannaabn          |a aaa      ")
        );
    }

    #[test]
    fn test_holdings_type_detection() {
        // Serial holdings
        let mut leader = create_test_leader();
        leader.record_type = 'y';
        let record = HoldingsRecord::new(leader.clone());
        assert_eq!(record.holdings_type(), HoldingsType::SerialItem);
        assert!(record.is_serial());

        // Multipart item holdings
        leader.record_type = 'v';
        let record = HoldingsRecord::new(leader.clone());
        assert_eq!(record.holdings_type(), HoldingsType::MultipartItem);
        assert!(record.is_multipart());

        // Single-part item holdings
        leader.record_type = 'x';
        let record = HoldingsRecord::new(leader);
        assert_eq!(record.holdings_type(), HoldingsType::SinglePartItem);
    }

    #[test]
    fn test_acquisition_status_parsing() {
        let leader = create_test_leader();

        // Received and complete (position 6 = '1')
        let record = HoldingsRecord::builder(leader.clone())
            .control_field(
                "008",
                "0001011 a azannaabn          |a aaa      ".to_string(),
            )
            .build();
        assert_eq!(
            record.acquisition_status(),
            Some(AcquisitionStatus::ReceivedAndComplete)
        );

        // On order (position 6 = '2')
        let record = HoldingsRecord::builder(leader.clone())
            .control_field(
                "008",
                "0001012 a azannaabn          |a aaa      ".to_string(),
            )
            .build();
        assert_eq!(
            record.acquisition_status(),
            Some(AcquisitionStatus::OnOrder)
        );

        // Received and incomplete (position 6 = '3')
        let record = HoldingsRecord::builder(leader)
            .control_field(
                "008",
                "0001013 a azannaabn          |a aaa      ".to_string(),
            )
            .build();
        assert_eq!(
            record.acquisition_status(),
            Some(AcquisitionStatus::ReceivedAndIncomplete)
        );
    }

    #[test]
    fn test_method_of_acquisition_parsing() {
        let leader = create_test_leader();

        // Purchase (position 7 = 'p')
        let record = HoldingsRecord::builder(leader.clone())
            .control_field("008", "00010n1pzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Purchase)
        );

        // Gift (position 7 = 'g')
        let record = HoldingsRecord::builder(leader)
            .control_field("008", "00010n1gzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Gift)
        );
    }

    #[test]
    fn test_completeness_parsing() {
        let leader = create_test_leader();

        // Create a 40-character 008 field with position 16 = '1' (Complete)
        let field_008_str = "0000001pzzzzzzzz1                       ".to_string();
        let record = HoldingsRecord::builder(leader)
            .control_field("008", field_008_str)
            .build();
        assert_eq!(record.completeness(), Some(Completeness::Complete));
    }

    #[test]
    fn test_add_location() {
        let leader = create_test_leader();
        let location = Field {
            tag: "852".into(),
            indicator1: ' ',
            indicator2: '1',
            subfields: smallvec::smallvec![Subfield {
                code: 'b',
                value: "Main Library".to_string(),
            }],
        };

        let record = HoldingsRecord::builder(leader).add_field(location).build();

        assert_eq!(record.locations().count(), 1);
        assert_eq!(record.locations().next().unwrap().tag, "852");
    }

    #[test]
    fn test_add_textual_holdings() {
        let leader = create_test_leader();
        let holdings = Field {
            tag: "866".into(),
            indicator1: '4',
            indicator2: '1',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "v.1 (1990)-v.10 (2000)".to_string(),
            }],
        };

        let record = HoldingsRecord::builder(leader).add_field(holdings).build();

        assert_eq!(record.textual_holdings_basic().count(), 1);
        assert_eq!(
            record
                .textual_holdings_basic()
                .next()
                .unwrap()
                .get_subfield('a'),
            Some("v.1 (1990)-v.10 (2000)")
        );
    }

    #[test]
    fn test_control_field_operations() {
        let leader = create_test_leader();
        let mut record = HoldingsRecord::new(leader);

        record.add_control_field("001", "ocm00123456".to_string());
        record.add_control_field("005", "20250101".to_string());

        assert_eq!(record.get_control_field("001"), Some("ocm00123456"));
        assert_eq!(record.get_control_field("005"), Some("20250101"));
    }

    #[test]
    fn test_acquisition_status_none() {
        let leader = create_test_leader();

        // Missing 008 field
        let record = HoldingsRecord::new(leader.clone());
        assert_eq!(record.acquisition_status(), None);

        // 008 field too short
        let record = HoldingsRecord::builder(leader)
            .control_field("008", "000".to_string())
            .build();
        assert_eq!(record.acquisition_status(), None);
    }

    #[test]
    fn test_method_of_acquisition_all_values() {
        let leader = create_test_leader();

        // Unknown
        let record = HoldingsRecord::builder(leader.clone())
            .control_field("008", "00010n1uzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Unknown)
        );

        // Free
        let record = HoldingsRecord::builder(leader.clone())
            .control_field("008", "00010n1fzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Free)
        );

        // Legal deposit
        let record = HoldingsRecord::builder(leader.clone())
            .control_field("008", "00010n1lzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::LegalDeposit)
        );

        // Membership
        let record = HoldingsRecord::builder(leader.clone())
            .control_field("008", "00010n1mzannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Membership)
        );

        // Exchange
        let record = HoldingsRecord::builder(leader)
            .control_field("008", "00010n1ezannaabn          |a aaa      ".to_string())
            .build();
        assert_eq!(
            record.method_of_acquisition(),
            Some(MethodOfAcquisition::Exchange)
        );
    }

    #[test]
    fn test_completeness_all_values() {
        let leader = create_test_leader();

        // Incomplete
        let record = HoldingsRecord::builder(leader.clone())
            .control_field(
                "008",
                "0000001pzzzzzzzz2                       ".to_string(),
            )
            .build();
        assert_eq!(record.completeness(), Some(Completeness::Incomplete));

        // Scattered
        let record = HoldingsRecord::builder(leader.clone())
            .control_field(
                "008",
                "0000001pzzzzzzzz3                       ".to_string(),
            )
            .build();
        assert_eq!(record.completeness(), Some(Completeness::Scattered));

        // Not applicable
        let record = HoldingsRecord::builder(leader)
            .control_field(
                "008",
                "0000001pzzzzzzzz4                       ".to_string(),
            )
            .build();
        assert_eq!(record.completeness(), Some(Completeness::NotApplicable));
    }

    #[test]
    fn test_captions_and_enumeration_fields() {
        let leader = create_test_leader();

        let caption_field = Field {
            tag: "853".into(),
            indicator1: ' ',
            indicator2: '1',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "v.".to_string(),
            }],
        };

        let enum_field = Field {
            tag: "863".into(),
            indicator1: ' ',
            indicator2: '1',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "v.1".to_string(),
            }],
        };

        let record = HoldingsRecord::builder(leader)
            .add_field(caption_field)
            .add_field(enum_field)
            .build();

        assert_eq!(record.captions_basic().count(), 1);
        assert_eq!(record.enumeration_basic().count(), 1);
        assert_eq!(record.captions_basic().next().unwrap().tag, "853");
        assert_eq!(record.enumeration_basic().next().unwrap().tag, "863");
    }

    #[test]
    fn test_item_information_fields() {
        let leader = create_test_leader();

        let item_876 = Field {
            tag: "876".into(),
            indicator1: ' ',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'p',
                value: "12345".to_string(),
            }],
        };

        let item_877 = Field {
            tag: "877".into(),
            indicator1: ' ',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'p',
                value: "12346".to_string(),
            }],
        };

        let record = HoldingsRecord::builder(leader)
            .add_field(item_876)
            .add_field(item_877)
            .build();

        assert!(record.get_item_information("876").next().is_some());
        assert!(record.get_item_information("877").next().is_some());
        assert_eq!(
            record.get_item_information("876").collect::<Vec<_>>().len(),
            1
        );
    }

    #[test]
    fn test_other_fields() {
        let leader = create_test_leader();

        let field_500 = Field {
            tag: "500".into(),
            indicator1: ' ',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "General note".to_string(),
            }],
        };

        let record = HoldingsRecord::builder(leader).add_field(field_500).build();

        assert!(record.get_field("500").is_some());
        assert_eq!(record.get_fields("500").collect::<Vec<_>>()[0].tag, "500");
    }

    #[test]
    fn test_single_part_item_type() {
        let mut leader = create_test_leader();
        leader.record_type = 'x';
        let record = HoldingsRecord::new(leader);
        assert_eq!(record.holdings_type(), HoldingsType::SinglePartItem);
        assert!(!record.is_serial());
        assert!(!record.is_multipart());
    }

    #[test]
    fn test_unknown_holdings_type() {
        let mut leader = create_test_leader();
        leader.record_type = 'z';
        let record = HoldingsRecord::new(leader);
        assert_eq!(record.holdings_type(), HoldingsType::Unknown);
    }

    #[test]
    fn get_field_returns_first_field_with_tag() {
        let leader = create_test_leader();
        let mut record = HoldingsRecord::new(leader);
        let field_a = Field {
            tag: "852".into(),
            indicator1: '0',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "MAIN".to_string(),
            }],
        };
        let field_b = Field {
            tag: "852".into(),
            indicator1: '0',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "BRANCH".to_string(),
            }],
        };
        record.add_field(field_a);
        record.add_field(field_b);

        let got = record.get_field("852").expect("852 field present");
        assert_eq!(got.get_subfield('a'), Some("MAIN"));
    }

    #[test]
    fn get_field_returns_none_for_absent_tag() {
        let leader = create_test_leader();
        let record = HoldingsRecord::new(leader);
        assert!(record.get_field("999").is_none());
    }

    #[test]
    fn get_field_or_err_returns_first_field_when_present() {
        let leader = create_test_leader();
        let mut record = HoldingsRecord::new(leader);
        let field = Field {
            tag: "852".into(),
            indicator1: '0',
            indicator2: ' ',
            subfields: smallvec::smallvec![Subfield {
                code: 'a',
                value: "MAIN".to_string(),
            }],
        };
        record.add_field(field);

        let got = record.get_field_or_err("852").expect("852 field present");
        assert_eq!(got.get_subfield('a'), Some("MAIN"));
    }

    #[test]
    fn get_field_or_err_returns_field_not_found_with_context() {
        let leader = create_test_leader();
        let mut record = HoldingsRecord::new(leader);
        record.add_control_field("001", "h00123456".to_string());

        let err = record
            .get_field_or_err("999")
            .expect_err("999 should be absent");
        match err {
            crate::error::MarcError::FieldNotFound {
                field_tag,
                record_control_number,
                record_index,
            } => {
                assert_eq!(field_tag, "999");
                assert_eq!(record_control_number.as_deref(), Some("h00123456"));
                assert_eq!(record_index, None);
            },
            other => panic!("expected FieldNotFound, got {other:?}"),
        }
    }
}
