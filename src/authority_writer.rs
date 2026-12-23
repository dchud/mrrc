//! Writing MARC Authority records to binary format.
//!
//! This module provides [`AuthorityMarcWriter`] for serializing [`AuthorityRecord`] instances
//! to ISO 2709 binary format. Authority records use the same binary format as bibliographic
//! records but with different content organization.

use crate::authority_record::AuthorityRecord;
use crate::error::Result;
use crate::iso2709::Iso2709Writer;
use std::io::Write;

/// Writer for ISO 2709 binary MARC Authority records.
///
/// `AuthorityMarcWriter` serializes [`AuthorityRecord`] instances to ISO 2709 binary format.
/// Records are written one at a time to any destination implementing [`std::io::Write`].
#[derive(Debug)]
pub struct AuthorityMarcWriter<W: Write> {
    inner: Iso2709Writer<W>,
}

impl<W: Write> AuthorityMarcWriter<W> {
    /// Create a new Authority MARC writer.
    ///
    /// # Arguments
    ///
    /// * `writer` - Any destination implementing [`std::io::Write`]
    pub fn new(writer: W) -> Self {
        AuthorityMarcWriter {
            inner: Iso2709Writer::new(writer),
        }
    }

    /// Write a single Authority MARC record.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MarcError::WriterError`] for a record ISO 2709 cannot
    /// represent or a write after [`Self::finish`], with the record's index
    /// and 001 control number, or an I/O error.
    pub fn write_record(&mut self, record: &AuthorityRecord) -> Result<()> {
        self.inner.write(&record.leader, record.fields())
    }

    /// Flush the writer and mark it as finished.
    ///
    /// After calling `finish`, no more records can be written.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing the underlying writer fails.
    pub fn finish(&mut self) -> Result<()> {
        self.inner.finish()
    }

    /// Returns the number of records written so far.
    #[must_use]
    pub fn records_written(&self) -> usize {
        self.inner.records_written()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leader::Leader;

    #[test]
    fn test_authority_writer_creation() {
        let buffer = Vec::new();
        let _writer = AuthorityMarcWriter::new(buffer);
    }

    #[test]
    fn test_write_empty_authority_record() -> Result<()> {
        let leader = Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'z',
            bibliographic_level: '|',
            control_record_type: ' ',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: 'n',
            cataloging_form: 'a',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let record = AuthorityRecord::new(leader);
        let buffer = Vec::new();
        let mut writer = AuthorityMarcWriter::new(buffer);

        writer.write_record(&record)?;

        let output = writer.inner.get_ref().clone();
        assert!(!output.is_empty());
        assert!(output.len() > 24); // At least leader + directory terminator + record terminator
        Ok(())
    }

    #[test]
    fn test_write_declares_utf8_in_leader() -> Result<()> {
        // Position 09 is ' ' (MARC-8) in memory; the writer serializes values
        // as UTF-8, so the emitted leader must say so.
        let leader = Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'z',
            bibliographic_level: '|',
            control_record_type: ' ',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: 'n',
            cataloging_form: 'a',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };
        let record = AuthorityRecord::new(leader);
        let mut writer = AuthorityMarcWriter::new(Vec::new());

        writer.write_record(&record)?;

        assert_eq!(writer.inner.get_ref()[9], b'a');
        Ok(())
    }

    #[test]
    fn test_write_authority_with_control_field() -> Result<()> {
        let leader = Leader {
            record_length: 0,
            record_status: 'n',
            record_type: 'z',
            bibliographic_level: '|',
            control_record_type: ' ',
            character_coding: ' ',
            indicator_count: 2,
            subfield_code_count: 2,
            data_base_address: 0,
            encoding_level: 'n',
            cataloging_form: 'a',
            multipart_level: ' ',
            reserved: "4500".to_string(),
        };

        let mut record = AuthorityRecord::new(leader);
        record.add_control_field("001", "n79021800");

        let buffer = Vec::new();
        let mut writer = AuthorityMarcWriter::new(buffer);
        writer.write_record(&record)?;

        let output = writer.inner.get_ref().clone();
        assert!(output.len() > 24);
        // Check for control field data
        assert!(output.windows(9).any(|w| w == b"n79021800"));
        Ok(())
    }
}
