//! MARC bibliographic record structures and operations.
//!
//! This module provides the core record types for working with MARC bibliographic records:
//! - [`Record`] — Main bibliographic record structure
//! - [`Field`] — Variable data fields (010+)
//! - [`Subfield`] — Named data elements within fields
//!
//! # Examples
//!
//! Create a record with the builder API:
//!
//! ```
//! use mrrc::{Record, Field, Leader};
//!
//! let leader = Leader {
//!     record_length: 0,
//!     record_status: 'n',
//!     record_type: 'a',
//!     bibliographic_level: 'm',
//!     control_record_type: ' ',
//!     character_coding: ' ',
//!     indicator_count: 2,
//!     subfield_code_count: 2,
//!     data_base_address: 0,
//!     encoding_level: ' ',
//!     cataloging_form: 'a',
//!     multipart_level: ' ',
//!     reserved: "4500".to_string(),
//! };
//!
//! let record = Record::builder(leader)
//!     .control_field_str("001", "12345")
//!     .field(
//!         Field::builder("245".to_string(), '1', '0')
//!             .subfield_str('a', "Title")
//!             .build()
//!     )
//!     .build();
//! ```
//!
//! Iterate over fields:
//!
//! ```
//! # use mrrc::{Leader, Record};
//! # let record = Record::new(Leader::default());
//! for field in record.fields_by_tag("650") {
//!     for value in field.subfields_by_code('a') {
//!         println!("Subject: {}", value);
//!     }
//! }
//! ```

use crate::leader::Leader;
use crate::marc_record::MarcRecord;
use foldhash::fast::FixedState;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::collections::BTreeMap;
use std::ops::Index;

/// Insertion-ordered map from a 3-byte MARC tag to its values, used for the
/// control-field and data-field maps of every record type.
///
/// Hashed with `foldhash`'s fixed-seed hasher rather than the default
/// `SipHash`: MARC tags are short, trusted keys for which a cryptographic hash
/// is needless overhead. [`IndexMap`] preserves insertion order independent of
/// the hasher, so record field ordering is unchanged.
pub type TagIndexMap<V> = IndexMap<String, V, FixedState>;

/// A MARC bibliographic record
///
/// Fields are stored in insertion order using `IndexMap`, preserving the order
/// in which fields were added to the record. This ensures round-trip fidelity
/// when serializing and deserializing records.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    /// Record leader (24 bytes)
    pub leader: Leader,
    /// Control fields (000-009) - tag -> values, preserves insertion order
    /// Multiple values per tag are supported (e.g., repeated 006/007 fields)
    pub control_fields: TagIndexMap<Vec<String>>,
    /// Data fields (010+) - tag -> fields, preserves insertion order
    pub fields: TagIndexMap<Vec<Field>>,
    /// Non-fatal errors accumulated while parsing this record. Always
    /// empty in `RecoveryMode::Strict` (the parser returns `Err` on the
    /// first error before the record is yielded). Populated in
    /// `Lenient` and `Permissive` with the diagnostics that would have
    /// been raised — same positional context, same code/slug. Wrapped in
    /// `Arc` so cloning a record is cheap and `MarcError` doesn't need
    /// to implement `Clone` (some variants carry non-Clone causes).
    /// Skipped during serialization (parse-time diagnostics, not record data).
    #[serde(skip)]
    pub errors: std::sync::Arc<Vec<crate::error::MarcError>>,
}

/// A data field in a MARC record (fields 010 and higher)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// Field tag (3 digits)
    pub tag: String,
    /// First indicator
    pub indicator1: char,
    /// Second indicator
    pub indicator2: char,
    /// Subfields (stored in `SmallVec` to avoid allocation for typical fields with 4 or fewer subfields)
    pub subfields: SmallVec<[Subfield; 4]>,
}

/// A subfield within a field
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subfield {
    /// Subfield code (single character)
    pub code: char,
    /// Subfield value
    pub value: String,
}

impl Record {
    /// Create a new MARC record with the given leader
    #[must_use]
    pub fn new(leader: Leader) -> Self {
        Record {
            leader,
            control_fields: TagIndexMap::default(),
            fields: TagIndexMap::default(),
            errors: crate::error::empty_errors_arc(),
        }
    }

    /// Create a builder for fluently constructing MARC records
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Record, Leader, Field};
    ///
    /// let leader = Leader {
    ///     record_length: 0,
    ///     record_status: 'n',
    ///     record_type: 'a',
    ///     bibliographic_level: 'm',
    ///     control_record_type: 'a',
    ///     character_coding: ' ',
    ///     indicator_count: 2,
    ///     subfield_code_count: 2,
    ///     data_base_address: 0,
    ///     encoding_level: ' ',
    ///     cataloging_form: ' ',
    ///     multipart_level: ' ',
    ///     reserved: "4500".to_string(),
    /// };
    ///
    /// let record = Record::builder(leader)
    ///     .control_field_str("001", "12345")
    ///     .field(Field::builder("245".to_string(), '1', '0')
    ///         .subfield_str('a', "Title")
    ///         .build())
    ///     .build();
    /// ```
    #[must_use]
    pub fn builder(leader: Leader) -> RecordBuilder {
        RecordBuilder {
            record: Record {
                leader,
                control_fields: TagIndexMap::default(),
                fields: TagIndexMap::default(),
                errors: crate::error::empty_errors_arc(),
            },
        }
    }

    /// Add a control field (000-009)
    ///
    /// Multiple values per tag are supported (e.g., repeated 006/007 fields).
    pub fn add_control_field(&mut self, tag: String, value: String) {
        self.control_fields.entry(tag).or_default().push(value);
    }

    /// Add a control field using string slices
    ///
    /// Convenience method that converts &str arguments to String automatically.
    pub fn add_control_field_str(&mut self, tag: &str, value: &str) {
        self.add_control_field(tag.to_string(), value.to_string());
    }

    /// Get the first control field value for a tag
    ///
    /// For tags that may have repeated values (e.g., 006, 007), access
    /// `control_fields` directly to retrieve all values.
    #[must_use]
    pub fn get_control_field(&self, tag: &str) -> Option<&str> {
        self.control_fields
            .get(tag)
            .and_then(|v| v.first())
            .map(String::as_str)
    }

    /// Add a data field
    pub fn add_field(&mut self, field: Field) {
        // Look up by the field's own tag before allocating a key clone: the
        // common read-path case is a tag already present (repeated 6xx/8xx
        // fields), where `entry(field.tag.clone())` would clone the tag string
        // on every call only to discard it. Clone only when inserting a new
        // tag, which genuinely needs an owned key.
        if let Some(existing) = self.fields.get_mut(&field.tag) {
            existing.push(field);
        } else {
            self.fields.insert(field.tag.clone(), vec![field]);
        }
    }

    /// Get all fields with a given tag
    #[must_use]
    pub fn get_fields(&self, tag: &str) -> Option<&[Field]> {
        self.fields.get(tag).map(std::vec::Vec::as_slice)
    }

    /// Get first field with a given tag
    #[must_use]
    pub fn get_field(&self, tag: &str) -> Option<&Field> {
        self.fields.get(tag).and_then(|v| v.first())
    }

    /// Get the first field with the given tag, returning
    /// [`crate::MarcError::FieldNotFound`] (E105) when the tag is not
    /// present.
    ///
    /// Inherent shim that delegates to the [`MarcRecord`] trait's
    /// default `get_field_or_err`; the typed error carries
    /// `field_tag` and `record_control_number` (read from the 001
    /// control field) for diagnostic context.
    ///
    /// `get_field` returns `Option<&Field>` for pymarc-compatible
    /// callers that want a `None` sentinel; this `*_or_err` variant
    /// is for callers who want the typed E105 error.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MarcError::FieldNotFound`] when no field with
    /// `tag` is present in the record.
    pub fn get_field_or_err(&self, tag: &str) -> crate::error::Result<&Field> {
        MarcRecord::get_field_or_err(self, tag)
    }

    /// Iterate over all fields in tag order
    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.fields.values().flat_map(|v| v.iter())
    }

    /// Iterate over fields matching a specific tag
    ///
    /// Returns an iterator over all fields with the given tag.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// for field in record.fields_by_tag("650") {
    ///     if let Some(subject) = field.get_subfield('a') {
    ///         println!("Subject: {}", subject);
    ///     }
    /// }
    /// ```
    pub fn fields_by_tag(&self, tag: &str) -> impl Iterator<Item = &Field> + use<'_> {
        self.fields.get(tag).map(|v| v.iter()).into_iter().flatten()
    }

    /// Iterate over all control fields
    ///
    /// Returns an iterator of (tag, value) tuples, yielding one entry per
    /// value. Repeated tags (e.g., two 007 fields) produce multiple entries.
    pub fn control_fields_iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.control_fields.iter().flat_map(|(tag, values)| {
            values
                .iter()
                .map(move |value| (tag.as_str(), value.as_str()))
        })
    }

    // ============================================================================
    // Advanced field queries
    // ============================================================================

    /// Iterate over fields matching a specific indicator pattern.
    ///
    /// # Arguments
    ///
    /// * `tag` - The field tag to search
    /// * `indicator1` - First indicator value, or `None` to match any
    /// * `indicator2` - Second indicator value, or `None` to match any
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// // Find all 650 fields with indicator2='0' (LCSH)
    /// for field in record.fields_by_indicator("650", None, Some('0')) {
    ///     println!("LCSH: {:?}", field);
    /// }
    /// ```
    pub fn fields_by_indicator(
        &self,
        tag: &str,
        indicator1: Option<char>,
        indicator2: Option<char>,
    ) -> impl Iterator<Item = &Field> + use<'_> {
        self.fields_by_tag(tag).filter(move |field| {
            if let Some(ind1) = indicator1
                && field.indicator1 != ind1
            {
                return false;
            }
            if let Some(ind2) = indicator2
                && field.indicator2 != ind2
            {
                return false;
            }
            true
        })
    }

    /// Iterate over fields within a tag range (inclusive).
    ///
    /// # Arguments
    ///
    /// * `start_tag` - Start of range (inclusive)
    /// * `end_tag` - End of range (inclusive)
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// // Find all subject-related fields (600-699)
    /// for field in record.fields_in_range("600", "699") {
    ///     println!("Subject field: {}", field.tag);
    /// }
    /// ```
    pub fn fields_in_range(
        &self,
        start_tag: &str,
        end_tag: &str,
    ) -> impl Iterator<Item = &Field> + use<'_> {
        let start = start_tag.to_string();
        let end = end_tag.to_string();
        self.fields
            .iter()
            .filter(move |(tag, _)| *tag >= &start && *tag <= &end)
            .flat_map(|(_, fields)| fields.iter())
    }

    /// Iterate over fields that have a specific subfield code.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// // Find all fields with subfield 'a'
    /// for field in record.fields_with_subfield("650", 'a') {
    ///     println!("Field: {}", field.tag);
    /// }
    /// ```
    pub fn fields_with_subfield(
        &self,
        tag: &str,
        code: char,
    ) -> impl Iterator<Item = &Field> + use<'_> {
        self.fields_by_tag(tag)
            .filter(move |field| field.get_subfield(code).is_some())
    }

    /// Iterate over fields that have all of the specified subfield codes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// // Find all 650 fields with both 'a' and 'x' subfields
    /// for field in record.fields_with_subfields("650", &['a', 'x']) {
    ///     println!("Subject: {:?}", field);
    /// }
    /// ```
    pub fn fields_with_subfields<'a>(
        &'a self,
        tag: &'a str,
        codes: &'a [char],
    ) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields_by_tag(tag)
            .filter(move |field| codes.iter().all(|&code| field.get_subfield(code).is_some()))
    }

    /// Iterate over fields matching a query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// use mrrc::FieldQuery;
    ///
    /// let query = FieldQuery::new()
    ///     .tag("650")
    ///     .indicator2(Some('0'))
    ///     .has_subfield('a');
    ///
    /// for field in record.fields_matching(&query) {
    ///     println!("LCSH: {:?}", field);
    /// }
    /// ```
    pub fn fields_matching<'a>(
        &'a self,
        query: &'a crate::field_query::FieldQuery,
    ) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields().filter(move |field| query.matches(field))
    }

    /// Iterate over fields matching a tag range query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// use mrrc::TagRangeQuery;
    ///
    /// let query = TagRangeQuery {
    ///     start_tag: "600".to_string(),
    ///     end_tag: "699".to_string(),
    ///     indicator1: None,
    ///     indicator2: Some('0'),
    ///     required_subfields: vec!['a'],
    /// };
    ///
    /// for field in record.fields_matching_range(&query) {
    ///     println!("Subject: {:?}", field);
    /// }
    /// ```
    pub fn fields_matching_range<'a>(
        &'a self,
        query: &'a crate::field_query::TagRangeQuery,
    ) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields_in_range(&query.start_tag, &query.end_tag)
            .filter(move |field| query.matches(field))
    }

    /// Find all fields where a subfield value matches a regex pattern.
    ///
    /// # Arguments
    ///
    /// * `query` - A `SubfieldPatternQuery` defining tag, subfield code, and regex pattern
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// use mrrc::field_query::SubfieldPatternQuery;
    ///
    /// // Find all ISBNs starting with 978
    /// let query = SubfieldPatternQuery::new("020", 'a', r"^978-.*")?;
    /// for field in record.fields_matching_pattern(&query) {
    ///     println!("ISBN: {:?}", field);
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fields_matching_pattern<'a>(
        &'a self,
        query: &'a crate::field_query::SubfieldPatternQuery,
    ) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields_by_tag(&query.tag)
            .filter(move |field| query.matches(field))
    }

    /// Find all fields where a subfield value matches a specific string.
    ///
    /// # Arguments
    ///
    /// * `query` - A `SubfieldValueQuery` defining tag, subfield code, and value to match
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// use mrrc::field_query::SubfieldValueQuery;
    ///
    /// // Find exact match
    /// let query = SubfieldValueQuery::new("650", 'a', "History");
    /// for field in record.fields_matching_value(&query) {
    ///     println!("Subject: {:?}", field);
    /// }
    ///
    /// // Find partial match
    /// let query = SubfieldValueQuery::partial("650", 'a', "History");
    /// for field in record.fields_matching_value(&query) {
    ///     println!("Subject: {:?}", field);
    /// }
    /// ```
    pub fn fields_matching_value<'a>(
        &'a self,
        query: &'a crate::field_query::SubfieldValueQuery,
    ) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields_by_tag(&query.tag)
            .filter(move |field| query.matches(field))
    }

    // ============================================================================
    // Linked field navigation (880 field linkage)
    // ============================================================================

    /// Find the 880 field linked to a given original field.
    ///
    /// In MARC records, 880 fields provide alternate graphical representations
    /// (e.g., romanized text paired with original script). The linkage is
    /// established via subfield 6 which contains an occurrence number.
    ///
    /// # Arguments
    ///
    /// * `field` - The original field to find the linked 880 for
    ///
    /// # Returns
    ///
    /// The linked 880 field if found, or None if:
    /// - Field has no subfield 6
    /// - Subfield 6 is malformed
    /// - No matching 880 field exists
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Field, Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// # let mut heading = Field::new("100".to_string(), '1', ' ');
    /// # heading.add_subfield('a', "Tolstoy, Leo".to_string());
    /// # record.add_field(heading);
    /// let field_100 = record.get_field("100").unwrap();
    /// if let Some(field_880) = record.get_linked_field(field_100) {
    ///     println!("Original: {}", field_100.get_subfield('a').unwrap());
    ///     println!("Romanized: {}", field_880.get_subfield('a').unwrap());
    /// }
    /// ```
    #[must_use]
    pub fn get_linked_field(&self, field: &Field) -> Option<&Field> {
        // Get subfield 6 from the field
        let subfield_6 = field.get_subfield('6')?;

        // Parse the linkage information
        let linkage = crate::field_linkage::LinkageInfo::parse(subfield_6)?;

        // Find all 880 fields
        let mut found = None;
        for field_880 in self.fields_by_tag("880") {
            if let Some(sf6) = field_880.get_subfield('6')
                && let Some(linkage_880) = crate::field_linkage::LinkageInfo::parse(sf6)
            {
                // Check if this 880's linkage points back to our original field
                if linkage_880.occurrence == linkage.occurrence {
                    found = Some(field_880);
                    break;
                }
            }
        }

        found
    }

    /// Find all 880 fields linked to a given original field (pymarc-compatible).
    ///
    /// Like [`Self::get_linked_field`] but returns all matching 880 fields
    /// rather than just the first. In practice MARC records typically have one
    /// 880 per occurrence, but the spec allows multiple.
    ///
    /// Returns an empty `Vec` when the field has no subfield 6 or no matching
    /// 880 fields exist.
    #[must_use]
    pub fn get_linked_fields(&self, field: &Field) -> Vec<&Field> {
        let Some(subfield_6) = field.get_subfield('6') else {
            return Vec::new();
        };
        let Some(linkage) = crate::field_linkage::LinkageInfo::parse(subfield_6) else {
            return Vec::new();
        };

        let mut results = Vec::new();
        for field_880 in self.fields_by_tag("880") {
            if let Some(sf6) = field_880.get_subfield('6')
                && let Some(linkage_880) = crate::field_linkage::LinkageInfo::parse(sf6)
                && linkage_880.occurrence == linkage.occurrence
            {
                results.push(field_880);
            }
        }
        results
    }

    /// Find the original field linked from a given 880 field.
    ///
    /// If an 880 field is provided, finds its linked original field.
    /// This is the reverse of [`Self::get_linked_field`].
    ///
    /// # Arguments
    ///
    /// * `field_880` - An 880 field
    ///
    /// # Returns
    ///
    /// The linked original field if found, or None if:
    /// - Field is not an 880
    /// - 880 has no subfield 6
    /// - Subfield 6 is malformed
    /// - No matching original field exists
    #[must_use]
    pub fn get_original_field(&self, field_880: &Field) -> Option<&Field> {
        // 880 fields should link to original fields
        if field_880.tag != "880" {
            return None;
        }

        // Get subfield 6 from the 880 field
        let subfield_6 = field_880.get_subfield('6')?;

        // Parse the linkage information
        let linkage = crate::field_linkage::LinkageInfo::parse(subfield_6)?;

        // Use the parsed tag from linkage info
        let original_tag = &linkage.tag;

        // Find the original field with matching tag and occurrence
        for field_orig in self.fields_by_tag(original_tag) {
            if let Some(sf6_orig) = field_orig.get_subfield('6')
                && let Some(linkage_orig) = crate::field_linkage::LinkageInfo::parse(sf6_orig)
            {
                // Check if this original field links to our 880
                if linkage_orig.occurrence == linkage.occurrence {
                    return Some(field_orig);
                }
            }
        }

        None
    }

    /// Get all 880 fields (alternate graphical representations).
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// for field_880 in record.get_all_880_fields() {
    ///     println!("880 field: {:?}", field_880);
    /// }
    /// ```
    #[must_use]
    pub fn get_all_880_fields(&self) -> Vec<&Field> {
        self.fields_by_tag("880").collect()
    }

    /// Get field pairs of original fields with their linked 880 counterparts.
    ///
    /// For a given tag, returns tuples of (`original_field`, Option<`linked_880`>).
    /// The Option will be None if the original field has no linked 880.
    ///
    /// # Arguments
    ///
    /// * `tag` - The original field tag to pair with 880s
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// for (orig, linked_880) in record.get_field_pairs("100") {
    ///     let name = orig.get_subfield('a').unwrap_or("unknown");
    ///     if let Some(field_880) = linked_880 {
    ///         let romanized = field_880.get_subfield('a').unwrap_or("unknown");
    ///         println!("Name: {} (romanized: {})", name, romanized);
    ///     } else {
    ///         println!("Name: {} (no alternate form)", name);
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn get_field_pairs(&self, tag: &str) -> Vec<(&Field, Option<&Field>)> {
        let mut pairs = Vec::new();

        for orig_field in self.fields_by_tag(tag) {
            let linked = self.get_linked_field(orig_field);
            pairs.push((orig_field, linked));
        }

        pairs
    }

    /// Find all fields linked by a specific occurrence number.
    ///
    /// # Arguments
    ///
    /// * `occurrence` - The occurrence number to search for (e.g., "01")
    ///
    /// # Returns
    ///
    /// Vector of all fields (original and 880) with matching occurrence in subfield 6
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let record = Record::new(Leader::default());
    /// let fields = record.find_linked_by_occurrence("01");
    /// // Returns both original field and its 880 counterpart, if both exist
    /// ```
    #[must_use]
    pub fn find_linked_by_occurrence(&self, occurrence: &str) -> Vec<&Field> {
        let mut results = Vec::new();

        // Search all fields
        for field in self.fields() {
            if let Some(sf6) = field.get_subfield('6')
                && let Some(linkage) = crate::field_linkage::LinkageInfo::parse(sf6)
                && linkage.occurrence == occurrence
            {
                results.push(field);
            }
        }

        results
    }

    // ============================================================================
    // Mutable field operations
    // ============================================================================

    /// Get mutable reference to first field with a given tag
    pub fn get_field_mut(&mut self, tag: &str) -> Option<&mut Field> {
        self.fields.get_mut(tag).and_then(|v| v.first_mut())
    }

    /// Get mutable slice of fields with a given tag
    pub fn get_fields_mut(&mut self, tag: &str) -> Option<&mut [Field]> {
        self.fields.get_mut(tag).map(std::vec::Vec::as_mut_slice)
    }

    /// Iterate mutably over all fields
    pub fn fields_mut(&mut self) -> impl Iterator<Item = &mut Field> {
        self.fields.values_mut().flat_map(|v| v.iter_mut())
    }

    /// Iterate mutably over fields matching a specific tag
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// for field in record.fields_by_tag_mut("650") {
    ///     field.indicator2 = '0';
    /// }
    /// ```
    pub fn fields_by_tag_mut(&mut self, tag: &str) -> impl Iterator<Item = &mut Field> + use<'_> {
        let tag_str = tag.to_string();
        self.fields
            .get_mut(tag_str.as_str())
            .map(|v| v.iter_mut())
            .into_iter()
            .flatten()
    }

    // ============================================================================
    // Batch field operations
    // ============================================================================

    /// Remove all fields with a given tag
    ///
    /// Returns the removed fields.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// let removed = record.remove_fields_by_tag("852");  // Remove holdings
    /// ```
    pub fn remove_fields_by_tag(&mut self, tag: &str) -> Vec<Field> {
        self.fields.shift_remove(tag).unwrap_or_default()
    }

    /// Remove fields matching a predicate
    ///
    /// Returns the removed fields.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// let removed = record.remove_fields_where(|field| field.tag == "852");
    /// ```
    pub fn remove_fields_where<F>(&mut self, predicate: F) -> Vec<Field>
    where
        F: Fn(&Field) -> bool,
    {
        let mut removed = Vec::new();
        for fields in self.fields.values_mut() {
            fields.retain(|f| {
                if predicate(f) {
                    removed.push(f.clone());
                    false
                } else {
                    true
                }
            });
        }
        // Clean up empty tag entries
        self.fields.retain(|_, v| !v.is_empty());
        removed
    }

    /// Update fields matching a predicate
    ///
    /// Applies the given operation to each matching field.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// record.update_fields_where(
    ///     |field| field.tag == "245",
    ///     |field| field.indicator2 = '0'
    /// );
    /// ```
    pub fn update_fields_where<F, G>(&mut self, predicate: F, mut operation: G)
    where
        F: Fn(&Field) -> bool,
        G: FnMut(&mut Field),
    {
        for fields in self.fields.values_mut() {
            for field in fields.iter_mut() {
                if predicate(field) {
                    operation(field);
                }
            }
        }
    }

    /// Update all subfield values in fields with a given tag
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// // Update all authority codes in 650 fields
    /// record.update_subfield_values("650", 'd', "updated-value");
    /// ```
    pub fn update_subfield_values(&mut self, tag: &str, subfield_code: char, new_value: &str) {
        if let Some(fields) = self.fields.get_mut(tag) {
            for field in fields {
                for subfield in &mut field.subfields {
                    if subfield.code == subfield_code {
                        subfield.value = new_value.to_string();
                    }
                }
            }
        }
    }

    /// Update subfield values in fields matching a predicate
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::{Leader, Record};
    /// # let mut record = Record::new(Leader::default());
    /// record.update_subfields_where(
    ///     |field| field.tag == "650",
    ///     'd',
    ///     "updated-value"
    /// );
    /// ```
    pub fn update_subfields_where<F>(&mut self, field_pred: F, subfield_code: char, new_value: &str)
    where
        F: Fn(&Field) -> bool,
    {
        for fields in self.fields.values_mut() {
            for field in fields {
                if field_pred(field) {
                    for subfield in &mut field.subfields {
                        if subfield.code == subfield_code {
                            subfield.value = new_value.to_string();
                        }
                    }
                }
            }
        }
    }

    /// Remove all fields from the record
    pub fn clear_fields(&mut self) {
        self.fields.clear();
    }

    /// Clear all control fields from the record
    pub fn clear_control_fields(&mut self) {
        self.control_fields.clear();
    }
}

impl MarcRecord for Record {
    fn leader(&self) -> &Leader {
        &self.leader
    }

    fn leader_mut(&mut self) -> &mut Leader {
        &mut self.leader
    }

    fn add_control_field(&mut self, tag: impl Into<String>, value: impl Into<String>) {
        self.control_fields
            .entry(tag.into())
            .or_default()
            .push(value.into());
    }

    fn get_control_field(&self, tag: &str) -> Option<&str> {
        self.control_fields
            .get(tag)
            .and_then(|v| v.first())
            .map(String::as_str)
    }

    fn control_fields_iter(&self) -> Box<dyn Iterator<Item = (&str, &str)> + '_> {
        Box::new(self.control_fields.iter().flat_map(|(tag, values)| {
            values
                .iter()
                .map(move |value| (tag.as_str(), value.as_str()))
        }))
    }

    fn get_fields(&self, tag: &str) -> Option<&[Field]> {
        self.fields.get(tag).map(std::vec::Vec::as_slice)
    }

    fn get_field(&self, tag: &str) -> Option<&Field> {
        self.fields.get(tag).and_then(|v| v.first())
    }
}

impl crate::field_query_helpers::FieldQueryHelpers for Record {
    fn fields_matching_pattern(
        &self,
        query: &crate::field_query::SubfieldPatternQuery,
    ) -> Vec<&Field> {
        self.fields_by_tag(&query.tag)
            .filter(|field| query.matches(field))
            .collect()
    }

    fn fields_matching_value(&self, query: &crate::field_query::SubfieldValueQuery) -> Vec<&Field> {
        self.fields_by_tag(&query.tag)
            .filter(|field| query.matches(field))
            .collect()
    }

    fn names_in_range(&self, start_tag: &str, end_tag: &str) -> Vec<&Field> {
        self.fields_in_range(start_tag, end_tag).collect()
    }

    fn authors_with_dates(&self) -> Vec<(&str, &str)> {
        let mut results = Vec::new();

        // Check primary author (100)
        if let Some(field) = self.get_field("100")
            && let Some(name) = field.get_subfield('a')
            && let Some(dates) = field.get_subfield('d')
        {
            results.push((name, dates));
        }

        // Check added entry authors (700)
        if let Some(fields) = self.get_fields("700") {
            for field in fields {
                if let Some(name) = field.get_subfield('a')
                    && let Some(dates) = field.get_subfield('d')
                {
                    results.push((name, dates));
                }
            }
        }

        results
    }
}

/// Enable dictionary-like access to Record fields using `record["245"]`.
///
/// Returns the first field with the given tag, or panics if not found.
/// For fallible access, use `Record::get_field()` instead.
///
/// # Examples
///
/// ```
/// # use mrrc::{Field, Leader, Record};
/// # let mut record = Record::new(Leader::default());
/// # let mut title = Field::new("245".to_string(), '1', '0');
/// # title.add_subfield('a', "The Great Gatsby".to_string());
/// # record.add_field(title);
/// let field = &record["245"];
/// ```
impl Index<&str> for Record {
    type Output = Field;

    fn index(&self, tag: &str) -> &Self::Output {
        self.get_field(tag).expect("field not found")
    }
}

/// Builder for fluently constructing MARC records
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Leader, Field};
///
/// let record = Record::builder(Leader::default())
///     .control_field_str("001", "12345")
///     .field(Field::builder("245".to_string(), '1', '0')
///         .subfield_str('a', "The Great Gatsby")
///         .subfield_str('c', "F. Scott Fitzgerald")
///         .build())
///     .build();
/// ```
#[derive(Debug)]
pub struct RecordBuilder {
    record: Record,
}

impl RecordBuilder {
    /// Add a control field to the record being built
    #[must_use]
    pub fn control_field(mut self, tag: String, value: String) -> Self {
        self.record.add_control_field(tag, value);
        self
    }

    /// Add a control field using string slices
    #[must_use]
    pub fn control_field_str(mut self, tag: &str, value: &str) -> Self {
        self.record.add_control_field_str(tag, value);
        self
    }

    /// Add a data field to the record being built
    #[must_use]
    pub fn field(mut self, field: Field) -> Self {
        self.record.add_field(field);
        self
    }

    /// Build the record
    #[must_use]
    pub fn build(self) -> Record {
        self.record
    }
}

impl Field {
    /// Create a new data field
    #[must_use]
    pub fn new(tag: String, indicator1: char, indicator2: char) -> Self {
        Field {
            tag,
            indicator1,
            indicator2,
            subfields: SmallVec::new(),
        }
    }

    /// Create a builder for constructing fields fluently
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::Field;
    ///
    /// let field = Field::builder("245".to_string(), '1', '0')
    ///     .subfield('a', "The Great Gatsby".to_string())
    ///     .subfield('c', "F. Scott Fitzgerald".to_string())
    ///     .build();
    /// ```
    #[must_use]
    pub fn builder(tag: String, indicator1: char, indicator2: char) -> FieldBuilder {
        FieldBuilder {
            field: Field {
                tag,
                indicator1,
                indicator2,
                subfields: SmallVec::new(),
            },
        }
    }

    /// Add a subfield
    pub fn add_subfield(&mut self, code: char, value: String) {
        self.subfields.push(Subfield { code, value });
    }

    /// Add a subfield using a string slice
    ///
    /// Convenience method that converts &str to String automatically.
    pub fn add_subfield_str(&mut self, code: char, value: &str) {
        self.add_subfield(code, value.to_string());
    }

    /// Get all values for a subfield code
    #[must_use]
    pub fn get_subfield_values(&self, code: char) -> Vec<&str> {
        self.subfields
            .iter()
            .filter(|sf| sf.code == code)
            .map(|sf| sf.value.as_str())
            .collect()
    }

    /// Get first value for a subfield code
    #[must_use]
    pub fn get_subfield(&self, code: char) -> Option<&str> {
        self.subfields
            .iter()
            .find(|sf| sf.code == code)
            .map(|sf| sf.value.as_str())
    }

    /// Iterate over all subfields
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// # let mut field = Field::new("245".to_string(), '1', '0');
    /// # field.add_subfield('a', "The Great Gatsby".to_string());
    /// for subfield in field.subfields() {
    ///     println!("Code: {}, Value: {}", subfield.code, subfield.value);
    /// }
    /// ```
    pub fn subfields(&self) -> impl Iterator<Item = &Subfield> {
        self.subfields.iter()
    }

    /// Iterate over subfields with a specific code
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// # let mut field = Field::new("100".to_string(), '1', ' ');
    /// # field.add_subfield('a', "Fitzgerald, F. Scott".to_string());
    /// for value in field.subfields_by_code('a') {
    ///     println!("Author: {}", value);
    /// }
    /// ```
    pub fn subfields_by_code(&self, code: char) -> impl Iterator<Item = &str> {
        self.subfields
            .iter()
            .filter(move |sf| sf.code == code)
            .map(|sf| sf.value.as_str())
    }

    /// Get all subfield values matching any of the given codes
    ///
    /// Returns a list of subfield values in the order they appear in the field.
    /// Accepts one or more subfield codes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// # let mut field = Field::new("245".to_string(), '1', '0');
    /// # field.add_subfield('a', "The Great Gatsby".to_string());
    /// let values = field.get_subfields(&['a', 'b', 'c']);
    /// ```
    #[must_use]
    pub fn get_subfields(&self, codes: &[char]) -> Vec<&str> {
        self.subfields
            .iter()
            .filter(|sf| codes.contains(&sf.code))
            .map(|sf| sf.value.as_str())
            .collect()
    }

    /// Get all subfields as a dictionary
    ///
    /// Returns a `BTreeMap` where keys are subfield codes (as `String`)
    /// and values are vectors of subfield values. Since subfield codes
    /// can repeat, the values are always vectors.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// # let mut field = Field::new("245".to_string(), '1', '0');
    /// # field.add_subfield('a', "The Great Gatsby".to_string());
    /// let subfields = field.subfields_as_dict();
    /// for (code, values) in subfields {
    ///     println!("Code {}: {:?}", code, values);
    /// }
    /// ```
    pub fn subfields_as_dict(&self) -> BTreeMap<String, Vec<String>> {
        let mut result = BTreeMap::new();
        for subfield in &self.subfields {
            result
                .entry(subfield.code.to_string())
                .or_insert_with(Vec::new)
                .push(subfield.value.clone());
        }
        result
    }

    /// Get the field's subfield values as one string
    ///
    /// Trims leading and trailing whitespace from each subfield value, then
    /// joins the values with single spaces. Every subfield is included, `$6`
    /// and `$8` among them. This matches pymarc's `Field.value()`.
    ///
    /// Whitespace is what Python's `str.strip()` removes: Unicode whitespace
    /// plus the information separators U+001C to U+001F.
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// let mut field = Field::new("245".to_string(), '1', '0');
    /// field.add_subfield_str('a', "The Great Gatsby /");
    /// field.add_subfield_str('c', " F. Scott Fitzgerald. ");
    /// assert_eq!(field.value(), "The Great Gatsby / F. Scott Fitzgerald.");
    /// ```
    #[must_use]
    pub fn value(&self) -> String {
        let mut text =
            String::with_capacity(self.subfields.iter().map(|sf| sf.value.len() + 1).sum());
        for (i, subfield) in self.subfields.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            text.push_str(subfield.value.trim_matches(is_python_whitespace));
        }
        text
    }

    /// Get the field's subfield values as display text
    ///
    /// Joins the subfield values with single spaces and skips the `$6`
    /// linkage subfield. In a subject field (a tag starting with `6`), the
    /// subdivision subfields `$v`, `$x`, `$y`, and `$z` are preceded by
    /// `" -- "` instead of a space. Leading and trailing whitespace is
    /// trimmed from the whole result, not from each value. This matches
    /// pymarc's `Field.format_field()`, including the whitespace definition
    /// described on [`Field::value`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// let mut field = Field::new("650".to_string(), ' ', '0');
    /// field.add_subfield_str('6', "880-01");
    /// field.add_subfield_str('a', "Cats");
    /// field.add_subfield_str('x', "Behavior");
    /// field.add_subfield_str('z', "France.");
    /// assert_eq!(field.format_field(), "Cats -- Behavior -- France.");
    /// ```
    #[must_use]
    pub fn format_field(&self) -> String {
        let is_subject = self.tag.starts_with('6');
        let mut text =
            String::with_capacity(self.subfields.iter().map(|sf| sf.value.len() + 4).sum());

        for subfield in &self.subfields {
            if subfield.code == '6' {
                continue;
            }
            if is_subject && matches!(subfield.code, 'v' | 'x' | 'y' | 'z') {
                text.push_str(" -- ");
            } else {
                text.push(' ');
            }
            text.push_str(&subfield.value);
        }

        // Trim in place rather than copying the trimmed slice.
        let end = text.trim_end_matches(is_python_whitespace).len();
        text.truncate(end);
        let start = text.len() - text.trim_start_matches(is_python_whitespace).len();
        text.drain(..start);
        text
    }

    // ============================================================================
    // Mutable subfield operations
    // ============================================================================

    /// Get mutable reference to first subfield with a given code
    pub fn get_subfield_mut(&mut self, code: char) -> Option<&mut Subfield> {
        self.subfields.iter_mut().find(|sf| sf.code == code)
    }

    /// Iterate mutably over all subfields
    pub fn subfields_mut(&mut self) -> impl Iterator<Item = &mut Subfield> {
        self.subfields.iter_mut()
    }

    /// Iterate mutably over subfields with a specific code
    pub fn subfields_by_code_mut(&mut self, code: char) -> impl Iterator<Item = &mut Subfield> {
        self.subfields.iter_mut().filter(move |sf| sf.code == code)
    }

    /// Remove the first subfield with a given code
    ///
    /// Returns the removed subfield's value, or `None` if no match.
    pub fn delete_subfield(&mut self, code: char) -> Option<String> {
        if let Some(pos) = self.subfields.iter().position(|sf| sf.code == code) {
            Some(self.subfields.remove(pos).value)
        } else {
            None
        }
    }

    /// Remove all subfields with a given code
    ///
    /// Returns the removed subfields.
    pub fn remove_subfields(&mut self, code: char) -> Vec<Subfield> {
        let mut removed = Vec::new();
        self.subfields.retain(|sf| {
            if sf.code == code {
                removed.push(sf.clone());
                false
            } else {
                true
            }
        });
        removed
    }

    /// Remove subfields matching a predicate
    ///
    /// Returns the removed subfields.
    pub fn remove_subfields_where<F>(&mut self, predicate: F) -> Vec<Subfield>
    where
        F: Fn(&Subfield) -> bool,
    {
        let mut removed = Vec::new();
        self.subfields.retain(|sf| {
            if predicate(sf) {
                removed.push(sf.clone());
                false
            } else {
                true
            }
        });
        removed
    }

    /// Update all subfield values with a given code
    ///
    /// # Examples
    ///
    /// ```
    /// # use mrrc::Field;
    /// # let mut field = Field::new("245".to_string(), '1', '0');
    /// # field.add_subfield('a', "The Great Gatsby".to_string());
    /// field.update_subfield_values('a', "new value");
    /// ```
    pub fn update_subfield_values(&mut self, code: char, new_value: &str) {
        for subfield in &mut self.subfields {
            if subfield.code == code {
                subfield.value = new_value.to_string();
            }
        }
    }

    /// Update subfield values matching a predicate
    pub fn update_subfields_where<F>(&mut self, predicate: F, new_value: &str)
    where
        F: Fn(&Subfield) -> bool,
    {
        for subfield in &mut self.subfields {
            if predicate(subfield) {
                subfield.value = new_value.to_string();
            }
        }
    }

    /// Clear all subfields from the field
    pub fn clear_subfields(&mut self) {
        self.subfields.clear();
    }
}

/// Enable dictionary-like access to Field subfields using `field['a']`.
///
/// Returns the first subfield with the given code, or panics if not found.
/// For fallible access, use `Field::get_subfield()` instead.
///
/// # Examples
///
/// ```
/// # use mrrc::Field;
/// # let mut field = Field::new("245".to_string(), '1', '0');
/// # field.add_subfield('a', "The Great Gatsby".to_string());
/// let title = &field['a'];
/// ```
impl Index<char> for Field {
    type Output = str;

    fn index(&self, code: char) -> &Self::Output {
        self.get_subfield(code).expect("subfield not found")
    }
}

/// Whether `c` is whitespace by Python's `str.isspace()` definition, which
/// pymarc's `strip()` calls use: Unicode whitespace plus the information
/// separators U+001C to U+001F.
fn is_python_whitespace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Builder for fluently constructing MARC fields
///
/// # Examples
///
/// ```
/// use mrrc::Field;
///
/// let field = Field::builder("245".to_string(), '1', '0')
///     .subfield('a', "Title".to_string())
///     .subfield('b', "Subtitle".to_string())
///     .build();
/// ```
#[derive(Debug)]
pub struct FieldBuilder {
    field: Field,
}

impl FieldBuilder {
    /// Add a subfield to the field being built
    #[must_use]
    pub fn subfield(mut self, code: char, value: String) -> Self {
        self.field.add_subfield(code, value);
        self
    }

    /// Add a subfield using a string slice
    #[must_use]
    pub fn subfield_str(mut self, code: char, value: &str) -> Self {
        self.field.add_subfield_str(code, value);
        self
    }

    /// Build the field
    #[must_use]
    pub fn build(self) -> Field {
        self.field
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leader::Leader;
    use crate::record_helpers::RecordHelpers;

    fn make_leader() -> Leader {
        Leader {
            record_length: 1000,
            record_status: 'a',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: 'a',
            character_coding: ' ',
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
    fn test_record_creation() {
        let leader = make_leader();
        let record = Record::new(leader.clone());
        assert_eq!(record.leader, leader);
        assert!(record.control_fields.is_empty());
        assert!(record.fields.is_empty());
    }

    #[test]
    fn test_add_control_field() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        record.add_control_field("001".to_string(), "12345".to_string());
        assert_eq!(record.get_control_field("001"), Some("12345"));
    }

    #[test]
    fn test_field_subfields() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield('a', "Title".to_string());
        field.add_subfield('c', "Author".to_string());
        field.add_subfield('a', "Title continued".to_string());

        assert_eq!(field.get_subfield('a'), Some("Title"));
        let a_values = field.get_subfield_values('a');
        assert_eq!(a_values.len(), 2);
    }

    #[test]
    fn test_add_and_retrieve_fields() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield('a', "Test Title".to_string());
        record.add_field(field);

        let fields = record.get_fields("245");
        assert!(fields.is_some());
        assert_eq!(fields.unwrap().len(), 1);
    }

    #[test]
    fn test_multiple_fields_same_tag() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        for i in 0..3 {
            let mut field = Field::new("650".to_string(), ' ', '0');
            field.add_subfield('a', format!("Subject {i}"));
            record.add_field(field);
        }

        let fields = record.get_fields("650");
        assert_eq!(fields.unwrap().len(), 3);
    }

    // ============================================================================
    // Tests for helper methods
    // ============================================================================

    #[test]
    fn test_helper_title() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield('a', "The Great Gatsby".to_string());
        record.add_field(field);

        assert_eq!(record.title(), Some("The Great Gatsby"));
    }

    #[test]
    fn test_helper_title_with_responsibility() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield('a', "The Great Gatsby /".to_string());
        field.add_subfield('c', "F. Scott Fitzgerald.".to_string());
        record.add_field(field);

        let (title, resp) = record.title_with_responsibility();
        assert_eq!(title, Some("The Great Gatsby /"));
        assert_eq!(resp, Some("F. Scott Fitzgerald."));
    }

    #[test]
    fn test_helper_author() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("100".to_string(), '1', ' ');
        field.add_subfield('a', "Fitzgerald, F. Scott".to_string());
        record.add_field(field);

        assert_eq!(record.author(), Some("Fitzgerald, F. Scott"));
    }

    #[test]
    fn test_helper_authors() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        for i in 0..2 {
            let mut field = Field::new("700".to_string(), '1', ' ');
            field.add_subfield('a', format!("Author {i}"));
            record.add_field(field);
        }

        let authors = record.authors();
        assert_eq!(authors.len(), 2);
        assert_eq!(authors[0], "Author 0");
        assert_eq!(authors[1], "Author 1");
    }

    #[test]
    fn test_helper_publisher() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("260".to_string(), ' ', '1');
        field.add_subfield('b', "Scribner".to_string());
        field.add_subfield('c', "1925".to_string());
        record.add_field(field);

        assert_eq!(record.publisher(), Some("Scribner"));
    }

    #[test]
    fn test_helper_publication_date_from_260() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("260".to_string(), ' ', '1');
        field.add_subfield('c', "1925".to_string());
        record.add_field(field);

        assert_eq!(record.publication_date(), Some("1925"));
    }

    #[test]
    fn test_helper_publication_date_from_008() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        // Field 008 positions 7-10 contain publication year
        record.add_control_field(
            "008".to_string(),
            "200101s1925    xxu||||||||||||||||eng||".to_string(),
        );

        assert_eq!(record.publication_date(), Some("1925"));
    }

    #[test]
    fn test_helper_isbn() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("020".to_string(), ' ', ' ');
        field.add_subfield('a', "978-0-7432-7356-5".to_string());
        record.add_field(field);

        assert_eq!(record.isbn(), Some("978-0-7432-7356-5"));
    }

    #[test]
    fn test_helper_isbns() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        for i in 0..2 {
            let mut field = Field::new("020".to_string(), ' ', ' ');
            field.add_subfield('a', format!("ISBN-{i}"));
            record.add_field(field);
        }

        let isbns = record.isbns();
        assert_eq!(isbns.len(), 2);
        assert_eq!(isbns[0], "ISBN-0");
        assert_eq!(isbns[1], "ISBN-1");
    }

    #[test]
    fn test_helper_subjects() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        for i in 0..3 {
            let mut field = Field::new("650".to_string(), ' ', '0');
            field.add_subfield('a', format!("Subject {i}"));
            record.add_field(field);
        }

        let subjects = record.subjects();
        assert_eq!(subjects.len(), 3);
        assert_eq!(subjects[0], "Subject 0");
    }

    #[test]
    fn test_helper_subjects_all_6xx() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        // 600 — Personal Name Subject
        let mut f600 = Field::new("600".to_string(), '1', '0');
        f600.add_subfield('a', "Maimonides, Moses,".to_string());
        record.add_field(f600);

        // 610 — Corporate Name Subject
        let mut f610 = Field::new("610".to_string(), '2', '0');
        f610.add_subfield('a', "United Nations".to_string());
        record.add_field(f610);

        // 630 — Uniform Title Subject
        let mut f630 = Field::new("630".to_string(), '0', '4');
        f630.add_subfield('a', "Talmud Bavli.".to_string());
        record.add_field(f630);

        // 650 — Topical Term
        let mut f650 = Field::new("650".to_string(), ' ', '0');
        f650.add_subfield('a', "Jewish law.".to_string());
        record.add_field(f650);

        // 651 — Geographic Name
        let mut f651 = Field::new("651".to_string(), ' ', '0');
        f651.add_subfield('a', "Jerusalem".to_string());
        record.add_field(f651);

        // 655 — Genre/Form
        let mut f655 = Field::new("655".to_string(), ' ', '7');
        f655.add_subfield('a', "Commentaries.".to_string());
        record.add_field(f655);

        let subjects = record.subjects();
        assert_eq!(subjects.len(), 6);
        assert!(subjects.contains(&"Maimonides, Moses,"));
        assert!(subjects.contains(&"United Nations"));
        assert!(subjects.contains(&"Talmud Bavli."));
        assert!(subjects.contains(&"Jewish law."));
        assert!(subjects.contains(&"Jerusalem"));
        assert!(subjects.contains(&"Commentaries."));
    }

    #[test]
    fn test_helper_language() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        // Field 008 is exactly 40 characters in MARC21
        // Index positions 35-37 (slice [35..38]) contain the language code
        // Manually build: 35 filler chars + "eng" + 2 more chars
        let mut field_008 = "12345678901234567890123456789012345".to_string(); // 35 chars
        field_008.push_str("eng"); // positions 35-37
        field_008.push_str("||"); // positions 38-39 (total 40)

        record.add_control_field("008".to_string(), field_008);
        assert_eq!(record.language(), Some("eng"));
    }

    #[test]
    fn test_helper_control_number() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        record.add_control_field("001".to_string(), "12345678".to_string());

        assert_eq!(record.control_number(), Some("12345678"));
    }

    #[test]
    fn test_helper_lccn() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("010".to_string(), ' ', ' ');
        field.add_subfield('a', "2004310216".to_string());
        record.add_field(field);

        assert_eq!(record.lccn(), Some("2004310216"));
    }

    #[test]
    fn test_helper_physical_description() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("300".to_string(), ' ', ' ');
        field.add_subfield('a', "256 pages".to_string());
        record.add_field(field);

        assert_eq!(record.physical_description(), Some("256 pages"));
    }

    #[test]
    fn test_helper_series() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("490".to_string(), '1', ' ');
        field.add_subfield('a', "Classic literature".to_string());
        record.add_field(field);

        assert_eq!(record.series(), Some("Classic literature"));
    }

    #[test]
    fn test_helper_corporate_author() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("110".to_string(), '2', ' ');
        field.add_subfield('a', "United States. Congress.".to_string());
        record.add_field(field);

        assert_eq!(record.corporate_author(), Some("United States. Congress."));
    }

    #[test]
    fn test_helper_issn() {
        let leader = make_leader();
        let mut record = Record::new(leader);

        let mut field = Field::new("022".to_string(), ' ', ' ');
        field.add_subfield('a', "0028-0836".to_string());
        record.add_field(field);

        assert_eq!(record.issn(), Some("0028-0836"));
    }

    #[test]
    fn test_helper_is_book() {
        let mut leader = make_leader();
        leader.record_type = 'a';
        leader.bibliographic_level = 'm';
        let record = Record::new(leader);

        assert!(record.is_book());
    }

    #[test]
    fn test_helper_is_serial() {
        let mut leader = make_leader();
        leader.bibliographic_level = 's';
        let record = Record::new(leader);

        assert!(record.is_serial());
    }

    #[test]
    fn test_helper_is_music() {
        let mut leader = make_leader();
        leader.record_type = 'c';
        let record = Record::new(leader);

        assert!(record.is_music());

        let mut leader2 = make_leader();
        leader2.record_type = 'd';
        let record2 = Record::new(leader2);

        assert!(record2.is_music());
    }

    #[test]
    fn test_helper_is_audiovisual() {
        let mut leader = make_leader();
        leader.record_type = 'g';
        let record = Record::new(leader);

        assert!(record.is_audiovisual());
    }

    #[test]
    fn test_helper_no_title_returns_none() {
        let leader = make_leader();
        let record = Record::new(leader);

        assert_eq!(record.title(), None);
    }

    #[test]
    fn test_helper_empty_authors_returns_empty_vec() {
        let leader = make_leader();
        let record = Record::new(leader);

        assert_eq!(record.authors(), Vec::<&str>::new());
    }

    // ============================================================================
    // Tests for builder API
    // ============================================================================

    #[test]
    fn test_field_builder() {
        let field = Field::builder("245".to_string(), '1', '0')
            .subfield('a', "The Great Gatsby".to_string())
            .subfield('c', "F. Scott Fitzgerald".to_string())
            .build();

        assert_eq!(field.tag, "245");
        assert_eq!(field.indicator1, '1');
        assert_eq!(field.indicator2, '0');
        assert_eq!(field.get_subfield('a'), Some("The Great Gatsby"));
        assert_eq!(field.get_subfield('c'), Some("F. Scott Fitzgerald"));
    }

    #[test]
    fn test_field_builder_with_str() {
        let field = Field::builder("650".to_string(), ' ', '0')
            .subfield_str('a', "Computer science")
            .subfield_str('x', "History")
            .build();

        assert_eq!(field.get_subfield('a'), Some("Computer science"));
        assert_eq!(field.get_subfield('x'), Some("History"));
    }

    #[test]
    fn test_record_builder() {
        let record = Record::builder(make_leader())
            .control_field_str("001", "12345")
            .field(
                Field::builder("245".to_string(), '1', '0')
                    .subfield_str('a', "Test Title")
                    .build(),
            )
            .build();

        assert_eq!(record.get_control_field("001"), Some("12345"));
        assert_eq!(record.title(), Some("Test Title"));
    }

    #[test]
    fn test_field_subfields_iterator() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject 1");
        field.add_subfield_str('x', "Subdivision");

        let mut count = 0;
        for _ in field.subfields() {
            count += 1;
        }
        assert_eq!(count, 2);
    }

    #[test]
    fn test_field_subfields_by_code_iterator() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Primary Subject");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('x', "Subdivision 2");

        let x_values: Vec<&str> = field.subfields_by_code('x').collect();
        assert_eq!(x_values.len(), 2);
        assert!(x_values.contains(&"Subdivision 1"));
        assert!(x_values.contains(&"Subdivision 2"));
    }

    #[test]
    fn test_record_fields_by_tag_iterator() {
        let mut record = Record::new(make_leader());

        for i in 0..3 {
            let mut field = Field::new("650".to_string(), ' ', '0');
            field.add_subfield('a', format!("Subject {i}"));
            record.add_field(field);
        }

        let subjects: Vec<&str> = record
            .fields_by_tag("650")
            .filter_map(|f| f.get_subfield('a'))
            .collect();

        assert_eq!(subjects.len(), 3);
    }

    #[test]
    fn test_record_control_fields_iterator() {
        let mut record = Record::new(make_leader());
        record.add_control_field_str("001", "id1");
        record.add_control_field_str("003", "source");

        let mut found = 0;
        for (tag, _value) in record.control_fields_iter() {
            if tag == "001" || tag == "003" {
                found += 1;
            }
        }

        assert_eq!(found, 2);
    }

    // =======================================================================
    // Integration tests for Phase 2 field query helpers
    // =======================================================================

    #[test]
    fn test_fields_matching_pattern_isbn() {
        use crate::field_query::SubfieldPatternQuery;

        let mut record = Record::new(make_leader());

        // Add ISBNs with different patterns
        let mut isbn1 = Field::new("020".to_string(), ' ', ' ');
        isbn1.add_subfield_str('a', "978-0-12345-678-9");
        record.add_field(isbn1);

        let mut isbn2 = Field::new("020".to_string(), ' ', ' ');
        isbn2.add_subfield_str('a', "979-10-000000-00-0");
        record.add_field(isbn2);

        let mut isbn3 = Field::new("020".to_string(), ' ', ' ');
        isbn3.add_subfield_str('a', "978-1-111111-11-1");
        record.add_field(isbn3);

        // Find all ISBNs starting with 978
        let query = SubfieldPatternQuery::new("020", 'a', r"^978-.*").unwrap();
        let matches: Vec<_> = record.fields_matching_pattern(&query).collect();
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn test_fields_matching_value_exact() {
        use crate::field_query::SubfieldValueQuery;

        let mut record = Record::new(make_leader());

        let mut subject1 = Field::new("650".to_string(), ' ', '0');
        subject1.add_subfield_str('a', "History");
        record.add_field(subject1);

        let mut subject2 = Field::new("650".to_string(), ' ', '0');
        subject2.add_subfield_str('a', "Science");
        record.add_field(subject2);

        let mut subject3 = Field::new("650".to_string(), ' ', '0');
        subject3.add_subfield_str('a', "History");
        record.add_field(subject3);

        let query = SubfieldValueQuery::new("650", 'a', "History");
        let matches: Vec<_> = record.fields_matching_value(&query).collect();
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn test_fields_matching_value_partial() {
        use crate::field_query::SubfieldValueQuery;

        let mut record = Record::new(make_leader());

        let mut subject1 = Field::new("650".to_string(), ' ', '0');
        subject1.add_subfield_str('a', "World History");
        record.add_field(subject1);

        let mut subject2 = Field::new("650".to_string(), ' ', '0');
        subject2.add_subfield_str('a', "Medieval History");
        record.add_field(subject2);

        let mut subject3 = Field::new("650".to_string(), ' ', '0');
        subject3.add_subfield_str('a', "Science");
        record.add_field(subject3);

        let query = SubfieldValueQuery::partial("650", 'a', "History");
        let matches: Vec<_> = record.fields_matching_value(&query).collect();
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn test_subjects_with_subdivision() {
        use crate::FieldQueryHelpers;

        let mut record = Record::new(make_leader());

        let mut subject1 = Field::new("650".to_string(), ' ', '0');
        subject1.add_subfield_str('a', "World");
        subject1.add_subfield_str('x', "History");
        record.add_field(subject1);

        let mut subject2 = Field::new("650".to_string(), ' ', '0');
        subject2.add_subfield_str('a', "Philosophy");
        subject2.add_subfield_str('x', "History");
        record.add_field(subject2);

        let mut subject3 = Field::new("650".to_string(), ' ', '0');
        subject3.add_subfield_str('a', "Science");
        subject3.add_subfield_str('y', "Geography");
        record.add_field(subject3);

        let results = record.subjects_with_subdivision('x', "History");
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_isbns_matching() {
        use crate::FieldQueryHelpers;

        let mut record = Record::new(make_leader());

        // Add multiple ISBNs
        let mut isbn1 = Field::new("020".to_string(), ' ', ' ');
        isbn1.add_subfield_str('a', "978-0-201-61622-4");
        record.add_field(isbn1);

        let mut isbn2 = Field::new("020".to_string(), ' ', ' ');
        isbn2.add_subfield_str('a', "979-10-90636-07-1");
        record.add_field(isbn2);

        let mut isbn3 = Field::new("020".to_string(), ' ', ' ');
        isbn3.add_subfield_str('a', "978-1-449-35582-1");
        record.add_field(isbn3);

        let results = record.isbns_matching(r"^978-.*").unwrap();
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_names_in_range() {
        use crate::FieldQueryHelpers;

        let mut record = Record::new(make_leader());

        // Add primary author
        let mut field100 = Field::new("100".to_string(), ' ', ' ');
        field100.add_subfield_str('a', "Smith, John");
        record.add_field(field100);

        // Add added entries
        let mut field700 = Field::new("700".to_string(), ' ', ' ');
        field700.add_subfield_str('a', "Doe, Jane");
        record.add_field(field700);

        let mut field710 = Field::new("710".to_string(), ' ', ' ');
        field710.add_subfield_str('a', "Publisher Inc.");
        record.add_field(field710);

        let names = record.names_in_range("700", "711");
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn test_authors_with_dates() {
        use crate::FieldQueryHelpers;

        let mut record = Record::new(make_leader());

        // Add primary author with dates
        let mut field100 = Field::new("100".to_string(), ' ', ' ');
        field100.add_subfield_str('a', "Smith, John");
        field100.add_subfield_str('d', "1873-1944");
        record.add_field(field100);

        // Add added entry with dates
        let mut field700a = Field::new("700".to_string(), ' ', ' ');
        field700a.add_subfield_str('a', "Doe, Jane");
        field700a.add_subfield_str('d', "1902-1989");
        record.add_field(field700a);

        // Add added entry without dates
        let mut field700b = Field::new("700".to_string(), ' ', ' ');
        field700b.add_subfield_str('a', "Johnson, Robert");
        record.add_field(field700b);

        let authors = record.authors_with_dates();
        assert_eq!(authors.len(), 2);
        assert_eq!(authors[0], ("Smith, John", "1873-1944"));
        assert_eq!(authors[1], ("Doe, Jane", "1902-1989"));
    }

    #[test]
    fn test_subjects_with_note() {
        use crate::FieldQueryHelpers;

        let mut record = Record::new(make_leader());

        let mut subject1 = Field::new("650".to_string(), ' ', '0');
        subject1.add_subfield_str('a', "World");
        subject1.add_subfield_str('x', "Medieval History");
        record.add_field(subject1);

        let mut subject2 = Field::new("650".to_string(), ' ', '0');
        subject2.add_subfield_str('a', "Philosophy");
        subject2.add_subfield_str('x', "Ancient History");
        record.add_field(subject2);

        let mut subject3 = Field::new("650".to_string(), ' ', '0');
        subject3.add_subfield_str('a', "Science");
        subject3.add_subfield_str('y', "Geography");
        record.add_field(subject3);

        let results = record.subjects_with_note("History");
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_record_index_field_by_tag() {
        let mut record = Record::new(make_leader());
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Test Title");
        record.add_field(field);

        let indexed_field = &record["245"];
        assert_eq!(indexed_field.tag, "245");
        assert_eq!(indexed_field.indicator1, '1');
        assert_eq!(indexed_field.indicator2, '0');
    }

    #[test]
    #[should_panic(expected = "field not found")]
    fn test_record_index_missing_field() {
        let record = Record::new(make_leader());
        let _ = &record["999"];
    }

    #[test]
    fn test_field_index_subfield_by_code() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Test Title");
        field.add_subfield_str('b', "Subtitle");

        assert_eq!(&field['a'], "Test Title");
        assert_eq!(&field['b'], "Subtitle");
    }

    #[test]
    #[should_panic(expected = "subfield not found")]
    fn test_field_index_missing_subfield() {
        let field = Field::new("245".to_string(), '1', '0');
        let _ = &field['a'];
    }

    #[test]
    fn test_field_index_multiple_subfields_same_code() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "First Subject");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('x', "Subdivision 2");

        // Index access should return the first matching subfield
        assert_eq!(&field['a'], "First Subject");
        assert_eq!(&field['x'], "Subdivision 1");
    }

    #[test]
    fn test_chained_index_access() {
        let mut record = Record::new(make_leader());
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('c', "Author");
        record.add_field(field);

        // Test chained index access: record["245"]['a']
        assert_eq!(&record["245"]['a'], "Title");
        assert_eq!(&record["245"]['c'], "Author");
    }

    #[test]
    fn test_field_get_subfields_single_code() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('b', "Subtitle");
        field.add_subfield_str('c', "Author");

        let values = field.get_subfields(&['a']);
        assert_eq!(values, vec!["Title"]);
    }

    #[test]
    fn test_field_get_subfields_multiple_codes() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('b', "Subtitle");
        field.add_subfield_str('c', "Author");

        let values = field.get_subfields(&['a', 'c']);
        assert_eq!(values, vec!["Title", "Author"]);
    }

    #[test]
    fn test_field_get_subfields_preserves_order() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('y', "Subdivision 2");
        field.add_subfield_str('z', "Geographic");

        let values = field.get_subfields(&['z', 'a', 'y']);
        assert_eq!(values.len(), 3);
        // Should preserve the order they appear in the field, not the order of codes requested
        assert_eq!(values, vec!["Subject", "Subdivision 2", "Geographic"]);
    }

    #[test]
    fn test_field_get_subfields_with_repeating_codes() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject 1");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('x', "Subdivision 2");
        field.add_subfield_str('z', "Geographic");

        let values = field.get_subfields(&['x']);
        assert_eq!(values, vec!["Subdivision 1", "Subdivision 2"]);
    }

    #[test]
    fn test_field_get_subfields_empty_result() {
        let field = Field::new("245".to_string(), '1', '0');
        let values = field.get_subfields(&['z']);
        assert!(values.is_empty());
    }

    #[test]
    fn test_field_subfields_as_dict_basic() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('b', "Subtitle");
        field.add_subfield_str('c', "Author");

        let dict = field.subfields_as_dict();
        assert_eq!(dict.get("a"), Some(&vec!["Title".to_string()]));
        assert_eq!(dict.get("b"), Some(&vec!["Subtitle".to_string()]));
        assert_eq!(dict.get("c"), Some(&vec!["Author".to_string()]));
    }

    #[test]
    fn test_field_subfields_as_dict_repeating_codes() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject 1");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('x', "Subdivision 2");
        field.add_subfield_str('y', "Geographic 1");
        field.add_subfield_str('y', "Geographic 2");

        let dict = field.subfields_as_dict();
        assert_eq!(dict.get("a"), Some(&vec!["Subject 1".to_string()]));
        assert_eq!(
            dict.get("x"),
            Some(&vec![
                "Subdivision 1".to_string(),
                "Subdivision 2".to_string()
            ])
        );
        assert_eq!(
            dict.get("y"),
            Some(&vec![
                "Geographic 1".to_string(),
                "Geographic 2".to_string()
            ])
        );
    }

    #[test]
    fn test_field_subfields_as_dict_empty_field() {
        let field = Field::new("245".to_string(), '1', '0');
        let dict = field.subfields_as_dict();
        assert!(dict.is_empty());
    }

    #[test]
    fn test_field_subfields_as_dict_keys_sorted() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('z', "Geographic");
        field.add_subfield_str('a', "Subject");
        field.add_subfield_str('x', "Subdivision");

        let dict = field.subfields_as_dict();
        let keys: Vec<_> = dict.keys().cloned().collect();
        // BTreeMap should keep keys sorted
        assert_eq!(
            keys,
            vec!["a".to_string(), "x".to_string(), "z".to_string()]
        );
    }

    #[test]
    fn test_field_value_simple() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('b', "Subtitle");
        field.add_subfield_str('c', "Author");

        assert_eq!(field.value(), "Title Subtitle Author");
    }

    #[test]
    fn test_field_value_empty_field() {
        let field = Field::new("245".to_string(), '1', '0');
        assert_eq!(field.value(), "");
    }

    #[test]
    fn test_field_value_single_subfield() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");

        assert_eq!(field.value(), "Title");
    }

    #[test]
    fn test_field_value_preserves_spaces_in_values() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "The Title");
        field.add_subfield_str('b', "With Spaces");

        assert_eq!(field.value(), "The Title With Spaces");
    }

    #[test]
    fn test_field_format_field_non_subject() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('b', "Subtitle");
        field.add_subfield_str('c', "Author");

        // Non-subject fields should just have spaces between values
        assert_eq!(field.format_field(), "Title Subtitle Author");
    }

    #[test]
    fn test_field_format_field_subject_with_subdivisions() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject");
        field.add_subfield_str('x', "Subdivision 1");
        field.add_subfield_str('y', "Geographic");
        field.add_subfield_str('z', "Time");

        // Subject field with subdivisions should use " -- " before v, x, y, z
        assert_eq!(
            field.format_field(),
            "Subject -- Subdivision 1 -- Geographic -- Time"
        );
    }

    #[test]
    fn test_field_format_field_subject_skips_linking() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('a', "Subject");
        field.add_subfield_str('6', "880-01");
        field.add_subfield_str('x', "Subdivision");

        // Field linking subfield (6) should be skipped
        assert_eq!(field.format_field(), "Subject -- Subdivision");
    }

    #[test]
    fn test_field_format_field_empty() {
        let field = Field::new("245".to_string(), '1', '0');
        assert_eq!(field.format_field(), "");
    }

    #[test]
    fn test_field_format_field_only_linking() {
        let mut field = Field::new("650".to_string(), ' ', '0');
        field.add_subfield_str('6', "880-01");

        // Only linking subfield should result in empty string
        assert_eq!(field.format_field(), "");
    }

    #[test]
    fn test_field_format_field_non_subject_ignores_subdivision_markers() {
        let mut field = Field::new("245".to_string(), '1', '0');
        field.add_subfield_str('a', "Title");
        field.add_subfield_str('x', "Something");
        field.add_subfield_str('y', "Something Else");

        // Non-subject fields don't treat x, y, z as subdivisions
        assert_eq!(field.format_field(), "Title Something Something Else");
    }

    #[test]
    fn test_field_format_field_other_subject_fields() {
        // Test that any 6xx field uses subdivision formatting
        let mut field = Field::new("651".to_string(), ' ', '0');
        field.add_subfield_str('a', "Geographic Name");
        field.add_subfield_str('x', "Subdivision");

        assert_eq!(field.format_field(), "Geographic Name -- Subdivision");
    }

    fn field_with(tag: &str, subfields: &[(char, &str)]) -> Field {
        let mut field = Field::new(tag.to_string(), ' ', '0');
        for (code, value) in subfields {
            field.add_subfield_str(*code, value);
        }
        field
    }

    #[test]
    fn test_field_value_trims_each_value() {
        let field = field_with("245", &[('a', "  A  "), ('b', "\tB\n"), ('c', " ")]);
        assert_eq!(field.value(), "A B ");
    }

    #[test]
    fn test_field_value_keeps_linkage_subfields() {
        let field = field_with("650", &[('6', "880-01"), ('a', "Cats"), ('8', "1\\c")]);
        assert_eq!(field.value(), "880-01 Cats 1\\c");
    }

    #[test]
    fn test_field_value_empty_subfield_leaves_double_space() {
        let field = field_with("245", &[('a', "A"), ('b', ""), ('c', "C")]);
        assert_eq!(field.value(), "A  C");
    }

    #[test]
    fn test_field_format_field_all_subdivision_codes() {
        let field = field_with(
            "650",
            &[
                ('a', "Cats"),
                ('x', "Behavior"),
                ('v', "Juvenile literature"),
                ('y', "20th century"),
                ('z', "France"),
            ],
        );
        assert_eq!(
            field.format_field(),
            "Cats -- Behavior -- Juvenile literature -- 20th century -- France"
        );
    }

    #[test]
    fn test_field_format_field_leading_subdivision_keeps_dashes() {
        let field = field_with("600", &[('x', "Lead"), ('a', "Name")]);
        assert_eq!(field.format_field(), "-- Lead Name");
    }

    #[test]
    fn test_field_format_field_keeps_subfield_8() {
        let field = field_with("650", &[('a', "Cats"), ('2', "fast"), ('8', "1\\c")]);
        assert_eq!(field.format_field(), "Cats fast 1\\c");
    }

    #[test]
    fn test_field_format_field_skips_linking_in_non_subject_field() {
        let field = field_with("245", &[('6', "880-02"), ('a', "Title")]);
        assert_eq!(field.format_field(), "Title");
    }

    #[test]
    fn test_field_format_field_880_uses_its_own_tag() {
        // An 880 linked to a 650 is not a subject field: its tag is 880.
        let field = field_with("880", &[('6', "650-01"), ('a', "Neko"), ('x', "Rekishi")]);
        assert_eq!(field.format_field(), "Neko Rekishi");
    }

    #[test]
    fn test_field_format_field_empty_subdivisions() {
        let field = field_with("650", &[('a', ""), ('x', ""), ('b', "B")]);
        assert_eq!(field.format_field(), "--  B");
    }

    #[test]
    fn test_field_format_field_trims_result_not_values() {
        let field = field_with("650", &[('a', " A "), ('x', " X ")]);
        assert_eq!(field.format_field(), "A  --  X");
    }

    #[test]
    fn test_field_format_field_uppercase_codes_are_not_subdivisions() {
        let field = field_with("650", &[('a', "A"), ('X', "Upper")]);
        assert_eq!(field.format_field(), "A Upper");
    }

    #[test]
    fn test_field_format_field_any_tag_starting_with_6_is_subject() {
        let field = field_with("6AB", &[('a', "A"), ('x', "X")]);
        assert_eq!(field.format_field(), "A -- X");
    }

    #[test]
    fn test_field_value_and_format_field_trim_information_separators() {
        let field = field_with("245", &[('a', "\u{1c}A\u{1f}"), ('b', "\u{a0}B\u{3000}")]);
        assert_eq!(field.value(), "A B");
        assert_eq!(field.format_field(), "A\u{1f} \u{a0}B");
    }

    #[test]
    fn test_is_python_whitespace_matches_str_isspace() {
        // The characters for which Python's str.isspace() is true.
        let expected: Vec<u32> = [
            0x09..=0x0d,
            0x1c..=0x20,
            0x85..=0x85,
            0xa0..=0xa0,
            0x1680..=0x1680,
            0x2000..=0x200a,
            0x2028..=0x2029,
            0x202f..=0x202f,
            0x205f..=0x205f,
            0x3000..=0x3000,
        ]
        .into_iter()
        .flatten()
        .collect();
        let actual: Vec<u32> = (0..=0x10_ffff_u32)
            .filter_map(char::from_u32)
            .filter(|&c| is_python_whitespace(c))
            .map(u32::from)
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_field_insertion_order_preserved() {
        let leader = crate::leader::Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: 'a',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let mut record = Record::new(leader);

        record.add_field(Field::new("650".to_string(), ' ', '0'));
        record.add_field(Field::new("245".to_string(), '1', '0'));
        record.add_field(Field::new("001".to_string(), ' ', ' '));
        record.add_field(Field::new("650".to_string(), ' ', '1'));

        let tags: Vec<&str> = record.fields().map(|f| f.tag.as_str()).collect();

        assert_eq!(tags, vec!["650", "650", "245", "001"]);
    }

    #[test]
    fn test_control_field_insertion_order_preserved() {
        let leader = crate::leader::Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: 'a',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let mut record = Record::new(leader);

        record.add_control_field_str("008", "Fixed length data");
        record.add_control_field_str("001", "Control number");
        record.add_control_field_str("005", "Date time");

        let tags: Vec<&str> = record.control_fields_iter().map(|(tag, _)| tag).collect();

        assert_eq!(tags, vec!["008", "001", "005"]);
    }

    #[test]
    fn test_mixed_field_insertion_order_preserved() {
        let leader = crate::leader::Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: 'a',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let mut record = Record::new(leader);

        record.add_control_field_str("001", "id1");
        record.add_field(Field::new("650".to_string(), ' ', '0'));
        record.add_field(Field::new("245".to_string(), '1', '0'));
        record.add_control_field_str("008", "fixed");
        record.add_field(Field::new("100".to_string(), '1', ' '));

        let control_tags: Vec<&str> = record.control_fields_iter().map(|(tag, _)| tag).collect();
        assert_eq!(control_tags, vec!["001", "008"]);

        let field_tags: Vec<&str> = record.fields().map(|f| f.tag.as_str()).collect();
        assert_eq!(field_tags, vec!["650", "245", "100"]);
    }
}
