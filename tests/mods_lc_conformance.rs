//! MODS conformance with the Library of Congress stylesheet
//! `MARC21slim_MODS3-8_XSLT1-0.xsl` (MARCXML to MODS 3.8).
//!
//! `tests/data/mods/marc-input/`, `tests/data/lc-books-2016/records.xml`, and
//! `tests/data/lc-materials-2016/records.xml` hold MARCXML records, and
//! `tests/data/mods/mods-output/` and the `mods.xml` files beside those
//! `records.xml` files the stylesheet's output for them; the READMEs there
//! say how both were made. For each record, these tests
//! compare mrrc's MODS with the stylesheet's, top-level element by
//! top-level element, as a multiset. Each element is compared in a
//! canonical form: attributes in name order (without `xmlns` and `xsi`
//! attributes), runs of whitespace in text as one space, and children in
//! sorted order except inside `subject`, whose child order carries meaning.
//! `recordOrigin` is left out: it names the converter.
//!
//! Before the comparison, both outputs are adjusted for the differences
//! the `mrrc::mods` module documents: elements mrrc does not write, defects
//! of the stylesheet that mrrc does not copy, and places where mrrc follows
//! the mapping or keeps more of the record than the stylesheet does. Each
//! adjustment below names the difference it covers.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use mrrc::marcxml::marcxml_to_records;
use mrrc::{Field, Record, mods};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

/// An XML element with its local name.
#[derive(Clone, Debug)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    fn text_of(&self, name: &str) -> Option<String> {
        self.children
            .iter()
            .find(|c| c.name == name)
            .map(|c| collapse(&c.text))
    }

    fn is_empty(&self) -> bool {
        self.children.is_empty() && self.text.trim().is_empty()
    }

    fn strip_attrs(&mut self, keys: &[&str]) {
        for key in keys {
            self.attrs.remove(*key);
        }
    }

    fn walk(&mut self, f: &mut impl FnMut(&mut Node)) {
        f(self);
        for child in &mut self.children {
            child.walk(f);
        }
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

fn start(e: &BytesStart<'_>) -> Node {
    let mut attrs = BTreeMap::new();
    for attr in e.attributes() {
        let attr = attr.expect("attribute parses");
        let key = attr.key.as_ref().to_string();
        if key == "xmlns" || key.starts_with("xmlns:") || key.starts_with("xsi:") {
            continue;
        }
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .expect("attribute value parses");
        attrs.insert(key, value.into_owned());
    }
    Node {
        name: local(e.name().as_ref()),
        attrs,
        text: String::new(),
        children: Vec::new(),
    }
}

/// The `mods` elements of an XML document, in document order.
fn parse_mods(xml: &str) -> Vec<Node> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = Vec::new();
    let mut found = Vec::new();
    let mut finish = |node: Node, stack: &mut Vec<Node>| {
        if node.name == "mods" {
            found.push(node);
        } else if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        }
    };
    loop {
        match reader.read_event().expect("the MODS output is XML") {
            Event::Start(e) => stack.push(start(&e)),
            Event::Empty(e) => finish(start(&e), &mut stack),
            Event::End(_) => {
                let node = stack.pop().expect("balanced elements");
                finish(node, &mut stack);
            },
            Event::Text(text) => {
                if let Some(top) = stack.last_mut() {
                    top.text
                        .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            },
            Event::GeneralRef(reference) => {
                let character = match reference.resolve_char_ref().unwrap() {
                    Some(character) => character,
                    None => match &*reference {
                        "lt" => '<',
                        "gt" => '>',
                        "amp" => '&',
                        "apos" => '\'',
                        "quot" => '"',
                        other => panic!("unexpected entity &{other};"),
                    },
                };
                if let Some(top) = stack.last_mut() {
                    top.text.push(character);
                }
            },
            Event::Eof => break,
            _ => {},
        }
    }
    found
}

fn canonical(node: &Node) -> String {
    let mut attrs = String::new();
    for (key, value) in &node.attrs {
        let _ = write!(attrs, " {key}=\"{value}\"");
    }
    let mut children: Vec<String> = node
        .children
        .iter()
        .filter(|c| c.name != "recordOrigin")
        .map(canonical)
        .collect();
    if node.name != "subject" {
        children.sort();
    }
    format!(
        "<{}{attrs}>{}{}</{}>",
        node.name,
        collapse(&node.text),
        children.concat(),
        node.name
    )
}

// ---------------------------------------------------------------------------
// Record facts the adjustments need
// ---------------------------------------------------------------------------

fn data_fields<'a>(record: &'a Record, tag: &'a str) -> impl Iterator<Item = &'a Field> + 'a {
    record
        .fields()
        .iter()
        .filter_map(|f| f.as_data())
        .filter(move |f| f.tag == tag)
}

fn values<'a>(record: &'a Record, tag: &'a str, code: char) -> Vec<String> {
    data_fields(record, tag)
        .flat_map(|f| f.subfields.iter())
        .filter(|s| s.code == code)
        .map(|s| collapse(&s.value))
        .collect()
}

fn chop(text: &str) -> &str {
    text.trim_end_matches(|c| ".:,;/ ".contains(c))
}

/// The uniform title text of a 130 or 240 as mrrc writes it (`lc` unset):
/// the title subfields other than `$s` before the last `$n` or `$p` (all of
/// them when the field has neither), and each `$s`. As the stylesheet writes
/// it (`lc` set): the title subfields with `$s` before the last `$n` or `$p`
/// and, for a 130, each `$s` again.
fn uniform_title(field: &Field, lc: bool) -> String {
    let subfields = &field.subfields;
    let has_part = subfields.iter().any(|s| matches!(s.code, 'n' | 'p'));
    let mut parts: Vec<&str> = Vec::new();
    for (i, s) in subfields.iter().enumerate() {
        let before_part = !has_part
            || subfields[i + 1..]
                .iter()
                .any(|t| matches!(t.code, 'n' | 'p'));
        let title = "adfklmor".contains(s.code) && before_part;
        if !lc && (title || s.code == 's') {
            parts.push(&s.value);
        }
        if lc && s.code == 's' && field.tag == "130" {
            parts.push(&s.value);
        }
        if lc && (title || (s.code == 's' && before_part)) {
            parts.push(&s.value);
        }
    }
    parts.join(" ")
}

/// The stylesheet's `subfieldSelect`: the subfields with `codes`, joined
/// by spaces.
fn select(field: &Field, codes: &str) -> String {
    field
        .subfields
        .iter()
        .filter(|s| codes.contains(s.code))
        .map(|s| s.value.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// Adjustments
// ---------------------------------------------------------------------------

/// Remove empty elements at every level: mrrc writes no element without
/// content, where the stylesheet writes some (an empty `typeOfResource`,
/// `subTitle`, or `namePart`).
fn drop_empty(node: &mut Node) {
    for child in &mut node.children {
        drop_empty(child);
    }
    node.children.retain(|c| !c.is_empty());
}

/// Adjustments made to both outputs.
fn adjust_both(mods: &mut Node) {
    for el in &mut mods.children {
        // The stylesheet puts `altRepGroup` and `script` on the children
        // of a related item and nests an 880 in its linked field's
        // `relatedItem`; mrrc marks the `relatedItem` itself.
        if el.name == "relatedItem" {
            el.walk(&mut |n| n.strip_attrs(&["altRepGroup", "script"]));
        }
        // The stylesheet numbers `nameTitleGroup` across 880 fields so that
        // linked names and titles do not pair; mrrc pairs regular fields
        // only.
        el.walk(&mut |n| {
            if n.attrs.contains_key("altRepGroup") {
                n.strip_attrs(&["nameTitleGroup"]);
            }
        });
        // mrrc marks the statement-of-responsibility note of a linked 245
        // with its `altRepGroup`; the stylesheet does so only when the 880
        // has a `$c`.
        if el.name == "note" && el.attr("type") == Some("statement of responsibility") {
            el.strip_attrs(&["altRepGroup", "script"]);
        }
    }
}

/// Adjust the stylesheet's output for the elements mrrc does not write and
/// the stylesheet defects mrrc does not copy.
fn adjust_lc(mods: &mut Node, record: &Record) {
    let related_urls: Vec<String> = mods
        .children
        .iter()
        .filter(|el| el.name == "relatedItem")
        .flat_map(|el| el.children.iter().filter(|c| c.name == "location"))
        .flat_map(|loc| loc.children.iter().filter(|c| c.name == "url"))
        .map(|u| collapse(&u.text))
        .collect();
    let constituent_titles: Vec<String> = mods
        .children
        .iter()
        .filter(|el| el.name == "relatedItem" && el.attr("type") == Some("constituent"))
        .flat_map(|el| el.children.iter().filter(|c| c.name == "titleInfo"))
        .filter_map(|ti| ti.text_of("title"))
        .collect();
    // The dates the stylesheet writes from 046: element, point, and value.
    let dates_046: Vec<(&str, &str, String)> = data_fields(record, "046")
        .flat_map(|f| f.subfields.iter())
        .filter_map(|s| {
            let (name, point) = match s.code {
                'c' => ("dateIssued", "start"),
                'e' => ("dateIssued", "end"),
                'k' => ("dateCreated", "start"),
                'l' => ("dateCreated", "end"),
                _ => return None,
            };
            Some((name, point, collapse(&s.value)))
        })
        .collect();
    let has_340 =
        data_fields(record, "340").next().is_some() || data_fields(record, "344").next().is_some();
    let extents_340 = values(record, "340", 'b');

    mods.children.retain(|el| match el.name.as_str() {
        // Subjects from 034, 045, 255, 656, 662, and 752, which mrrc does
        // not map.
        "subject" => !el.children.iter().any(|c| {
            matches!(
                c.name.as_str(),
                "cartographics" | "hierarchicalGeographic" | "occupation"
            ) || (c.name == "temporal" && c.attrs.contains_key("encoding"))
        }),
        // The stylesheet writes an 856 with second indicator 2 both as a
        // related item and, when the record has another 856, as a location.
        "location" => !el
            .children
            .iter()
            .all(|u| u.name == "url" && related_urls.contains(&collapse(&u.text))),
        // A 740 with second indicator 2 is a related item; the stylesheet
        // also writes it as an alternative title.
        "titleInfo" => {
            !(el.attr("type") == Some("alternative")
                && el
                    .text_of("title")
                    .is_some_and(|t| constituent_titles.contains(&t)))
        },
        // 340 and 344, which mrrc does not map, each give a
        // `physicalDescription` whose forms are typed by label, with 340
        // `$b` as an extent.
        "physicalDescription" => {
            !(has_340
                && el.children.iter().any(|c| {
                    c.attrs.contains_key("displayLabel")
                        || (c.name == "extent" && extents_340.contains(&collapse(&c.text)))
                        || (c.name == "form"
                            && c.attrs.contains_key("type")
                            && !matches!(c.attr("type"), Some("media" | "carrier")))
                }))
        },
        _ => true,
    });

    for el in &mut mods.children {
        match el.name.as_str() {
            "originInfo" => el.children.retain(|d| {
                // 046, which mrrc does not map.
                let from_046 = d.attrs.contains_key("encoding")
                    && dates_046.iter().any(|(name, point, value)| {
                        d.name == *name
                            && d.attr("point") == Some(*point)
                            && *value == collapse(&d.text)
                    });
                !(from_046
                    || matches!(
                        d.name.as_str(),
                        "dateValid" | "dateModified" | "dateCaptured"
                    ))
            }),
            "physicalDescription" => {
                el.children.retain(|c| {
                    // 007, which mrrc does not map.
                    !(matches!(c.attr("authority"), Some("marccategory" | "marcsmd"))
                        || matches!(c.name.as_str(), "reformattingQuality" | "digitalOrigin"))
                });
                // A general material designation ends at its closing
                // bracket; the stylesheet keeps the rest of the subfield.
                for c in &mut el.children {
                    if c.attr("authority") == Some("gmd")
                        && let Some((inside, _)) = c.text.split_once(']')
                    {
                        c.text = inside.to_string();
                    }
                }
            },
            _ => {},
        }
        // The stylesheet writes the script code of `(3` as `>Arab`.
        el.walk(&mut |n| {
            if let Some(script) = n.attrs.get_mut("script")
                && let Some(rest) = script.strip_prefix('>')
            {
                *script = rest.to_string();
            }
        });
    }
    drop_empty(mods);
}

/// Adjust mrrc's output where it follows the mapping, or keeps more of the
/// record, than the stylesheet does.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one adjustment per difference
fn adjust_mrrc(mods: &mut Node, record: &Record) {
    let lang_008 = record
        .get_control_field("008")
        .and_then(|f| f.get(35..38))
        .unwrap_or("")
        .to_string();
    let invalid_024 = values(record, "024", 'z');
    let sudocs_086 = values(record, "086", 'a');
    let relators_x11: Vec<String> = ["111", "711"]
        .iter()
        .flat_map(|tag| values(record, tag, 'j'))
        .map(|v| chop(&v).to_string())
        .collect();
    let sources_041 = values(record, "041", '2');
    // A 100 or 700 with a first indicator other than 0, 1, or 3.
    let odd_x00: Vec<String> = ["100", "700"]
        .iter()
        .flat_map(|tag| data_fields(record, tag))
        .filter(|f| !matches!(f.indicator1, '0' | '1' | '3') && f.get_subfield('t').is_none())
        .flat_map(|f| f.subfields.iter().filter(|s| s.code == 'a'))
        .map(|s| collapse(&s.value))
        .collect();
    // mrrc's uniform title and the stylesheet's. The stylesheet drops the
    // last character of a 730 title before it removes the trailing
    // punctuation; it leaves a 240 `$s` that follows `$n` or `$p` out of the
    // title and writes a 130 `$s` twice unless it follows them. The mapping
    // puts each `$s` in the title once.
    let mut uniform_titles: Vec<(String, String)> = data_fields(record, "730")
        .filter(|f| f.indicator2 != '2')
        .map(|f| {
            let text = select(f, "adfklmorst");
            let mut shortened = text.clone();
            shortened.pop();
            (collapse(chop(&text)), collapse(chop(&shortened)))
        })
        .collect();
    uniform_titles.extend(
        ["130", "240"]
            .iter()
            .flat_map(|tag| data_fields(record, tag))
            .map(|f| {
                (
                    collapse(chop(&uniform_title(f, false))),
                    collapse(chop(&uniform_title(f, true))),
                )
            }),
    );
    let plain_dates: Vec<(String, String)> = mods
        .children
        .iter()
        .filter(|el| el.name == "originInfo")
        .flat_map(|el| el.children.iter())
        .filter(|d| !d.attrs.contains_key("encoding"))
        .map(|d| (d.name.clone(), collapse(&d.text)))
        .collect();

    // The stylesheet puts the unlinked 880s (`altRepGroup="00"`) of one
    // type of related item in one `relatedItem`, which it writes once for
    // each of them.
    let unlinked = |el: &Node| el.name == "relatedItem" && el.attr("altRepGroup") == Some("00");
    let mut merged: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    for el in mods.children.iter().filter(|el| unlinked(el)) {
        merged
            .entry(el.attr("type").unwrap_or("").to_string())
            .or_default()
            .extend(el.children.iter().cloned());
    }
    for el in mods.children.iter_mut().filter(|el| unlinked(el)) {
        let kind = el.attr("type").unwrap_or("").to_string();
        el.children.clone_from(&merged[&kind]);
    }

    let mut kept: Vec<Node> = Vec::new();
    let mut related: BTreeMap<(String, String), usize> = BTreeMap::new();
    for mut el in std::mem::take(&mut mods.children) {
        el.walk(&mut |n| {
            // mrrc writes `altRepGroup="00"` for an 880 with no linked
            // field.
            if n.attr("altRepGroup") == Some("00") {
                n.strip_attrs(&["altRepGroup"]);
            }
        });
        match el.name.as_str() {
            // mrrc marks the main entry of any kind `usage="primary"`; the
            // stylesheet marks personal names only.
            "name" if matches!(el.attr("type"), Some("corporate" | "conference")) => {
                el.strip_attrs(&["usage"]);
                // mrrc takes the role of a meeting name from `$j`.
                if el.attr("type") == Some("conference") {
                    for role in el.children.iter_mut().filter(|c| c.name == "role") {
                        role.children
                            .retain(|t| !relators_x11.contains(&collapse(&t.text)));
                    }
                }
            },
            // mrrc writes a 100 or 700 with any first indicator; the
            // stylesheet writes 0, 1, and 3 only.
            "name"
                if el.attr("type") == Some("personal")
                    && el.children.iter().any(|c| {
                        c.name == "namePart"
                            && c.attr("type").is_none()
                            && odd_x00.contains(&collapse(&c.text))
                    }) =>
            {
                continue;
            },
            // mrrc writes a 600 with first indicator 3 as a family name,
            // as the mapping does for 100 and 700.
            "subject" => {
                for c in el.children.iter_mut().filter(|c| c.name == "name") {
                    if c.attr("type") == Some("family") {
                        c.attrs.insert("type".into(), "personal".into());
                    }
                }
            },
            // 024 with first indicator 3, which the mapping does not
            // type, and the invalid 024 numbers the mapping lists and the
            // stylesheet leaves out.
            "identifier"
                if el.attr("type") == Some("ean")
                    || (el.attr("invalid") == Some("yes")
                        && invalid_024.contains(&collapse(&el.text))) =>
            {
                continue;
            },
            // The stylesheet writes no 086 classification.
            "classification" if sudocs_086.contains(&collapse(&el.text)) => continue,
            "titleInfo" if el.attr("type") == Some("uniform") => {
                for title in el.children.iter_mut().filter(|c| c.name == "title") {
                    if let Some((_, lc)) = uniform_titles
                        .iter()
                        .find(|(mrrc, _)| *mrrc == collapse(&title.text))
                    {
                        title.text.clone_from(lc);
                    }
                }
            },
            // A language code of 041 `$b`-`$j` that 008/35-37 already
            // gives, and any 041 `$j`, which the mapping has and the
            // stylesheet skips.
            "language"
                if el.attrs.contains_key("objectPart")
                    && (el.text_of("languageTerm").as_deref() == Some(lang_008.trim())
                        || el.attr("objectPart") == Some("subtitle or caption")) =>
            {
                continue;
            },
            "originInfo" => {
                // mrrc writes the 008 date even when 260 or 264 gives the
                // same date, as the mapping does.
                el.children.retain(|d| {
                    !(d.attr("encoding") == Some("marc")
                        && !d.attrs.contains_key("point")
                        && plain_dates.contains(&(d.name.clone(), collapse(&d.text))))
                });
                // mrrc writes 264 with second indicator 4 as a
                // `copyrightDate`, as the mapping does.
                if el.children.iter().all(|c| c.name == "copyrightDate") {
                    continue;
                }
                // 260 `$g` is a manufacture date and the role of a 260
                // `$f` manufacturer is part of its agent, as the mapping and
                // the MODS schema have them. (264 gives an `eventType`.)
                if !el.attrs.contains_key("eventType") {
                    let mut roles = Vec::new();
                    for c in &mut el.children {
                        if c.name == "dateOther" && c.attr("type") == Some("manufacture") {
                            c.name = "dateCreated".into();
                            c.strip_attrs(&["type"]);
                        }
                        if c.name == "agent" {
                            roles.extend(c.children.iter().filter(|r| r.name == "role").cloned());
                            c.children.retain(|r| r.name != "role");
                        }
                    }
                    el.children.extend(roles);
                }
            },
            _ => {},
        }
        if el.name == "language" {
            for term in el.children.iter_mut().filter(|c| c.name == "languageTerm") {
                if term
                    .attr("authority")
                    .is_some_and(|a| sources_041.iter().any(|s| s == a))
                {
                    term.attrs.insert("authority".into(), "iso639-2b".into());
                }
            }
        }
        // The stylesheet writes an 880 inside the related item of its
        // linked field.
        if el.name == "relatedItem"
            && let Some(group) = el.attr("altRepGroup")
        {
            let key = (group.to_string(), el.attr("type").unwrap_or("").to_string());
            if let Some(&at) = related.get(&key) {
                let children = std::mem::take(&mut el.children);
                kept[at].children.extend(children);
                continue;
            }
            related.insert(key, kept.len());
        }
        kept.push(el);
    }
    mods.children = kept;
    drop_empty(mods);
}

// ---------------------------------------------------------------------------
// The comparison
// ---------------------------------------------------------------------------

fn data_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(relative)
}

fn counts(mods: &Node) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for el in &mods.children {
        *out.entry(canonical(el)).or_insert(0) += 1;
    }
    out
}

/// Compare mrrc's MODS for each record of `input` with the stylesheet's
/// output in `output` (both under `tests/data`), and return the number of
/// records.
fn assert_matches_lc(input: &str, output: &str) -> usize {
    let marc = std::fs::read_to_string(data_path(input)).unwrap();
    let records = marcxml_to_records(&marc).expect("the MARCXML input parses");
    let lc = parse_mods(&std::fs::read_to_string(data_path(output)).unwrap());
    assert_eq!(records.len(), lc.len(), "{input}: record count");

    let mut differences = Vec::new();
    for (index, (record, mut expected)) in records.iter().zip(lc).enumerate() {
        let xml = mods::record_to_mods_xml(record).expect("MODS writes");
        let mut actual = parse_mods(&xml).remove(0);
        // mrrc writes no element without content, at any level.
        actual.clone().walk(&mut |node: &mut Node| {
            for child in &node.children {
                assert!(
                    !child.is_empty(),
                    "{input} record {}: empty <{}> in\n{xml}",
                    index + 1,
                    child.name
                );
            }
        });
        adjust_lc(&mut expected, record);
        adjust_mrrc(&mut actual, record);
        adjust_both(&mut expected);
        adjust_both(&mut actual);
        let (expected, actual) = (counts(&expected), counts(&actual));
        let mut lines = Vec::new();
        for (element, n) in &expected {
            for _ in actual.get(element).copied().unwrap_or(0)..*n {
                lines.push(format!("  stylesheet only: {element}"));
            }
        }
        for (element, n) in &actual {
            for _ in expected.get(element).copied().unwrap_or(0)..*n {
                lines.push(format!("  mrrc only:       {element}"));
            }
        }
        if !lines.is_empty() {
            differences.push(format!("record {}:\n{}", index + 1, lines.join("\n")));
        }
    }
    assert!(
        differences.is_empty(),
        "{input}: {} of {} records differ from the stylesheet\n{}",
        differences.len(),
        records.len(),
        differences.join("\n")
    );
    records.len()
}

#[test]
fn hand_built_records_match_lc_stylesheet() {
    let n = assert_matches_lc(
        "mods/marc-input/hand-built.xml",
        "mods/mods-output/hand-built.xml",
    );
    assert_eq!(n, 7);
}

#[test]
fn fixture_records_match_lc_stylesheet() {
    let n = assert_matches_lc(
        "mods/marc-input/fixtures.xml",
        "mods/mods-output/fixtures.xml",
    );
    assert_eq!(n, 5);
}

#[test]
fn lc_books_2016_records_match_lc_stylesheet() {
    let n = assert_matches_lc("lc-books-2016/records.xml", "lc-books-2016/mods.xml");
    assert_eq!(n, 50);
}

#[test]
fn lc_materials_2016_records_match_lc_stylesheet() {
    let n = assert_matches_lc(
        "lc-materials-2016/records.xml",
        "lc-materials-2016/mods.xml",
    );
    assert_eq!(n, 62);
}
