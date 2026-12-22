//! Indicator and field validation for MARC records.
//!
//! This module provides validation of MARC field indicators according to MARC21 standards.
//! Indicators are the two characters following a field tag that specify how the field should
//! be interpreted.

use crate::error::{MarcError, Result};
use crate::record::Field;
use std::collections::HashMap;

/// Validation rules for a field's indicators
#[derive(Debug, Clone)]
pub struct IndicatorRules {
    /// Tag this rule applies to
    pub tag: String,
    /// Validation for first indicator
    pub indicator1: IndicatorValidation,
    /// Validation for second indicator
    pub indicator2: IndicatorValidation,
}

/// Validation rule for a single indicator
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum IndicatorValidation {
    /// Indicator is undefined; blank (#) is required
    Undefined,
    /// Indicator can be any single character
    Any,
    /// Indicator must be one of the specified values
    Values(Vec<char>),
    /// Indicator must be a digit (0-9) within the specified range
    DigitRange {
        /// Minimum digit value (0-9)
        min: u8,
        /// Maximum digit value (0-9)
        max: u8,
    },
    /// Indicator is not defined in current standard (deprecated)
    Obsolete,
}

/// Semantic meaning of an indicator value for a specific field
#[derive(Debug, Clone)]
pub struct IndicatorMeaning {
    /// The character value
    pub value: char,
    /// Human-readable meaning
    pub meaning: String,
}

impl IndicatorValidation {
    /// Check if the given character is valid for this indicator
    #[must_use]
    pub fn is_valid(&self, c: char) -> bool {
        match self {
            IndicatorValidation::Undefined => c == '#' || c == ' ',
            IndicatorValidation::Any | IndicatorValidation::Obsolete => true,
            IndicatorValidation::Values(values) => values.contains(&c),
            IndicatorValidation::DigitRange { min, max } => {
                if let Some(digit) = c.to_digit(10) {
                    #[allow(clippy::cast_possible_truncation)]
                    let d = digit as u8;
                    d >= *min && d <= *max
                } else {
                    false
                }
            },
        }
    }

    /// Human-readable description of allowed values for this rule, suitable
    /// for use as the `expected:` field on [`MarcError::InvalidIndicator`].
    #[must_use]
    pub fn expected_human(&self) -> String {
        match self {
            IndicatorValidation::Undefined => "blank or '#'".to_string(),
            IndicatorValidation::Any | IndicatorValidation::Obsolete => "any value".to_string(),
            IndicatorValidation::Values(values) => {
                // Blank is stored as both '#' and ' '; name it once.
                let blank = values.iter().any(|&c| c == '#' || c == ' ');
                let parts: Vec<String> = blank
                    .then(|| "blank".to_string())
                    .into_iter()
                    .chain(
                        values
                            .iter()
                            .filter(|&&c| c != '#' && c != ' ')
                            .map(|c| format!("'{c}'")),
                    )
                    .collect();
                match parts.split_last() {
                    None => "<no allowed values>".to_string(),
                    Some((only, [])) => only.clone(),
                    Some((last, [first])) => format!("{first} or {last}"),
                    Some((last, rest)) => format!("{}, or {last}", rest.join(", ")),
                }
            },
            IndicatorValidation::DigitRange { min, max } => format!("digit {min}-{max}"),
        }
    }
}

/// A [`IndicatorValidation::Values`] rule from a list of allowed values,
/// where a space stands for blank and accepts both a space and `#`.
fn values(spec: &str) -> IndicatorValidation {
    let mut allowed = Vec::with_capacity(spec.len() + 1);
    for c in spec.chars() {
        if c == ' ' {
            allowed.extend([' ', '#']);
        } else {
            allowed.push(c);
        }
    }
    IndicatorValidation::Values(allowed)
}

/// Semantic descriptions for indicator values
type SemanticMap = HashMap<char, String>;

/// Validator for MARC field indicators
#[derive(Debug)]
pub struct IndicatorValidator {
    rules: HashMap<String, IndicatorRules>,
    semantics: HashMap<String, (SemanticMap, SemanticMap)>, // (ind1_meanings, ind2_meanings)
}

impl IndicatorValidator {
    /// Create a new validator with MARC21 standard rules
    #[must_use]
    pub fn new() -> Self {
        let rules = Self::build_standard_rules();
        let semantics = Self::build_semantic_rules();
        IndicatorValidator { rules, semantics }
    }

    /// Build MARC21 standard indicator validation rules
    ///
    /// The values follow the MARC 21 Format for Bibliographic Data. Values
    /// MARC 21 marks obsolete are not accepted.
    #[allow(clippy::too_many_lines)]
    fn build_standard_rules() -> HashMap<String, IndicatorRules> {
        use IndicatorValidation::Undefined;

        // Second indicator of 600-655: source of heading or term (0-7)
        let thesaurus = || IndicatorValidation::DigitRange { min: 0, max: 7 };
        // Number of nonfiling characters (0-9)
        let nonfiling = || IndicatorValidation::DigitRange { min: 0, max: 9 };

        let table: Vec<(&str, IndicatorValidation, IndicatorValidation)> = vec![
            // 010 - Library of Congress Control Number
            ("010", Undefined, Undefined),
            // 020 - International Standard Book Number
            ("020", Undefined, Undefined),
            // 024 - Other standard identifier
            // Ind1: 0=ISRC, 1=UPC, 2=ISMN, 3=EAN, 4=SICI, 7=Source in $2,
            //       8=Unspecified type of standard number or code
            // Ind2: #=No information provided, 0=No difference,
            //       1=Difference (scanned and eye-readable forms)
            ("024", values("0123478"), values(" 01")),
            // 028 - Publisher or distributor number
            // Ind1: 0=Issue number, 1=Matrix number, 2=Plate number,
            //       3=Other music publisher number, 4=Video recording publisher
            //       number, 5=Other publisher number, 6=Distributor number
            // Ind2: 0=No note, no added entry, 1=Note, added entry,
            //       2=Note, no added entry, 3=No note, added entry
            ("028", values("0123456"), values("0123")),
            // 030 - CODEN designation
            ("030", Undefined, Undefined),
            // 035 - System control number
            ("035", Undefined, Undefined),
            // 037 - Source of acquisition
            // Ind1: #=Not applicable/No information provided/Earliest,
            //       2=Intervening, 3=Current/Latest
            ("037", values(" 23"), Undefined),
            // 040 - Cataloging source
            ("040", Undefined, Undefined),
            // 100 - Main entry -- Personal name
            // Ind1: 0=Forename, 1=Surname, 3=Family name
            ("100", values("013"), Undefined),
            // 110 - Main entry -- Corporate name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("110", values("012"), Undefined),
            // 111 - Main entry -- Meeting name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("111", values("012"), Undefined),
            // 130 - Main entry -- Uniform title
            // Ind1: 0-9=Number of nonfiling characters
            ("130", nonfiling(), Undefined),
            // 240 - Uniform title
            // Ind1: 0=Not printed or displayed, 1=Printed or displayed
            // Ind2: 0-9=Number of nonfiling characters
            ("240", values("01"), nonfiling()),
            // 245 - Title statement
            // Ind1: 0=No added entry, 1=Added entry
            // Ind2: 0-9=Number of nonfiling characters
            ("245", values("01"), nonfiling()),
            // 260 - Publication, distribution, etc. (imprint)
            // Ind1: #=Not applicable/No information provided/Earliest
            //       available publisher, 2=Intervening publisher,
            //       3=Current/Latest publisher
            ("260", values(" 23"), Undefined),
            // 264 - Production, publication, distribution, manufacture, and
            // copyright notice
            // Ind1: #=Not applicable/No information provided/Earliest,
            //       2=Intervening, 3=Current/Latest
            // Ind2: 0=Production, 1=Publication, 2=Distribution,
            //       3=Manufacture, 4=Copyright notice date
            ("264", values(" 23"), values("01234")),
            // 300 - Physical description
            ("300", Undefined, Undefined),
            // 490 - Series statement
            // Ind1: 0=Series not traced, 1=Series traced
            ("490", values("01"), Undefined),
            // 500 - General note
            ("500", Undefined, Undefined),
            // 501 - With note
            ("501", Undefined, Undefined),
            // 502 - Dissertation note
            ("502", Undefined, Undefined),
            // 504 - Bibliography, etc. note
            ("504", Undefined, Undefined),
            // 505 - Formatted contents note
            // Ind1: 0=Contents, 1=Incomplete contents, 2=Partial contents,
            //       8=No display constant generated
            // Ind2: #=Basic, 0=Enhanced
            ("505", values("0128"), values(" 0")),
            // 506 - Restrictions on access note
            // Ind1: #=No information provided, 0=No restrictions,
            //       1=Restrictions apply
            ("506", values(" 01"), Undefined),
            // 508 - Creation/production credits note
            ("508", Undefined, Undefined),
            // 511 - Participant or performer note
            // Ind1: 0=No display constant generated, 1=Cast
            ("511", values("01"), Undefined),
            // 520 - Summary, etc.
            // Ind1: #=Summary, 0=Subject, 1=Review, 2=Scope and content,
            //       3=Abstract, 4=Content advice, 8=No display constant generated
            ("520", values(" 012348"), Undefined),
            // 521 - Target audience note
            // Ind1: #=Audience, 0=Reading grade level, 1=Interest age level,
            //       2=Interest grade level, 3=Special audience characteristics,
            //       4=Motivation/interest level, 8=No display constant generated
            ("521", values(" 012348"), Undefined),
            // 522 - Geographic coverage note
            // Ind1: #=Geographic coverage, 8=No display constant generated
            ("522", values(" 8"), Undefined),
            // 524 - Preferred citation of described materials note
            // Ind1: #=Cite as, 8=No display constant generated
            ("524", values(" 8"), Undefined),
            // 525 - Supplement note
            ("525", Undefined, Undefined),
            // 526 - Study program information note
            // Ind1: 0=Reading program, 8=No display constant generated
            ("526", values("08"), Undefined),
            // 530 - Additional physical form available note
            ("530", Undefined, Undefined),
            // 533 - Reproduction note
            ("533", Undefined, Undefined),
            // 535 - Location of originals/duplicates note
            // Ind1: 1=Holder of originals, 2=Holder of duplicates
            ("535", values("12"), Undefined),
            // 538 - System details note
            ("538", Undefined, Undefined),
            // 541 - Immediate source of acquisition note
            // Ind1: #=No information provided, 0=Private, 1=Not private
            ("541", values(" 01"), Undefined),
            // 546 - Language note
            ("546", Undefined, Undefined),
            // 547 - Former title complexity note
            ("547", Undefined, Undefined),
            // 550 - Issuing body note
            ("550", Undefined, Undefined),
            // 552 - Entity and attribute information note
            ("552", Undefined, Undefined),
            // 555 - Cumulative index/finding aids note
            // Ind1: #=Indexes, 0=Finding aids, 8=No display constant generated
            ("555", values(" 08"), Undefined),
            // 556 - Information about documentation note
            // Ind1: #=Documentation, 8=No display constant generated
            ("556", values(" 8"), Undefined),
            // 561 - Ownership and custodial history
            // Ind1: #=No information provided, 0=Private, 1=Not private
            ("561", values(" 01"), Undefined),
            // 562 - Copy and version identification note
            ("562", Undefined, Undefined),
            // 563 - Binding information
            ("563", Undefined, Undefined),
            // 565 - Case file characteristics note
            // Ind1: #=File size, 0=Case file characteristics,
            //       8=No display constant generated
            ("565", values(" 08"), Undefined),
            // 567 - Methodology note
            // Ind1: #=Methodology, 8=No display constant generated
            ("567", values(" 8"), Undefined),
            // 580 - Linking entry complexity note
            ("580", Undefined, Undefined),
            // 581 - Publications about described materials note
            // Ind1: #=Publications, 8=No display constant generated
            ("581", values(" 8"), Undefined),
            // 583 - Action note
            // Ind1: #=No information provided, 0=Private, 1=Not private
            ("583", values(" 01"), Undefined),
            // 586 - Awards note
            // Ind1: #=Awards, 8=No display constant generated
            ("586", values(" 8"), Undefined),
            // 588 - Source of description note
            // Ind1: #=No information provided, 0=Source of description,
            //       1=Latest issue consulted
            ("588", values(" 01"), Undefined),
            // 600 - Subject added entry -- Personal name
            // Ind1: 0=Forename, 1=Surname, 3=Family name
            // Ind2: 0-7=Source of heading or term
            ("600", values("013"), thesaurus()),
            // 610 - Subject added entry -- Corporate name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("610", values("012"), thesaurus()),
            // 611 - Subject added entry -- Meeting name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("611", values("012"), thesaurus()),
            // 650 - Subject added entry -- Topical term
            // Ind1: #=No information provided, 0=No level specified,
            //       1=Primary, 2=Secondary
            ("650", values(" 012"), thesaurus()),
            // 651 - Subject added entry -- Geographic name
            ("651", Undefined, thesaurus()),
            // 655 - Index term -- Genre/form
            // Ind1: #=Basic, 0=Faceted
            ("655", values(" 0"), thesaurus()),
            // 700 - Added entry -- Personal name
            // Ind1: 0=Forename, 1=Surname, 3=Family name
            // Ind2: #=No information provided, 2=Analytical entry
            ("700", values("013"), values(" 2")),
            // 710 - Added entry -- Corporate name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            // Ind2: #=No information provided, 2=Analytical entry
            ("710", values("012"), values(" 2")),
            // 711 - Added entry -- Meeting name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            // Ind2: #=No information provided, 2=Analytical entry
            ("711", values("012"), values(" 2")),
            // 740 - Added entry -- Uncontrolled related/analytical title
            // Ind1: 0-9=Number of nonfiling characters
            // Ind2: #=No information provided, 2=Analytical entry
            ("740", nonfiling(), values(" 2")),
            // 800 - Series added entry -- Personal name
            // Ind1: 0=Forename, 1=Surname, 3=Family name
            ("800", values("013"), Undefined),
            // 810 - Series added entry -- Corporate name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("810", values("012"), Undefined),
            // 811 - Series added entry -- Meeting name
            // Ind1: 0=Inverted name, 1=Jurisdiction name, 2=Name in direct order
            ("811", values("012"), Undefined),
            // 830 - Series added entry -- Uniform title
            // Ind2: 0-9=Number of nonfiling characters
            ("830", Undefined, nonfiling()),
            // 856 - Electronic location and access
            // Ind1: #=No information provided, 0=Email, 1=FTP,
            //       2=Remote login (Telnet), 3=Dial-up, 4=HTTP,
            //       7=Method specified in $2
            // Ind2: #=No information provided, 0=Resource,
            //       1=Version of resource, 2=Related resource,
            //       3=Component part(s) of resource,
            //       4=Version of component part(s) of resource,
            //       8=No display constant generated
            ("856", values(" 012347"), values(" 012348")),
        ];

        table
            .into_iter()
            .map(|(tag, indicator1, indicator2)| {
                (
                    tag.to_string(),
                    IndicatorRules {
                        tag: tag.to_string(),
                        indicator1,
                        indicator2,
                    },
                )
            })
            .collect()
    }

    /// Validate a field's indicators
    ///
    /// # Errors
    ///
    /// Returns `Err` if indicators don't meet validation rules for this field tag.
    pub fn validate_field(&self, field: &Field) -> Result<()> {
        self.validate_indicators(&field.tag, field.indicator1, field.indicator2)
    }

    /// Validate indicators for a specific tag
    ///
    /// # Errors
    ///
    /// Returns `Err` if indicators don't meet validation rules.
    pub fn validate_indicators(&self, tag: &str, indicator1: char, indicator2: char) -> Result<()> {
        if let Some(rules) = self.rules.get(tag) {
            if !rules.indicator1.is_valid(indicator1) {
                return Err(MarcError::invalid_field_msg(format!(
                    "Invalid indicator1 '{}' for field {}: expected {}",
                    indicator1,
                    tag,
                    rules.indicator1.expected_human()
                )));
            }
            if !rules.indicator2.is_valid(indicator2) {
                return Err(MarcError::invalid_field_msg(format!(
                    "Invalid indicator2 '{}' for field {}: expected {}",
                    indicator2,
                    tag,
                    rules.indicator2.expected_human()
                )));
            }
        }
        // Fields without rules are assumed to accept any indicators

        Ok(())
    }

    /// Build semantic meaning mappings for common field indicators
    #[allow(clippy::too_many_lines)]
    fn build_semantic_rules() -> HashMap<String, (SemanticMap, SemanticMap)> {
        let mut semantics = HashMap::new();

        // 100 - Main entry -- Personal name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Forename".to_string());
        ind1.insert('1', "Surname".to_string());
        ind1.insert('3', "Family name".to_string());
        let ind2 = HashMap::new(); // undefined
        semantics.insert("100".to_string(), (ind1, ind2));

        // 110 - Main entry -- Corporate name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let ind2 = HashMap::new(); // undefined
        semantics.insert("110".to_string(), (ind1, ind2));

        // 111 - Main entry -- Meeting name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let ind2 = HashMap::new(); // undefined
        semantics.insert("111".to_string(), (ind1, ind2));

        // 130 - Main entry -- Uniform title
        // Ind1: 0-9 = nonfiling characters (semantic value is the digit count itself)
        let ind2 = HashMap::new(); // undefined
        semantics.insert("130".to_string(), (HashMap::new(), ind2));

        // 240 - Uniform title
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Not printed or displayed".to_string());
        ind1.insert('1', "Printed or displayed".to_string());
        // Ind2: 0-9 = nonfiling characters
        semantics.insert("240".to_string(), (ind1, HashMap::new()));

        // 245 - Title statement
        let mut ind1 = HashMap::new();
        ind1.insert('0', "No title added entry".to_string());
        ind1.insert('1', "Title added entry".to_string());
        // Ind2: 0-9 = nonfiling characters
        semantics.insert("245".to_string(), (ind1, HashMap::new()));

        // 490 - Series statement
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Not traced".to_string());
        ind1.insert('1', "Traced".to_string());
        let ind2 = HashMap::new(); // undefined
        semantics.insert("490".to_string(), (ind1, ind2));

        // 600 - Subject added entry -- Personal name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Forename".to_string());
        ind1.insert('1', "Surname".to_string());
        ind1.insert('3', "Family name".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('0', "LCSH".to_string());
        ind2.insert(
            '1',
            "LC Children's and Young Adults' Subject Headings".to_string(),
        );
        ind2.insert('2', "MeSH".to_string());
        ind2.insert('3', "NAL".to_string());
        ind2.insert('4', "Source not specified".to_string());
        ind2.insert('5', "Canadian subjects".to_string());
        ind2.insert('6', "RVM (répertoire de vedettes-matière)".to_string());
        ind2.insert('7', "Source in $2".to_string());
        semantics.insert("600".to_string(), (ind1, ind2));

        // 610 - Subject added entry -- Corporate name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('0', "LCSH".to_string());
        ind2.insert(
            '1',
            "LC Children's and Young Adults' Subject Headings".to_string(),
        );
        ind2.insert('2', "MeSH".to_string());
        ind2.insert('3', "NAL".to_string());
        ind2.insert('4', "Source not specified".to_string());
        ind2.insert('5', "Canadian subjects".to_string());
        ind2.insert('6', "RVM".to_string());
        ind2.insert('7', "Source in $2".to_string());
        semantics.insert("610".to_string(), (ind1, ind2));

        // 611 - Subject added entry -- Meeting name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('0', "LCSH".to_string());
        ind2.insert(
            '1',
            "LC Children's and Young Adults' Subject Headings".to_string(),
        );
        ind2.insert('2', "MeSH".to_string());
        ind2.insert('3', "NAL".to_string());
        ind2.insert('4', "Source not specified".to_string());
        ind2.insert('5', "Canadian subjects".to_string());
        ind2.insert('6', "RVM".to_string());
        ind2.insert('7', "Source in $2".to_string());
        semantics.insert("611".to_string(), (ind1, ind2));

        // 650 - Subject added entry -- Topical term
        let mut ind1 = HashMap::new();
        ind1.insert('#', "No information provided".to_string());
        ind1.insert(' ', "No information provided".to_string());
        ind1.insert('0', "No level specified".to_string());
        ind1.insert('1', "Primary".to_string());
        ind1.insert('2', "Secondary".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('0', "LCSH".to_string());
        ind2.insert(
            '1',
            "LC Children's and Young Adults' Subject Headings".to_string(),
        );
        ind2.insert('2', "MeSH".to_string());
        ind2.insert('3', "NAL".to_string());
        ind2.insert('4', "Source not specified".to_string());
        ind2.insert('5', "Canadian subjects".to_string());
        ind2.insert('6', "RVM".to_string());
        ind2.insert('7', "Source in $2".to_string());
        semantics.insert("650".to_string(), (ind1, ind2));

        // 651 - Subject added entry -- Geographic name
        let ind1 = HashMap::new(); // undefined
        let mut ind2 = HashMap::new();
        ind2.insert('0', "LCSH".to_string());
        ind2.insert(
            '1',
            "LC Children's and Young Adults' Subject Headings".to_string(),
        );
        ind2.insert('2', "MeSH".to_string());
        ind2.insert('3', "NAL".to_string());
        ind2.insert('4', "Source not specified".to_string());
        ind2.insert('5', "Canadian subjects".to_string());
        ind2.insert('6', "RVM".to_string());
        ind2.insert('7', "Source in $2".to_string());
        semantics.insert("651".to_string(), (ind1, ind2));

        // 700 - Added entry -- Personal name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Forename".to_string());
        ind1.insert('1', "Surname".to_string());
        ind1.insert('3', "Family name".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('#', "No information provided".to_string());
        ind2.insert(' ', "No information provided".to_string());
        ind2.insert('2', "Analytical entry".to_string());
        semantics.insert("700".to_string(), (ind1, ind2));

        // 710 - Added entry -- Corporate name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('#', "No information provided".to_string());
        ind2.insert(' ', "No information provided".to_string());
        ind2.insert('2', "Analytical entry".to_string());
        semantics.insert("710".to_string(), (ind1, ind2));

        // 711 - Added entry -- Meeting name
        let mut ind1 = HashMap::new();
        ind1.insert('0', "Inverted name".to_string());
        ind1.insert('1', "Jurisdiction".to_string());
        ind1.insert('2', "Name in direct order".to_string());
        let mut ind2 = HashMap::new();
        ind2.insert('#', "No information provided".to_string());
        ind2.insert(' ', "No information provided".to_string());
        ind2.insert('2', "Analytical entry".to_string());
        semantics.insert("711".to_string(), (ind1, ind2));

        // 740 - Added entry -- Uncontrolled related/analytical title
        // Ind1: 0-9 = nonfiling characters
        let mut ind2 = HashMap::new();
        ind2.insert('#', "No information provided".to_string());
        ind2.insert(' ', "No information provided".to_string());
        ind2.insert('2', "Analytical entry".to_string());
        semantics.insert("740".to_string(), (HashMap::new(), ind2));

        semantics
    }

    /// Get the semantic meaning of an indicator value for a field
    ///
    /// Returns the human-readable meaning if available, or `None` if the indicator
    /// is semantic or not defined for this field.
    #[must_use]
    pub fn get_indicator_meaning(
        &self,
        tag: &str,
        indicator_num: u8,
        value: char,
    ) -> Option<String> {
        if indicator_num != 1 && indicator_num != 2 {
            return None;
        }

        self.semantics.get(tag).and_then(|(ind1, ind2)| {
            if indicator_num == 1 {
                ind1.get(&value).cloned()
            } else {
                ind2.get(&value).cloned()
            }
        })
    }

    /// Get all semantic meanings for a field's indicator
    ///
    /// Returns a vector of (value, meaning) pairs for a given field indicator.
    #[must_use]
    pub fn get_indicator_meanings(&self, tag: &str, indicator_num: u8) -> Vec<IndicatorMeaning> {
        if indicator_num != 1 && indicator_num != 2 {
            return Vec::new();
        }

        self.semantics
            .get(tag)
            .and_then(|(ind1, ind2)| {
                let map = if indicator_num == 1 { ind1 } else { ind2 };
                if map.is_empty() {
                    None
                } else {
                    Some(
                        map.iter()
                            .map(|(&value, meaning)| IndicatorMeaning {
                                value,
                                meaning: meaning.clone(),
                            })
                            .collect(),
                    )
                }
            })
            .unwrap_or_default()
    }

    /// Get the validation rules for a tag
    #[must_use]
    pub fn get_rules(&self, tag: &str) -> Option<&IndicatorRules> {
        self.rules.get(tag)
    }
}

impl Default for IndicatorValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_undefined_indicator_validation() {
        let validation = IndicatorValidation::Undefined;
        assert!(validation.is_valid('#'));
        assert!(validation.is_valid(' '));
        assert!(!validation.is_valid('0'));
        assert!(!validation.is_valid('1'));
    }

    #[test]
    fn test_values_indicator_validation() {
        let validation = IndicatorValidation::Values(vec!['0', '1', '3']);
        assert!(validation.is_valid('0'));
        assert!(validation.is_valid('1'));
        assert!(validation.is_valid('3'));
        assert!(!validation.is_valid('2'));
        assert!(!validation.is_valid('#'));
    }

    #[test]
    fn test_digit_range_validation() {
        let validation = IndicatorValidation::DigitRange { min: 0, max: 9 };
        assert!(validation.is_valid('0'));
        assert!(validation.is_valid('5'));
        assert!(validation.is_valid('9'));
        assert!(!validation.is_valid('a'));
        assert!(!validation.is_valid('#'));
    }

    #[test]
    fn test_field_100_validation() {
        let validator = IndicatorValidator::new();
        assert!(validator.validate_indicators("100", '1', '#').is_ok());
        assert!(validator.validate_indicators("100", '0', ' ').is_ok());
        assert!(validator.validate_indicators("100", '3', '#').is_ok());
        assert!(validator.validate_indicators("100", '2', '#').is_err()); // Invalid
        assert!(validator.validate_indicators("100", '1', '0').is_err()); // Ind2 should be undefined
    }

    #[test]
    fn test_field_245_validation() {
        let validator = IndicatorValidator::new();
        assert!(validator.validate_indicators("245", '1', '0').is_ok());
        assert!(validator.validate_indicators("245", '0', '4').is_ok());
        assert!(validator.validate_indicators("245", '1', '9').is_ok());
        assert!(validator.validate_indicators("245", '2', '0').is_err()); // Invalid ind1
        assert!(validator.validate_indicators("245", '1', 'a').is_err()); // Invalid ind2
    }

    #[test]
    fn test_field_650_validation() {
        let validator = IndicatorValidator::new();
        assert!(validator.validate_indicators("650", '#', '0').is_ok());
        assert!(validator.validate_indicators("650", ' ', '7').is_ok());
        assert!(validator.validate_indicators("650", '#', '2').is_ok()); // Valid 0-7 range
        // Ind1: 0=No level specified, 1=Primary, 2=Secondary
        assert!(validator.validate_indicators("650", '0', '0').is_ok());
        assert!(validator.validate_indicators("650", '1', '0').is_ok());
        assert!(validator.validate_indicators("650", '2', '0').is_ok());
        assert!(validator.validate_indicators("650", '3', '0').is_err()); // Invalid ind1
        assert!(validator.validate_indicators("650", '#', '8').is_err()); // Invalid ind2 (out of range)
    }

    #[test]
    fn test_values_blank_accepts_hash_and_space() {
        let validation = values(" 01");
        assert!(validation.is_valid('#'));
        assert!(validation.is_valid(' '));
        assert!(validation.is_valid('0'));
        assert!(validation.is_valid('1'));
        assert!(!validation.is_valid('2'));
    }

    #[test]
    fn test_expected_human_names_blank_once() {
        assert_eq!(values(" 01").expected_human(), "blank, '0', or '1'");
        assert_eq!(values(" 2").expected_human(), "blank or '2'");
        assert_eq!(values("01").expected_human(), "'0' or '1'");
        assert_eq!(values("013").expected_human(), "'0', '1', or '3'");
    }

    #[test]
    fn test_field_700_validation() {
        let validator = IndicatorValidator::new();
        assert!(validator.validate_indicators("700", '1', '#').is_ok());
        assert!(validator.validate_indicators("700", '1', ' ').is_ok());
        assert!(validator.validate_indicators("700", '3', '2').is_ok());
        assert!(validator.validate_indicators("700", '1', '0').is_err()); // Invalid ind2
    }

    #[test]
    fn test_indicator_meaning_100() {
        let validator = IndicatorValidator::new();
        assert_eq!(
            validator.get_indicator_meaning("100", 1, '0'),
            Some("Forename".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("100", 1, '1'),
            Some("Surname".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("100", 1, '3'),
            Some("Family name".to_string())
        );
        assert_eq!(validator.get_indicator_meaning("100", 2, '0'), None); // Ind2 undefined
    }

    #[test]
    fn test_indicator_meaning_245() {
        let validator = IndicatorValidator::new();
        assert_eq!(
            validator.get_indicator_meaning("245", 1, '0'),
            Some("No title added entry".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("245", 1, '1'),
            Some("Title added entry".to_string())
        );
        // Ind2 has numeric meanings for nonfiling chars, not stored individually
        assert_eq!(validator.get_indicator_meaning("245", 2, '0'), None);
    }

    #[test]
    fn test_indicator_meaning_650() {
        let validator = IndicatorValidator::new();
        assert_eq!(
            validator.get_indicator_meaning("650", 2, '0'),
            Some("LCSH".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("650", 2, '2'),
            Some("MeSH".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("650", 2, '7'),
            Some("Source in $2".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("650", 1, '0'),
            Some("No level specified".to_string())
        );
        assert_eq!(
            validator.get_indicator_meaning("650", 1, '1'),
            Some("Primary".to_string())
        );
        assert_eq!(validator.get_indicator_meaning("651", 1, '0'), None); // Ind1 undefined
    }

    #[test]
    fn test_get_indicator_meanings_100() {
        let validator = IndicatorValidator::new();
        let meanings = validator.get_indicator_meanings("100", 1);
        assert!(!meanings.is_empty());
        assert!(
            meanings
                .iter()
                .any(|m| m.value == '0' && m.meaning == "Forename")
        );
        assert!(
            meanings
                .iter()
                .any(|m| m.value == '1' && m.meaning == "Surname")
        );
    }

    #[test]
    fn test_get_indicator_meanings_empty() {
        let validator = IndicatorValidator::new();
        // Ind2 for field 100 is undefined (empty)
        let meanings = validator.get_indicator_meanings("100", 2);
        assert!(meanings.is_empty());
    }

    #[test]
    fn test_get_indicator_meanings_650() {
        let validator = IndicatorValidator::new();
        let meanings = validator.get_indicator_meanings("650", 2);
        assert!(!meanings.is_empty());
        assert_eq!(meanings.len(), 8); // 0-7 thesaurus codes
        assert!(
            meanings
                .iter()
                .any(|m| m.value == '0' && m.meaning == "LCSH")
        );
        assert!(
            meanings
                .iter()
                .any(|m| m.value == '7' && m.meaning == "Source in $2")
        );
    }
}
