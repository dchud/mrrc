//! MODS (Metadata Object Description Schema) conversion for MARC records.
//!
//! This module provides bidirectional conversion between MARC records and MODS XML format,
//! a metadata schema developed by the Library of Congress that is richer than
//! Dublin Core and suitable for detailed bibliographic description.
//!
//! [`record_to_mods_xml`] writes MODS 3.8 following the Library of Congress
//! MARC 21 to MODS 3.8 mapping and its stylesheet
//! `MARC21slim_MODS3-8_XSLT1-0.xsl`: titles, names, type of resource and
//! genre, origin information, language, physical description, abstracts,
//! tables of contents, target audiences, access conditions, notes,
//! subjects, classification, locations, related items, identifiers, and
//! record information, with alternate graphic representations (880) as
//! parallel elements that share an `altRepGroup`. [`mods_xml_to_record`]
//! and [`mods_xml_to_records`] read MODS back into MARC and are the inverse
//! of the writer for every element it writes.
//!
//! # Not mapped
//!
//! The writer does not map 007 (`form` with the `marccategory` and
//! `marcsmd` authorities, `reformattingQuality`, `digitalOrigin`), 033 and
//! 046 dates, 034 and 255 cartographic data, 045 time periods, 340 and 344
//! physical medium and sound characteristics, 656 occupations, 662 and 752
//! hierarchical places, or the media type of an 856 `$q` on reading.
//!
//! # Round trips
//!
//! MARC to MODS and back keeps the fields above, but MODS does not carry
//! everything in a MARC record. A round trip loses field order; most
//! indicators (MODS carries the 245 and 242 nonfiling characters, the
//! 6XX and 655 thesaurus, the family-name first indicator of 100, 600,
//! 700, and 800, the second indicators of 246 (parallel title) and 264,
//! the first indicators of 505, 520, 521, 024, and 028, and second
//! indicator 2 of 856); the subfield boundaries of text that the
//! mapping joins into one element, such as a 300 or a 5XX note; trailing
//! ISBD punctuation and the brackets of a general material designation;
//! which identifier subfields share a field; the subfield code of an
//! invalid ISSN (`$y` and `$z` both become `invalid="yes"`); the 008
//! positions MODS does not carry; and every field the mapping does not
//! cover. A second 1XX comes back as a 7XX; in a record without a 1XX, the
//! first added name whose role is creator comes back as the 1XX; and the
//! 260 fields of a record come back as one 260.
//!
//! # Differences from LC's stylesheet
//!
//! The output differs from the stylesheet's where the stylesheet has a
//! defect or departs from the mapping:
//!
//! - No element is written without content (the stylesheet writes empty
//!   `typeOfResource`, `subTitle`, and `namePart` elements).
//! - The 008 date is written with `encoding="marc"` even when 260 or 264
//!   gives the same date; the mapping writes it always.
//! - 264 with second indicator 4 is a `copyrightDate`; 260 `$g` is a
//!   `dateOther` with `type="manufacture"`; the role of a 260 `$f`
//!   manufacturer is inside its `agent`; 024 `$z` is an identifier with
//!   `invalid="yes"`; 041 `$2` is the `authority` of the language term.
//!   Each follows the mapping or the MODS schema.
//! - 086 gives a `classification` (the stylesheet writes none); a 730
//!   title keeps its last character; a general material designation ends
//!   at its closing bracket; a 1XX or 7XX meeting name takes its role from
//!   `$j`; and the MARC-8 script code `(3` is `Arab`, not `>Arab`.
//! - 110 and 111 main entries are marked `usage="primary"` as 100 is; 600
//!   with first indicator 3 is a family name, as 100 and 700 are; a 100 or
//!   700 with a first indicator other than 0, 1, or 3 is a personal name
//!   (the stylesheet drops it); 024 with first indicator 3 is an `ean`
//!   identifier.
//! - Each 130 or 240 `$s` is in the uniform title once, as the mapping has
//!   it; the stylesheet drops a 240 `$s` that follows `$n` or `$p` and
//!   writes a 130 `$s` twice unless it follows them.
//! - An 041 code in `$b` through `$j` is written even when 008/35-37 gives
//!   the same language; the stylesheet skips it. 041 `$j` is a language
//!   with `objectPart="subtitle or caption"`, as the mapping has it; the
//!   stylesheet skips `$j`.
//! - A 740 with second indicator 2 is a related item only; the stylesheet
//!   also writes it as an alternative title. An 856 with second indicator
//!   2 is a related item only; the stylesheet also writes it as a location
//!   when the record has another 856.
//! - An 880 of a 7XX, 8XX, 490, 510, or 76X-78X field is its own
//!   `relatedItem` with the `altRepGroup` of its linked field; the
//!   stylesheet nests it in the linked field's `relatedItem` and, for
//!   unlinked 880s (`$6` occurrence `00`), puts all of them in one
//!   `relatedItem`, written once for each of them. An unlinked 880 gets
//!   `altRepGroup="00"`.
//! - `nameTitleGroup` pairs the names and titles of regular fields; the
//!   stylesheet numbers 880 fields so that their names and titles do not
//!   pair. The statement-of-responsibility note of a linked 245 carries the
//!   `altRepGroup` of its field.
//! - `recordOrigin` names mrrc.
//!
//! # Examples
//!
//! ```
//! use mrrc::{Record, Field, Leader, mods};
//!
//! let mut record = Record::new(Leader::default());
//! let mut field = Field::new("245", '1', '0');
//! field.add_subfield('a', "Title".to_string());
//! record.add_field(field);
//!
//! let mods_xml = mods::record_to_mods_xml(&record)?;
//! println!("{}", mods_xml);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod read;
mod write;
mod xml;

#[cfg(test)]
mod tests;

pub use read::{mods_xml_to_record, mods_xml_to_records};
pub use write::record_to_mods_xml;

/// Strip trailing ISBD punctuation (`.:,;/` and spaces), as the stylesheet's
/// `chopPunctuation` template.
fn chop(text: &str) -> &str {
    text.trim_end_matches(|c| ".:,;/ ".contains(c))
}

/// Strip leading ISBD punctuation and `[`, as `chopPunctuationFront`.
fn chop_front(text: &str) -> &str {
    text.trim_start_matches(|c| ".:,;/[ ".contains(c))
}

/// MARC-8 script identification codes in `$6` and the MODS `script` value
/// the stylesheet writes for each.
const SCRIPTS: [(&str, &str); 9] = [
    ("(3", "Arab"),
    ("(4", "Arab"),
    ("(B", "Latn"),
    ("!E", "Latn"),
    ("$1", "CJK"),
    ("(N", "Cyrl"),
    ("(Q", "Cyrl"),
    ("(2", "Hebr"),
    ("(S", "Grek"),
];

/// Subject `authority` values by the second indicator of a 6XX field.
const SUBJECT_AUTHORITIES: [(char, &str); 6] = [
    ('0', "lcsh"),
    ('1', "lcshac"),
    ('2', "mesh"),
    ('3', "nal"),
    ('5', "csh"),
    ('6', "rvm"),
];

/// The `authority` of a 655 genre term by its second indicator, when the
/// field has no `$2`.
const GENRE_AUTHORITIES: [(char, &str); 7] = [
    ('0', "Library of Congress Subject Headings"),
    ('1', "LC subject headings for children's literature"),
    ('2', "Medical Subject Headings"),
    ('3', "National Agricultural Library subject authority file"),
    ('4', "Source not specified"),
    ('5', "Canadian Subject Headings"),
    ('6', "Répertoire de vedettes-matière"),
];

/// The 520 abstract `type` by first indicator.
const ABSTRACT_TYPES: [(char, &str); 6] = [
    (' ', "Summary"),
    ('0', "Subject"),
    ('1', "Review"),
    ('2', "Scope and content"),
    ('3', "Abstract"),
    ('4', "Content advice"),
];

/// The 505 table of contents `type` by first indicator.
const TOC_TYPES: [(char, &str); 3] = [
    ('0', "Contents"),
    ('1', "Incomplete contents"),
    ('2', "Partial contents"),
];

/// The 041 subfields other than `$a` and the `objectPart` of each.
const LANGUAGE_PARTS: [(char, &str); 7] = [
    ('b', "summary"),
    ('d', "sung or spoken text"),
    ('e', "libretto"),
    ('f', "table of contents"),
    ('g', "accompanying material"),
    ('h', "translation"),
    ('j', "subtitle or caption"),
];

/// Notes by tag: the note `type` (empty for none) and the subfields left
/// out of the note text.
const NOTE_TYPES: [(&str, &str, &str); 22] = [
    ("362", "date/sequential designation", "68"),
    ("500", "", "68"),
    ("502", "thesis", "68"),
    ("504", "bibliography", "68"),
    ("508", "creation/production credits", "u368"),
    ("511", "performers", "68"),
    ("515", "numbering", "68"),
    ("518", "venue", "368"),
    ("524", "preferred citation", "68"),
    ("530", "additional physical form", "u368"),
    ("533", "reproduction", "68"),
    ("535", "original location", "68"),
    ("536", "funding", "68"),
    ("538", "system details", "68"),
    ("541", "acquisition", "68"),
    ("545", "biographical/historical", "68"),
    ("546", "language", "68"),
    ("561", "ownership", "68"),
    ("562", "version identification", "68"),
    ("581", "publications", "68"),
    ("583", "action", "68"),
    ("585", "exhibitions", "68"),
];
