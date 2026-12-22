//! MARC → MODS → MARC over every record of the bibliographic fixtures.
//!
//! Each record is written to MODS and read back. Every field the MARC 21
//! to MODS mapping carries must come back: each mapped subfield value
//! must appear in a field of the round-tripped record with the tag the
//! reader gives that MODS element, and the indicators MODS carries must
//! match. Values are compared after the changes the mapping makes:
//! trailing ISBD punctuation (`.:,;/`), a leading `[` or ISBD
//! punctuation, the brackets around a general material designation,
//! subfields joined into one element (a value is found inside the joined
//! text), and repeated whitespace. Leader positions, control fields, the
//! 008 positions MODS carries, and the set of language codes are checked
//! the same way.
//!
//! The test reports the first field that does not come back for each
//! record, so a mapped field the writer drops or the reader cannot restore
//! fails it.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mrrc::{Field, MarcReader, Record, marcxml, mods};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn mrc_records(path: &Path) -> Vec<Record> {
    let mut reader = MarcReader::from_path(path).expect("fixture opens");
    let mut records = Vec::new();
    while let Some(record) = reader.read_record().expect("fixture record parses") {
        records.push(record);
    }
    records
}

fn xml_records(path: &Path) -> Vec<Record> {
    let text = std::fs::read_to_string(path).expect("fixture reads");
    marcxml::marcxml_to_records(&text).expect("fixture MARCXML parses")
}

/// Every record of the bibliographic fixtures, with a name for reports.
fn fixture_records() -> Vec<(String, Record)> {
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in ["fixtures", "mods/marc-input", "dublin-core/marc-input"] {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(data_dir().join(dir))
            .expect("fixture directory")
            .map(|e| e.expect("directory entry").path())
            .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("mrc" | "xml")))
            .collect();
        entries.sort();
        files.extend(entries);
    }
    files.push(data_dir().join("loc_collection.marcxml"));
    files.push(data_dir().join("lc-books-2016/records.xml"));
    files.push(data_dir().join("lc-materials-2016/records.xml"));
    let mut out = Vec::new();
    for path in files {
        let records = if path.extension().and_then(|e| e.to_str()) == Some("mrc") {
            mrc_records(&path)
        } else {
            xml_records(&path)
        };
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for (i, record) in records.into_iter().enumerate() {
            out.push((format!("{name}#{i}"), record));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Normalization the mapping documents
// ---------------------------------------------------------------------------

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Trailing ISBD punctuation, then a leading `[` or ISBD punctuation.
fn chop(text: &str) -> String {
    let text = text.trim_end_matches(|c| ".:,;/ ".contains(c));
    collapse(text.trim_start_matches(|c| ".:,;/[ ".contains(c)))
}

/// A general material designation without its brackets.
fn chop_brackets(text: &str) -> String {
    let text = text.trim_end_matches(|c| ".:,;/ ".contains(c));
    match text.strip_prefix('[') {
        Some(inner) => collapse(inner.split(']').next().unwrap_or(inner)),
        None => collapse(text),
    }
}

// ---------------------------------------------------------------------------
// What the mapping carries for each tag
// ---------------------------------------------------------------------------

/// How `$0` is carried.
#[derive(Clone, Copy)]
enum Uri {
    None,
    /// The last `$0` that is an HTTP URI (`valueURI`).
    LastHttp,
    /// The last `$0` (`xlink:href`).
    Last,
    /// The last `$u` or `$0` (`xlink:href` on notes).
    LastU0,
}

/// The subfields of a field that MODS carries, and the tags the reader
/// may give the MODS element.
struct Mapping {
    /// Every occurrence of these subfields is carried.
    all: String,
    /// Only the first occurrence of these subfields is carried.
    first: &'static str,
    /// Only the last occurrence of these subfields is carried.
    last: &'static str,
    uri: Uri,
    tags: &'static [&'static str],
}

fn mapping(all: &str, first: &'static str, tags: &'static [&'static str]) -> Mapping {
    Mapping {
        all: all.to_string(),
        first,
        last: "",
        uri: Uri::None,
        tags,
    }
}

impl Mapping {
    fn uri(mut self, uri: Uri) -> Self {
        self.uri = uri;
        self
    }

    fn last(mut self, last: &'static str) -> Self {
        self.last = last;
        self
    }
}

/// The 5XX notes and the subfields each leaves out of its text.
const NOTES: [(&str, &str); 42] = [
    ("362", "68"),
    ("500", "68"),
    ("502", "68"),
    ("504", "68"),
    ("508", "u368"),
    ("511", "68"),
    ("515", "68"),
    ("518", "368"),
    ("524", "68"),
    ("530", "u368"),
    ("533", "68"),
    ("535", "68"),
    ("536", "68"),
    ("538", "68"),
    ("541", "68"),
    ("545", "68"),
    ("546", "68"),
    ("561", "68"),
    ("562", "68"),
    ("581", "68"),
    ("583", "68"),
    ("585", "68"),
    ("501", "68"),
    ("507", "68"),
    ("513", "68"),
    ("514", "68"),
    ("516", "68"),
    ("522", "68"),
    ("525", "68"),
    ("526", "68"),
    ("544", "68"),
    ("547", "68"),
    ("550", "68"),
    ("552", "68"),
    ("555", "68"),
    ("556", "68"),
    ("565", "68"),
    ("567", "68"),
    ("580", "68"),
    ("584", "68"),
    ("586", "68"),
    ("588", "68"),
];

/// Notes written without a type, which the reader returns as 500.
const UNTYPED_NOTES: [&str; 21] = [
    "500", "501", "507", "513", "514", "516", "522", "525", "526", "544", "547", "550", "552",
    "555", "556", "565", "567", "580", "584", "586", "588",
];

/// The tags the reader gives a 76X–78X linking entry, by its MODS type.
fn linking_tags(tag: &str, ind2: char) -> &'static [&'static str] {
    match tag {
        "760" | "762" => &["760", "762", "830"],
        "770" | "774" => &["770", "774", "730", "740"],
        "765" | "767" => &["765", "767", "775"],
        "775" if ind2 == ' ' => &["765", "767", "775"],
        "772" | "773" => &["772", "773"],
        "776" => &["776"],
        "780" => &["780"],
        "785" => &["785"],
        "786" => &["786", "534"],
        _ => &["777", "787", "775"],
    }
}

/// The mapping of a data field converted as `tag` (an 880 is converted as
/// the tag in its `$6`). `repeated` marks a field the reader returns with
/// another tag: a second 1XX or 245, or the 7XX it makes the main entry.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one arm per mapped tag
fn field_mapping(tag: &str, field: &Field, is_880: bool, repeated: bool) -> Option<Mapping> {
    let has = |code: char| field.subfields.iter().any(|s| s.code == code);
    let regular_only = matches!(
        tag,
        "010" | "020" | "022" | "024" | "028" | "035" | "037" | "040" | "041" | "334"
    );
    if is_880 && regular_only {
        return None;
    }
    // A subject's `$2` is its authority only with second indicator 7.
    let source = if field.indicator2 == '7' { "2" } else { "" };
    let m = match tag {
        "010" => mapping("", "az", &["010"]),
        "020" => mapping("", "az", &["020"]),
        "022" => mapping("", "azylm", &["022"]),
        "024" if field.indicator1 == '4' => mapping("abz", "", &["024"]),
        "024" => mapping("z", "a", &["024"]),
        "028" => mapping("ab", "", &["028", "024"]),
        "037" => mapping("ab", "", &["037"]),
        "040" => mapping("b", "ae", &["040"]),
        "044" => mapping("c", "", &["044"]),
        "047" => mapping("abcdef", source, &["047"]),
        "050" => mapping("ab", "3", &["050"]),
        "060" => mapping("ab", "", &["060"]),
        "080" => mapping("abx", "", &["080"]),
        "082" | "084" => mapping("ab", "2", &["082", "084"]),
        "086" if matches!(field.indicator1, '0' | '1') => mapping("", "a", &["086"]),
        "086" => mapping("", "a2", &["086", "084"]),
        // 1XX does not repeat; the reader returns a second one as a 7XX.
        // In a record without a 1XX, the reader returns the first 7XX whose
        // role is creator as the 1XX.
        "100" | "700" if !has('t') => {
            let tags: &[&str] = match (tag, repeated) {
                ("100", false) => &["100"],
                ("100", true) => &["100", "700"],
                ("700", true) => &["700", "100"],
                _ => &["700"],
            };
            mapping("aqbcdeu41", "", tags).uri(Uri::LastHttp)
        },
        "110" | "710" if !has('t') => {
            let tags: &[&str] = match (tag, repeated) {
                ("110", false) => &["110"],
                ("110", true) => &["110", "710"],
                ("710", true) => &["710", "110"],
                _ => &["710"],
            };
            mapping("abcdne41", "", tags).uri(Uri::LastHttp)
        },
        "111" | "711" if !has('t') => {
            let tags: &[&str] = match (tag, repeated) {
                ("111", false) => &["111"],
                ("111", true) => &["111", "711"],
                ("711", true) => &["711", "111"],
                _ => &["711"],
            };
            mapping("acdenqj41", "", tags).uri(Uri::LastHttp)
        },
        "720" if field.indicator1 == '1' => mapping("ae4", "", &["700", "720"]),
        "720" => mapping("ae4", "", &["720"]),
        "130" | "240" => mapping("adfklmorsnp", "", &["130", "240", "730"]).uri(Uri::Last),
        "730" if field.indicator2 != '2' => {
            mapping("adfklmorstn", "p", &["130", "240", "730"]).uri(Uri::Last)
        },
        "730" => mapping("adfklmorstnhx", "p", &["730", "740", "774"]),
        "740" if field.indicator2 != '2' => mapping("ahn", "p", &["740", "246"]),
        "740" => mapping("nh", "ap", &["730", "740", "774"]),
        "210" => mapping("a", "b", &["210"]),
        "242" => mapping("anp", "b", &["242", "246"]).last("y"),
        // 245 does not repeat; the reader returns a second one as a 246,
        // and its statement of responsibility joins the first 245.
        "245" if repeated => mapping("abfgknps", "", &["245", "246"]),
        "245" => mapping("abfgknpsc", "", &["245"]),
        "246" => mapping("afnp", "b", &["246"]).last("i"),
        "250" | "256" => mapping("a", "", if tag == "250" { &["250"] } else { &["256"] }),
        "260" => mapping("abcfg", "", &["260"]),
        "264" if matches!(field.indicator2, '0'..='3') => mapping("ab", "c", &["264"]),
        "264" if field.indicator2 == '4' => mapping("", "c", &["264"]),
        "300" => mapping("abce3gf", "", &["300"]),
        "310" | "321" => mapping("ab", "", &["310", "321"]),
        "336" | "337" | "338" if !has('a') => return None,
        "336" => mapping("a", "2", &["336", "655"]).uri(Uri::LastHttp),
        "337" => mapping("a", "2", &["337"]).uri(Uri::LastHttp),
        "338" => mapping("a", "2", &["338"]).uri(Uri::LastHttp),
        "505" => mapping("agrt", "", &["505"]).uri(Uri::LastU0),
        "506" => mapping("abcd35", "2u", &["506"]),
        "540" => mapping("abcde35", "2u", &["540"]),
        "520" => mapping("abc", "", &["520"]).uri(Uri::LastU0),
        "521" => mapping("ab", "", &["521"]),
        "510" => mapping("abc", "x", &["510"]),
        "534" => mapping("tabcxzn", "", &["534", "786"]),
        "490" if !matches!(field.indicator1, '0' | ' ') => return None,
        "490" | "440" => mapping("av", "", &["490", "440", "830"]),
        "600" => mapping("aqbcdeu41tnpvxyz", source, &["600"]).uri(Uri::LastHttp),
        "610" => mapping("abcdnpe41tvxyz", source, &["610"]).uri(Uri::LastHttp),
        "611" => mapping("abcdeqnpj41tvxyz", source, &["611"]).uri(Uri::LastHttp),
        "630" => mapping("adfhklortnpvxyz", source, &["630"]).uri(Uri::Last),
        "648" => mapping("abcdvxyz", "2", &["648"]).uri(Uri::LastU0),
        "650" => mapping("abcdvxyz", source, &["650"]).uri(Uri::Last),
        "651" => mapping("avxyz", source, &["651"]).uri(Uri::Last),
        "653" => mapping("a", "", &["653", "650", "600", "610", "611", "648", "651"]),
        "655" => mapping("abvxyz", "2", &["655", "336"]).uri(Uri::LastHttp),
        "700" => mapping("atnp", "", &["700"]),
        "710" => mapping("atnp", "", &["710"]),
        "711" => mapping("atnp", "", &["711"]),
        "760" | "762" | "765" | "767" | "770" | "772" | "773" | "774" | "775" | "776" | "777"
        | "780" | "785" | "786" | "787" => {
            let mut all = String::from("tpsdbhnjoxzwa");
            if tag == "773" {
                all.push_str("gq");
            } else if has('t') || has('p') || has('s') {
                all.push('g');
            }
            if tag == "775" {
                all.push('f');
            }
            let first = match (tag == "775", has('i')) {
                (true, true) => "ei",
                (true, false) => "e3",
                (false, true) => "i",
                (false, false) => "3",
            };
            mapping(&all, first, linking_tags(tag, field.indicator2))
        },
        "800" => mapping("atnpvh", "", &["800"]).uri(Uri::Last),
        "810" => mapping("atnpvh", "", &["810"]).uri(Uri::Last),
        "811" => mapping("atnpvh", "", &["811"]).uri(Uri::Last),
        "830" => mapping("adfgklmorsvph", "", &["830", "490", "440"]).uri(Uri::Last),
        "852" => mapping("abeuhijklmtp", "", &["852"]),
        // MODS has a URL element for each link and nothing without one.
        "856" if !has('u') => return None,
        "856" => mapping("yz3", "u", &["856"]),
        _ => {
            let (_, excluded) = NOTES.iter().find(|(t, _)| *t == tag)?;
            let all: String = field
                .subfields
                .iter()
                .map(|s| s.code)
                .filter(|c| !excluded.contains(*c))
                .collect();
            let tags: &'static [&'static str] = if UNTYPED_NOTES.contains(&tag) {
                &["500"]
            } else {
                NOTES
                    .iter()
                    .find(|(t, _)| *t == tag)
                    .map_or(&[], |(t, _)| std::slice::from_ref(t))
            };
            mapping(&all, "", tags).uri(Uri::LastU0)
        },
    };
    Some(m)
}

/// The values a field must bring back, normalized.
fn required_values(tag: &str, field: &Field, m: &Mapping) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |code: char, value: &str| {
        let value = if code == 'h' && matches!(tag, "245") {
            chop_brackets(value)
        } else if tag == "035" {
            chop(value.split_once("(OCoLC)").map_or(value, |(_, v)| v))
        } else {
            chop(value)
        };
        if !value.is_empty() {
            out.push(value);
        }
    };
    for sf in &field.subfields {
        if m.all.contains(sf.code) {
            push(sf.code, &sf.value);
        }
    }
    for code in m.first.chars() {
        if let Some(sf) = field.subfields.iter().find(|s| s.code == code) {
            push(code, &sf.value);
        }
    }
    for code in m.last.chars() {
        if let Some(sf) = field.subfields.iter().rev().find(|s| s.code == code) {
            push(code, &sf.value);
        }
    }
    let uri = match m.uri {
        Uri::None => None,
        Uri::LastHttp => field
            .subfields
            .iter()
            .rev()
            .find(|s| s.code == '0' && s.value.starts_with("http")),
        Uri::Last => field.subfields.iter().rev().find(|s| s.code == '0'),
        Uri::LastU0 => field
            .subfields
            .iter()
            .rev()
            .find(|s| s.code == 'u' || s.code == '0'),
    };
    if let Some(sf) = uri {
        push(sf.code, &sf.value);
    }
    out
}

/// The indicators MODS carries for a field, as the reader restores them.
fn indicator_facts(tag: &str, field: &Field) -> String {
    let (i1, i2) = (field.indicator1, field.indicator2);
    let has_source = field.subfields.iter().any(|s| s.code == '2');
    let subject_authority = |i2: char| match i2 {
        '0' | '1' | '2' | '3' | '5' | '6' => i2,
        '7' if has_source => i2,
        _ => '-',
    };
    match tag {
        "245" | "242" if i2.is_ascii_digit() => i2.to_string(),
        "245" | "242" => "0".to_string(),
        "100" | "700" | "800" => (i1 == '3').to_string(),
        "600" => format!("{} {}", i1 == '3', subject_authority(i2)),
        "610" | "611" | "630" | "650" | "651" => subject_authority(i2).to_string(),
        "655" => match i2 {
            '0'..='6' => i2.to_string(),
            '7' if has_source => i2.to_string(),
            _ => "-".to_string(),
        },
        "246" => (i2 == '1').to_string(),
        "264" => i2.to_string(),
        "520" => match i1 {
            '0'..='4' | '8' => i1.to_string(),
            _ => " ".to_string(),
        },
        "505" => match i1 {
            '0'..='2' => i1.to_string(),
            _ => "8".to_string(),
        },
        "521" => match i1 {
            ' ' | '0'..='4' => i1.to_string(),
            _ => "8".to_string(),
        },
        "024" => match i1 {
            '0'..='4' => i1.to_string(),
            '7' if field.subfields.iter().any(|s| s.code == '2') => "7".to_string(),
            _ => "8".to_string(),
        },
        "028" => i1.to_string(),
        "856" => (i2 == '2').to_string(),
        "710" | "711" if field.subfields.iter().any(|s| s.code == 't') => (i2 == '2').to_string(),
        _ => String::new(),
    }
}

/// A data field converted as `tag`, with its text for matching.
struct Converted<'a> {
    field: Cow<'a, Field>,
    tag: String,
    is_880: bool,
    text: String,
}

/// The parts of an 050 that become separate `classification` elements: each
/// `$a` with the subfields that follow it.
fn classification_parts(field: &Field) -> Vec<Field> {
    let mut parts: Vec<Field> = Vec::new();
    for sf in &field.subfields {
        if sf.code == 'a' || parts.is_empty() {
            let mut part = field.clone();
            part.subfields.clear();
            parts.push(part);
        }
        if let Some(part) = parts.last_mut() {
            part.subfields.push(sf.clone());
        }
    }
    parts
}

fn converted(record: &Record) -> Vec<Converted<'_>> {
    let mut out = Vec::new();
    for field in record.fields().iter().filter_map(|f| f.as_data()) {
        let is_880 = field.tag.as_str() == "880";
        let tag = if is_880 {
            match field.get_subfield('6').and_then(|link| link.get(0..3)) {
                Some(tag) => tag.to_string(),
                None => continue,
            }
        } else {
            field.tag.as_str().to_string()
        };
        let parts = if tag == "050" && field.subfields.iter().filter(|s| s.code == 'a').count() > 1
        {
            classification_parts(field)
                .into_iter()
                .map(Cow::Owned)
                .collect()
        } else {
            vec![Cow::Borrowed(field)]
        };
        for field in parts {
            let text = collapse(
                &field
                    .subfields
                    .iter()
                    .filter(|s| s.code != '6')
                    .map(|s| s.value.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            out.push(Converted {
                field,
                tag: tag.clone(),
                is_880,
                text,
            });
        }
    }
    out
}

fn describe(field: &Field) -> String {
    let mut out = format!("{} {}{}", field.tag, field.indicator1, field.indicator2);
    for sf in &field.subfields {
        let _ = write!(out, " ${}{}", sf.code, sf.value);
    }
    out
}

// ---------------------------------------------------------------------------
// Leader, control fields, 008, and languages
// ---------------------------------------------------------------------------

/// The 008 material type the mapping reads from leader/06 and /07.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Material {
    Book,
    Serial,
    Mixed,
    Computer,
    Map,
    Visual,
    Music,
}

fn material(record: &Record) -> Option<Material> {
    match record.leader.record_type {
        'a' => match record.leader.bibliographic_level {
            'a' | 'c' | 'd' | 'm' => Some(Material::Book),
            'b' | 'i' | 's' => Some(Material::Serial),
            _ => None,
        },
        't' => Some(Material::Book),
        'p' => Some(Material::Mixed),
        'm' => Some(Material::Computer),
        'e' | 'f' => Some(Material::Map),
        'g' | 'k' | 'o' | 'r' => Some(Material::Visual),
        'c' | 'd' | 'i' | 'j' => Some(Material::Music),
        _ => None,
    }
}

fn has_origin_info(record: &Record) -> bool {
    record.get_control_field("008").is_some()
        || converted(record).iter().any(|c| {
            matches!(
                c.tag.as_str(),
                "044" | "260" | "046" | "033" | "250" | "310" | "321"
            )
        })
}

/// The leader, control-field, and 008 facts MODS carries. Leader/07 is
/// carried only in an `originInfo`, which the writer makes only for some
/// fields; `restored` checks it without that condition.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one check per position
fn record_facts(record: &Record, restored: bool) -> Vec<String> {
    let leader = &record.leader;
    let mut facts = Vec::new();
    let typed = "atefcdijkgrmp".contains(leader.record_type);
    if typed {
        facts.push(format!("leader/06 {}", leader.record_type));
    }
    let level = match leader.bibliographic_level {
        'c' if typed => Some('c'),
        'a' | 'c' | 'd' | 'm' => Some('m'),
        'b' | 's' => Some('s'),
        'i' => Some('i'),
        _ => None,
    };
    if let Some(level) = level
        && (level == 'c' || restored || has_origin_info(record))
    {
        facts.push(format!("leader/07 {level}"));
    }
    if leader.cataloging_form == 'a' {
        facts.push("leader/18 a".to_string());
    }
    let id = record.get_control_field("001");
    if let Some(id) = id {
        facts.push(format!("001 {id}"));
        if let Some(source) = record
            .get_control_field("003")
            .filter(|s| !s.trim().is_empty())
        {
            facts.push(format!("003 {source}"));
        }
    }
    if let Some(date) = record.get_control_field("005") {
        facts.push(format!("005 {date}"));
    }
    let Some(f008) = record.get_control_field("008") else {
        return facts;
    };
    let f: Vec<char> = f008.chars().collect();
    let range = |a: usize, b: usize| -> String {
        f.get(a..b.min(f.len()))
            .map(|c| c.iter().collect::<String>())
            .unwrap_or_default()
    };
    let at = |i: usize| f.get(i).copied().unwrap_or('\0');
    if f.len() >= 6 {
        facts.push(format!("008/00-05 {}", range(0, 6)));
    }
    let place = range(15, 18);
    if !place.trim().replace('|', "").is_empty() {
        facts.push(format!("008/15-17 {}", place.trim()));
    }
    let date1 = range(7, 11);
    let date2 = range(11, 15);
    let (date1, date2) = (date1.trim(), date2.trim());
    match at(6) {
        'e' | 'p' | 'r' | 's' | 't' if !date1.is_empty() => {
            facts.push(format!("008 date {date1}"));
        },
        'c' | 'd' | 'i' | 'k' | 'm' | 'u' => {
            if !date1.is_empty() {
                facts.push(format!("008 start {date1}"));
            }
            if !date2.is_empty() {
                facts.push(format!("008 end {date2}"));
            }
        },
        'q' => {
            if !date1.is_empty() {
                facts.push(format!("008 questionable start {date1}"));
            }
            if !date2.is_empty() {
                facts.push(format!("008 questionable end {date2}"));
            }
        },
        _ => {},
    }
    if at(6) == 't' && !date2.is_empty() {
        facts.push(format!("008 copyright {date2}"));
    }
    let m = material(record);
    if m == Some(Material::Serial) && "abcdefghijkmqstuw ".contains(at(18)) {
        facts.push(format!("008/18 {}", at(18)));
    }
    if matches!(
        m,
        Some(Material::Book | Material::Computer | Material::Music | Material::Visual)
    ) && "abcdefgj".contains(at(22))
    {
        let code = if matches!(at(22), 'b' | 'c') {
            'j'
        } else {
            at(22)
        };
        facts.push(format!("008/22 {code}"));
    }
    let check23 = matches!(
        m,
        Some(Material::Book | Material::Music | Material::Serial | Material::Mixed)
    );
    let check29 = matches!(m, Some(Material::Map | Material::Visual));
    let coded = |c| (check23 && at(23) == c) || (check29 && at(29) == c);
    let form = if coded('f') {
        "braille"
    } else if (at(23) == ' ' && matches!(leader.record_type, 'c' | 'd'))
        || (matches!(m, Some(Material::Book | Material::Serial)) && matches!(at(23), ' ' | 'r'))
    {
        "print"
    } else if leader.record_type == 'm' || coded('s') {
        "electronic"
    } else if coded('b') {
        "microfiche"
    } else if coded('a') {
        "microfilm"
    } else {
        ""
    };
    if !form.is_empty() {
        facts.push(format!("form {form}"));
    }
    facts
}

/// The language codes of the 008 and 041, with the 041 subfield.
fn languages(record: &Record) -> HashSet<(char, String)> {
    let mut out = HashSet::new();
    if let Some(f008) = record.get_control_field("008") {
        let code: String = f008.chars().skip(35).take(3).collect();
        let code = code.trim();
        if !code.replace(['|', '#'], "").is_empty() {
            out.insert(('a', code.to_string()));
        }
    }
    for c in converted(record)
        .iter()
        .filter(|c| c.tag == "041" && !c.is_880)
    {
        let has_source = c.field.subfields.iter().any(|s| s.code == '2');
        for sf in c
            .field
            .subfields
            .iter()
            .filter(|s| "abdefghj".contains(s.code))
        {
            if has_source {
                out.insert((sf.code, sf.value.trim().to_string()));
            } else {
                let chars: Vec<char> = sf.value.chars().collect();
                for chunk in chars.chunks(3) {
                    let code: String = chunk.iter().collect();
                    if !code.trim().is_empty() {
                        out.insert((sf.code, code.trim().to_string()));
                    }
                }
            }
        }
    }
    out.retain(|(_, code)| !code.is_empty());
    out
}

// ---------------------------------------------------------------------------
// The comparison
// ---------------------------------------------------------------------------

/// The fields whose subfields MODS writes as separate elements (the
/// identifiers and the 040 sources) or joins with the other fields of the
/// tag in one element (260), so their grouping into fields does not
/// survive.
const POOLED: [&str; 6] = ["010", "020", "022", "024", "040", "260"];

/// Whether a name field's role is creator: a relator term (`$e`, or `$j`
/// of a meeting name) of "creator" or the relator code `cre`.
fn is_creator(field: &Field) -> bool {
    field.subfields.iter().any(|s| {
        (matches!(s.code, 'e' | 'j') && s.value.trim_end_matches(['.', ',', ' ']) == "creator")
            || (s.code == '4' && s.value.trim() == "cre")
    })
}

/// The position in `originals` of the name the reader makes the main entry
/// of a record without a 1XX: the first whose role is creator, in the
/// writer's order (700, then 710, then 711).
fn promoted_name(originals: &[Converted<'_>]) -> Option<usize> {
    let has_main_entry = originals
        .iter()
        .any(|c| !c.is_880 && matches!(c.tag.as_str(), "100" | "110" | "111"));
    if has_main_entry {
        return None;
    }
    ["700", "710", "711"].iter().find_map(|tag| {
        originals.iter().position(|c| {
            !c.is_880
                && c.tag == *tag
                && c.field.get_subfield('t').is_none()
                && is_creator(&c.field)
        })
    })
}

/// The first thing in `original` that `restored` does not bring back.
fn first_loss(original: &Record, restored: &Record) -> Option<String> {
    let restored_facts = record_facts(restored, true);
    for fact in record_facts(original, false) {
        if !restored_facts.contains(&fact) {
            return Some(format!("{fact} (restored: {restored_facts:?})"));
        }
    }
    let restored_languages = languages(restored);
    for language in languages(original) {
        if !restored_languages.contains(&language) {
            return Some(format!("language {language:?}"));
        }
    }

    let candidates = converted(restored);
    let mut used = vec![false; candidates.len()];
    let originals = converted(original);
    // 1XX and 245 do not repeat: the reader returns a second one (and the
    // 880 linked to it) as a 7XX or 246.
    let mut seen: HashSet<String> = HashSet::new();
    let mut repeated_links: HashSet<String> = HashSet::new();
    let repeated_flags: Vec<bool> = originals
        .iter()
        .map(|c| {
            let once = matches!(c.tag.as_str(), "245" | "100" | "110" | "111");
            let repeated = once && !c.is_880 && !seen.insert(c.tag.clone());
            if repeated && let Some(link) = c.field.get_subfield('6').and_then(|l| l.get(4..6)) {
                repeated_links.insert(format!("{}-{link}", c.tag));
            }
            repeated
        })
        .collect();
    let promoted = promoted_name(&originals);
    for (i, (c, repeated)) in originals.iter().zip(repeated_flags).enumerate() {
        let repeated = repeated
            || promoted == Some(i)
            || (c.is_880
                && c.field
                    .get_subfield('6')
                    .and_then(|l| l.get(0..6))
                    .is_some_and(|l| repeated_links.contains(l)));
        let Some(m) = field_mapping(&c.tag, &c.field, c.is_880, repeated) else {
            continue;
        };
        let values = required_values(&c.tag, &c.field, &m);
        if values.is_empty() {
            continue;
        }
        let indicators = indicator_facts(&c.tag, &c.field);
        if POOLED.contains(&c.tag.as_str()) {
            let pool: Vec<&Converted> = candidates
                .iter()
                .filter(|r| {
                    m.tags.contains(&r.tag.as_str())
                        && (r.tag != c.tag || indicator_facts(&r.tag, &r.field) == indicators)
                })
                .collect();
            if let Some(value) = values
                .iter()
                .find(|v| !pool.iter().any(|r| r.text.contains(*v)))
            {
                return Some(format!(
                    "{}: value {value:?} not in any {}",
                    describe(&c.field),
                    c.tag
                ));
            }
            continue;
        }
        let mut best: Option<(usize, String)> = None;
        let mut found = false;
        for (i, r) in candidates.iter().enumerate() {
            if used[i] || r.is_880 != c.is_880 || !m.tags.contains(&r.tag.as_str()) {
                continue;
            }
            let missing: Vec<&String> = values.iter().filter(|v| !r.text.contains(*v)).collect();
            let indicators_match =
                r.tag != c.tag || indicator_facts(&r.tag, &r.field) == indicators;
            if missing.is_empty() && indicators_match {
                used[i] = true;
                found = true;
                break;
            }
            let score = values.len() - missing.len();
            let reason = match missing.first() {
                Some(value) => format!("value {value:?} not in {}", describe(&r.field)),
                None => format!("indicators differ in {}", describe(&r.field)),
            };
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, reason));
            }
        }
        if !found {
            let reason = best.map_or_else(
                || format!("no {} field came back", m.tags.join("/")),
                |(_, reason)| reason,
            );
            return Some(format!("{}: {reason}", describe(&c.field)));
        }
    }
    None
}

#[test]
fn every_fixture_record_round_trips_through_mods() {
    let records = fixture_records();
    assert!(records.len() > 19_000, "fixtures: {}", records.len());
    let mut failures = Vec::new();
    for (name, record) in &records {
        let xml = mods::record_to_mods_xml(record).expect("MODS writes");
        let restored = mods::mods_xml_to_record(&xml).expect("MODS reads");
        if let Some(loss) = first_loss(record, &restored) {
            failures.push(format!("{name}: {loss}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} records lost mapped content; first per record:\n{}",
        failures.len(),
        records.len(),
        failures
            .iter()
            .take(400)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
    );
}
