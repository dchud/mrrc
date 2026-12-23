//! Cutting a buffer of ISO 2709 records into records, for parsing them in
//! parallel.
//!
//! [`RecordBoundaryScanner`] cuts a buffer as [`MarcReader`](crate::MarcReader)
//! cuts a stream: each record is as long as its leader says, whitespace
//! between records is skipped, a leader whose record length cannot be used
//! runs to the next record terminator (0x1D), and bytes at the end that are
//! too short for their record still form one. Parsing each boundary with
//! [`parse_batch_parallel`](crate::rayon_parser_pool::parse_batch_parallel)
//! gives the records, and the errors, the reader gives.
//!
//! # Example
//!
//! ```no_run
//! use mrrc::boundary_scanner::RecordBoundaryScanner;
//!
//! let buffer = std::fs::read("records.mrc")?;
//! let mut scanner = RecordBoundaryScanner::new();
//! let boundaries = scanner.scan(&buffer)?;
//!
//! for (offset, len) in boundaries {
//!     println!("Record at offset {} with length {}", offset, len);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use crate::error::{MarcError, Result};
use crate::iso2709::{Frame, find_record_terminator, frame_record};

/// Cuts a buffer of ISO 2709 records into records as
/// [`MarcReader`](crate::MarcReader) does, for parallel parsing.
#[derive(Debug, Default)]
pub struct RecordBoundaryScanner {
    /// Pre-allocated buffer for reuse across scans
    boundaries: Vec<(usize, usize)>,
}

/// Call `each` with the `(offset, length)` of every record in `buffer`, cut
/// as the readers cut a stream (see the module documentation).
fn for_each_record(buffer: &[u8], mut each: impl FnMut(usize, usize)) {
    let mut pos = 0;
    while pos < buffer.len() {
        let rest = &buffer[pos..];
        let len = match frame_record(rest, true) {
            Frame::Gap(len) => {
                pos += len;
                continue;
            },
            Frame::Record(len) | Frame::Truncated { len, .. } | Frame::PartialLeader(len) => len,
            Frame::BadLength(_) => find_record_terminator(rest).map_or(rest.len(), |i| i + 1),
            Frame::End | Frame::NeedMore(_) => break,
        };
        each(pos, len);
        pos += len;
    }
}

impl RecordBoundaryScanner {
    /// Create a new boundary scanner with default capacity.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::boundary_scanner::RecordBoundaryScanner;
    ///
    /// let scanner = RecordBoundaryScanner::new();
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self {
            boundaries: Vec::with_capacity(100),
        }
    }

    /// Cut a buffer into records.
    ///
    /// Returns an (offset, length) pair for each record, in buffer order:
    /// the offset of its first byte and its length, record terminator
    /// included. Records are cut as [`MarcReader`](crate::MarcReader) cuts
    /// them, so a pair can hold a record the reader would raise an error
    /// for, such as a truncated last record; parsing it raises that error.
    ///
    /// # Errors
    ///
    /// Returns an error if the buffer holds no record: it is empty or holds
    /// only the whitespace that may separate records.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::boundary_scanner::RecordBoundaryScanner;
    ///
    /// // Two 30-byte records separated by a line break.
    /// let record = b"00030nam a2200025   4500\x1e    \x1d";
    /// let data = [&record[..], b"\r\n", &record[..]].concat();
    /// let mut scanner = RecordBoundaryScanner::new();
    /// let boundaries = scanner.scan(&data)?;
    ///
    /// assert_eq!(boundaries, [(0, 30), (32, 30)]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn scan(&mut self, buffer: &[u8]) -> Result<Vec<(usize, usize)>> {
        self.boundaries.clear();
        for_each_record(buffer, |offset, len| self.boundaries.push((offset, len)));
        if self.boundaries.is_empty() {
            return Err(MarcError::invalid_field_msg(
                "no MARC records found: the buffer is empty or holds only whitespace".to_string(),
            ));
        }
        Ok(self.boundaries.clone())
    }

    /// Cut a buffer into records, and return the first `limit` of them.
    ///
    /// Useful for limiting the number of records returned in a single batch.
    ///
    /// # Errors
    ///
    /// Same as [`RecordBoundaryScanner::scan`].
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::boundary_scanner::RecordBoundaryScanner;
    ///
    /// let record = b"00030nam a2200025   4500\x1e    \x1d";
    /// let data = record.repeat(3);
    /// let mut scanner = RecordBoundaryScanner::new();
    /// let boundaries = scanner.scan_limited(&data, 2)?;
    ///
    /// assert_eq!(boundaries, [(0, 30), (30, 30)]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn scan_limited(&mut self, buffer: &[u8], limit: usize) -> Result<Vec<(usize, usize)>> {
        let mut all_boundaries = self.scan(buffer)?;
        all_boundaries.truncate(limit);
        Ok(all_boundaries)
    }

    /// Count the records [`RecordBoundaryScanner::scan`] would return,
    /// without parsing them. Zero for a buffer that holds no record.
    ///
    /// # Examples
    ///
    /// ```
    /// use mrrc::boundary_scanner::RecordBoundaryScanner;
    ///
    /// let record = b"00030nam a2200025   4500\x1e    \x1d";
    /// let scanner = RecordBoundaryScanner::new();
    ///
    /// assert_eq!(scanner.count_records(&record.repeat(2)), 2);
    /// ```
    #[must_use]
    pub fn count_records(&self, buffer: &[u8]) -> usize {
        let mut count = 0;
        for_each_record(buffer, |_, _| count += 1);
        count
    }

    /// Clear the scanner's internal boundaries buffer, keeping its capacity.
    pub fn clear(&mut self) {
        self.boundaries.clear();
    }

    /// Get the current capacity of the scanner.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.boundaries.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 30-byte record: leader, directory terminator, 4 data bytes, record
    /// terminator.
    const RECORD: &[u8; 30] = b"00030nam a2200025   4500\x1e    \x1d";

    fn scan(data: &[u8]) -> Vec<(usize, usize)> {
        RecordBoundaryScanner::new().scan(data).unwrap()
    }

    #[test]
    fn records_are_cut_by_leader_length() {
        assert_eq!(scan(RECORD), [(0, 30)]);
        assert_eq!(scan(&RECORD.repeat(3)), [(0, 30), (30, 30), (60, 30)]);
    }

    #[test]
    fn terminator_bytes_inside_a_record_do_not_cut_it() {
        let mut record = *RECORD;
        record[26] = 0x1D;
        assert_eq!(scan(&record.repeat(2)), [(0, 30), (30, 30)]);
    }

    #[test]
    fn whitespace_between_records_is_skipped() {
        let data = [&b"\n"[..], RECORD, b"\r\n", RECORD, b" \t\r\n"].concat();
        assert_eq!(scan(&data), [(1, 30), (33, 30)]);
    }

    #[test]
    fn a_truncated_last_record_is_one_record() {
        let data = [&RECORD[..], &RECORD[..20]].concat();
        assert_eq!(scan(&data), [(0, 30), (30, 20)]);
        let data = [&RECORD[..], &RECORD[..26]].concat();
        assert_eq!(scan(&data), [(0, 30), (30, 26)]);
    }

    #[test]
    fn an_unusable_length_runs_to_the_next_record_terminator() {
        let mut bad = *RECORD;
        bad[0] = b'X';
        let data = [&RECORD[..], &bad, RECORD].concat();
        assert_eq!(scan(&data), [(0, 30), (30, 30), (60, 30)]);
        let data = [&RECORD[..], &bad[..29]].concat();
        assert_eq!(scan(&data), [(0, 30), (30, 29)]);
    }

    #[test]
    fn a_buffer_with_no_record_is_an_error() {
        let mut scanner = RecordBoundaryScanner::new();
        assert!(scanner.scan(b"").is_err());
        assert!(scanner.scan(b" \r\n").is_err());
        assert_eq!(scanner.count_records(b""), 0);
        assert_eq!(scanner.count_records(b"\r\n"), 0);
    }

    #[test]
    fn scan_limited_returns_the_first_records() {
        let mut scanner = RecordBoundaryScanner::new();
        let data = RECORD.repeat(3);
        assert_eq!(scanner.scan_limited(&data, 2).unwrap(), [(0, 30), (30, 30)]);
        assert_eq!(scanner.scan_limited(&data, 10).unwrap().len(), 3);
    }

    #[test]
    fn count_records_counts_what_scan_returns() {
        let scanner = RecordBoundaryScanner::new();
        let data = [&RECORD[..], b"\r\n", RECORD, &RECORD[..10]].concat();
        assert_eq!(scanner.count_records(&data), 3);
    }

    #[test]
    fn a_scanner_is_reusable() {
        let mut scanner = RecordBoundaryScanner::new();
        assert_eq!(scanner.scan(&RECORD.repeat(2)).unwrap().len(), 2);
        assert_eq!(scanner.scan(RECORD).unwrap(), [(0, 30)]);
    }
}
