//! Core trait for all MARC record types.
//!
//! This module defines the `MarcRecord` trait that provides a common interface for
//! all MARC record types (bibliographic, authority, and holdings records).

use crate::leader::Leader;
use crate::record::{ControlField, Field, VariableField};
use crate::tag::Tag;

pub(crate) mod sealed {
    use crate::record::VariableField;

    /// Access to a record's field list. Implemented only by the record
    /// types in this crate, which keeps [`MarcRecord`](super::MarcRecord)
    /// closed to other implementations.
    pub trait FieldStorage {
        /// Every field, in record order.
        fn storage(&self) -> &Vec<VariableField>;

        /// Every field, in record order, for adding and removing fields.
        fn storage_mut(&mut self) -> &mut Vec<VariableField>;
    }
}

/// Common trait for all MARC record types.
///
/// A record holds its leader and one list of fields, control fields and data
/// fields together, in record order. This trait provides the operations on
/// that list, so generic code can work with any record type. The record
/// types also have these methods as inherent methods, so calling them does
/// not require this trait to be in scope.
///
/// The trait is implemented by [`Record`](crate::Record),
/// [`AuthorityRecord`](crate::AuthorityRecord), and
/// [`HoldingsRecord`](crate::HoldingsRecord) only.
///
/// # Examples
///
/// ```
/// use mrrc::{MarcRecord, Record, AuthorityRecord, Leader};
///
/// fn print_record_type<T: MarcRecord>(record: &T) {
///     println!("Record type: {}", record.leader().record_type);
/// }
///
/// let bib_record = Record::new(Leader::default());
/// let auth_record = AuthorityRecord::new(Leader::default());
///
/// print_record_type(&bib_record);
/// print_record_type(&auth_record);
/// ```
pub trait MarcRecord: sealed::FieldStorage {
    /// Get a reference to the record's leader (24-byte header).
    fn leader(&self) -> &Leader;

    /// Get a mutable reference to the record's leader.
    fn leader_mut(&mut self) -> &mut Leader;

    /// Every field of the record, control fields and data fields, in record
    /// order.
    ///
    /// This is the list pymarc calls `record.fields`.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Field, Leader, MarcRecord, Record};
    ///
    /// let mut record = Record::new(Leader::default());
    /// record.add_control_field("001", "12345");
    /// record.add_field(Field::new("650", ' ', '0'));
    /// record.add_field(Field::new("245", '1', '0'));
    /// record.add_field(Field::new("650", ' ', '0'));
    ///
    /// let tags: Vec<&str> = record.fields().iter().map(|f| f.tag().as_str()).collect();
    /// assert_eq!(tags, ["001", "650", "245", "650"]);
    /// ```
    #[must_use]
    fn fields(&self) -> &[VariableField] {
        self.storage()
    }

    /// Every field of the record, mutably, in record order. Use this to edit
    /// fields in place; [`insert_field`](Self::insert_field) and
    /// [`remove_field`](Self::remove_field) add and remove them.
    fn fields_mut(&mut self) -> &mut [VariableField] {
        self.storage_mut()
    }

    /// Iterate over the data fields, in record order.
    fn data_fields(&self) -> impl DoubleEndedIterator<Item = &Field> + Clone {
        self.storage().iter().filter_map(VariableField::as_data)
    }

    /// Iterate mutably over the data fields, in record order.
    fn data_fields_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut Field> {
        self.storage_mut()
            .iter_mut()
            .filter_map(VariableField::as_data_mut)
    }

    /// Iterate over the control fields, in record order.
    fn control_fields(&self) -> impl DoubleEndedIterator<Item = &ControlField> + Clone {
        self.storage().iter().filter_map(VariableField::as_control)
    }

    /// Get the first data field with a given tag.
    ///
    /// Returns `None` if no data field has the tag.
    #[must_use]
    fn get_field(&self, tag: &str) -> Option<&Field> {
        self.get_fields(tag).next()
    }

    /// Iterate over the data fields with a given tag, in record order.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Field, Leader, MarcRecord, Record};
    ///
    /// let mut record = Record::new(Leader::default());
    /// record.add_field(Field::new("650", ' ', '0'));
    /// record.add_field(Field::new("245", '1', '0'));
    /// record.add_field(Field::new("650", ' ', '7'));
    ///
    /// let indicators: Vec<char> = record.get_fields("650").map(|f| f.indicator2).collect();
    /// assert_eq!(indicators, ['0', '7']);
    /// ```
    fn get_fields<'a>(
        &'a self,
        tag: &str,
    ) -> impl DoubleEndedIterator<Item = &'a Field> + Clone + use<'a, Self> {
        let tag = Tag::from(tag);
        self.storage().iter().filter_map(move |field| match field {
            VariableField::Data(field) if field.tag == tag => Some(field),
            _ => None,
        })
    }

    /// Get the first data field with a given tag, mutably.
    fn get_field_mut(&mut self, tag: &str) -> Option<&mut Field> {
        self.get_fields_mut(tag).next()
    }

    /// Iterate mutably over the data fields with a given tag, in record
    /// order.
    fn get_fields_mut<'a>(
        &'a mut self,
        tag: &str,
    ) -> impl DoubleEndedIterator<Item = &'a mut Field> + use<'a, Self> {
        let tag = Tag::from(tag);
        self.storage_mut()
            .iter_mut()
            .filter_map(move |field| match field {
                VariableField::Data(field) if field.tag == tag => Some(field),
                _ => None,
            })
    }

    /// Get the value of the first control field with a given tag.
    ///
    /// Returns `None` if no control field has the tag.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{MarcRecord, Record, Leader};
    ///
    /// fn id_of<T: MarcRecord>(record: &T) -> Option<&str> {
    ///     record.get_control_field("001")
    /// }
    ///
    /// let mut record = Record::new(Leader::default());
    /// record.add_control_field("001", "12345");
    /// assert_eq!(id_of(&record), Some("12345"));
    /// ```
    #[must_use]
    fn get_control_field(&self, tag: &str) -> Option<&str> {
        self.get_control_fields(tag).next()
    }

    /// Iterate over the values of the control fields with a given tag, in
    /// record order. A record can repeat a control tag such as 006 or 007.
    fn get_control_fields<'a>(
        &'a self,
        tag: &str,
    ) -> impl DoubleEndedIterator<Item = &'a str> + Clone + use<'a, Self> {
        let tag = Tag::from(tag);
        self.storage().iter().filter_map(move |field| match field {
            VariableField::Control(field) if field.tag == tag => Some(field.value.as_str()),
            _ => None,
        })
    }

    /// Get the first data field with the given tag, returning
    /// [`crate::MarcError::FieldNotFound`] (E105) when the tag is not
    /// present.
    ///
    /// [`get_field`](Self::get_field) returns `Option<&Field>` for
    /// pymarc-compatible callers that want a `None` sentinel; this
    /// `*_or_err` variant is for callers who want the typed E105 error
    /// with `record_control_number` (read from the 001 control field)
    /// and `field_tag` populated for diagnostic context.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MarcError::FieldNotFound`] when no field with
    /// `tag` is present in the record.
    fn get_field_or_err(&self, tag: &str) -> crate::error::Result<&Field> {
        self.get_field(tag)
            .ok_or_else(|| crate::error::MarcError::FieldNotFound {
                record_index: None,
                record_control_number: self.get_control_field("001").map(String::from),
                field_tag: tag.to_string(),
            })
    }

    /// Add a data field at the end of the record.
    fn add_field(&mut self, field: Field) {
        self.storage_mut().push(VariableField::Data(field));
    }

    /// Add a control field at the end of the record.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{MarcRecord, Record, Leader};
    ///
    /// fn stamp_id<T: MarcRecord>(record: &mut T) {
    ///     record.add_control_field("001", "12345");
    /// }
    ///
    /// let mut record = Record::new(Leader::default());
    /// stamp_id(&mut record);
    /// ```
    fn add_control_field(&mut self, tag: impl Into<Tag>, value: impl Into<String>) {
        self.storage_mut()
            .push(VariableField::Control(ControlField::new(tag, value)));
    }

    /// Insert a field at position `index` in the record's field list,
    /// shifting the fields after it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the number of fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Field, Leader, MarcRecord, Record};
    ///
    /// let mut record = Record::new(Leader::default());
    /// record.add_field(Field::new("245", '1', '0'));
    /// record.insert_field(0, Field::new("100", '1', ' '));
    /// assert_eq!(record.fields()[0].tag(), "100");
    /// ```
    fn insert_field(&mut self, index: usize, field: impl Into<VariableField>) {
        self.storage_mut().insert(index, field.into());
    }

    /// Remove and return the field at position `index` in the record's
    /// field list, shifting the fields after it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    fn remove_field(&mut self, index: usize) -> VariableField {
        self.storage_mut().remove(index)
    }

    /// Insert a field in numeric tag order, as pymarc's
    /// `Record.add_ordered_field` does, and return its position.
    ///
    /// The field goes before the first field whose tag is not all digits or
    /// is numerically greater than its own, or at the end when there is
    /// none. A field whose tag is not all digits goes at the end.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Field, Leader, MarcRecord, Record};
    ///
    /// let mut record = Record::new(Leader::default());
    /// record.add_control_field("001", "12345");
    /// record.add_field(Field::new("245", '1', '0'));
    /// record.add_control_field("008", "fixed");
    /// let index = record.add_ordered_field(Field::new("100", '1', ' '));
    ///
    /// assert_eq!(index, 1);
    /// let tags: Vec<&str> = record.fields().iter().map(|f| f.tag().as_str()).collect();
    /// assert_eq!(tags, ["001", "100", "245", "008"]);
    /// ```
    fn add_ordered_field(&mut self, field: impl Into<VariableField>) -> usize {
        let field = field.into();
        let index = insertion_position(self.storage(), field.tag(), false);
        self.storage_mut().insert(index, field);
        index
    }

    /// Insert a field in order of its tag's first digit, as pymarc's
    /// `Record.add_grouped_field` does, and return its position.
    ///
    /// The rule is [`add_ordered_field`](Self::add_ordered_field)'s, comparing
    /// only the first digit of each tag: the field goes before the first
    /// field whose tag is not all digits or starts with a greater digit.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::{Field, Leader, MarcRecord, Record};
    ///
    /// let mut record = Record::new(Leader::default());
    /// for tag in ["100", "650", "600", "700"] {
    ///     record.add_field(Field::new(tag, ' ', ' '));
    /// }
    /// let index = record.add_grouped_field(Field::new("651", ' ', '0'));
    ///
    /// assert_eq!(index, 3);
    /// let tags: Vec<&str> = record.fields().iter().map(|f| f.tag().as_str()).collect();
    /// assert_eq!(tags, ["100", "650", "600", "651", "700"]);
    /// ```
    fn add_grouped_field(&mut self, field: impl Into<VariableField>) -> usize {
        let field = field.into();
        let index = insertion_position(self.storage(), field.tag(), true);
        self.storage_mut().insert(index, field);
        index
    }

    /// Remove every field with a given tag, control and data fields alike,
    /// and return them in record order.
    fn remove_fields_by_tag(&mut self, tag: &str) -> Vec<VariableField> {
        let tag = Tag::from(tag);
        self.storage_mut()
            .extract_if(.., |field| *field.tag() == tag)
            .collect()
    }

    /// Remove every field, control and data fields alike.
    fn clear_fields(&mut self) {
        self.storage_mut().clear();
    }
}

/// Where pymarc's `_sort_fields` inserts a field with `tag` into `fields`:
/// before the first field whose tag is not all digits or whose sort key is
/// greater, or at the end. A `tag` that is not all digits goes at the end.
fn insertion_position(fields: &[VariableField], tag: &Tag, grouped: bool) -> usize {
    let Some(key) = sort_key(tag, grouped) else {
        return fields.len();
    };
    fields
        .iter()
        .position(|field| sort_key(field.tag(), grouped).is_none_or(|other| other > key))
        .unwrap_or(fields.len())
}

/// pymarc's sort key for a tag of ASCII digits: its first digit when
/// `grouped`, its numeric value otherwise. The value is compared as the
/// digits without leading zeros, shorter first, so a tag of any length
/// compares by value. `None` when the tag is empty or not all digits.
fn sort_key(tag: &Tag, grouped: bool) -> Option<(usize, &[u8])> {
    let digits = tag.as_bytes();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if grouped {
        return Some((1, &digits[..1]));
    }
    let start = digits
        .iter()
        .position(|&d| d != b'0')
        .unwrap_or(digits.len());
    let value = &digits[start..];
    Some((value.len(), value))
}

/// Inherent forwarding methods for the [`MarcRecord`] field operations, so
/// that calling them on a record type does not require the trait in scope.
macro_rules! record_field_methods {
    () => {
        /// Every field of the record, control fields and data fields, in
        /// record order. See [`MarcRecord::fields`].
        #[must_use]
        pub fn fields(&self) -> &[$crate::record::VariableField] {
            $crate::marc_record::MarcRecord::fields(self)
        }

        /// Every field of the record, mutably, in record order. See
        /// [`MarcRecord::fields_mut`].
        pub fn fields_mut(&mut self) -> &mut [$crate::record::VariableField] {
            $crate::marc_record::MarcRecord::fields_mut(self)
        }

        /// Iterate over the data fields, in record order.
        pub fn data_fields(
            &self,
        ) -> impl DoubleEndedIterator<Item = &$crate::record::Field> + Clone {
            $crate::marc_record::MarcRecord::data_fields(self)
        }

        /// Iterate mutably over the data fields, in record order.
        pub fn data_fields_mut(
            &mut self,
        ) -> impl DoubleEndedIterator<Item = &mut $crate::record::Field> {
            $crate::marc_record::MarcRecord::data_fields_mut(self)
        }

        /// Iterate over the control fields, in record order.
        pub fn control_fields(
            &self,
        ) -> impl DoubleEndedIterator<Item = &$crate::record::ControlField> + Clone {
            $crate::marc_record::MarcRecord::control_fields(self)
        }

        /// Get the first data field with a given tag. See
        /// [`MarcRecord::get_field`].
        #[must_use]
        pub fn get_field(&self, tag: &str) -> Option<&$crate::record::Field> {
            $crate::marc_record::MarcRecord::get_field(self, tag)
        }

        /// Iterate over the data fields with a given tag, in record order.
        /// See [`MarcRecord::get_fields`].
        pub fn get_fields<'a>(
            &'a self,
            tag: &str,
        ) -> impl DoubleEndedIterator<Item = &'a $crate::record::Field> + Clone + use<'a> {
            $crate::marc_record::MarcRecord::get_fields(self, tag)
        }

        /// Get the first data field with a given tag, mutably.
        pub fn get_field_mut(&mut self, tag: &str) -> Option<&mut $crate::record::Field> {
            $crate::marc_record::MarcRecord::get_field_mut(self, tag)
        }

        /// Iterate mutably over the data fields with a given tag, in record
        /// order.
        pub fn get_fields_mut<'a>(
            &'a mut self,
            tag: &str,
        ) -> impl DoubleEndedIterator<Item = &'a mut $crate::record::Field> + use<'a> {
            $crate::marc_record::MarcRecord::get_fields_mut(self, tag)
        }

        /// Get the value of the first control field with a given tag. See
        /// [`MarcRecord::get_control_field`].
        #[must_use]
        pub fn get_control_field(&self, tag: &str) -> Option<&str> {
            $crate::marc_record::MarcRecord::get_control_field(self, tag)
        }

        /// Iterate over the values of the control fields with a given tag,
        /// in record order.
        pub fn get_control_fields<'a>(
            &'a self,
            tag: &str,
        ) -> impl DoubleEndedIterator<Item = &'a str> + Clone + use<'a> {
            $crate::marc_record::MarcRecord::get_control_fields(self, tag)
        }

        /// Get the first data field with the given tag, returning
        /// [`MarcError::FieldNotFound`](crate::MarcError::FieldNotFound)
        /// (E105) when the tag is not present. See
        /// [`MarcRecord::get_field_or_err`].
        ///
        /// # Errors
        ///
        /// Returns [`MarcError::FieldNotFound`](crate::MarcError::FieldNotFound)
        /// when no data field with `tag` is present in the record.
        pub fn get_field_or_err(&self, tag: &str) -> $crate::error::Result<&$crate::record::Field> {
            $crate::marc_record::MarcRecord::get_field_or_err(self, tag)
        }

        /// Add a data field at the end of the record.
        pub fn add_field(&mut self, field: $crate::record::Field) {
            $crate::marc_record::MarcRecord::add_field(self, field);
        }

        /// Add a control field at the end of the record.
        pub fn add_control_field(
            &mut self,
            tag: impl Into<$crate::tag::Tag>,
            value: impl Into<String>,
        ) {
            $crate::marc_record::MarcRecord::add_control_field(self, tag, value);
        }

        /// Insert a field at position `index`, shifting the fields after it.
        /// See [`MarcRecord::insert_field`].
        ///
        /// # Panics
        ///
        /// Panics if `index` is greater than the number of fields.
        pub fn insert_field(
            &mut self,
            index: usize,
            field: impl Into<$crate::record::VariableField>,
        ) {
            $crate::marc_record::MarcRecord::insert_field(self, index, field);
        }

        /// Remove and return the field at position `index`, shifting the
        /// fields after it. See [`MarcRecord::remove_field`].
        ///
        /// # Panics
        ///
        /// Panics if `index` is out of bounds.
        pub fn remove_field(&mut self, index: usize) -> $crate::record::VariableField {
            $crate::marc_record::MarcRecord::remove_field(self, index)
        }

        /// Insert a field in numeric tag order, as pymarc does, and return
        /// its position. See [`MarcRecord::add_ordered_field`].
        pub fn add_ordered_field(
            &mut self,
            field: impl Into<$crate::record::VariableField>,
        ) -> usize {
            $crate::marc_record::MarcRecord::add_ordered_field(self, field)
        }

        /// Insert a field after the fields of its tag's hundreds group, as
        /// pymarc does, and return its position. See
        /// [`MarcRecord::add_grouped_field`].
        pub fn add_grouped_field(
            &mut self,
            field: impl Into<$crate::record::VariableField>,
        ) -> usize {
            $crate::marc_record::MarcRecord::add_grouped_field(self, field)
        }

        /// Remove every field with a given tag, control and data fields
        /// alike, and return them in record order.
        pub fn remove_fields_by_tag(&mut self, tag: &str) -> Vec<$crate::record::VariableField> {
            $crate::marc_record::MarcRecord::remove_fields_by_tag(self, tag)
        }

        /// Remove every field, control and data fields alike.
        pub fn clear_fields(&mut self) {
            $crate::marc_record::MarcRecord::clear_fields(self);
        }
    };
}

pub(crate) use record_field_methods;
