//! MODS XML → MARC record: the inverse of the writer in [`super::write`].

use std::collections::HashMap;

use crate::error::{MarcError, Result};
use crate::leader::Leader;
use crate::record::{Field, Record};

use super::write::{AUDIENCE_LABELS, IDENTIFIER_024_TYPES, IDENTIFIER_028_TYPES};
use super::xml::{Element, parse_mods_elements};
use super::{
    ABSTRACT_TYPES, GENRE_AUTHORITIES, LANGUAGE_PARTS, NOTE_TYPES, SCRIPTS, SUBJECT_AUTHORITIES,
    TOC_TYPES,
};

/// Parse a single MODS XML document into a MARC [`Record`].
///
/// The XML should contain a `<mods>` element (with or without namespace
/// prefixes); the first one is read. The reader is the inverse of
/// [`record_to_mods_xml`](super::record_to_mods_xml): each MODS element
/// becomes the MARC field the Library of Congress MARC 21 to MODS mapping
/// derives it from, with the indicators MODS carries (title nonfiling
/// characters, name type, subject thesaurus, note and abstract types).
///
/// The main entry (100, 110, or 111) is the first `<name>` with
/// `usage="primary"`, or, when no name has it, the first name whose role is
/// `creator`; every other name becomes an added entry (700, 710, 711).
/// Data fields are returned in tag order.
///
/// # Errors
///
/// Returns an error if the XML is malformed or truncated, nests elements more
/// than 256 deep, or has no `<mods>` element.
pub fn mods_xml_to_record(xml: &str) -> Result<Record> {
    parse_mods_elements(xml)?
        .first()
        .map(read_mods)
        .ok_or_else(|| MarcError::invalid_field_msg("No <mods> element found".to_string()))
}

/// Parse a `<modsCollection>` containing multiple MODS records.
///
/// Each `<mods>` element becomes one record, read as by
/// [`mods_xml_to_record`].
///
/// # Errors
///
/// Returns an error if the XML is malformed or truncated, nests elements more
/// than 256 deep, or has no `<mods>` element.
pub fn mods_xml_to_records(xml: &str) -> Result<Vec<Record>> {
    let elements = parse_mods_elements(xml)?;
    if elements.is_empty() {
        return Err(MarcError::invalid_field_msg(
            "No <mods> element found".to_string(),
        ));
    }
    Ok(elements.iter().map(read_mods).collect())
}

/// A field built from `subfields`, skipping empty values.
fn field(tag: &str, ind1: char, ind2: char, subfields: &[(char, &str)]) -> Field {
    let mut f = Field::new(tag, ind1, ind2);
    for (code, value) in subfields {
        add(&mut f, *code, value);
    }
    f
}

/// Add a subfield unless `value` is empty after trimming.
fn add(field: &mut Field, code: char, value: &str) {
    if !value.trim().is_empty() {
        field.add_subfield(code, value.to_string());
    }
}

fn text<'a>(element: &'a Element, name: &str) -> &'a str {
    element.text_of(name).unwrap_or("")
}

/// The reverse of a `(code, value)` table.
fn code_for<T: Copy>(table: &[(T, &str)], value: &str) -> Option<T> {
    table.iter().find(|(_, v)| *v == value).map(|(c, _)| *c)
}

/// The `altRepGroup` of an 880 with no linked field.
const UNLINKED: &str = "00";

/// The record being built from one `<mods>` element.
struct Builder {
    leader: Leader,
    control: Vec<(&'static str, String)>,
    f008: Option<Vec<char>>,
    fields: Vec<Field>,
    /// The tag of the regular field of each element name and
    /// `altRepGroup`.
    groups: HashMap<(String, String), String>,
    /// The `altRepGroup` of the 245.
    title_group: Option<String>,
    main_entry: MainEntry,
    has_main_entry: bool,
    manuscript: bool,
    /// Statements of responsibility: the `altRepGroup`, whether the note
    /// belongs to the 880 of the group, and the text.
    responsibility: Vec<(Option<String>, bool, String)>,
    gmd: Vec<String>,
    languages: Vec<(char, String, String)>,
    /// The `marcform` form, for 008/23 or 008/29.
    form: Option<String>,
    /// Whether an earlier `originInfo` held `issuance`; the writer repeats
    /// it in every `originInfo`.
    issuance_read: bool,
}

/// Which `<name>` becomes the main entry: the first with `usage="primary"`,
/// or, when none has it, the first whose role is `creator`.
#[derive(Default)]
struct MainEntry {
    any_primary: bool,
    taken: bool,
    group: Option<String>,
}

fn is_creator(name: &Element) -> bool {
    name.all("role")
        .flat_map(|r| r.all("roleTerm"))
        .any(|t| t.text.trim() == "creator" || t.text.trim() == "cre")
}

fn read_mods(mods: &Element) -> Record {
    let any_primary = mods.all("name").any(|n| n.get("usage") == Some("primary"));
    let has_main_entry = any_primary || mods.all("name").any(is_creator);
    let manuscript = mods
        .all("typeOfResource")
        .any(|t| t.get("manuscript") == Some("yes"));
    let mut b = Builder {
        leader: default_leader(),
        control: Vec::new(),
        f008: None,
        fields: Vec::new(),
        groups: HashMap::new(),
        title_group: None,
        main_entry: MainEntry {
            any_primary,
            ..MainEntry::default()
        },
        has_main_entry,
        manuscript,
        responsibility: Vec::new(),
        gmd: Vec::new(),
        languages: Vec::new(),
        issuance_read: false,
        form: None,
    };
    for element in &mods.children {
        let produced = b.element(element);
        b.push_linked(element, produced);
    }
    b.finish()
}

/// The leader of a record read from MODS before `typeOfResource`,
/// `issuance`, and `descriptionStandard` set its positions.
fn default_leader() -> Leader {
    Leader {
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

/// Map a MODS `typeOfResource` string to a MARC leader record type code.
fn resource_type_to_leader_code(s: &str, manuscript: bool) -> char {
    let code = match s.trim() {
        "cartographic" => 'e',
        "notated music" => 'c',
        "sound recording" | "sound recording-nonmusical" => 'i',
        "sound recording-musical" => 'j',
        "still image" => 'k',
        "moving image" => 'g',
        "software, multimedia" | "computer resource" => 'm',
        "three dimensional object" => 'r',
        "mixed material" => 'p',
        // "text" and anything unrecognized are language material
        _ => 'a',
    };
    match (code, manuscript) {
        ('a', true) => 't',
        ('e', true) => 'f',
        ('c', true) => 'd',
        _ => code,
    }
}

impl Builder {
    /// Add the fields made from one top-level element, linking them as an
    /// alternate graphic representation when the element has `altRepGroup`:
    /// the first element of each name and group is the regular field, with
    /// `$6 880-NN`; later ones become 880 fields with `$6` naming the
    /// regular field. Group `00` marks an 880 with no linked field, and a
    /// grouped `physicalDescription` or an element in a non-Latin script
    /// is always an 880.
    fn push_linked(&mut self, element: &Element, mut produced: Vec<Field>) {
        produced.retain(|f| !f.subfields.is_empty());
        let Some(group) = element.get("altRepGroup") else {
            self.fields.extend(produced);
            return;
        };
        let script = element
            .get("script")
            .and_then(|s| SCRIPTS.iter().find(|(_, name)| *name == s))
            .map(|(code, _)| format!("/{code}"))
            .unwrap_or_default();
        let key = (element.name.clone(), group.to_string());
        for mut f in produced {
            // The writer groups only the 880 versions of 300, 256, 337,
            // and 338; their regular fields share one physicalDescription.
            // An element in a non-Latin script is an 880 even when no
            // element for its regular field came first.
            let non_latin = element.get("script").is_some_and(|s| s != "Latn");
            let regular = if group == UNLINKED
                || element.name == "physicalDescription"
                || (non_latin && !self.groups.contains_key(&key))
            {
                Some(f.tag.as_str().to_string())
            } else if let Some(tag) = self.groups.get(&key) {
                Some(tag.clone())
            } else {
                self.groups.insert(key.clone(), f.tag.as_str().to_string());
                None
            };
            let linkage = match regular {
                None => format!("880-{group}"),
                Some(tag) => {
                    f.tag = "880".into();
                    format!("{tag}-{group}{script}")
                },
            };
            f.subfields.insert(
                0,
                crate::record::Subfield {
                    code: '6',
                    value: linkage,
                },
            );
            self.fields.push(f);
        }
    }

    fn f008(&mut self) -> &mut Vec<char> {
        self.f008.get_or_insert_with(|| vec![' '; 40])
    }

    /// Write `value` into the `width` positions of 008 starting at `start`,
    /// padded with blanks or cut to fit, so a long value cannot overwrite
    /// the positions after it.
    fn set_008(&mut self, start: usize, width: usize, value: &str) {
        let f008 = self.f008();
        let mut chars = value.chars();
        for slot in f008.iter_mut().skip(start).take(width) {
            *slot = chars.next().unwrap_or(' ');
        }
    }

    fn element(&mut self, e: &Element) -> Vec<Field> {
        match e.name.as_str() {
            "titleInfo" => self.title_info(e),
            "name" => self.name(e),
            "typeOfResource" => {
                if !e.text.trim().is_empty() {
                    self.leader.record_type =
                        resource_type_to_leader_code(&e.text, self.manuscript);
                }
                if e.get("collection") == Some("yes") {
                    self.leader.bibliographic_level = 'c';
                }
                Vec::new()
            },
            "genre" => genre(e),
            "originInfo" => self.origin_info(e),
            "language" => {
                self.language(e);
                Vec::new()
            },
            "physicalDescription" => self.physical_description(e),
            "abstract" => {
                let ind1 = match e.get("type") {
                    None => '8',
                    Some(kind) => code_for(&ABSTRACT_TYPES, kind).unwrap_or(' '),
                };
                vec![with_href(field("520", ind1, ' ', &[('a', &e.text)]), e)]
            },
            "tableOfContents" => {
                let ind1 = e
                    .get("type")
                    .and_then(|kind| code_for(&TOC_TYPES, kind))
                    .unwrap_or('8');
                vec![with_href(field("505", ind1, ' ', &[('a', &e.text)]), e)]
            },
            "targetAudience" => self.target_audience(e),
            "accessCondition" => vec![access_condition(e)],
            "note" => self.note(e),
            "subject" => subject(e).into_iter().collect(),
            "classification" => classification(e).into_iter().collect(),
            "location" => location(e),
            "relatedItem" => related_item(e).into_iter().collect(),
            "identifier" => self.identifier(e).into_iter().collect(),
            "recordInfo" => self.record_info(e),
            _ => Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // titleInfo
    // -----------------------------------------------------------------------

    fn has_field(&self, tag: &str) -> bool {
        self.fields.iter().any(|f| f.tag.as_str() == tag)
    }

    fn title_info(&mut self, e: &Element) -> Vec<Field> {
        let title = text(e, "title");
        let subtitle = text(e, "subTitle");
        let mut parts: Vec<(char, &str)> = Vec::new();
        for child in &e.children {
            match child.name.as_str() {
                "partNumber" => parts.push(('n', &child.text)),
                "partName" => parts.push(('p', &child.text)),
                _ => {},
            }
        }
        let with_parts = |mut f: Field| {
            for (code, value) in &parts {
                add(&mut f, *code, value);
            }
            f
        };
        let f = match e.get("type") {
            Some("abbreviated") => field("210", '0', ' ', &[('a', title), ('b', subtitle)]),
            Some("translated") if e.get("lang").is_some() => {
                let (a, nonfiling) = join_non_sort(e.text_of("nonSort"), title);
                let mut f = with_parts(field("242", '1', nonfiling, &[('a', &a), ('b', subtitle)]));
                add(&mut f, 'y', e.get("lang").unwrap_or(""));
                f
            },
            Some(kind @ ("translated" | "alternative")) => {
                let ind2 = if kind == "translated" { '1' } else { ' ' };
                let mut f = Field::new("246", '3', ind2);
                if let Some(label) = e.get("displayLabel") {
                    f.indicator1 = '1';
                    add(&mut f, 'i', label);
                }
                add(&mut f, 'a', title);
                add(&mut f, 'b', subtitle);
                with_parts(f)
            },
            Some("uniform") => {
                let tag = if e.get("nameTitleGroup").is_some() {
                    "240"
                } else if !self.has_main_entry && !self.has_field("130") {
                    "130"
                } else {
                    "730"
                };
                let (ind1, ind2) = if tag == "240" { ('1', '0') } else { ('0', ' ') };
                let mut f = with_parts(field(tag, ind1, ind2, &[('a', title)]));
                add(&mut f, '0', e.get("href").unwrap_or(""));
                f
            },
            _ if self.has_field("245")
                && !e
                    .get("altRepGroup")
                    .is_some_and(|g| g == UNLINKED || Some(g) == self.title_group.as_deref()) =>
            {
                let (a, _) = join_non_sort(e.text_of("nonSort"), title);
                with_parts(field("246", '3', ' ', &[('a', &a), ('b', subtitle)]))
            },
            _ => {
                if !self.has_field("245") && e.get("altRepGroup") != Some(UNLINKED) {
                    self.title_group = e.get("altRepGroup").map(String::from);
                }
                let (a, nonfiling) = join_non_sort(e.text_of("nonSort"), title);
                let ind1 = if self.has_main_entry { '1' } else { '0' };
                let mut f = field("245", ind1, nonfiling, &[('a', &a)]);
                add(&mut f, 'b', subtitle);
                with_parts(f)
            },
        };
        if f.subfields.is_empty() {
            Vec::new()
        } else {
            vec![f]
        }
    }

    // -----------------------------------------------------------------------
    // name
    // -----------------------------------------------------------------------

    /// The tag of a name: the main entry (1XX) or an added entry (7XX).
    fn name_tag(&mut self, e: &Element, kind: &str) -> String {
        let main = if self.main_entry.any_primary {
            e.get("usage") == Some("primary")
        } else {
            is_creator(e)
        };
        let group = e.get("altRepGroup").map(String::from);
        let first = if group.as_deref() == Some(UNLINKED) {
            main
        } else if main && !self.main_entry.taken {
            self.main_entry.taken = true;
            self.main_entry.group.clone_from(&group);
            true
        } else {
            main && group.is_some() && group == self.main_entry.group
        };
        format!("{}{kind}", if first { '1' } else { '7' })
    }

    fn name(&mut self, e: &Element) -> Vec<Field> {
        let (kind, ind1) = match e.get("type") {
            Some("personal") => ("00", '1'),
            Some("family") => ("00", '3'),
            Some("corporate") => ("10", '2'),
            Some("conference") => ("11", '2'),
            _ => {
                let mut f = Field::new("720", ' ', ' ');
                add(&mut f, 'a', text(e, "namePart"));
                push_name_roles(&mut f, e, 'e');
                return if f.subfields.is_empty() {
                    Vec::new()
                } else {
                    vec![f]
                };
            },
        };
        let tag = self.name_tag(e, kind);
        let mut f = Field::new(tag.as_str(), ind1, ' ');
        name_subfields(&mut f, e, kind);
        if f.get_subfield('a').is_none() {
            return Vec::new();
        }
        vec![f]
    }

    // -----------------------------------------------------------------------
    // originInfo
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per originInfo child
    fn origin_info(&mut self, e: &Element) -> Vec<Field> {
        if let Some(event) = e.get("eventType") {
            let ind2 = match event {
                "production" => '0',
                "distribution" => '2',
                "manufacture" => '3',
                _ => '1',
            };
            let mut f = Field::new("264", ' ', ind2);
            for child in &e.children {
                match child.name.as_str() {
                    "place" => add(&mut f, 'a', text(child, "placeTerm")),
                    "agent" => add(&mut f, 'b', text(child, "namePart")),
                    "publisher" => add(&mut f, 'b', &child.text),
                    "dateIssued" | "dateOther" | "dateCreated" => add(&mut f, 'c', &child.text),
                    _ => {},
                }
            }
            return if f.subfields.is_empty() {
                Vec::new()
            } else {
                vec![f]
            };
        }

        let mut out = Vec::new();
        let mut f260 = Field::new("260", ' ', ' ');
        let mut f044 = Field::new("044", ' ', ' ');
        let mut marc_dates: Vec<&Element> = Vec::new();
        let mut issuance_seen = false;
        for child in &e.children {
            match child.name.as_str() {
                "place" => {
                    for term in child.all("placeTerm") {
                        match (term.get("type"), term.get("authority")) {
                            (Some("code"), Some("marccountry")) => {
                                if self.f008.as_ref().is_none_or(|f| f[15] == ' ') {
                                    self.set_008(15, 3, term.text.trim());
                                }
                            },
                            (Some("code"), Some("iso3166")) => add(&mut f044, 'c', &term.text),
                            (Some("code"), _) => {},
                            _ => add(&mut f260, 'a', &term.text),
                        }
                    }
                },
                "agent" => {
                    let manufacturer = child
                        .all("role")
                        .flat_map(|r| r.all("roleTerm"))
                        .any(|t| t.text.trim().eq_ignore_ascii_case("manufacturer"));
                    add(
                        &mut f260,
                        if manufacturer { 'f' } else { 'b' },
                        text(child, "namePart"),
                    );
                },
                "publisher" => add(&mut f260, 'b', &child.text),
                "dateIssued" | "dateCreated" | "copyrightDate"
                    if child.get("encoding") == Some("marc") =>
                {
                    marc_dates.push(child);
                },
                "dateIssued" | "dateCreated" => add(&mut f260, 'c', &child.text),
                "dateOther" if child.get("type") == Some("manufacture") => {
                    add(&mut f260, 'g', &child.text);
                },
                "copyrightDate" => out.push(field("264", ' ', '4', &[('c', &child.text)])),
                "edition" => out.push(field("250", ' ', ' ', &[('a', &child.text)])),
                "issuance" if self.issuance_read => {},
                "issuance" if issuance_seen => {
                    out.push(field("334", ' ', ' ', &[('a', &child.text)]));
                },
                "issuance" => {
                    issuance_seen = true;
                    let level = match child.text.trim() {
                        "serial" | "continuing" => 's',
                        "integrating resource" => 'i',
                        _ => 'm',
                    };
                    if self.leader.bibliographic_level != 'c' || level != 'm' {
                        self.leader.bibliographic_level = level;
                    }
                },
                "frequency" if child.get("authority") == Some("marcfrequency") => {
                    if let Some(code) = FREQUENCY_CODES
                        .iter()
                        .find(|(_, t)| *t == child.text.trim())
                    {
                        self.set_008(18, 1, &code.0.to_string());
                    }
                },
                "frequency" => out.push(field("310", ' ', ' ', &[('a', &child.text)])),
                _ => {},
            }
        }
        if !marc_dates.is_empty() {
            self.dates_008(&marc_dates);
        }
        self.issuance_read |= issuance_seen;
        let mut fields = Vec::new();
        if !f044.subfields.is_empty() {
            fields.push(f044);
        }
        if !f260.subfields.is_empty() {
            fields.push(f260);
        }
        fields.extend(out);
        fields
    }

    /// Set 008/06–14 from the `encoding="marc"` dates, unless an earlier
    /// originInfo set them.
    fn dates_008(&mut self, dates: &[&Element]) {
        if self.f008.as_ref().is_some_and(|f| f[6] != ' ') {
            return;
        }
        let mut kind = 's';
        let mut date1 = "";
        let mut date2 = "";
        for d in dates {
            let value = d.text.trim();
            match (d.name.as_str(), d.get("point")) {
                ("copyrightDate", _) => {
                    kind = 't';
                    date2 = value;
                },
                (_, Some("end")) => {
                    date2 = value;
                    if kind != 'q' {
                        kind = 'm';
                    }
                },
                (_, Some("start")) => {
                    date1 = value;
                    if kind != 'q' {
                        kind = 'm';
                    }
                },
                _ => date1 = value,
            }
            if d.get("qualifier") == Some("questionable") {
                kind = 'q';
            }
        }
        self.set_008(6, 1, &kind.to_string());
        self.set_008(7, 4, date1);
        self.set_008(11, 4, date2);
    }

    // -----------------------------------------------------------------------
    // language, physicalDescription, targetAudience, note
    // -----------------------------------------------------------------------

    fn language(&mut self, e: &Element) {
        let code = e
            .get("objectPart")
            .and_then(|part| code_for(&LANGUAGE_PARTS, part))
            .unwrap_or('a');
        for term in e.all("languageTerm") {
            if term.get("type") == Some("text") || term.text.trim().is_empty() {
                continue;
            }
            let authority = term.get("authority").unwrap_or("iso639-2b").to_string();
            self.languages
                .push((code, term.text.trim().to_string(), authority));
        }
    }

    fn physical_description(&mut self, e: &Element) -> Vec<Field> {
        let mut out = Vec::new();
        for child in &e.children {
            match child.name.as_str() {
                "form" => match (child.get("authority"), child.get("type")) {
                    (Some("gmd"), _) => self.gmd.push(child.text.clone()),
                    (Some("marcform"), _) => self.form = Some(child.text.trim().to_string()),
                    (_, Some(kind @ ("media" | "carrier"))) => {
                        let tag = if kind == "media" { "337" } else { "338" };
                        out.push(field(
                            tag,
                            ' ',
                            ' ',
                            &[
                                ('a', &child.text),
                                ('0', child.get("valueURI").unwrap_or("")),
                                ('2', child.get("authority").unwrap_or("")),
                            ],
                        ));
                    },
                    (None, None) => out.push(field("256", ' ', ' ', &[('a', &child.text)])),
                    _ => {},
                },
                "note" if child.get("type") == Some("arrangement") => {
                    out.push(field("351", ' ', ' ', &[('a', &child.text)]));
                },
                "extent" => out.push(field(
                    "300",
                    ' ',
                    ' ',
                    &[('a', &child.text), ('f', child.get("unit").unwrap_or(""))],
                )),
                _ => {},
            }
        }
        out
    }

    fn target_audience(&mut self, e: &Element) -> Vec<Field> {
        if e.get("authority") == Some("marctarget") {
            let code = match e.text.trim() {
                "adolescent" => 'd',
                "adult" => 'e',
                "general" => 'g',
                "juvenile" => 'j',
                "preschool" => 'a',
                "specialized" => 'f',
                _ => return Vec::new(),
            };
            self.set_008(22, 1, &code.to_string());
            return Vec::new();
        }
        let ind1 = e
            .get("displayLabel")
            .and_then(|label| code_for(&AUDIENCE_LABELS, label))
            .unwrap_or('8');
        vec![field("521", ind1, ' ', &[('a', &e.text)])]
    }

    fn note(&mut self, e: &Element) -> Vec<Field> {
        let kind = e.get("type").unwrap_or("");
        if kind == "statement of responsibility" {
            let group = e.get("altRepGroup").map(String::from);
            let linked = group.as_ref().is_some_and(|g| {
                let key = ("note".to_string(), g.clone());
                g == UNLINKED || self.groups.insert(key, "245".to_string()).is_some()
            });
            self.responsibility.push((group, linked, e.text.clone()));
            return Vec::new();
        }
        let tag = NOTE_TYPES
            .iter()
            .find(|(_, k, _)| !kind.is_empty() && *k == kind)
            .map_or("500", |(tag, _, _)| tag);
        // The note text ends with the URI of a `$u` that `xlink:href` repeats.
        let href = e.get("href").unwrap_or("");
        let text = e.text.trim_end();
        let text = match text.strip_suffix(href) {
            Some(rest) if !href.is_empty() && rest.ends_with(' ') => rest.trim_end(),
            _ => text,
        };
        vec![field(tag, ' ', ' ', &[('a', text), ('u', href)])]
    }

    // -----------------------------------------------------------------------
    // identifier and recordInfo
    // -----------------------------------------------------------------------

    fn identifier(&mut self, e: &Element) -> Option<Field> {
        let value = e.text.trim();
        if value.is_empty() {
            return None;
        }
        let invalid = e.get("invalid") == Some("yes");
        let kind = e.get("type").unwrap_or("");
        let simple = |tag: &str, ind1: char, code: char| field(tag, ind1, ' ', &[(code, value)]);
        let mut f = match kind {
            "isbn" => simple("020", ' ', if invalid { 'z' } else { 'a' }),
            "issn" => simple("022", ' ', if invalid { 'z' } else { 'a' }),
            "issn-l" => simple("022", ' ', if invalid { 'm' } else { 'l' }),
            "lccn" => simple("010", ' ', if invalid { 'z' } else { 'a' }),
            "oclc" => field("035", ' ', ' ', &[('a', &format!("(OCoLC){value}"))]),
            // Derived from an 856 URL, which carries it.
            "hdl" => return None,
            "stock number" => simple("037", ' ', 'a'),
            "local" if !self.control.iter().any(|(t, _)| *t == "001") => {
                self.control.push(("001", value.to_string()));
                return None;
            },
            _ => {
                let code = if invalid { 'z' } else { 'a' };
                if let Some(ind1) = code_for(&IDENTIFIER_028_TYPES, kind) {
                    simple("028", ind1, 'a')
                } else if let Some(ind1) = code_for(&IDENTIFIER_024_TYPES, kind) {
                    simple("024", ind1, code)
                } else if kind.is_empty() {
                    simple("024", '8', code)
                } else {
                    field("024", '7', ' ', &[(code, value), ('2', kind)])
                }
            },
        };
        // 010 does not repeat: its canceled numbers join the field.
        if f.tag.as_str() == "010"
            && let Some(last) = self.fields.iter_mut().find(|l| l.tag.as_str() == "010")
        {
            last.subfields.append(&mut f.subfields);
            return None;
        }
        Some(f)
    }

    fn record_info(&mut self, e: &Element) -> Vec<Field> {
        let mut f040 = Field::new("040", ' ', ' ');
        let mut standards = Vec::new();
        for child in &e.children {
            let value = child.text.trim();
            match child.name.as_str() {
                // A control number keeps its spaces (LC's are padded).
                "recordIdentifier" if !value.is_empty() => {
                    self.control.push(("001", child.text.clone()));
                    if let Some(source) = child.get("source").filter(|s| !s.is_empty()) {
                        self.control.push(("003", source.to_string()));
                    }
                },
                "recordChangeDate" if !value.is_empty() => {
                    self.control.push(("005", value.replacen('T', "", 1)));
                },
                "recordCreationDate" if child.get("encoding") == Some("marc") => {
                    self.set_008(0, 6, value);
                },
                "recordContentSource" => add(&mut f040, 'a', value),
                "languageOfCataloging" => add(&mut f040, 'b', text(child, "languageTerm")),
                "descriptionStandard" if value == "aacr" => self.leader.cataloging_form = 'a',
                "descriptionStandard" => standards.push(value.to_string()),
                _ => {},
            }
        }
        for standard in standards {
            add(&mut f040, 'e', &standard);
        }
        if f040.subfields.is_empty() {
            Vec::new()
        } else {
            vec![f040]
        }
    }

    /// Set the form of item (008/23, or 008/29 for maps and visual
    /// materials) from a `marcform` term.
    fn form_008(&mut self, form: &str) {
        let position = match (self.leader.record_type, self.leader.bibliographic_level) {
            ('a' | 't' | 'c' | 'd' | 'i' | 'j' | 'p', _) => 23,
            ('e' | 'f' | 'g' | 'k' | 'o' | 'r', _) => 29,
            _ => return,
        };
        let code = match form {
            "braille" => 'f',
            "electronic" => 's',
            "microfiche" => 'b',
            "microfilm" => 'a',
            _ => return,
        };
        self.set_008(position, 1, &code.to_string());
    }

    // -----------------------------------------------------------------------
    // Assembly
    // -----------------------------------------------------------------------

    fn finish(mut self) -> Record {
        // 245 $c from the statement of responsibility and $h from the
        // general material designation.
        if !self.responsibility.is_empty() || !self.gmd.is_empty() {
            let ind1 = if self.has_main_entry { '1' } else { '0' };
            if !self.has_field("245") {
                self.fields.push(Field::new("245", ind1, '0'));
            }
            if let Some(f245) = self.fields.iter_mut().find(|f| f.tag.as_str() == "245") {
                let after_a = f245.subfields.iter().position(|s| s.code == 'a');
                for (i, gmd) in self.gmd.iter().enumerate() {
                    let at = after_a.map_or(f245.subfields.len(), |p| p + 1 + i);
                    f245.subfields.insert(
                        at,
                        crate::record::Subfield {
                            code: 'h',
                            value: format!("[{gmd}]"),
                        },
                    );
                }
            }
        }
        for (group, linked, c) in &self.responsibility {
            let linkage = match (group, linked) {
                (Some(g), false) => Some(format!("880-{g}")),
                (Some(g), true) => Some(format!("245-{g}")),
                (None, _) => None,
            };
            let target = linkage
                .and_then(|linkage| {
                    self.fields.iter().position(|f| {
                        matches!(f.tag.as_str(), "245" | "880")
                            && f.get_subfield('6').is_some_and(|l| l.starts_with(&linkage))
                    })
                })
                .or_else(|| self.fields.iter().position(|f| f.tag.as_str() == "245"));
            if let Some(i) = target {
                add(&mut self.fields[i], 'c', c);
            }
        }

        // Language: 008/35-37 from the first language, and an 041 with
        // every language unless the 008 holds the only one.
        if !self.languages.is_empty() {
            let has_008 = self.f008.is_some();
            let iso = |(_, _, a): &&(char, String, String)| a == "iso639-2b";
            if has_008
                && let Some((_, code, _)) = self.languages.iter().filter(iso).find(|l| l.0 == 'a')
            {
                let code = code.clone();
                self.set_008(35, 3, &code);
            }
            let only_008 = has_008
                && self.languages.len() == 1
                && self.languages[0].0 == 'a'
                && self.languages[0].2 == "iso639-2b";
            if !only_008 {
                let mut f041 = Field::new("041", ' ', ' ');
                let mut source = None;
                for (code, value, authority) in &self.languages {
                    add(&mut f041, *code, value);
                    if authority != "iso639-2b" {
                        source = Some(authority.clone());
                    }
                }
                if let Some(source) = source {
                    f041.indicator2 = '7';
                    add(&mut f041, '2', &source);
                }
                self.fields.push(f041);
            }
        }

        if let Some(form) = self.form.take()
            && self.f008.is_some()
        {
            self.form_008(&form);
        }

        let mut record = Record::new(self.leader);
        for tag in ["001", "003", "005"] {
            if let Some((_, value)) = self.control.iter().find(|(t, _)| *t == tag) {
                record.add_control_field(tag, value.clone());
            }
        }
        if let Some(f008) = self.f008 {
            record.add_control_field("008", f008.into_iter().collect::<String>());
        }
        self.fields
            .sort_by(|a, b| a.tag.as_str().cmp(b.tag.as_str()));
        for f in self.fields {
            record.add_field(f);
        }
        record
    }
}

/// The 008/18 frequency codes by term.
const FREQUENCY_CODES: [(char, &str); 18] = [
    ('a', "Annual"),
    ('b', "Bimonthly"),
    ('c', "Semiweekly"),
    ('d', "Daily"),
    ('e', "Biweekly"),
    ('f', "Semiannual"),
    ('g', "Biennial"),
    ('h', "Triennial"),
    ('i', "Three times a week"),
    ('j', "Three times a month"),
    ('k', "Continuously updated"),
    ('m', "Monthly"),
    ('q', "Quarterly"),
    ('s', "Semimonthly"),
    ('t', "Three times a year"),
    ('u', "Unknown"),
    ('w', "Weekly"),
    (' ', "Completely irregular"),
];

/// `$u` from the element's `xlink:href`.
fn with_href(mut f: Field, e: &Element) -> Field {
    add(&mut f, 'u', e.get("href").unwrap_or(""));
    f
}

/// Join `nonSort` and `title` into a title with its nonfiling-characters
/// count. The writer ends `nonSort` with one added space; other MODS
/// writers often leave the space between the article and the title out.
fn join_non_sort(non_sort: Option<&str>, title: &str) -> (String, char) {
    let Some(non_sort) = non_sort.filter(|n| !n.is_empty()) else {
        return (title.to_string(), '0');
    };
    let prefix = match non_sort.strip_suffix(' ') {
        Some(prefix) => prefix.to_string(),
        None if non_sort.ends_with(['\'', '-', '’']) => non_sort.to_string(),
        None => format!("{non_sort} "),
    };
    let count = prefix.chars().count();
    let nonfiling = char::from_digit(u32::try_from(count).unwrap_or(0), 10).unwrap_or('0');
    (format!("{prefix}{title}"), nonfiling)
}

/// Add `$e` (or `$j`) for each role term and `$4` for each role code.
fn push_name_roles(f: &mut Field, e: &Element, term_code: char) {
    for term in e.all("role").flat_map(|r| r.all("roleTerm")) {
        let code = if term.get("type") == Some("code") {
            '4'
        } else {
            term_code
        };
        add(f, code, &term.text);
    }
}

/// Split `$q` (a fuller form of name in parentheses) from the end of a
/// personal name part.
fn split_fuller_form(name: &str) -> (&str, Option<&str>) {
    if name.ends_with(')')
        && let Some(open) = name.rfind(" (")
    {
        return (&name[..open], Some(&name[open + 1..]));
    }
    (name, None)
}

/// The subfields of a name: name parts, dates, roles, affiliation, and
/// identifiers. `kind` is the last two digits of the tag.
fn name_subfields(f: &mut Field, e: &Element, kind: &str) {
    let parts: Vec<&Element> = e.all("namePart").collect();
    let untyped: Vec<&str> = parts
        .iter()
        .filter(|p| p.get("type").is_none())
        .map(|p| p.text.as_str())
        .collect();
    let typed = |kind: &str| {
        parts
            .iter()
            .filter(|p| p.get("type") == Some(kind))
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
    };
    match kind {
        "00" => {
            let family = typed("family");
            let given = typed("given");
            let name = if untyped.is_empty() && !family.is_empty() {
                let mut name = family.join(" ");
                if !given.is_empty() {
                    name = format!("{name}, {}", given.join(" "));
                }
                name
            } else {
                untyped.join(" ")
            };
            let (a, q) = split_fuller_form(&name);
            add(f, 'a', a);
            add(f, 'q', q.unwrap_or(""));
            for terms in typed("termsOfAddress") {
                add(f, 'c', terms);
            }
        },
        "10" => {
            for (i, part) in untyped.iter().enumerate() {
                add(f, if i == 0 { 'a' } else { 'b' }, part);
            }
        },
        _ => add(f, 'a', &untyped.join(" ")),
    }
    for date in typed("date") {
        add(f, 'd', date);
    }
    push_name_roles(f, e, if kind == "11" { 'j' } else { 'e' });
    for affiliation in e.all("affiliation") {
        add(f, 'u', &affiliation.text);
    }
    add(f, '0', e.get("valueURI").unwrap_or(""));
    for id in e.all("nameIdentifier") {
        add(f, '1', &id.text);
    }
}

fn genre(e: &Element) -> Vec<Field> {
    let authority = e.get("authority").unwrap_or("");
    if e.get("type") == Some("musical composition") {
        // 047: one code per subfield, joined with hyphens.
        let (ind2, source) = match authority {
            "marcmuscomp" | "marcgt" => (' ', ""),
            _ => ('7', authority),
        };
        let mut f = Field::new("047", ' ', ind2);
        for code in e.text.split('-').filter(|c| !c.trim().is_empty()) {
            add(&mut f, 'a', code.trim());
        }
        add(&mut f, '2', source);
        return if f.subfields.is_empty() {
            Vec::new()
        } else {
            vec![f]
        };
    }
    if authority == "marcgt" || e.text.trim().is_empty() {
        return Vec::new();
    }
    let uri = e.get("valueURI").unwrap_or("");
    if authority.starts_with("rda") {
        return vec![field(
            "336",
            ' ',
            ' ',
            &[('a', &e.text), ('0', uri), ('2', authority)],
        )];
    }
    let (ind2, source) = match code_for(&GENRE_AUTHORITIES, authority) {
        Some(ind2) => (ind2, ""),
        None if authority.is_empty() => (' ', ""),
        None => ('7', authority),
    };
    vec![field(
        "655",
        ' ',
        ind2,
        &[('a', &e.text), ('0', uri), ('2', source)],
    )]
}

fn access_condition(e: &Element) -> Field {
    let tag = match e.get("type") {
        Some("restriction on access" | "restrictionOnAccess") => "506",
        _ => "540",
    };
    field(
        tag,
        ' ',
        ' ',
        &[
            ('a', &e.text),
            ('u', e.get("valueURI").unwrap_or("")),
            ('2', e.get("authority").unwrap_or("")),
        ],
    )
}

// ---------------------------------------------------------------------------
// subject
// ---------------------------------------------------------------------------

fn subject(e: &Element) -> Option<Field> {
    let first = e.children.first()?;
    if first.name == "geographicCode" {
        let mut f = Field::new("043", ' ', ' ');
        for code in e.all("geographicCode") {
            match code.get("authority") {
                Some("marcgac") => add(&mut f, 'a', &code.text),
                Some("iso3166") => add(&mut f, 'c', &code.text),
                Some(source) => {
                    add(&mut f, 'b', &code.text);
                    add(&mut f, '2', source);
                },
                None => add(&mut f, 'b', &code.text),
            }
        }
        return Some(f);
    }
    let (tag, ind1) = match first.name.as_str() {
        "name" => match first.get("type") {
            Some("family") => ("600", '3'),
            Some("corporate") => ("610", '2'),
            Some("conference") => ("611", '2'),
            _ => ("600", '1'),
        },
        "titleInfo" => ("630", '0'),
        "topic" => ("650", ' '),
        "geographic" => ("651", ' '),
        "temporal" => ("648", ' '),
        "genre" => ("653", ' '),
        _ => return None,
    };
    let authority = e.get("authority");
    let ind2 = match authority {
        None => '4',
        Some(a) => code_for(&SUBJECT_AUTHORITIES, a).unwrap_or('7'),
    };
    if tag == "653" {
        let mut f = Field::new("653", ' ', '6');
        for genre in e.all("genre") {
            add(&mut f, 'a', &genre.text);
        }
        return Some(f);
    }
    let mut f = Field::new(tag, ind1, ind2);
    match first.name.as_str() {
        "name" => {
            name_subfields(&mut f, first, &tag[1..]);
            if let Some(ti) = e.first("titleInfo") {
                add(&mut f, 't', text(ti, "title"));
                title_parts(&mut f, ti);
            }
        },
        "titleInfo" => {
            add(&mut f, 'a', text(first, "title"));
            title_parts(&mut f, first);
        },
        _ => add(&mut f, 'a', &first.text),
    }
    for child in &e.children[1..] {
        let code = match child.name.as_str() {
            "genre" => 'v',
            "topic" => 'x',
            "temporal" => 'y',
            "geographic" => 'z',
            _ => continue,
        };
        add(&mut f, code, &child.text);
    }
    add(&mut f, '0', e.get("href").unwrap_or(""));
    if ind2 == '7' {
        add(&mut f, '2', authority.unwrap_or(""));
    }
    f.get_subfield('a')?;
    Some(f)
}

fn title_parts(f: &mut Field, title_info: &Element) {
    for child in &title_info.children {
        match child.name.as_str() {
            "partNumber" => add(f, 'n', &child.text),
            "partName" => add(f, 'p', &child.text),
            _ => {},
        }
    }
}

// ---------------------------------------------------------------------------
// classification and location
// ---------------------------------------------------------------------------

fn classification(e: &Element) -> Option<Field> {
    let value = e.text.trim();
    if value.is_empty() {
        return None;
    }
    let f = match e.get("authority") {
        Some("lcc") => {
            let mut f = Field::new("050", ' ', '4');
            match value.split_once(' ') {
                Some((a, b)) => {
                    add(&mut f, 'a', a);
                    add(&mut f, 'b', b);
                },
                None => add(&mut f, 'a', value),
            }
            add(&mut f, '3', e.get("displayLabel").unwrap_or(""));
            f
        },
        Some("ddc") => field(
            "082",
            '0',
            '4',
            &[('a', value), ('2', e.get("edition").unwrap_or(""))],
        ),
        Some("nlm") => field("060", ' ', '4', &[('a', value)]),
        Some("udc") => field("080", ' ', ' ', &[('a', value)]),
        Some("sudocs") => field("086", '0', ' ', &[('a', value)]),
        Some("candoc" | "candocs") => field("086", '1', ' ', &[('a', value)]),
        authority => field(
            "084",
            ' ',
            ' ',
            &[('a', value), ('2', authority.unwrap_or(""))],
        ),
    };
    Some(f)
}

fn location(e: &Element) -> Vec<Field> {
    let mut out = Vec::new();
    let mut f852 = Field::new("852", ' ', ' ');
    for child in &e.children {
        match child.name.as_str() {
            "url" => {
                let label = child
                    .get("displayLabel")
                    .filter(|l| *l != "electronic resource")
                    .unwrap_or("");
                out.push(field(
                    "856",
                    '4',
                    ' ',
                    &[
                        ('u', &child.text),
                        ('y', label),
                        ('z', child.get("note").unwrap_or("")),
                    ],
                ));
            },
            "physicalLocation" => match child.get("href") {
                Some(href) => add(&mut f852, 'u', href),
                None => add(&mut f852, 'a', &child.text),
            },
            "shelfLocator" => add(&mut f852, 'h', &child.text),
            "holdingSimple" => {
                for id in child
                    .all("copyInformation")
                    .flat_map(|c| c.all("itemIdentifier"))
                {
                    let code = if id.get("type") == Some("copy number") {
                        't'
                    } else {
                        'p'
                    };
                    add(&mut f852, code, &id.text);
                }
            },
            _ => {},
        }
    }
    if !f852.subfields.is_empty() {
        out.insert(0, f852);
    }
    out
}

// ---------------------------------------------------------------------------
// relatedItem
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per related item type
fn related_item(e: &Element) -> Option<Field> {
    let kind = e.get("type");
    let name = e.first("name").filter(|n| n.get("type").is_some());
    let has_title = e.first("titleInfo").is_some();
    let f = match kind {
        Some("isReferencedBy") => {
            let mut f = Field::new("510", ' ', ' ');
            for ti in e.all("titleInfo") {
                add(&mut f, 'a', text(ti, "title"));
            }
            for origin in e.all("originInfo") {
                add(&mut f, 'b', text(origin, "dateOther"));
            }
            for part in e.all("part") {
                for detail in part.all("detail") {
                    add(&mut f, 'c', text(detail, "number"));
                }
            }
            for id in e.all("identifier") {
                add(&mut f, 'x', &id.text);
            }
            f
        },
        Some("series") if name.is_some() => name_title_entry(e, name?, "8", ' '),
        Some("series") if is_title_only(e) => {
            let mut f = Field::new("830", ' ', '0');
            if let Some(ti) = e.first("titleInfo") {
                add(&mut f, 'a', text(ti, "title"));
                for child in &ti.children {
                    match child.name.as_str() {
                        "partNumber" => add(&mut f, 'v', &child.text),
                        "partName" => add(&mut f, 'p', &child.text),
                        _ => {},
                    }
                }
            }
            related_forms(&mut f, e);
            add(&mut f, '0', e.get("href").unwrap_or(""));
            f
        },
        Some("original")
            if e.all("note")
                .any(|n| n.get("type") == Some("publication information")) =>
        {
            let mut f = Field::new("534", ' ', ' ');
            for name in e.all("name") {
                add(&mut f, 'a', text(name, "namePart"));
            }
            for ti in e.all("titleInfo") {
                add(&mut f, 't', text(ti, "title"));
            }
            for origin in e.all("originInfo") {
                for edition in origin.all("edition") {
                    add(&mut f, 'b', &edition.text);
                }
                for publisher in origin.all("publisher") {
                    add(&mut f, 'c', &publisher.text);
                }
            }
            for id in e.all("identifier") {
                match id.get("type") {
                    Some("issn") => add(&mut f, 'x', &id.text),
                    Some("isbn") => add(&mut f, 'z', &id.text),
                    _ => {},
                }
            }
            for note in e.all("note").filter(|n| n.get("type").is_none()) {
                add(&mut f, 'n', &note.text);
            }
            f
        },
        Some("constituent") if name.is_none() && is_added_title(e) => {
            let ti = e.first("titleInfo")?;
            let mut f = Field::new("730", '0', '2');
            if let Some(other) = e.get("otherType") {
                add(&mut f, 'i', other);
            }
            add(&mut f, 'a', text(ti, "title"));
            title_parts(&mut f, ti);
            related_forms(&mut f, e);
            for id in e.all("identifier") {
                add(&mut f, 'x', &id.text);
            }
            f
        },
        Some("constituent") | None if name.is_some() && has_title => {
            let ind2 = if kind.is_some() { '2' } else { ' ' };
            let mut f = name_title_entry(e, name?, "7", ind2);
            if let Some(other) = e.get("otherType") {
                f.subfields.insert(
                    0,
                    crate::record::Subfield {
                        code: 'i',
                        value: other.to_string(),
                    },
                );
            }
            f
        },
        None if e.first("location").is_some() && !has_title => {
            let url = e.first("location").and_then(|l| l.first("url"))?;
            field(
                "856",
                '4',
                '2',
                &[
                    ('u', &url.text),
                    ('y', url.get("displayLabel").unwrap_or("")),
                    ('z', url.get("note").unwrap_or("")),
                ],
            )
        },
        _ => {
            let tag = match kind {
                Some("series") => "760",
                Some("constituent") => "774",
                Some("otherVersion") => "775",
                Some("host") => "773",
                Some("otherFormat") => "776",
                Some("preceding") => "780",
                Some("succeeding") => "785",
                Some("original") => "786",
                _ => "787",
            };
            linking_entry(e, tag)
        },
    };
    if f.subfields.is_empty() {
        None
    } else {
        Some(f)
    }
}

/// Whether a related item holds only a title and physical form, as the
/// writer makes for series statements (440, 490, 830).
fn is_title_only(e: &Element) -> bool {
    e.children
        .iter()
        .all(|c| matches!(c.name.as_str(), "titleInfo" | "physicalDescription"))
        && e.all("titleInfo").count() == 1
}

/// Whether a constituent related item is an added title (730 or 740 with
/// second indicator 2): one untyped title, with physical forms and ISSNs
/// at most.
fn is_added_title(e: &Element) -> bool {
    e.all("titleInfo").count() == 1
        && e.all("titleInfo").all(|t| t.get("type").is_none())
        && e.children.iter().all(|c| match c.name.as_str() {
            "titleInfo" | "physicalDescription" => true,
            "identifier" => c.get("type") == Some("issn"),
            _ => false,
        })
}

fn related_forms(f: &mut Field, e: &Element) {
    for pd in e.all("physicalDescription") {
        for form in pd.all("form") {
            add(f, 'h', &form.text);
        }
    }
}

/// An X00, X10, or X11 name/title entry (`prefix` is `7` or `8`).
fn name_title_entry(e: &Element, name: &Element, prefix: &str, ind2: char) -> Field {
    let (kind, ind1) = match name.get("type") {
        Some("corporate") => ("10", '2'),
        Some("conference") => ("11", '2'),
        Some("family") => ("00", '3'),
        _ => ("00", '1'),
    };
    let mut f = Field::new(format!("{prefix}{kind}").as_str(), ind1, ind2);
    name_subfields(&mut f, name, kind);
    if let Some(ti) = e.first("titleInfo") {
        add(&mut f, 't', text(ti, "title"));
        for child in &ti.children {
            match child.name.as_str() {
                "partNumber" if prefix == "8" => add(&mut f, 'v', &child.text),
                "partNumber" => add(&mut f, 'n', &child.text),
                "partName" => add(&mut f, 'p', &child.text),
                _ => {},
            }
        }
    }
    related_forms(&mut f, e);
    for id in e.all("identifier") {
        if id.get("type") == Some("issn") {
            add(&mut f, 'x', &id.text);
        }
    }
    add(&mut f, '0', e.get("href").unwrap_or(""));
    f
}

/// A 76X–78X linking entry.
fn linking_entry(e: &Element, tag: &str) -> Field {
    let mut f = Field::new(tag, '0', ' ');
    if let Some(other) = e.get("otherType") {
        add(&mut f, 'i', other);
    } else if let Some(label) = e.get("displayLabel") {
        add(&mut f, '3', label);
    }
    for name in e.all("name") {
        add(&mut f, 'a', text(name, "namePart"));
    }
    let mut part_number_done = false;
    for ti in e.all("titleInfo") {
        let code = match ti.get("type") {
            Some("abbreviated") => 'p',
            Some("uniform") => 's',
            _ => 't',
        };
        add(&mut f, code, text(ti, "title"));
        if !part_number_done {
            for number in ti.all("partNumber") {
                add(&mut f, 'g', &number.text);
                part_number_done = true;
            }
        }
    }
    for origin in e.all("originInfo") {
        for child in &origin.children {
            match child.name.as_str() {
                "edition" => add(&mut f, 'b', &child.text),
                "publisher" => add(&mut f, 'd', &child.text),
                "place" => add(&mut f, 'f', text(child, "placeTerm")),
                _ => {},
            }
        }
    }
    for language in e.all("language") {
        add(&mut f, 'e', text(language, "languageTerm"));
    }
    related_forms(&mut f, e);
    for note in e.all("note") {
        add(&mut f, 'n', &note.text);
    }
    for subject in e.all("subject") {
        add(&mut f, 'j', text(subject, "temporal"));
    }
    for id in e.all("identifier") {
        let code = match id.get("type") {
            Some("issn") => 'x',
            Some("isbn") => 'z',
            Some("local") => 'w',
            _ => 'o',
        };
        add(&mut f, code, &id.text);
    }
    for part in e.all("part") {
        add(&mut f, 'g', text(part, "text"));
        add(&mut f, 'q', &enumeration(part));
    }
    f
}

/// A 773 `$q` (`level1:level2:level3<page`) from a `part` with numbered
/// `detail` levels and a starting page.
fn enumeration(part: &Element) -> String {
    let levels: Vec<&str> = part
        .all("detail")
        .filter(|d| d.get("level").is_some())
        .map(|d| text(d, "number"))
        .collect();
    let mut q = levels.join(":");
    if let Some(start) = part.first("extent").and_then(|e| e.text_of("start")) {
        q.push('<');
        q.push_str(start);
    }
    q
}
