//! MARC record leader parsing and manipulation.
//!
//! The MARC leader is a 24-byte fixed-length field at the start of every MARC record.
//! It contains metadata describing the record's structure, content type, and encoding.
//!
//! # Structure
//!
//! - Positions 0-4: Record length (5 digits)
//! - Position 5: Record status
//! - Position 6: Record type (a = language material, c = music, etc.)
//! - Position 7: Bibliographic level (m = monograph, s = serial, etc.)
//! - Position 8: Control record type
//! - Position 9: Character coding (space = MARC-8, a = UTF-8)
//! - Position 10: Indicator count (usually 2)
//! - Position 11: Subfield code count (usually 2)
//! - Positions 12-16: Base address of data (5 digits)
//! - Positions 17-19: Encoding level, cataloging form, multipart level
//! - Positions 20-23: Reserved (usually "4500")

use crate::error::{MarcError, Result};

/// MARC Leader - 24 bytes at the start of every MARC record.
///
/// Contains metadata about the record structure and content.
/// All MARC records must begin with exactly 24 bytes of leader information.
///
/// With serde, a leader serializes and deserializes as its 24-character
/// string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leader {
    /// Record length (5 digits) - positions 0-4
    pub record_length: u32,
    /// Record status (1 char) - position 5
    pub record_status: char,
    /// Type of record (1 char) - position 6
    pub record_type: char,
    /// Bibliographic level (1 char) - position 7
    pub bibliographic_level: char,
    /// Type of control record (1 char) - position 8
    pub control_record_type: char,
    /// Character coding scheme (1 char) - position 9
    pub character_coding: char,
    /// Indicator count (1 digit) - position 10 (usually 2)
    pub indicator_count: u8,
    /// Subfield code count (1 digit) - position 11 (usually 2)
    pub subfield_code_count: u8,
    /// Base address of data (5 digits) - positions 12-16
    pub data_base_address: u32,
    /// Encoding level (1 char) - position 17
    pub encoding_level: char,
    /// Cataloging form (1 char) - position 18
    pub cataloging_form: char,
    /// Multipart resource record level (1 char) - position 19
    pub multipart_level: char,
    /// Reserved (4 chars) - positions 20-23
    pub reserved: String,
}

impl Leader {
    /// Get valid values for a specific leader position (MARC 21 spec reference).
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    ///
    /// # Returns
    ///
    /// A vector of tuples containing (value, description) for valid values at that position.
    /// Returns an empty vector for unknown positions.
    ///
    /// # Example
    ///
    /// ```
    /// use mrrc::Leader;
    /// let valid_values = Leader::valid_values_at_position(5);
    /// // Returns: [("a", "increase in encoding level"), ("c", "corrected"), ...]
    /// ```
    #[must_use]
    pub fn valid_values_at_position(position: usize) -> Option<Vec<(&'static str, &'static str)>> {
        match position {
            5 => Some(vec![
                ("a", "Increase in encoding level"),
                ("c", "Corrected or revised"),
                ("d", "Deleted"),
                ("n", "New"),
                ("p", "Increase in encoding level from prepublication"),
            ]),
            6 => Some(vec![
                ("a", "Language material"),
                ("c", "Notated music"),
                ("d", "Manuscript notated music"),
                ("e", "Cartographic material"),
                ("f", "Manuscript cartographic material"),
                ("g", "Projected medium"),
                ("i", "Nonmusical sound recording"),
                ("j", "Musical sound recording"),
                ("k", "Two-dimensional nonprojectable graphic"),
                ("m", "Computer file"),
                ("o", "Kit"),
                ("p", "Mixed materials"),
                (
                    "r",
                    "Three-dimensional artifact or naturally occurring object",
                ),
                ("t", "Manuscript language material"),
            ]),
            7 => Some(vec![
                ("a", "Monographic component part"),
                ("b", "Serial component part"),
                ("c", "Collection"),
                ("d", "Subunit"),
                ("i", "Integrating resource"),
                ("m", "Monograph/Item"),
                ("s", "Serial"),
            ]),
            8 => Some(vec![(" ", "No specified type"), ("a", "Archival")]),
            9 => Some(vec![(" ", "MARC-8"), ("a", "UCS/Unicode")]),
            17 => Some(vec![
                (" ", "Full level"),
                ("1", "Full level, material not examined"),
                ("2", "Less-than-full level, material not examined"),
                ("3", "Abbreviated level"),
                ("4", "Core level"),
                ("5", "Partial (preliminary) level"),
                ("7", "Minimal level"),
                ("8", "Prepublication level"),
                ("u", "Unknown"),
                ("z", "Not applicable"),
            ]),
            18 => Some(vec![
                (" ", "Non-ISBD"),
                ("a", "AACR 2"),
                ("c", "ISBD punctuation omitted"),
                ("i", "ISBD punctuation included"),
                ("n", "Non-ISBD punctuation omitted"),
                ("u", "Unknown"),
            ]),
            19 => Some(vec![
                (" ", "Not specified or not applicable"),
                ("a", "Set"),
                ("b", "Part with independent title"),
                ("c", "Part with dependent title"),
            ]),
            _ => None,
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
    /// The description if found, or None if the value is invalid for the position.
    ///
    /// # Example
    ///
    /// ```
    /// use mrrc::Leader;
    /// let desc = Leader::describe_value(5, "a");
    /// // Returns: Some("increase in encoding level")
    /// ```
    #[must_use]
    pub fn describe_value(position: usize, value: &str) -> Option<&'static str> {
        Self::valid_values_at_position(position).and_then(|values| {
            values
                .into_iter()
                .find(|(v, _)| *v == value)
                .map(|(_, desc)| desc)
        })
    }

    /// Check if a value is valid for a specific leader position.
    ///
    /// If the position has no defined valid values, any value is considered valid.
    ///
    /// # Arguments
    ///
    /// * `position` - The leader position (5-19)
    /// * `value` - The character value to validate
    ///
    /// # Returns
    ///
    /// True if the value is valid for the position, false otherwise.
    #[must_use]
    pub fn is_valid_value(position: usize, value: &str) -> bool {
        match Self::valid_values_at_position(position) {
            Some(values) => values.iter().any(|(v, _)| *v == value),
            None => true, // Positions without defined values accept any value
        }
    }

    /// Parse a leader from 24 bytes
    ///
    /// # Errors
    ///
    /// Returns an error if the bytes are invalid or too short. Specifically:
    /// [`MarcError::RecordLengthInvalid`] when bytes 0-4 are not five ASCII
    /// digits, [`MarcError::BaseAddressInvalid`] when bytes 12-16 are not five
    /// ASCII digits, and [`MarcError::InvalidLeader`] for other malformations
    /// (length too short, non-digit indicator/subfield-code count, a byte
    /// above 0x7F in any position).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 24 {
            return Err(MarcError::leader_msg(format!(
                "Leader must be at least 24 bytes, got {}",
                bytes.len()
            )));
        }

        let record_length =
            parse_digits(&bytes[0..5]).ok_or_else(|| MarcError::RecordLengthInvalid {
                record_index: None,
                byte_offset: None,
                source_name: None,
                found: Some(crate::error::truncate_bytes(&bytes[0..5])),
                expected: Some("5 ASCII digits".to_string()),
                bytes_near: None,
            })?;
        let record_status = bytes[5] as char;
        let record_type = bytes[6] as char;
        let bibliographic_level = bytes[7] as char;
        let control_record_type = bytes[8] as char;
        let character_coding = bytes[9] as char;

        let indicator_count = u8::try_from((bytes[10] as char).to_digit(10).ok_or_else(|| {
            MarcError::leader_msg(format!(
                "Invalid indicator count at position 10: {}",
                bytes[10] as char
            ))
        })?)
        .map_err(|_| MarcError::leader_msg("Indicator count exceeds valid range".to_string()))?;

        let subfield_code_count =
            u8::try_from((bytes[11] as char).to_digit(10).ok_or_else(|| {
                MarcError::leader_msg(format!(
                    "Invalid subfield code count at position 11: {}",
                    bytes[11] as char
                ))
            })?)
            .map_err(|_| {
                MarcError::leader_msg("Subfield code count exceeds valid range".to_string())
            })?;

        let data_base_address =
            parse_digits(&bytes[12..17]).ok_or_else(|| MarcError::BaseAddressInvalid {
                record_index: None,
                byte_offset: None,
                source_name: None,
                record_control_number: None,
                found: Some(crate::error::truncate_bytes(&bytes[12..17])),
                expected: Some("5 ASCII digits".to_string()),
                bytes_near: None,
            })?;
        // The numeric positions are digits by now. A byte above 0x7F in any
        // other position has no single character to stand for, and the
        // record could not be written back; pymarc rejects it too.
        if let Some(position) = bytes[..24].iter().position(|b| !b.is_ascii()) {
            return Err(MarcError::leader_msg(format!(
                "Leader position {position:02} is not ASCII: 0x{:02X}",
                bytes[position]
            )));
        }
        let encoding_level = bytes[17] as char;
        let cataloging_form = bytes[18] as char;
        let multipart_level = bytes[19] as char;
        let reserved = String::from_utf8_lossy(&bytes[20..24]).to_string();

        Ok(Leader {
            record_length,
            record_status,
            record_type,
            bibliographic_level,
            control_record_type,
            character_coding,
            indicator_count,
            subfield_code_count,
            data_base_address,
            encoding_level,
            cataloging_form,
            multipart_level,
            reserved,
        })
    }

    /// Parse a leader from a format other than ISO 2709 (MARCXML,
    /// MARC-in-JSON).
    ///
    /// The numeric positions describe the layout of an ISO 2709 file and mean
    /// nothing in these formats, so a writer may leave them blank, as the
    /// MARCXML schema allows. A blank record length (00-04) or base address
    /// (12-16) reads as 0, a blank indicator or subfield code count (10, 11)
    /// as 2, and a number padded with spaces as that number.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Leader::from_bytes`] for a leader that is too
    /// short or has anything but digits and spaces in a numeric position.
    pub(crate) fn from_text(text: &str) -> Result<Self> {
        let Some(leader) = text.as_bytes().first_chunk::<24>() else {
            return Self::from_bytes(text.as_bytes());
        };
        let mut leader = *leader;
        fill_blank_number(&mut leader[0..5]);
        fill_blank_number(&mut leader[12..17]);
        for count in &mut leader[10..12] {
            if *count == b' ' {
                *count = b'2';
            }
        }
        Self::from_bytes(&leader)
    }

    /// Validate that the leader is suitable for binary record reading.
    ///
    /// Checks structural invariants between the leader's `record_length` and
    /// `data_base_address` fields before binary ISO 2709 parsing performs
    /// arithmetic on them.
    ///
    /// # Errors
    ///
    /// - [`MarcError::RecordLengthInvalid`] (E001) when `record_length < 24`.
    ///   The leader alone occupies 24 bytes, so any smaller value is impossible.
    /// - [`MarcError::BaseAddressInvalid`] (E003) when `data_base_address < 24`.
    ///   A base address inside the leader is structurally invalid.
    /// - [`MarcError::BaseAddressNotFound`] (E004) when `data_base_address >
    ///   record_length`. The leader claims data starts past the record's own
    ///   declared end.
    pub fn validate_for_reading(&self) -> Result<()> {
        if self.record_length < 24 {
            return Err(MarcError::RecordLengthInvalid {
                record_index: None,
                byte_offset: None,
                source_name: None,
                found: None,
                expected: Some(format!("at least 24, got {}", self.record_length)),
                bytes_near: None,
            });
        }
        if self.data_base_address < 24 {
            return Err(MarcError::BaseAddressInvalid {
                record_index: None,
                byte_offset: None,
                source_name: None,
                record_control_number: None,
                found: None,
                expected: Some(format!("at least 24, got {}", self.data_base_address)),
                bytes_near: None,
            });
        }
        if self.data_base_address > self.record_length {
            return Err(MarcError::BaseAddressNotFound {
                record_index: None,
                byte_offset: None,
                source_name: None,
                record_control_number: None,
                bytes_near: None,
            });
        }
        Ok(())
    }

    /// Serialize leader to 24-byte array
    ///
    /// # Errors
    ///
    /// Returns [`MarcError::InvalidLeader`] when the leader cannot be written
    /// as 24 ISO 2709 bytes: a one-character position that isn't ASCII, an
    /// indicator or subfield-code count above 9, a length above 99999, or a
    /// `reserved` that isn't four ASCII characters.
    pub fn as_bytes(&self) -> Result<Vec<u8>> {
        Ok(self
            .iso2709_bytes()
            .map_err(MarcError::leader_msg)?
            .to_vec())
    }

    /// Append this leader's 24 serialized bytes to `buf`.
    ///
    /// Equivalent to extending `buf` with [`Leader::as_bytes`] without
    /// allocating, so a writer can reuse one buffer across records.
    ///
    /// # Errors
    ///
    /// As [`Leader::as_bytes`]; `buf` is left untouched.
    pub fn write_into(&self, buf: &mut Vec<u8>) -> Result<()> {
        buf.extend_from_slice(&self.iso2709_bytes().map_err(MarcError::leader_msg)?);
        Ok(())
    }

    /// The leader's 24 bytes, or a message naming the first position that
    /// cannot be written as one ISO 2709 byte.
    pub(crate) fn iso2709_bytes(&self) -> std::result::Result<[u8; 24], String> {
        fn ascii(position: usize, c: char) -> std::result::Result<u8, String> {
            u8::try_from(c)
                .ok()
                .filter(u8::is_ascii)
                .ok_or_else(|| format!("Leader position {position:02} is not ASCII: {c:?}"))
        }
        fn five_digits(
            out: &mut [u8],
            position: usize,
            mut value: u32,
        ) -> std::result::Result<(), String> {
            if value > 99_999 {
                return Err(format!(
                    "Leader position {position:02} holds a length of five digits, got {value}"
                ));
            }
            for byte in out.iter_mut().rev() {
                // value % 10 is below 10, so the cast is exact.
                #[allow(clippy::cast_possible_truncation)]
                {
                    *byte = b'0' + (value % 10) as u8;
                }
                value /= 10;
            }
            Ok(())
        }
        fn digit(position: usize, value: u8) -> std::result::Result<u8, String> {
            if value <= 9 {
                Ok(b'0' + value)
            } else {
                Err(format!(
                    "Leader position {position:02} holds a count of one digit, got {value}"
                ))
            }
        }

        let mut text = [0u8; 24];
        five_digits(&mut text[0..5], 0, self.record_length)?;
        text[5] = ascii(5, self.record_status)?;
        text[6] = ascii(6, self.record_type)?;
        text[7] = ascii(7, self.bibliographic_level)?;
        text[8] = ascii(8, self.control_record_type)?;
        text[9] = ascii(9, self.character_coding)?;
        text[10] = digit(10, self.indicator_count)?;
        text[11] = digit(11, self.subfield_code_count)?;
        five_digits(&mut text[12..17], 12, self.data_base_address)?;
        text[17] = ascii(17, self.encoding_level)?;
        text[18] = ascii(18, self.cataloging_form)?;
        text[19] = ascii(19, self.multipart_level)?;
        let reserved = self.reserved.as_bytes();
        if reserved.len() != 4 || !reserved.is_ascii() {
            return Err(format!(
                "Leader positions 20-23 hold four ASCII characters, got {:?}",
                self.reserved
            ));
        }
        text[20..24].copy_from_slice(reserved);
        Ok(text)
    }
}

impl Default for Leader {
    /// A leader for a new, unwritten MARC 21 bibliographic record.
    ///
    /// Positions carry the conventional values for a new monograph: record
    /// status `n` (new), record type `a` (language material), bibliographic
    /// level `m` (monograph), the standard indicator and subfield-code counts
    /// of 2, and the reserved `4500`. Undetermined positions are left blank.
    ///
    /// Character coding is `a` (Unicode), not blank (MARC-8), because mrrc
    /// holds field values as Rust `String`s and [`MarcWriter`] serializes them
    /// as UTF-8. A blank here would declare an encoding the writer never
    /// produces.
    ///
    /// `record_length` and `data_base_address` are zero because neither is
    /// known until the record is serialized; [`MarcWriter`] computes both when
    /// it writes the record. A default leader therefore does not satisfy
    /// [`Leader::validate_for_reading`], which is a check for leaders that
    /// came off the wire, not for ones being built.
    ///
    /// [`MarcWriter`]: crate::MarcWriter
    ///
    /// # Example
    ///
    /// ```
    /// use mrrc::Leader;
    ///
    /// let leader = Leader::default();
    /// assert_eq!(leader.to_string(), "00000nam a2200000   4500");
    /// ```
    fn default() -> Self {
        Self {
            record_length: 0,
            record_status: 'n',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: ' ',
            character_coding: 'a',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        }
    }
}

impl std::fmt::Display for Leader {
    /// Render the leader in its 24-character MARC 21 string form, e.g.
    /// `00136nam a2200061   4500`.
    ///
    /// Unlike [`Leader::as_bytes`], rendering never fails: fields are
    /// formatted as-is without validation, so a leader with out-of-range
    /// values still displays (useful for diagnostics).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(text) = self.ascii_text() {
            // `ascii_text` writes only ASCII, so the bytes are UTF-8.
            return f.write_str(std::str::from_utf8(&text).unwrap_or_default());
        }
        write!(
            f,
            "{:05}{}{}{}{}{}{}{}{:05}{}{}{}{}",
            self.record_length,
            self.record_status,
            self.record_type,
            self.bibliographic_level,
            self.control_record_type,
            self.character_coding,
            self.indicator_count,
            self.subfield_code_count,
            self.data_base_address,
            self.encoding_level,
            self.cataloging_form,
            self.multipart_level,
            self.reserved,
        )
    }
}

impl Leader {
    /// The leader's 24 characters as [`Display`](std::fmt::Display) writes
    /// them, when each one-character position holds an ASCII character, the
    /// lengths fit in five digits, the counts in one, and `reserved` is four
    /// ASCII characters; `None` otherwise. Building the bytes directly is
    /// several times faster than formatting the leader.
    pub(crate) fn ascii_text(&self) -> Option<[u8; 24]> {
        self.iso2709_bytes().ok()
    }

    /// The leader's 24 bytes for a writer: [`MarcError::WriterError`] (E404)
    /// naming the first position that is not ASCII, or a length or count
    /// too large for its digits, since no MARC format can hold such a
    /// leader.
    ///
    /// # Errors
    ///
    /// As described above.
    pub(crate) fn writer_bytes(&self) -> Result<[u8; 24]> {
        self.iso2709_bytes()
            .map_err(|message| MarcError::WriterError {
                record_index: None,
                record_control_number: None,
                message,
            })
    }

    /// [`Leader::writer_bytes`] as a string. The Python bindings use this
    /// for `as_dict()`.
    ///
    /// # Errors
    ///
    /// As [`Leader::writer_bytes`].
    #[doc(hidden)]
    pub fn writer_text(&self) -> Result<String> {
        Ok(self
            .writer_bytes()?
            .iter()
            .copied()
            .map(char::from)
            .collect())
    }
}

/// Parse a 5-byte ASCII-digit field. Returns `None` when the slice is not
/// exactly 5 bytes or when any byte is not an ASCII digit; callers map
/// `None` to the appropriate field-specific error variant
/// ([`MarcError::RecordLengthInvalid`] for bytes 0-4,
/// [`MarcError::BaseAddressInvalid`] for bytes 12-16).
fn parse_digits(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 5 {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse::<u32>().ok()
}

/// Rewrite a 5-byte field of digits and spaces as zero-padded digits: the
/// number it holds, or 0 when it holds none. A field with any other byte is
/// left as it is, for [`Leader::from_bytes`] to report.
fn fill_blank_number(field: &mut [u8]) {
    if !field.contains(&b' ') || !field.iter().all(|b| b.is_ascii_digit() || *b == b' ') {
        return;
    }
    let number = std::str::from_utf8(field)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .unwrap_or(0);
    field.copy_from_slice(format!("{number:05}").as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The leader's text as `Display` writes it with `write!`, for leaders
    /// whose text `ascii_text` builds directly.
    fn formatted(leader: &Leader) -> String {
        format!(
            "{:05}{}{}{}{}{}{}{}{:05}{}{}{}{}",
            leader.record_length,
            leader.record_status,
            leader.record_type,
            leader.bibliographic_level,
            leader.control_record_type,
            leader.character_coding,
            leader.indicator_count,
            leader.subfield_code_count,
            leader.data_base_address,
            leader.encoding_level,
            leader.cataloging_form,
            leader.multipart_level,
            leader.reserved,
        )
    }

    #[test]
    fn blank_values_are_keyed_by_a_space() {
        // MARC documentation prints a blank as '#'; the tables hold the byte.
        for position in [5, 6, 7, 8, 9, 17, 18, 19] {
            let values = Leader::valid_values_at_position(position).unwrap();
            assert!(values.iter().all(|(v, _)| *v != "#"), "{position}");
        }
        assert!(Leader::is_valid_value(8, " "));
        assert!(!Leader::is_valid_value(8, "#"));
    }

    #[test]
    fn non_ascii_leader_bytes_are_an_invalid_leader() {
        for position in [5, 9, 17, 22] {
            let mut bytes = *b"00100nam a2200049   4500";
            bytes[position] = 0xFF;
            let err = Leader::from_bytes(&bytes).unwrap_err();
            assert_eq!(err.code(), "E002", "{position}: {err}");
        }
    }

    #[test]
    fn test_leader_display_matches_formatting_each_position() {
        let plain = Leader::default();
        let full = Leader {
            record_length: 99_999,
            data_base_address: 7,
            indicator_count: 9,
            subfield_code_count: 0,
            reserved: "4500".to_string(),
            ..Leader::default()
        };
        for leader in [plain, full] {
            assert!(leader.ascii_text().is_some());
            assert_eq!(leader.to_string(), formatted(&leader));
        }
        // Values `ascii_text` does not build are formatted as they are.
        let long_length = Leader {
            record_length: 123_456,
            ..Leader::default()
        };
        assert_eq!(long_length.to_string(), "123456nam a2200000   4500");
        let wide_count = Leader {
            indicator_count: 12,
            ..Leader::default()
        };
        assert_eq!(wide_count.to_string(), "00000nam a12200000   4500");
        let non_ascii = Leader {
            record_status: 'é',
            ..Leader::default()
        };
        assert_eq!(non_ascii.to_string(), "00000éam a2200000   4500");
        let short_reserved = Leader {
            reserved: "45".to_string(),
            ..Leader::default()
        };
        assert_eq!(short_reserved.to_string(), "00000nam a2200000   45");
        for leader in [long_length, wide_count, non_ascii, short_reserved] {
            assert!(leader.ascii_text().is_none());
            assert_eq!(leader.to_string(), formatted(&leader));
        }
    }

    #[test]
    fn test_leader_default_is_a_new_bibliographic_monograph() {
        let leader = Leader::default();

        assert_eq!(leader.record_status, 'n');
        assert_eq!(leader.record_type, 'a');
        assert_eq!(leader.bibliographic_level, 'm');
        assert_eq!(leader.indicator_count, 2);
        assert_eq!(leader.subfield_code_count, 2);
        assert_eq!(leader.reserved, "4500");
        assert_eq!(leader.to_string(), "00000nam a2200000   4500");
    }

    /// The writer emits field values as UTF-8 unconditionally, so a default
    /// leader must declare Unicode rather than MARC-8.
    #[test]
    fn test_leader_default_declares_unicode_coding() {
        assert_eq!(Leader::default().character_coding, 'a');
    }

    #[test]
    fn test_leader_default_round_trips_through_bytes() {
        let leader = Leader::default();
        let bytes = leader.as_bytes().unwrap();

        assert_eq!(bytes.len(), 24);
        assert_eq!(Leader::from_bytes(&bytes).unwrap(), leader);
    }

    #[test]
    fn test_leader_from_bytes() {
        let bytes = b"01234567890120123456DUMMY";
        let leader = Leader::from_bytes(bytes).unwrap();

        assert_eq!(leader.record_length, 1234);
        assert_eq!(leader.record_status, '5');
        assert_eq!(leader.record_type, '6');
        assert_eq!(leader.bibliographic_level, '7');
        assert_eq!(leader.control_record_type, '8');
        assert_eq!(leader.character_coding, '9');
        assert_eq!(leader.indicator_count, 0);
        assert_eq!(leader.subfield_code_count, 1);
        assert_eq!(leader.data_base_address, 20123);
        assert_eq!(leader.encoding_level, '4');
        assert_eq!(leader.cataloging_form, '5');
        assert_eq!(leader.multipart_level, '6');
        assert_eq!(leader.reserved, "DUMM");
    }

    #[test]
    fn test_leader_roundtrip() {
        let original = Leader {
            record_length: 2048,
            record_status: 'a',
            record_type: 'a',
            bibliographic_level: 'm',
            control_record_type: 'a',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 256,
            encoding_level: ' ',
            cataloging_form: ' ',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let bytes = original.as_bytes().unwrap();
        let parsed = Leader::from_bytes(&bytes).unwrap();

        assert_eq!(original, parsed);
    }

    #[test]
    fn test_leader_too_short() {
        let bytes = b"0123456789012";
        let result = Leader::from_bytes(bytes);
        assert!(result.is_err());
    }

    #[test]
    fn test_leader_invalid_indicator_count() {
        let bytes = b"01234567890X20123456DUMMY";
        let result = Leader::from_bytes(bytes);
        assert!(result.is_err());
    }

    #[test]
    fn test_valid_values_position_5() {
        let values = Leader::valid_values_at_position(5);
        assert!(values.is_some());

        let values = values.unwrap();
        let value_codes: Vec<&str> = values.iter().map(|(code, _)| *code).collect();
        assert!(value_codes.contains(&"a"));
        assert!(value_codes.contains(&"n"));
    }

    #[test]
    fn test_valid_values_position_6() {
        let values = Leader::valid_values_at_position(6);
        assert!(values.is_some());

        let values = values.unwrap();
        let value_codes: Vec<&str> = values.iter().map(|(code, _)| *code).collect();
        assert!(value_codes.contains(&"a"));
        assert!(value_codes.contains(&"t"));
        assert!(value_codes.contains(&"m"));
    }

    #[test]
    fn test_valid_values_position_7() {
        let values = Leader::valid_values_at_position(7);
        assert!(values.is_some());

        let values = values.unwrap();
        let value_codes: Vec<&str> = values.iter().map(|(code, _)| *code).collect();
        assert!(value_codes.contains(&"m"));
        assert!(value_codes.contains(&"s"));
    }

    #[test]
    fn test_valid_values_invalid_position() {
        let values = Leader::valid_values_at_position(0);
        assert!(values.is_none());

        let values = Leader::valid_values_at_position(99);
        assert!(values.is_none());
    }

    #[test]
    fn test_describe_value_position_5() {
        let desc = Leader::describe_value(5, "a");
        assert_eq!(desc, Some("Increase in encoding level"));

        let desc = Leader::describe_value(5, "n");
        assert_eq!(desc, Some("New"));
    }

    #[test]
    fn test_describe_value_position_6() {
        let desc = Leader::describe_value(6, "a");
        assert_eq!(desc, Some("Language material"));

        let desc = Leader::describe_value(6, "t");
        assert_eq!(desc, Some("Manuscript language material"));
    }

    #[test]
    fn test_describe_value_invalid_value() {
        let desc = Leader::describe_value(5, "z");
        assert_eq!(desc, None);

        let desc = Leader::describe_value(99, "a");
        assert_eq!(desc, None);
    }

    #[test]
    fn test_describe_value_all_valid_position_5() {
        let values = Leader::valid_values_at_position(5).unwrap();
        for (code, expected_desc) in values {
            let desc = Leader::describe_value(5, code);
            assert_eq!(desc, Some(expected_desc));
        }
    }

    #[test]
    fn test_describe_value_all_valid_position_6() {
        let values = Leader::valid_values_at_position(6).unwrap();
        for (code, expected_desc) in values {
            let desc = Leader::describe_value(6, code);
            assert_eq!(desc, Some(expected_desc));
        }
    }

    #[test]
    fn test_describe_value_all_valid_position_7() {
        let values = Leader::valid_values_at_position(7).unwrap();
        for (code, expected_desc) in values {
            let desc = Leader::describe_value(7, code);
            assert_eq!(desc, Some(expected_desc));
        }
    }

    #[test]
    fn test_validate_for_reading_rejects_small_record_length() {
        // Leader with record_length=00010 (< 24)
        let bytes = b"00010nam a2200025 i 4500";
        let leader = Leader::from_bytes(bytes).unwrap();
        let err = leader.validate_for_reading().unwrap_err();
        assert!(
            matches!(err, MarcError::RecordLengthInvalid { .. }),
            "expected RecordLengthInvalid, got: {err:?}"
        );
        assert_eq!(err.code(), "E001");
    }

    #[test]
    fn test_validate_for_reading_rejects_small_base_address() {
        // Leader with valid record_length=00050 but base_address=00010 (< 24)
        let bytes = b"00050nam a2200010 i 4500";
        let leader = Leader::from_bytes(bytes).unwrap();
        let err = leader.validate_for_reading().unwrap_err();
        assert!(
            matches!(err, MarcError::BaseAddressInvalid { .. }),
            "expected BaseAddressInvalid, got: {err:?}"
        );
        assert_eq!(err.code(), "E003");
    }

    #[test]
    fn test_validate_for_reading_rejects_base_address_past_record_length() {
        // Leader with record_length=00050 but base_address=00099 (> 50).
        let bytes = b"00050nam a2200099 i 4500";
        let leader = Leader::from_bytes(bytes).unwrap();
        let err = leader.validate_for_reading().unwrap_err();
        assert!(
            matches!(err, MarcError::BaseAddressNotFound { .. }),
            "expected BaseAddressNotFound, got: {err:?}"
        );
        assert_eq!(err.code(), "E004");
    }

    #[test]
    fn test_from_text_reads_blank_numbers() {
        // (leader, the 24 characters it reads as)
        let cases = [
            ("     cam a22      c 4500", "00000cam a2200000 c 4500"),
            ("     cam a2200049 c 4500", "00000cam a2200049 c 4500"),
            ("00062cam a22      c 4500", "00062cam a2200000 c 4500"),
            ("00062cam a  00049 c 4500", "00062cam a2200049 c 4500"),
            ("   62cam a2249    c 4500", "00062cam a2200049 c 4500"),
            ("6  2 cam a2200049 c 4500", "00000cam a2200049 c 4500"),
            ("00062cam a2200049 c     ", "00062cam a2200049 c     "),
            ("00062cam a2200049 c 4500", "00062cam a2200049 c 4500"),
        ];
        for (text, expected) in cases {
            let leader = Leader::from_text(text).unwrap();
            assert_eq!(leader.as_bytes().unwrap(), expected.as_bytes(), "{text:?}");
        }
    }

    #[test]
    fn test_from_text_rejects_other_characters() {
        // (leader, error code)
        let cases = [
            ("X0062cam a2200049 c 4500", "E001"),
            ("   X cam a2200049 c 4500", "E001"),
            ("00062cam aX200049 c 4500", "E002"),
            ("00062cam a2X00049 c 4500", "E002"),
            ("00062cam a22  X   c 4500", "E003"),
            ("     cam a22", "E002"),
            ("", "E002"),
        ];
        for (text, code) in cases {
            assert_eq!(
                Leader::from_text(text).unwrap_err().code(),
                code,
                "{text:?}"
            );
        }
    }

    #[test]
    fn test_from_bytes_rejects_blank_numbers() {
        // An ISO 2709 reader needs the two lengths to find the fields.
        let cases: [(&[u8], &str); 3] = [
            (b"     cam a2200049 c 4500", "E001"),
            (b"00062cam a  00049 c 4500", "E002"),
            (b"00062cam a22      c 4500", "E003"),
        ];
        for (bytes, code) in cases {
            assert_eq!(Leader::from_bytes(bytes).unwrap_err().code(), code);
        }
    }

    #[test]
    fn test_from_bytes_non_digit_record_length() {
        // Leader byte 0 replaced with 'X'.
        let bytes = b"X0150nam a2200061 i 4500";
        let err = Leader::from_bytes(bytes).unwrap_err();
        assert!(
            matches!(err, MarcError::RecordLengthInvalid { .. }),
            "expected RecordLengthInvalid, got: {err:?}"
        );
        assert_eq!(err.code(), "E001");
    }

    #[test]
    fn test_from_bytes_non_digit_base_address() {
        // Leader byte 12 replaced with 'X'.
        let bytes = b"00150nam a22X0061 i 4500";
        let err = Leader::from_bytes(bytes).unwrap_err();
        assert!(
            matches!(err, MarcError::BaseAddressInvalid { .. }),
            "expected BaseAddressInvalid, got: {err:?}"
        );
        assert_eq!(err.code(), "E003");
    }
}
