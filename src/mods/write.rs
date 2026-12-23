//! MARC record → MODS 3.8 XML, following the Library of Congress MARC 21 to
//! MODS 3.8 mapping and its stylesheet (`MARC21slim_MODS3-8_XSLT1-0.xsl`).

use crate::error::Result;
use crate::record::{Field, Record};

use super::xml::Element;
use super::{
    ABSTRACT_TYPES, GENRE_AUTHORITIES, NOTE_TYPES, SCRIPTS, SUBJECT_AUTHORITIES, TOC_TYPES, chop,
    chop_front,
};

/// The `recordOrigin` text of every record mrrc writes.
const RECORD_ORIGIN: &str = "Converted from MARC 21 to MODS version 3.8 by mrrc";

/// Convert a MARC record to a MODS 3.8 XML document.
///
/// The conversion follows the Library of Congress MARC 21 to MODS 3.8
/// mapping and its XSLT stylesheet: titles (130, 210, 240, 242, 245, 246,
/// 730, 740), names (100, 110, 111, 700, 710, 711, 720), the type of
/// resource and genre (leader, 008, 047, 336, 655), origin information (008,
/// 250, 260, 264, 310, 321), language (008, 041), physical description
/// (008, 256, 300, 337, 338, 856 `$q`), abstract (520), table of contents
/// (505), target audience (008, 521), access conditions (506, 540), notes
/// (245 `$c`, 362, 5XX), subjects (600, 610, 611, 630, 648, 650, 651, 653),
/// classification (050, 060, 080, 082, 084, 086), location (852, 856),
/// related items (440, 490, 510, 534, 7XX with `$t`, 76X–78X, 8XX),
/// identifiers (010, 020, 022, 024, 028, 035, 037), and record information
/// (001, 003, 005, 008, 040, leader/18). Alternate graphic representations
/// (880) are written as parallel elements with `altRepGroup`.
///
/// # Examples
///
/// ```
/// use mrrc::{Record, Field, Leader, mods};
///
/// let mut record = Record::new(Leader::default());
/// let mut field = Field::new("245", '1', '0');
/// field.add_subfield('a', "My Book".to_string());
/// record.add_field(field);
///
/// let mods_xml = mods::record_to_mods_xml(&record)?;
/// assert!(mods_xml.contains("<mods:title>My Book</mods:title>"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// Returns [`crate::MarcError::WriterError`] for a value holding a character
/// XML 1.0 does not allow.
pub fn record_to_mods_xml(record: &Record) -> Result<String> {
    let elements = Writer::new(record).elements();
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<mods xmlns=\"http://www.loc.gov/mods/v3\" ");
    xml.push_str("xmlns:mods=\"http://www.loc.gov/mods/v3\" ");
    xml.push_str("xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"3.8\">\n");
    for element in &elements {
        element.write(&mut xml, 1)?;
    }
    xml.push_str("</mods>\n");
    Ok(xml)
}

// ---------------------------------------------------------------------------
// Subfield selection, as in the stylesheet's utility templates
// ---------------------------------------------------------------------------

/// The values of the subfields whose codes are in `codes`, in field order,
/// joined with `delimiter`.
fn select_with(field: &Field, codes: &str, delimiter: &str) -> String {
    let mut out = String::new();
    for sf in field.subfields.iter().filter(|s| codes.contains(s.code)) {
        if !out.is_empty() {
            out.push_str(delimiter);
        }
        out.push_str(&sf.value);
    }
    out
}

/// The values of the subfields whose codes are in `codes`, joined with spaces.
fn select(field: &Field, codes: &str) -> String {
    select_with(field, codes, " ")
}

/// The stylesheet's `specialSubfieldSelect`: subfields in `any`, subfields
/// in `before` that precede an `axis` subfield, and subfields in `after`
/// that follow one, joined with spaces.
fn special(field: &Field, any: &str, axis: char, before: &str, after: &str) -> String {
    let subfields = &field.subfields;
    let mut parts: Vec<&str> = Vec::new();
    for (i, sf) in subfields.iter().enumerate() {
        let include = any.contains(sf.code)
            || (before.contains(sf.code) && subfields[i + 1..].iter().any(|s| s.code == axis))
            || (after.contains(sf.code) && subfields[..i].iter().any(|s| s.code == axis));
        if include {
            parts.push(&sf.value);
        }
    }
    parts.join(" ")
}

fn values(field: &Field, code: char) -> impl Iterator<Item = &str> {
    field
        .subfields
        .iter()
        .filter(move |s| s.code == code)
        .map(|s| s.value.as_str())
}

fn has(field: &Field, codes: &str) -> bool {
    field.subfields.iter().any(|s| codes.contains(s.code))
}

/// The last `$0` that is an HTTP(S) URI, as the stylesheet's `valueURI` mode.
fn value_uri(field: &Field) -> Option<&str> {
    values(field, '0').filter(|v| v.starts_with("http")).last()
}

/// Add `xlink:href` from the last `$0` with a value.
fn set_xlink_0(element: &mut Element, field: &Field) {
    if let Some(uri) = values(field, '0').filter(|v| !v.is_empty()).last() {
        element.set_attr("xlink:href", uri);
    }
}

/// Add `xlink:href` from the last `$u` or `$0`, as the `uri` template.
fn set_xlink_u0(element: &mut Element, field: &Field) {
    if let Some(uri) = field
        .subfields
        .iter()
        .filter(|s| s.code == 'u' || s.code == '0')
        .map(|s| s.value.as_str())
        .next_back()
    {
        element.set_attr("xlink:href", uri);
    }
}

fn chopped(name: &str, text: &str) -> Element {
    Element::text(name, chop(text))
}

/// Push `name` holding `chop(text)`, unless it is empty.
fn push_chopped(parent: &mut Element, name: &str, text: &str) {
    parent.push_text(name, chop(text));
}

// ---------------------------------------------------------------------------
// Fields and their alternate graphic representations
// ---------------------------------------------------------------------------

/// A data field together with the tag it is converted as: its own tag, or,
/// for an 880, the tag in its `$6`.
struct Linked<'a> {
    field: &'a Field,
    tag: &'a str,
    /// The `altRepGroup` and `script` attributes: the occurrence number in
    /// `$6` and the script named by its script code. A regular field with
    /// occurrence `00` has no group; an 880 with `00` (no linked field)
    /// keeps it, so the reader can restore it as an 880.
    group: Option<&'a str>,
    script: Option<&'static str>,
}

impl<'a> Linked<'a> {
    fn new(field: &'a Field) -> Self {
        let linkage = field.get_subfield('6').map(str::trim);
        let mut tag = field.tag.as_str();
        let mut group = None;
        let mut script = None;
        if let Some(link) = linkage {
            let occurrence = link.get(4..6).filter(|o| *o != "00" || tag == "880");
            group = occurrence;
            if tag == "880" {
                if let Some(linked) = link.get(0..3) {
                    tag = linked;
                }
                script = link
                    .get(7..9)
                    .and_then(|code| SCRIPTS.iter().find(|(c, _)| *c == code))
                    .map(|(_, name)| *name);
            } else if link.starts_with("880-") {
                script = Some("Latn");
            }
        }
        Linked {
            field,
            tag,
            group,
            script,
        }
    }

    fn is_880(&self) -> bool {
        self.field.tag == "880"
    }

    /// Add the `altRepGroup` and `script` attributes to `element`.
    fn mark(&self, mut element: Element) -> Element {
        if let Some(group) = self.group {
            element.set_attr("altRepGroup", group);
        }
        if let Some(script) = self.script {
            element.set_attr("script", script);
        }
        element
    }
}

/// The 008 material type the stylesheet derives from leader/06 and /07.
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

struct Writer<'a> {
    record: &'a Record,
    fields: Vec<Linked<'a>>,
    leader6: char,
    leader7: char,
    f008: Vec<char>,
    material: Option<Material>,
    has_main_entry: bool,
}

impl<'a> Writer<'a> {
    fn new(record: &'a Record) -> Self {
        let leader6 = record.leader.record_type;
        let leader7 = record.leader.bibliographic_level;
        let material = match leader6 {
            'a' => match leader7 {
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
        };
        let fields: Vec<Linked<'a>> = record
            .fields()
            .iter()
            .filter_map(|f| f.as_data())
            .map(Linked::new)
            .collect();
        let has_main_entry = fields
            .iter()
            .any(|l| !l.is_880() && matches!(l.tag, "100" | "110" | "111"));
        Writer {
            record,
            fields,
            leader6,
            leader7,
            f008: record
                .get_control_field("008")
                .map(|v| v.chars().collect())
                .unwrap_or_default(),
            material,
            has_main_entry,
        }
    }

    /// The fields converted as one of `tags`, in record order.
    fn each<'s>(
        &'s self,
        tags: &'s [&'s str],
    ) -> impl Iterator<Item = &'s Linked<'a>> + use<'s, 'a> {
        self.fields.iter().filter(move |l| tags.contains(&l.tag))
    }

    /// The fields converted as `tag`, in record order.
    fn each_tag<'s>(&'s self, tag: &'s str) -> impl Iterator<Item = &'s Linked<'a>> + use<'s, 'a> {
        self.fields.iter().filter(move |l| l.tag == tag)
    }

    /// 008 positions `start..end` as a string (empty when the 008 is shorter).
    fn f008(&self, start: usize, end: usize) -> String {
        self.f008
            .get(start..end.min(self.f008.len()))
            .map(|c| c.iter().collect())
            .unwrap_or_default()
    }

    fn f008_at(&self, pos: usize) -> char {
        self.f008.get(pos).copied().unwrap_or('\0')
    }

    fn manuscript(&self) -> bool {
        matches!(self.leader6, 'd' | 'f' | 'p' | 't')
    }

    fn elements(&self) -> Vec<Element> {
        let mut out = Vec::new();
        self.titles(&mut out);
        self.names(&mut out);
        self.type_of_resource(&mut out);
        self.genres(&mut out);
        self.origin_info(&mut out);
        self.language(&mut out);
        self.physical_description(&mut out);
        self.abstracts_and_notes(&mut out);
        self.subjects(&mut out);
        self.classification(&mut out);
        self.locations(&mut out);
        self.related_items(&mut out);
        self.identifiers(&mut out);
        self.record_info(&mut out);
        out
    }
}

// ---------------------------------------------------------------------------
// titleInfo
// ---------------------------------------------------------------------------

/// Split `title` into `nonSort` and `title` by a nonfiling-characters
/// indicator, as the stylesheet does for 242 and 245.
fn push_title_with_nonsort(element: &mut Element, title: &str, nonfiling: char) {
    let count = nonfiling.to_digit(10).unwrap_or(0) as usize;
    if count > 0 {
        let split = title
            .char_indices()
            .nth(count)
            .map_or(title.len(), |(i, _)| i);
        let (non_sort, rest) = title.split_at(split);
        element
            .push(Element::text("nonSort", format!("{non_sort} ")).attr("xml:space", "preserve"));
        element.push_text("title", rest);
    } else {
        element.push_text("title", title);
    }
}

/// The stylesheet's `part` template: `partNumber` from `$n` and `partName`
/// from `$p`, each with the subfields that follow them; for the added
/// entries and series of `tag`, `partName` is the first `$p` alone.
fn push_part(element: &mut Element, tag: &str, field: &Field) {
    let number = special(field, "n", 'n', "", "fgkdlmor");
    let name = if matches!(
        tag,
        "700" | "800" | "710" | "810" | "711" | "811" | "730" | "830" | "740" | "440"
    ) {
        values(field, 'p').next().unwrap_or("").to_string()
    } else {
        special(field, "p", 'p', "", "fgkdlmor")
    };
    push_chopped(element, "partNumber", &number);
    push_chopped(element, "partName", &name);
}

/// The uniform title text of a 130 or 240: the title subfields before
/// `$n` and `$p` (all of them when the field has neither), and `$s`.
fn uniform_title_text(field: &Field) -> String {
    let subfields = &field.subfields;
    let has_part = subfields.iter().any(|s| s.code == 'n' || s.code == 'p');
    let mut parts: Vec<&str> = Vec::new();
    for (i, sf) in subfields.iter().enumerate() {
        let before_part = !has_part
            || subfields[i + 1..]
                .iter()
                .any(|s| s.code == 'n' || s.code == 'p');
        if sf.code == 's' || ("adfklmor".contains(sf.code) && before_part) {
            parts.push(&sf.value);
        }
    }
    parts.join(" ")
}

impl Writer<'_> {
    fn titles(&self, out: &mut Vec<Element>) {
        for l in self.each(&["245"]) {
            let f = l.field;
            let mut ti = Element::new("titleInfo");
            let title = if has(f, "b") {
                special(f, "", 'b', "afgks", "")
            } else {
                select(f, "abfgks")
            };
            push_title_with_nonsort(&mut ti, chop(&title), f.indicator2);
            if has(f, "b") {
                push_chopped(&mut ti, "subTitle", &special(f, "b", 'b', "", "afgks"));
            }
            push_part(&mut ti, l.tag, f);
            out.push(l.mark(ti));
        }
        for l in self.each(&["210"]) {
            let f = l.field;
            let mut ti = Element::new("titleInfo").attr("type", "abbreviated");
            push_chopped(&mut ti, "title", &select(f, "a"));
            if let Some(b) = values(f, 'b').next() {
                push_chopped(&mut ti, "subTitle", b);
            }
            out.push(l.mark(ti));
        }
        for l in self.each(&["246"]) {
            let f = l.field;
            let kind = if f.indicator2 == '1' {
                "translated"
            } else {
                "alternative"
            };
            let mut ti = Element::new("titleInfo").attr("type", kind);
            if let Some(label) = values(f, 'i').last() {
                ti.set_attr("displayLabel", label);
            }
            push_chopped(&mut ti, "title", &select(f, "af"));
            if let Some(b) = values(f, 'b').next() {
                push_chopped(&mut ti, "subTitle", b);
            }
            push_part(&mut ti, l.tag, f);
            out.push(l.mark(ti));
        }
        for l in self.each(&["240"]) {
            let mut ti = Element::new("titleInfo").attr("type", "uniform");
            if self.has_main_entry && !l.is_880() {
                ti.set_attr("nameTitleGroup", "1");
            }
            set_xlink_0(&mut ti, l.field);
            push_chopped(&mut ti, "title", &uniform_title_text(l.field));
            push_part(&mut ti, l.tag, l.field);
            out.push(l.mark(ti));
        }
        for l in self.each(&["740"]).filter(|l| l.field.indicator2 != '2') {
            let mut ti = Element::new("titleInfo").attr("type", "alternative");
            push_chopped(&mut ti, "title", &select(l.field, "ah"));
            push_part(&mut ti, l.tag, l.field);
            out.push(l.mark(ti));
        }
        for l in self.each(&["130"]) {
            let mut ti = Element::new("titleInfo").attr("type", "uniform");
            set_xlink_0(&mut ti, l.field);
            push_chopped(&mut ti, "title", &uniform_title_text(l.field));
            push_part(&mut ti, l.tag, l.field);
            out.push(l.mark(ti));
        }
        for l in self.each(&["730"]).filter(|l| l.field.indicator2 != '2') {
            let mut ti = Element::new("titleInfo").attr("type", "uniform");
            set_xlink_0(&mut ti, l.field);
            push_chopped(&mut ti, "title", &select(l.field, "adfklmorst"));
            push_part(&mut ti, l.tag, l.field);
            out.push(l.mark(ti));
        }
        for l in self.each(&["242"]) {
            let f = l.field;
            let mut ti = Element::new("titleInfo").attr("type", "translated");
            if let Some(lang) = values(f, 'y').last() {
                ti.set_attr("lang", lang);
            }
            push_title_with_nonsort(&mut ti, chop(&select(f, "a")), f.indicator2);
            if let Some(b) = values(f, 'b').next() {
                push_chopped(&mut ti, "subTitle", b);
            }
            push_part(&mut ti, l.tag, f);
            out.push(l.mark(ti));
        }
    }
}

// ---------------------------------------------------------------------------
// name
// ---------------------------------------------------------------------------

/// Add a `role` for each relator term in `$term` and each relator code in
/// `$4`.
fn push_roles(element: &mut Element, field: &Field, term: char) {
    for text in values(field, term) {
        element.push(Element::new("role").child(chopped("roleTerm", text).attr("type", "text")));
    }
    for code in values(field, '4') {
        element.push(
            Element::new("role").child(
                Element::text("roleTerm", code)
                    .attr("authority", "marcrelator")
                    .attr("type", "code"),
            ),
        );
    }
}

fn push_name_identifier(element: &mut Element, field: &Field) {
    if has(field, "1") {
        element.push_text("nameIdentifier", &select(field, "1"));
    }
}

/// A personal or family name (X00): `$a $q`, terms of address `$b $c`,
/// dates `$d`, affiliation `$u`, roles, and identifiers.
fn personal_name(field: &Field) -> Element {
    let kind = if field.indicator1 == '3' {
        "family"
    } else {
        "personal"
    };
    let mut name = Element::new("name").attr("type", kind);
    name.push_text("namePart", &select(field, "aq"));
    if has(field, "bc") {
        name.push(Element::text("namePart", select(field, "bc")).attr("type", "termsOfAddress"));
    }
    for date in values(field, 'd') {
        name.push(chopped("namePart", date).attr("type", "date"));
    }
    for affiliation in values(field, 'u') {
        name.push_text("affiliation", affiliation);
    }
    push_roles(&mut name, field, 'e');
    push_name_identifier(&mut name, field);
    name
}

/// A corporate name (X10): each `$a`, each `$b`, and `$c $d $n`.
fn corporate_name(field: &Field, number_codes: &str) -> Element {
    let mut name = Element::new("name").attr("type", "corporate");
    for a in values(field, 'a') {
        name.push_text("namePart", a);
    }
    for b in values(field, 'b') {
        name.push_text("namePart", b);
    }
    if has(field, number_codes) {
        name.push_text("namePart", &select(field, number_codes));
    }
    push_roles(&mut name, field, 'e');
    push_name_identifier(&mut name, field);
    name
}

/// A meeting name (X11): `$a $c $d $e $n $q` as one name part; the
/// relator term is `$j`.
fn conference_name(field: &Field, codes: &str) -> Element {
    let mut name = Element::new("name").attr("type", "conference");
    name.push_text("namePart", &select(field, codes));
    push_roles(&mut name, field, 'j');
    push_name_identifier(&mut name, field);
    name
}

fn with_value_uri(mut name: Element, field: &Field) -> Element {
    if let Some(uri) = value_uri(field) {
        // valueURI follows the type and usage attributes.
        name.set_attr("valueURI", uri);
    }
    name
}

impl Writer<'_> {
    fn names(&self, out: &mut Vec<Element>) {
        let has_240 = self.each(&["240"]).any(|l| !l.is_880());
        for tag in ["100", "110", "111", "700", "710", "711"] {
            for l in self.each(&[tag]).filter(|l| !has(l.field, "t")) {
                let f = l.field;
                let mut name = match &tag[1..] {
                    "00" => personal_name(f),
                    "10" => corporate_name(f, "cdn"),
                    _ => conference_name(f, "acdenq"),
                };
                if tag.starts_with('1') {
                    name.set_attr("usage", "primary");
                    if has_240 && !l.is_880() {
                        name.set_attr("nameTitleGroup", "1");
                    }
                }
                out.push(l.mark(with_value_uri(name, f)));
            }
        }
        for l in self.each(&["720"]).filter(|l| !has(l.field, "t")) {
            let mut name = Element::new("name");
            if l.field.indicator1 == '1' {
                name.set_attr("type", "personal");
            }
            if let Some(a) = values(l.field, 'a').next() {
                name.push_text("namePart", a);
            }
            push_roles(&mut name, l.field, 'e');
            out.push(l.mark(name));
        }
    }

    // -----------------------------------------------------------------------
    // typeOfResource and genre
    // -----------------------------------------------------------------------

    fn type_of_resource(&self, out: &mut Vec<Element>) {
        let text = match self.leader6 {
            'a' | 't' => "text",
            'e' | 'f' => "cartographic",
            'c' | 'd' => "notated music",
            'i' => "sound recording-nonmusical",
            'j' => "sound recording-musical",
            'k' => "still image",
            'g' => "moving image",
            'r' => "three dimensional object",
            'm' => "software, multimedia",
            'p' => "mixed material",
            _ => return,
        };
        let mut element = Element::text("typeOfResource", text);
        if self.leader7 == 'c' {
            element.set_attr("collection", "yes");
        }
        if self.manuscript() {
            element.set_attr("manuscript", "yes");
        }
        out.push(element);
    }

    /// Whether a 007 starts with category `c0` and has `c1` at position 01.
    fn has_007(&self, c0: char, c1: Option<char>) -> bool {
        self.record
            .fields()
            .iter()
            .filter_map(|f| f.as_control())
            .filter(|f| f.tag == "007")
            .any(|f| {
                let mut chars = f.value.chars();
                chars.next() == Some(c0) && c1.is_none_or(|c| chars.next() == Some(c))
            })
    }

    fn genres(&self, out: &mut Vec<Element>) {
        for term in self.fixed_field_genres() {
            out.push(Element::text("genre", term).attr("authority", "marcgt"));
        }
        self.field_genres(out);
    }

    /// The `marcgt` genre terms of the 008 and 007.
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one table per material type
    fn fixed_field_genres(&self) -> Vec<&'static str> {
        let mut terms: Vec<&'static str> = Vec::new();
        let at = |pos| self.f008_at(pos);
        let m = self.material;
        if at(25) == 'd' {
            terms.push("globe");
        }
        if self.has_007('a', Some('r')) {
            terms.push("remote-sensing image");
        }
        if m == Some(Material::Map) {
            if matches!(at(25), 'a' | 'b' | 'c') || self.has_007('a', Some('j')) {
                terms.push("map");
            } else if at(25) == 'e' || self.has_007('a', Some('d')) {
                terms.push("atlas");
            }
        }
        if m == Some(Material::Serial) {
            let term = match at(21) {
                'd' => "database",
                'l' => "loose-leaf",
                'm' => "series",
                'n' => "newspaper",
                'p' => "periodical",
                'w' => "web site",
                _ => "",
            };
            if !term.is_empty() {
                terms.push(term);
            }
        }
        if matches!(m, Some(Material::Book | Material::Serial)) {
            let contents = self.f008(24, 28);
            let table = [
                ('a', "abstract or summary"),
                ('b', "bibliography"),
                ('c', "catalog"),
                ('d', "dictionary"),
                ('e', "encyclopedia"),
                ('f', "handbook"),
                ('g', "legal article"),
                ('i', "index"),
                ('k', "discography"),
                ('l', "legislation"),
                ('m', "theses"),
                ('n', "survey of literature"),
                ('o', "review"),
                ('p', "programmed text"),
                ('q', "filmography"),
                ('r', "directory"),
                ('s', "statistics"),
                ('t', "technical report"),
                ('v', "legal case and case notes"),
                ('w', "law report or digest"),
                ('z', "treaty"),
            ];
            if let Some((_, term)) = table.iter().find(|(c, _)| contents.contains(*c)) {
                terms.push(term);
            }
            if at(29) == '1' {
                terms.push("conference publication");
            }
        }
        if m == Some(Material::Computer) {
            let term = match at(26) {
                'a' => "numeric data",
                'e' => "database",
                'f' => "font",
                'g' => "game",
                _ => "",
            };
            if !term.is_empty() {
                terms.push(term);
            }
        }
        if m == Some(Material::Book) {
            if at(24) == 'j' {
                terms.push("patent");
            }
            if at(24) == '2' {
                terms.push("offprint");
            }
            if at(30) == '1' {
                terms.push("festschrift");
            }
            if matches!(at(34), 'a' | 'b' | 'c' | 'd') {
                terms.push("biography");
            }
            let term = match at(33) {
                'e' => "essay",
                'd' => "drama",
                'c' => "comic strip",
                'l' => "fiction",
                'h' => "humor, satire",
                'i' => "letter",
                'f' => "novel",
                'j' => "short story",
                's' => "speech",
                _ => "",
            };
            if !term.is_empty() {
                terms.push(term);
            }
        }
        if m == Some(Material::Music) {
            let codes = self.f008(30, 32);
            for (c, term) in [
                ('b', "biography"),
                ('c', "conference publication"),
                ('d', "drama"),
                ('e', "essay"),
                ('f', "fiction"),
                ('o', "folktale"),
                ('h', "history"),
                ('k', "humor, satire"),
                ('m', "memoir"),
                ('p', "poetry"),
                ('r', "rehearsal"),
                ('g', "reporting"),
                ('s', "sound"),
                ('l', "speech"),
            ] {
                if codes.contains(c) {
                    terms.push(term);
                }
            }
        }
        if m == Some(Material::Visual) {
            let term = match at(33) {
                'a' => "art original",
                'b' => "kit",
                'c' => "art reproduction",
                'd' => "diorama",
                'f' => "filmstrip",
                'g' => "legal article",
                'i' => "picture",
                'k' => "graphic",
                'l' => "technical drawing",
                'm' => "motion picture",
                'n' => "chart",
                'o' => "flash card",
                'p' => "microscope slide",
                'q' => "model",
                'r' => "realia",
                's' => "slide",
                't' => "transparency",
                'v' => "videorecording",
                'w' => "toy",
                _ if self.has_007('a', Some('q')) => "model",
                _ => "",
            };
            if !term.is_empty() {
                terms.push(term);
            }
        }
        if matches!(
            m,
            Some(Material::Book | Material::Computer | Material::Map | Material::Visual)
        ) && matches!(
            at(28),
            'a' | 'c' | 'f' | 'i' | 'l' | 'm' | 'o' | 's' | 'u' | 'z'
        ) {
            terms.push("government publication");
        }
        terms
    }

    /// The genres of 047, 336, and 655.
    fn field_genres(&self, out: &mut Vec<Element>) {
        for l in self.each(&["047"]) {
            let f = l.field;
            let mut genre = Element::new("genre");
            match (f.indicator2, values(f, '2').next()) {
                (' ', _) => genre.set_attr("authority", "marcmuscomp"),
                ('7', Some(source)) => genre.set_attr("authority", source),
                ('7', None) => {},
                _ => genre.set_attr("authority", "marcgt"),
            }
            genre.set_attr("type", "musical composition");
            genre.text = select_with(f, "abcdef", "-");
            out.push(l.mark(genre));
        }
        for l in self.each(&["336"]) {
            let mut genre = Element::text("genre", select_with(l.field, "a", "-"));
            if let Some(uri) = value_uri(l.field) {
                genre.set_attr("valueURI", uri);
            }
            if let Some(source) = values(l.field, '2').next() {
                genre.set_attr("authority", source);
            }
            out.push(l.mark(genre));
        }
        for l in self.each(&["655"]) {
            let f = l.field;
            let mut genre = Element::text("genre", select_with(f, "abvxyz", "-"));
            if let Some(uri) = value_uri(f) {
                genre.set_attr("valueURI", uri);
            }
            let authority = values(f, '2').next().or_else(|| {
                GENRE_AUTHORITIES
                    .iter()
                    .find(|(ind, _)| *ind == f.indicator2)
                    .map(|(_, name)| *name)
            });
            if let Some(authority) = authority {
                genre.set_attr("authority", authority);
            }
            out.push(l.mark(genre));
        }
    }
}

// ---------------------------------------------------------------------------
// originInfo
// ---------------------------------------------------------------------------

/// The 008/18 frequency terms of a continuing resource.
const FREQUENCIES: [(char, &str); 18] = [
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

/// The 264 events by second indicator: `eventType`, the agent's role, and
/// the date element (with its `type`, if any).
const EVENTS_264: [(char, &str, Option<&str>, &str, Option<&str>); 4] = [
    ('0', "production", None, "dateOther", Some("production")),
    ('1', "publication", Some("publisher"), "dateIssued", None),
    (
        '2',
        "distribution",
        Some("distributor"),
        "dateOther",
        Some("distribution"),
    ),
    (
        '3',
        "manufacture",
        Some("manufacturer"),
        "dateOther",
        Some("manufacture"),
    ),
];

fn place_text(text: &str) -> Element {
    Element::new("place").child(Element::text("placeTerm", text).attr("type", "text"))
}

fn agent(name: &str, role: Option<&str>) -> Element {
    let mut agent = Element::new("agent").child(Element::text("namePart", name));
    if let Some(role) = role {
        agent.push(Element::new("role").child(Element::text("roleTerm", role)));
    }
    agent
}

/// Strip trailing `:,;/` and spaces, keeping a final period, as the
/// stylesheet does for 260 `$b` and `$f`.
fn chop_agent(text: &str) -> &str {
    text.trim_end_matches(|c| ":,;/ ".contains(c))
}

impl Writer<'_> {
    /// An `issuance` with the first `$a` of each 334 (mode of issuance),
    /// which every originInfo element of the record carries.
    fn issuance_334(&self) -> Vec<Element> {
        self.each(&["334"])
            .filter(|l| !l.is_880())
            .filter_map(|l| values(l.field, 'a').next())
            .map(|a| Element::text("issuance", a))
            .collect()
    }

    /// The originInfo content every originInfo element of the record
    /// repeats: the 008 place, dates, and frequency, and the leader/07
    /// issuance.
    fn origin_shared(&self) -> Vec<Element> {
        let mut out = Vec::new();
        let place = self.f008(15, 18);
        let place = place.trim();
        if !place.replace('|', "").is_empty() {
            out.push(
                Element::new("place").child(
                    Element::text("placeTerm", place)
                        .attr("type", "code")
                        .attr("authority", "marccountry"),
                ),
            );
        }
        let date_type = self.f008(6, 7);
        let date1 = self.f008(7, 11);
        let date1 = date1.trim();
        let date2 = self.f008(11, 15);
        let date2 = date2.trim();
        let marc_date = |name: &str, text: &str| Element::text(name, text).attr("encoding", "marc");
        match date_type.as_str() {
            "e" | "p" | "r" | "s" | "t" if !date1.is_empty() => {
                let name = if self.manuscript() {
                    "dateCreated"
                } else {
                    "dateIssued"
                };
                out.push(marc_date(name, date1));
            },
            "c" | "d" | "i" | "k" | "m" | "u" => {
                if !date1.is_empty() {
                    out.push(marc_date("dateIssued", date1).attr("point", "start"));
                }
                if !date2.is_empty() {
                    out.push(marc_date("dateIssued", date2).attr("point", "end"));
                }
            },
            "q" => {
                if !date1.is_empty() {
                    out.push(
                        marc_date("dateIssued", date1)
                            .attr("point", "start")
                            .attr("qualifier", "questionable"),
                    );
                }
                if !date2.is_empty() {
                    out.push(
                        marc_date("dateIssued", date2)
                            .attr("point", "end")
                            .attr("qualifier", "questionable"),
                    );
                }
            },
            _ => {},
        }
        if date_type == "t" && !date2.is_empty() {
            out.push(marc_date("copyrightDate", date2));
        }
        let issuance = match self.leader7 {
            'a' | 'c' | 'd' | 'm' => "monographic",
            'b' | 's' => "serial",
            'i' => "integrating resource",
            _ => "",
        };
        if !issuance.is_empty() {
            out.push(Element::text("issuance", issuance));
            out.extend(self.issuance_334());
        }
        if self.material == Some(Material::Serial) {
            let code = self.f008_at(18);
            if let Some((_, term)) = FREQUENCIES.iter().find(|(c, _)| *c == code) {
                out.push(Element::text("frequency", *term).attr("authority", "marcfrequency"));
            }
        }
        out
    }

    /// The originInfo content of one 044, 250, 260, 310, or 321 field.
    fn origin_content(&self, l: &Linked<'_>, out: &mut Element) {
        let f = l.field;
        match l.tag {
            "044" => {
                for c in values(f, 'c') {
                    out.push(
                        Element::new("place").child(
                            Element::text("placeTerm", chop_front(chop(c)))
                                .attr("type", "code")
                                .attr("authority", "iso3166"),
                        ),
                    );
                }
            },
            "260" => {
                for a in values(f, 'a') {
                    out.push(place_text(chop_front(chop(a))));
                }
                for b in values(f, 'b') {
                    out.push(agent(chop_agent(b), None));
                }
                for manufacturer in values(f, 'f') {
                    out.push(agent(chop_agent(manufacturer), Some("manufacturer")));
                }
                let date = if self.manuscript() {
                    "dateCreated"
                } else {
                    "dateIssued"
                };
                for c in values(f, 'c') {
                    out.push_text(date, chop(c));
                }
                for g in values(f, 'g') {
                    out.push(Element::text("dateOther", g).attr("type", "manufacture"));
                }
            },
            "250" => {
                for a in values(f, 'a') {
                    out.push_text("edition", a);
                }
            },
            _ => out.push_text("frequency", &select(f, "ab")),
        }
    }

    fn origin_info(&self, out: &mut Vec<Element>) {
        const TAGS: [&str; 5] = ["044", "260", "250", "310", "321"];
        let shared = self.origin_shared();
        let with_shared = || Element {
            name: "originInfo".to_string(),
            children: shared.clone(),
            ..Element::default()
        };
        let regular: Vec<&Linked<'_>> = TAGS
            .iter()
            .flat_map(|t| self.each_tag(t))
            .filter(|l| !l.is_880())
            .collect();
        let (linked, unlinked): (Vec<_>, Vec<_>) =
            regular.into_iter().partition(|l| l.group.is_some());
        for l in &linked {
            let mut origin = with_shared();
            self.origin_content(l, &mut origin);
            out.push(l.mark(origin));
        }
        let dates = self.record.get_control_field("008").is_some()
            || self.each(&["046", "033"]).next().is_some();
        if !unlinked.is_empty() || (linked.is_empty() && dates) {
            let mut origin = with_shared();
            for l in &unlinked {
                self.origin_content(l, &mut origin);
            }
            out.push(origin);
        }
        for l in self.each(&TAGS).filter(|l| l.is_880()) {
            let mut origin = with_shared();
            self.origin_content(l, &mut origin);
            out.push(l.mark(origin));
        }

        for l in self.each(&["264"]) {
            let f = l.field;
            let Some(&(_, event, role, date_name, date_type)) =
                EVENTS_264.iter().find(|e| e.0 == f.indicator2)
            else {
                if f.indicator2 == '4'
                    && let Some(c) = values(f, 'c').next()
                {
                    let origin =
                        Element::new("originInfo").child(Element::text("copyrightDate", c));
                    out.push(l.mark(origin));
                }
                continue;
            };
            let mut origin = Element::new("originInfo").attr("eventType", event);
            let subfields = &f.subfields;
            if values(f, 'a').count() > 1 {
                for (i, sf) in subfields.iter().enumerate().filter(|(_, s)| s.code == 'a') {
                    origin.push(place_text(&sf.value));
                    if let Some(b) = subfields[i + 1..].iter().find(|s| s.code == 'b') {
                        origin.push(agent(&b.value, role));
                    }
                }
            } else {
                if let Some(a) = values(f, 'a').next() {
                    origin.push(place_text(a));
                }
                for b in values(f, 'b') {
                    origin.push(agent(b, role));
                }
            }
            if let Some(c) = values(f, 'c').next() {
                let mut date = Element::text(date_name, c);
                if let Some(kind) = date_type {
                    date.set_attr("type", kind);
                }
                origin.push(date);
            }
            for issuance in self.issuance_334() {
                origin.push(issuance);
            }
            out.push(l.mark(origin));
        }
    }

    // -----------------------------------------------------------------------
    // language
    // -----------------------------------------------------------------------

    fn language(&self, out: &mut Vec<Element>) {
        let lang008 = self.f008(35, 38);
        let lang008 = lang008.trim();
        let mut written: Vec<(char, String)> = Vec::new();
        if !lang008.replace(['|', '#'], "").is_empty() {
            out.push(language_element(None, lang008, "iso639-2b"));
            written.push(('a', lang008.to_string()));
        }
        for l in self.each(&["041"]) {
            let f = l.field;
            let source = values(f, '2').next();
            for sf in f.subfields.iter().filter(|s| "abdefghj".contains(s.code)) {
                let codes: Vec<String> = match source {
                    Some(_) => vec![sf.value.clone()],
                    None => sf
                        .value
                        .chars()
                        .collect::<Vec<_>>()
                        .chunks(3)
                        .map(|c| c.iter().collect())
                        .collect(),
                };
                for code in codes {
                    if code.trim().is_empty() || written.contains(&(sf.code, code.clone())) {
                        continue;
                    }
                    out.push(l.mark(language_element(
                        Some(sf.code),
                        &code,
                        source.unwrap_or("iso639-2b"),
                    )));
                    written.push((sf.code, code));
                }
            }
        }
    }
}

/// A `language` element with one `languageTerm`; `subfield` gives the
/// `objectPart` of an 041 code other than `$a`.
fn language_element(subfield: Option<char>, code: &str, authority: &str) -> Element {
    let mut language = Element::new("language");
    if let Some(part) = subfield.and_then(|c| {
        super::LANGUAGE_PARTS
            .iter()
            .find(|(code, _)| *code == c)
            .map(|(_, part)| *part)
    }) {
        language.set_attr("objectPart", part);
    }
    language.child(
        Element::text("languageTerm", code)
            .attr("authority", authority)
            .attr("type", "code"),
    )
}

// ---------------------------------------------------------------------------
// physicalDescription
// ---------------------------------------------------------------------------

/// The text of a general material designation (`$h`) without its square
/// brackets and the ISBD punctuation that follows them, such as the ` =`
/// before a parallel title.
pub(super) fn chop_brackets(text: &str) -> &str {
    let text = chop(text);
    match text.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(inner),
        None => text,
    }
}

impl Writer<'_> {
    fn marc_form(&self) -> Option<&'static str> {
        let m = self.material;
        let check23 = matches!(
            m,
            Some(Material::Book | Material::Music | Material::Serial | Material::Mixed)
        );
        let check29 = matches!(m, Some(Material::Map | Material::Visual));
        let f23 = self.f008_at(23);
        let f29 = self.f008_at(29);
        let coded = |c| (check23 && f23 == c) || (check29 && f29 == c);
        if coded('f') {
            Some("braille")
        } else if (f23 == ' ' && matches!(self.leader6, 'c' | 'd'))
            || (matches!(m, Some(Material::Book | Material::Serial)) && matches!(f23, ' ' | 'r'))
        {
            Some("print")
        } else if self.leader6 == 'm' || coded('s') {
            Some("electronic")
        } else if self.leader6 == 'o' {
            Some("kit")
        } else if coded('b') {
            Some("microfiche")
        } else if coded('a') {
            Some("microfilm")
        } else {
            None
        }
    }

    /// The physicalDescription content of one field.
    fn physical_content(l: &Linked<'_>, out: &mut Element) {
        let f = l.field;
        match l.tag {
            "130" | "240" | "242" | "245" | "246" | "730" => {
                for h in values(f, 'h') {
                    out.push(Element::text("form", chop_brackets(h)).attr("authority", "gmd"));
                }
            },
            "256" => {
                for a in values(f, 'a') {
                    out.push_text("form", a);
                }
            },
            "337" | "338" => {
                let kind = if l.tag == "337" { "media" } else { "carrier" };
                for a in values(f, 'a') {
                    let mut form = Element::text("form", a).attr("type", kind);
                    if let Some(source) = values(f, '2').next() {
                        form.set_attr("authority", source);
                    }
                    if let Some(uri) = value_uri(f) {
                        form.set_attr("valueURI", uri);
                    }
                    out.push(form);
                }
            },
            "856" => {
                for q in values(f, 'q').filter(|q| q.chars().count() > 1) {
                    out.push_text("internetMediaType", q);
                }
            },
            _ => {
                let mut extent = Element::text("extent", select(f, "abce3g"));
                if has(f, "f") {
                    extent.set_attr("unit", select(f, "f"));
                }
                out.push(extent);
            },
        }
    }

    fn physical_description(&self, out: &mut Vec<Element>) {
        const TAGS: [&str; 10] = [
            "130", "240", "242", "245", "246", "730", "256", "337", "338", "856",
        ];
        let mut description = Element::new("physicalDescription");
        if let Some(form) = self.marc_form() {
            description.push(Element::text("form", form).attr("authority", "marcform"));
        }
        let fields: Vec<&Linked<'_>> = self
            .fields
            .iter()
            .filter(|l| TAGS.contains(&l.tag) && !l.is_880())
            .collect();
        for l in fields.iter().filter(|l| l.tag != "856") {
            Self::physical_content(l, &mut description);
        }
        for l in fields
            .iter()
            .filter(|l| l.tag == "856" && l.field.indicator2 != '2')
        {
            Self::physical_content(l, &mut description);
        }
        for l in self.each(&["300"]).filter(|l| !l.is_880()) {
            Self::physical_content(l, &mut description);
        }
        for l in self.each(&["351"]).filter(|l| !l.is_880()) {
            let f = l.field;
            let mut text = String::new();
            for part in values(f, '3') {
                text.push_str(part);
                text.push_str(": ");
            }
            text.push_str(&select(f, "abc"));
            description.push(Element::text("note", text).attr("type", "arrangement"));
        }
        if !description.is_empty() {
            out.push(description);
        }
        for l in self
            .each(&["300", "256", "337", "338"])
            .filter(|l| l.is_880())
        {
            let mut description = Element::new("physicalDescription");
            Self::physical_content(l, &mut description);
            out.push(l.mark(description));
        }
    }

    // -----------------------------------------------------------------------
    // abstract, tableOfContents, targetAudience, accessCondition, note
    // -----------------------------------------------------------------------

    fn abstracts_and_notes(&self, out: &mut Vec<Element>) {
        for l in self.each(&["520"]) {
            let f = l.field;
            let mut element = Element::text("abstract", select(f, "abc"));
            if let Some((_, kind)) = ABSTRACT_TYPES.iter().find(|(i, _)| *i == f.indicator1) {
                element.set_attr("type", *kind);
            } else if f.indicator1 != '8' {
                element.set_attr("type", "Summary");
            }
            set_xlink_u0(&mut element, f);
            out.push(l.mark(element));
        }
        for l in self.each(&["505"]) {
            let f = l.field;
            let mut element = Element::text("tableOfContents", select(f, "agrt"));
            if let Some((_, kind)) = TOC_TYPES.iter().find(|(i, _)| *i == f.indicator1) {
                element.set_attr("type", *kind);
            }
            set_xlink_u0(&mut element, f);
            out.push(l.mark(element));
        }
        for l in self.each(&["521"]) {
            let f = l.field;
            let mut element = Element::text("targetAudience", select(f, "ab"));
            if let Some((_, label)) = AUDIENCE_LABELS.iter().find(|(i, _)| *i == f.indicator1) {
                element.set_attr("displayLabel", *label);
            }
            out.push(l.mark(element));
        }
        for (tag, kind, codes) in [
            ("506", "restriction on access", "abcd35"),
            ("540", "use and reproduction", "abcde35"),
        ] {
            for l in self.each(&[tag]) {
                let f = l.field;
                let mut element =
                    Element::text("accessCondition", select(f, codes)).attr("type", kind);
                if let Some(source) = values(f, '2').next() {
                    element.set_attr("authority", source);
                }
                if let Some(uri) = values(f, 'u').next() {
                    element.set_attr("valueURI", uri);
                }
                out.push(l.mark(element));
            }
        }
        if matches!(
            self.material,
            Some(Material::Book | Material::Computer | Material::Music | Material::Visual)
        ) {
            let term = match self.f008_at(22) {
                'd' => "adolescent",
                'e' => "adult",
                'g' => "general",
                'b' | 'c' | 'j' => "juvenile",
                'a' => "preschool",
                'f' => "specialized",
                _ => "",
            };
            if !term.is_empty() {
                out.push(Element::text("targetAudience", term).attr("authority", "marctarget"));
            }
        }

        for l in self.each(&["245"]).filter(|l| has(l.field, "c")) {
            let note = Element::text("note", select(l.field, "c"))
                .attr("type", "statement of responsibility");
            out.push(l.mark(note));
        }
        for (tag, kind, excluded) in NOTE_TYPES {
            for l in self.each(&[tag]) {
                out.push(l.mark(note(l.field, kind, excluded)));
            }
        }
        for l in self
            .fields
            .iter()
            .filter(|l| UNTYPED_NOTES.contains(&l.tag))
        {
            out.push(l.mark(note(l.field, "", "68")));
        }
    }
}

/// The 5XX notes written without a `type`, other than 500.
pub(super) const UNTYPED_NOTES: [&str; 20] = [
    "501", "507", "513", "514", "516", "522", "525", "526", "544", "547", "550", "552", "555",
    "556", "565", "567", "580", "584", "586", "588",
];

/// The 521 `displayLabel` by first indicator.
pub(super) const AUDIENCE_LABELS: [(char, &str); 6] = [
    (' ', "Audience"),
    ('0', "Reading grade level"),
    ('1', "Interest age level"),
    ('2', "Interest grade level"),
    ('3', "Special audience characteristics"),
    ('4', "Motivation or interest level"),
];

/// A note: every subfield except those in `excluded`, joined with spaces.
fn note(field: &Field, kind: &str, excluded: &str) -> Element {
    let text = field
        .subfields
        .iter()
        .filter(|s| !excluded.contains(s.code))
        .map(|s| s.value.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut element = Element::text("note", text);
    if !kind.is_empty() {
        element.set_attr("type", kind);
    }
    set_xlink_u0(&mut element, field);
    element
}

// ---------------------------------------------------------------------------
// subject
// ---------------------------------------------------------------------------

/// The `authority` of a subject by its second indicator, or `$2` for
/// second indicator 7.
fn subject_authority(field: &Field) -> Option<&str> {
    if field.indicator2 == '7' {
        return values(field, '2').next();
    }
    SUBJECT_AUTHORITIES
        .iter()
        .find(|(ind, _)| *ind == field.indicator2)
        .map(|(_, name)| *name)
}

fn subject_element(field: &Field) -> Element {
    let mut subject = Element::new("subject");
    if let Some(authority) = subject_authority(field) {
        subject.set_attr("authority", authority);
    }
    subject
}

/// The subdivisions `$v`, `$x`, `$y`, `$z`, in field order.
fn push_subdivisions(subject: &mut Element, field: &Field) {
    for sf in &field.subfields {
        let name = match sf.code {
            'v' => "genre",
            'x' => "topic",
            'y' => "temporal",
            'z' => "geographic",
            _ => continue,
        };
        push_chopped(subject, name, &sf.value);
    }
}

/// The `titleInfo` of a name/title subject (X00, X10, X11 with `$t`).
fn push_subject_title(subject: &mut Element, field: &Field, codes: &str) {
    if has(field, "t") {
        let mut ti = Element::new("titleInfo");
        push_chopped(&mut ti, "title", &select(field, codes));
        push_part(&mut ti, field.tag.as_str(), field);
        subject.push(ti);
    }
}

impl Writer<'_> {
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per subject field
    fn subjects(&self, out: &mut Vec<Element>) {
        for l in self.each(&["043"]) {
            let f = l.field;
            let mut subject = Element::new("subject");
            for (i, sf) in f.subfields.iter().enumerate() {
                let authority = match sf.code {
                    'a' => Some("marcgac"),
                    'c' => Some("iso3166"),
                    'b' => f.subfields[i + 1..]
                        .iter()
                        .find(|s| s.code == '2')
                        .map(|s| s.value.as_str()),
                    _ => continue,
                };
                let mut code = Element::text("geographicCode", sf.value.as_str());
                if let Some(authority) = authority {
                    code.set_attr("authority", authority);
                }
                subject.push(code);
            }
            if !subject.is_empty() {
                out.push(l.mark(subject));
            }
        }
        for l in self.each(&["600"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            subject.push(with_value_uri(personal_name(f), f));
            push_subject_title(&mut subject, f, "t");
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["610"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            subject.push(with_value_uri(corporate_name(f, "cdnp"), f));
            push_subject_title(&mut subject, f, "t");
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["611"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            let mut name = Element::new("name").attr("type", "conference");
            name.push_text("namePart", &select(f, "abcdeqnp"));
            push_roles(&mut name, f, 'j');
            subject.push(with_value_uri(name, f));
            push_subject_title(&mut subject, f, "tpn");
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["630"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            set_xlink_0(&mut subject, f);
            let mut ti = Element::new("titleInfo");
            push_chopped(&mut ti, "title", &select(f, "adfhklort"));
            push_part(&mut ti, l.tag, f);
            subject.push(ti);
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["648"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            if subject.get("authority").is_none()
                && let Some(source) = values(f, '2').next()
            {
                subject.set_attr("authority", source);
            }
            set_xlink_u0(&mut subject, f);
            push_chopped(&mut subject, "temporal", &select(f, "abcd"));
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["650"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            set_xlink_0(&mut subject, f);
            push_chopped(&mut subject, "topic", &select(f, "abcd"));
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["651"]) {
            let f = l.field;
            let mut subject = subject_element(f);
            set_xlink_0(&mut subject, f);
            for a in values(f, 'a') {
                push_chopped(&mut subject, "geographic", a);
            }
            push_subdivisions(&mut subject, f);
            out.push(l.mark(subject));
        }
        for l in self.each(&["653"]) {
            let f = l.field;
            let mut subject = Element::new("subject");
            for a in values(f, 'a') {
                let element = match f.indicator2 {
                    ' ' | '0' => Element::text("topic", a),
                    '1' | '2' | '3' => {
                        let kind = match f.indicator2 {
                            '1' => "personal",
                            '2' => "corporate",
                            _ => "conference",
                        };
                        Element::new("name")
                            .attr("type", kind)
                            .child(Element::text("namePart", a))
                    },
                    '4' => Element::text("temporal", a),
                    '5' => Element::text("geographic", a),
                    '6' => Element::text("genre", a),
                    _ => continue,
                };
                subject.push(element);
            }
            if !subject.is_empty() {
                out.push(l.mark(subject));
            }
        }
    }

    // -----------------------------------------------------------------------
    // classification
    // -----------------------------------------------------------------------

    fn classification(&self, out: &mut Vec<Element>) {
        let class = |authority: &str, text: String| {
            Element::text("classification", text).attr("authority", authority)
        };
        for l in self.each(&["050"]) {
            let f = l.field;
            let subfields = &f.subfields;
            let label = values(f, '3').next();
            for (i, sf) in subfields.iter().enumerate() {
                let text = match sf.code {
                    'b' => {
                        let a = subfields[..i].iter().rev().find(|s| s.code == 'a');
                        match a {
                            Some(a) => format!("{} {}", a.value, sf.value),
                            None => format!(" {}", sf.value),
                        }
                    },
                    'a' if !subfields[i + 1..].iter().any(|s| s.code == 'b') => sf.value.clone(),
                    _ => continue,
                };
                let mut element = class("lcc", text);
                if let Some(label) = label {
                    element.set_attr("displayLabel", label);
                }
                out.push(l.mark(element));
            }
        }
        for l in self.each(&["060"]) {
            out.push(l.mark(class("nlm", select(l.field, "ab"))));
        }
        for l in self.each(&["080"]) {
            out.push(l.mark(class("udc", select(l.field, "abx"))));
        }
        for l in self.each(&["082"]) {
            let mut element = class("ddc", select(l.field, "ab"));
            if let Some(edition) = values(l.field, '2').next() {
                element.set_attr("edition", edition);
            }
            out.push(l.mark(element));
        }
        for l in self.each(&["084"]) {
            let mut element = Element::text("classification", select(l.field, "ab"));
            if let Some(source) = values(l.field, '2').next() {
                element.set_attr("authority", source);
            }
            out.push(l.mark(element));
        }
        for l in self.each(&["086"]) {
            let f = l.field;
            let Some(a) = values(f, 'a').next() else {
                continue;
            };
            let mut element = Element::text("classification", a);
            let authority = match f.indicator1 {
                '0' => Some("sudocs"),
                '1' => Some("candoc"),
                _ => values(f, '2').next(),
            };
            if let Some(authority) = authority {
                element.set_attr("authority", authority);
            }
            out.push(l.mark(element));
        }
    }

    // -----------------------------------------------------------------------
    // location
    // -----------------------------------------------------------------------

    fn locations(&self, out: &mut Vec<Element>) {
        for l in self.each(&["852"]) {
            let f = l.field;
            let mut location = Element::new("location");
            if has(f, "abe") {
                location.push_text("physicalLocation", &select(f, "abe"));
            }
            for u in values(f, 'u') {
                location.push(Element::text("physicalLocation", u).attr("xlink:href", u));
            }
            if has(f, "hijklmt") {
                location.push_text("shelfLocator", &select(f, "hijklmt"));
            }
            if has(f, "pt") {
                let mut copy = Element::new("copyInformation");
                for sf in f
                    .subfields
                    .iter()
                    .filter(|s| s.code == 'p' || s.code == 't')
                {
                    let mut id = Element::text("itemIdentifier", sf.value.as_str());
                    if sf.code == 't' {
                        id.set_attr("type", "copy number");
                    }
                    copy.push(id);
                }
                location.push(Element::new("holdingSimple").child(copy));
            }
            if !location.is_empty() {
                out.push(l.mark(location));
            }
        }
        let first_with = |ind2: char| {
            self.each(&["856"])
                .position(|l| !l.is_880() && l.field.indicator2 == ind2)
        };
        let first_0 = first_with('0');
        let first_1 = first_with('1');
        for (i, l) in self.each(&["856"]).enumerate() {
            let f = l.field;
            let Some(u) = values(f, 'u').next() else {
                continue;
            };
            if f.indicator2 == '2' {
                continue;
            }
            let mut url = Element::text("url", u).attr("displayLabel", "electronic resource");
            let primary = match f.indicator2 {
                '0' => first_0 == Some(i),
                '1' => first_0.is_none() && first_1 == Some(i),
                _ => first_0.is_none() && first_1.is_none() && i == 0,
            };
            if primary && !l.is_880() {
                url.set_attr("usage", "primary display");
            }
            if has(f, "y3") {
                url.set_attr("displayLabel", select(f, "y3"));
            }
            if has(f, "z") {
                url.set_attr("note", select(f, "z"));
            }
            out.push(l.mark(Element::new("location").child(url)));
        }
    }
}

// ---------------------------------------------------------------------------
// relatedItem
// ---------------------------------------------------------------------------

/// The `relatedItem` type of a 76X–78X linking entry.
pub(super) fn linking_entry_type(tag: &str, ind2: char) -> Option<&'static str> {
    match tag {
        "760" | "762" => Some("series"),
        "770" | "774" => Some("constituent"),
        "765" | "767" => Some("otherVersion"),
        "775" if ind2 == ' ' => Some("otherVersion"),
        "772" | "773" => Some("host"),
        "776" => Some("otherFormat"),
        "780" => Some("preceding"),
        "785" => Some("succeeding"),
        "786" => Some("original"),
        _ => None,
    }
}

/// The 76X–78X linking-entry tags.
pub(super) const LINKING_ENTRIES: [&str; 15] = [
    "760", "762", "765", "767", "770", "772", "773", "774", "775", "776", "777", "780", "785",
    "786", "787",
];

fn related(kind: Option<&str>) -> Element {
    let mut item = Element::new("relatedItem");
    if let Some(kind) = kind {
        item.set_attr("type", kind);
    }
    item
}

fn push_related_forms(item: &mut Element, field: &Field) {
    for h in values(field, 'h') {
        item.push(Element::new("physicalDescription").child(Element::text("form", h)));
    }
}

fn push_identifiers(item: &mut Element, field: &Field, code: char, kind: Option<&str>) {
    for value in values(field, code) {
        let mut id = Element::text("identifier", value);
        if let Some(kind) = kind {
            id.set_attr("type", kind);
        }
        item.push(id);
    }
}

/// The series or related-work name of an X00, X10, or X11 field with `$t`.
fn related_name(tag: &str, field: &Field) -> Element {
    match &tag[1..] {
        "00" => {
            let mut name = Element::new("name").attr("type", "personal");
            name.push_text("namePart", &special(field, "aq", 't', "g", ""));
            if has(field, "bc") {
                name.push(
                    Element::text("namePart", select(field, "bc")).attr("type", "termsOfAddress"),
                );
            }
            for date in values(field, 'd') {
                name.push(chopped("namePart", date).attr("type", "date"));
            }
            push_roles(&mut name, field, 'e');
            name
        },
        "10" => {
            let mut name = Element::new("name").attr("type", "corporate");
            for a in values(field, 'a') {
                name.push_text("namePart", a);
            }
            for b in values(field, 'b') {
                name.push_text("namePart", b);
            }
            name.push_text("namePart", &special(field, "c", 't', "dgn", ""));
            push_roles(&mut name, field, 'e');
            name
        },
        _ => {
            let mut name = Element::new("name").attr("type", "conference");
            name.push_text("namePart", &special(field, "aqdc", 't', "gn", ""));
            push_roles(&mut name, field, 'j');
            name
        },
    }
}

/// The title of an X00, X10, or X11 field with `$t`.
fn related_name_title(tag: &str, field: &Field) -> Element {
    let mut ti = Element::new("titleInfo");
    let kind = &tag[1..];
    let (title_codes, after) = match kind {
        "00" => (
            if tag == "700" {
                "tfklmorsv"
            } else {
                "tfklmors"
            },
            "g",
        ),
        "10" => ("tfklmors", "dg"),
        _ => ("tfkls", "g"),
    };
    push_chopped(
        &mut ti,
        "title",
        &special(field, title_codes, 't', "", after),
    );
    if tag == "700" {
        push_part(&mut ti, tag, field);
        return ti;
    }
    if kind == "00" {
        for n in values(field, 'n') {
            push_chopped(&mut ti, "partNumber", n);
        }
    } else {
        push_chopped(&mut ti, "partNumber", &select(field, "n"));
    }
    if tag.starts_with('8') {
        for v in values(field, 'v') {
            push_chopped(&mut ti, "partNumber", v);
        }
    }
    for p in values(field, 'p') {
        push_chopped(&mut ti, "partName", p);
    }
    ti
}

impl Writer<'_> {
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per related item field
    fn related_items(&self, out: &mut Vec<Element>) {
        for l in self
            .each(&["490", "440"])
            .filter(|l| matches!(l.field.indicator1, '0' | ' ') || l.tag == "440")
        {
            let f = l.field;
            let mut ti = Element::new("titleInfo");
            push_chopped(&mut ti, "title", &select(f, "a"));
            if has(f, "v") {
                push_chopped(&mut ti, "partNumber", &select(f, "v"));
            }
            out.push(l.mark(related(Some("series")).child(ti)));
        }
        for l in self.each(&["510"]) {
            let f = l.field;
            let mut item = related(Some("isReferencedBy"));
            for a in values(f, 'a') {
                item.push(Element::new("titleInfo").child(Element::text("title", a)));
            }
            for b in values(f, 'b') {
                item.push(
                    Element::new("originInfo")
                        .child(Element::text("dateOther", b).attr("type", "coverage")),
                );
            }
            if has(f, "c") {
                item.push(
                    Element::new("part").child(
                        Element::new("detail")
                            .attr("type", "part")
                            .child(chopped("number", &select(f, "c"))),
                    ),
                );
            }
            if let Some(x) = values(f, 'x').next() {
                item.push(Element::text("identifier", x).attr("type", "issn"));
            }
            out.push(l.mark(item));
        }
        for l in self.each(&["534"]) {
            let f = l.field;
            let mut item = related(Some("original"));
            for t in values(f, 't') {
                item.push(Element::new("titleInfo").child(chopped("title", t)));
            }
            for a in values(f, 'a') {
                item.push(Element::new("name").child(Element::text("namePart", a)));
            }
            if has(f, "bc") {
                let mut origin = Element::new("originInfo");
                for c in values(f, 'c') {
                    origin.push_text("publisher", c);
                }
                for b in values(f, 'b') {
                    origin.push_text("edition", b);
                }
                item.push(origin);
            }
            push_identifiers(&mut item, f, 'x', Some("issn"));
            push_identifiers(&mut item, f, 'z', Some("isbn"));
            for n in values(f, 'n') {
                item.push_text("note", n);
            }
            for c in values(f, 'c') {
                item.push(Element::text("note", c).attr("type", "publication information"));
            }
            out.push(l.mark(item));
        }
        for l in self
            .each(&["700", "710", "711"])
            .filter(|l| has(l.field, "t"))
        {
            let f = l.field;
            let mut item = related((f.indicator2 == '2').then_some("constituent"));
            if let Some(i) = values(f, 'i').next() {
                item.set_attr("otherType", i);
            }
            item.push(related_name_title(l.tag, f));
            item.push(related_name(l.tag, f));
            push_related_forms(&mut item, f);
            push_identifiers(&mut item, f, 'x', Some("issn"));
            out.push(l.mark(item));
        }
        for l in self
            .each(&["730", "740"])
            .filter(|l| l.field.indicator2 == '2')
        {
            let f = l.field;
            let mut item = related(Some("constituent"));
            if let Some(i) = values(f, 'i').next() {
                item.set_attr("otherType", i);
            }
            let mut ti = Element::new("titleInfo");
            if l.tag == "730" {
                push_chopped(&mut ti, "title", &select(f, "adfgklmorst"));
            } else if let Some(a) = values(f, 'a').next() {
                push_chopped(&mut ti, "title", a);
            }
            push_part(&mut ti, l.tag, f);
            item.push(ti);
            push_related_forms(&mut item, f);
            if l.tag == "730" {
                push_identifiers(&mut item, f, 'x', Some("issn"));
            }
            out.push(l.mark(item));
        }
        for l in self.each(&LINKING_ENTRIES) {
            out.push(l.mark(linking_entry(l.tag, l.field)));
        }
        for l in self.each(&["800", "810", "811", "830"]) {
            let f = l.field;
            let mut item = related(Some("series"));
            set_xlink_0(&mut item, f);
            if l.tag == "830" {
                let mut ti = Element::new("titleInfo");
                push_chopped(&mut ti, "title", &select(f, "adfgklmors"));
                if has(f, "v") {
                    push_chopped(&mut ti, "partNumber", &select(f, "v"));
                }
                if has(f, "p") {
                    push_chopped(&mut ti, "partName", &select(f, "p"));
                }
                item.push(ti);
            } else {
                item.push(related_name_title(l.tag, f));
                item.push(related_name(l.tag, f));
            }
            push_related_forms(&mut item, f);
            out.push(l.mark(item));
        }
        for l in self.each(&["856"]).filter(|l| l.field.indicator2 == '2') {
            let f = l.field;
            let Some(u) = values(f, 'u').next() else {
                continue;
            };
            let mut url = Element::text("url", u);
            if has(f, "y3") {
                url.set_attr("displayLabel", select(f, "y3"));
            }
            if has(f, "z") {
                url.set_attr("note", select(f, "z"));
            }
            out.push(l.mark(related(None).child(Element::new("location").child(url))));
        }
    }
}

/// A 76X–78X linking entry.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per linking entry subfield
fn linking_entry(tag: &str, f: &Field) -> Element {
    let mut item = related(linking_entry_type(tag, f.indicator2));
    if let Some(i) = values(f, 'i').next() {
        item.set_attr("otherType", i);
        item.set_attr("displayLabel", i);
    } else if let Some(label) = values(f, '3').next() {
        item.set_attr("displayLabel", label);
    }
    for (code, kind) in [
        ('t', None),
        ('p', Some("abbreviated")),
        ('s', Some("uniform")),
    ] {
        for value in values(f, code) {
            let mut ti = Element::new("titleInfo");
            if let Some(kind) = kind {
                ti.set_attr("type", kind);
            }
            push_chopped(&mut ti, "title", value);
            if tag != "773" {
                for g in values(f, 'g') {
                    push_chopped(&mut ti, "partNumber", g);
                }
            }
            item.push(ti);
        }
    }
    if has(f, "bdf") {
        let mut origin = Element::new("originInfo");
        if tag == "775" {
            for place in values(f, 'f') {
                origin.push(
                    Element::new("place").child(
                        chopped("placeTerm", place)
                            .attr("type", "code")
                            .attr("authority", "marcgac"),
                    ),
                );
            }
        }
        for d in values(f, 'd') {
            push_chopped(&mut origin, "publisher", d);
        }
        for b in values(f, 'b') {
            origin.push_text("edition", b);
        }
        if !origin.is_empty() {
            item.push(origin);
        }
    }
    if tag == "775"
        && let Some(e) = values(f, 'e').next()
    {
        item.push(
            Element::new("language").child(
                Element::text("languageTerm", e)
                    .attr("type", "code")
                    .attr("authority", "iso639-2b"),
            ),
        );
    }
    push_related_forms(&mut item, f);
    for n in values(f, 'n') {
        item.push_text("note", n);
    }
    for j in values(f, 'j') {
        item.push(
            Element::new("subject").child(chopped("temporal", j).attr("encoding", "iso8601")),
        );
    }
    push_identifiers(&mut item, f, 'o', None);
    push_identifiers(&mut item, f, 'x', Some("issn"));
    push_identifiers(&mut item, f, 'z', Some("isbn"));
    push_identifiers(&mut item, f, 'w', Some("local"));
    if tag == "773" {
        for g in values(f, 'g') {
            item.push(Element::new("part").child(Element::text("text", g)));
        }
        for q in values(f, 'q') {
            item.push(enumeration_part(q));
        }
    }
    for a in values(f, 'a') {
        item.push(Element::new("name").child(Element::text("namePart", a)));
    }
    item
}

/// A `part` from a 773 `$q` enumeration and first page, written
/// `level1:level2:level3<page`.
fn enumeration_part(q: &str) -> Element {
    let (levels, page) = q.split_once('<').unwrap_or((q, ""));
    let mut part = Element::new("part");
    for (i, number) in levels.splitn(3, ':').enumerate() {
        if !number.is_empty() {
            part.push(
                Element::new("detail")
                    .attr("level", (i + 1).to_string())
                    .child(Element::text("number", number)),
            );
        }
    }
    if !page.is_empty() {
        part.push(
            Element::new("extent")
                .attr("unit", "page")
                .child(Element::text("start", page)),
        );
    }
    part
}

// ---------------------------------------------------------------------------
// identifier and recordInfo
// ---------------------------------------------------------------------------

/// The `type` of a 024 identifier by first indicator.
pub(super) const IDENTIFIER_024_TYPES: [(char, &str); 5] = [
    ('0', "isrc"),
    ('1', "upc"),
    ('2', "ismn"),
    ('3', "ean"),
    ('4', "sici"),
];

/// The `type` of a 028 publisher number by first indicator.
pub(super) const IDENTIFIER_028_TYPES: [(char, &str); 5] = [
    ('0', "issue number"),
    ('1', "matrix number"),
    ('2', "music plate"),
    ('3', "music publisher"),
    ('4', "videorecording identifier"),
];

fn identifier(kind: Option<&str>, value: &str, invalid: bool) -> Element {
    let mut id = Element::text("identifier", value);
    if let Some(kind) = kind {
        id.set_attr("type", kind);
    }
    if invalid {
        id.set_attr("invalid", "yes");
    }
    id
}

impl Writer<'_> {
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)] // one branch per identifier field
    fn identifiers(&self, out: &mut Vec<Element>) {
        let regular = |tag: &'static str| self.each_tag(tag).filter(|l| !l.is_880());
        for l in regular("020") {
            for (code, invalid) in [('a', false), ('z', true)] {
                if let Some(value) = values(l.field, code).next() {
                    out.push(identifier(Some("isbn"), value, invalid));
                }
            }
        }
        for l in regular("024") {
            let f = l.field;
            let kind = match f.indicator1 {
                '7' => values(f, '2').next(),
                ind => IDENTIFIER_024_TYPES
                    .iter()
                    .find(|(i, _)| *i == ind)
                    .map(|(_, kind)| *kind),
            };
            let value = if f.indicator1 == '4' {
                select(f, "ab")
            } else {
                values(f, 'a').next().unwrap_or("").to_string()
            };
            if !value.is_empty() {
                out.push(identifier(kind, &value, false));
            }
            for z in values(f, 'z') {
                out.push(identifier(kind, z, true));
            }
        }
        for l in regular("022") {
            for (code, kind, invalid) in [
                ('a', "issn", false),
                ('z', "issn", true),
                ('y', "issn", true),
                ('l', "issn-l", false),
                ('m', "issn-l", true),
            ] {
                if let Some(value) = values(l.field, code).next() {
                    out.push(identifier(Some(kind), value, invalid));
                }
            }
        }
        for l in regular("010") {
            for (code, invalid) in [('a', false), ('z', true)] {
                if let Some(value) = values(l.field, code).next() {
                    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                    out.push(identifier(Some("lccn"), &value, invalid));
                }
            }
        }
        for l in regular("028") {
            let f = l.field;
            let kind = IDENTIFIER_028_TYPES
                .iter()
                .find(|(i, _)| *i == f.indicator1)
                .map(|(_, kind)| *kind);
            out.push(identifier(kind, &select(f, "ab"), false));
        }
        for l in regular("035") {
            if let Some(a) = values(l.field, 'a').find(|a| a.contains("(OCoLC)")) {
                let value = a.split_once("(OCoLC)").map_or("", |(_, v)| v).trim();
                out.push(identifier(Some("oclc"), value, false));
            }
        }
        for l in regular("037") {
            out.push(identifier(
                Some("stock number"),
                &select(l.field, "ab"),
                false,
            ));
        }
        for l in regular("856") {
            if let Some(handle) = values(l.field, 'u')
                .next()
                .and_then(|u| u.strip_prefix("http://hdl.loc.gov/"))
            {
                out.push(identifier(Some("hdl"), &format!("hdl:{handle}"), false));
            }
        }
    }

    fn record_info(&self, out: &mut Vec<Element>) {
        let mut info = Element::new("recordInfo");
        if self.record.leader.cataloging_form == 'a' {
            info.push_text("descriptionStandard", "aacr");
        }
        for l in self.each(&["040"]).filter(|l| !l.is_880()) {
            if let Some(e) = values(l.field, 'e').next() {
                info.push_text("descriptionStandard", e);
            }
            if let Some(a) = values(l.field, 'a').next() {
                info.push(Element::text("recordContentSource", a).attr("authority", "marcorg"));
            }
        }
        let created = self.f008(0, 6);
        if !created.trim().is_empty() {
            info.push(Element::text("recordCreationDate", created).attr("encoding", "marc"));
        }
        if let Some(id) = self.record.get_control_field("001") {
            let mut element = Element::text("recordIdentifier", id);
            if let Some(source) = self.record.get_control_field("003") {
                element.set_attr("source", source);
            }
            info.push(element);
        }
        if let Some(date) = self.record.get_control_field("005") {
            let date = if date.contains('T') || date.chars().count() <= 8 {
                date.to_string()
            } else {
                let split = date.char_indices().nth(8).map_or(date.len(), |(i, _)| i);
                format!("{}T{}", &date[..split], &date[split..])
            };
            info.push(Element::text("recordChangeDate", date).attr("encoding", "iso8601"));
        }
        info.push_text("recordOrigin", RECORD_ORIGIN);
        for l in self.each(&["040"]).filter(|l| !l.is_880()) {
            for b in values(l.field, 'b') {
                info.push(
                    Element::new("languageOfCataloging").child(
                        Element::text("languageTerm", b)
                            .attr("authority", "iso639-2b")
                            .attr("type", "code"),
                    ),
                );
            }
        }
        out.push(info);
    }
}
