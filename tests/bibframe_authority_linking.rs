//! Authority linking in MARC to BIBFRAME conversion: agents and subjects
//! identified by the URI their `$0`, `$1`, or `$w` names
//! (`BibframeConfig::link_authorities`), following the Library of Congress
//! converter marc2bibframe2, and the `$0`/`$1` the reverse conversion
//! restores from those URIs.

use mrrc::bibframe::{
    BF, BibframeConfig, RDF, RDFS, RdfFormat, RdfGraph, RdfNode, bibframe_to_marc, classes,
    marc_to_bibframe, properties,
};
use mrrc::{Field, Leader, Record};

/// How the converter attaches the node for a field to the graph.
#[derive(Clone, Copy, Debug)]
enum Link {
    /// The `bf:agent` of a contribution (1XX, 7XX, and 8XX series).
    Agent,
    /// A `bf:subject` of the work (6XX).
    Subject,
}

/// Which marc2bibframe2 rule picks the field's URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// Agents, and the people, organizations, and meetings of 600-611.
    Agent,
    /// Places (651).
    Place,
    /// Topics (650) and genre/form terms (655).
    Authority,
    /// Works (630).
    Work,
}

struct Group {
    tag: &'static str,
    ind1: char,
    ind2: char,
    class: &'static str,
    link: Link,
    rule: Rule,
}

const fn group(
    tag: &'static str,
    ind1: char,
    ind2: char,
    class: &'static str,
    link: Link,
    rule: Rule,
) -> Group {
    Group {
        tag,
        ind1,
        ind2,
        class,
        link,
        rule,
    }
}

const GROUPS: &[Group] = &[
    group("100", '1', ' ', classes::PERSON, Link::Agent, Rule::Agent),
    group(
        "110",
        '2',
        ' ',
        classes::ORGANIZATION,
        Link::Agent,
        Rule::Agent,
    ),
    group("111", '2', ' ', classes::MEETING, Link::Agent, Rule::Agent),
    group("700", '1', ' ', classes::PERSON, Link::Agent, Rule::Agent),
    group(
        "710",
        '2',
        ' ',
        classes::ORGANIZATION,
        Link::Agent,
        Rule::Agent,
    ),
    group("711", '2', ' ', classes::MEETING, Link::Agent, Rule::Agent),
    group("800", '1', ' ', classes::PERSON, Link::Agent, Rule::Agent),
    group(
        "810",
        '2',
        ' ',
        classes::ORGANIZATION,
        Link::Agent,
        Rule::Agent,
    ),
    group("811", '2', ' ', classes::MEETING, Link::Agent, Rule::Agent),
    group("600", '1', '0', classes::PERSON, Link::Subject, Rule::Agent),
    group(
        "610",
        '2',
        '0',
        classes::ORGANIZATION,
        Link::Subject,
        Rule::Agent,
    ),
    group(
        "611",
        '2',
        '0',
        classes::MEETING,
        Link::Subject,
        Rule::Agent,
    ),
    group("630", '0', '0', classes::WORK, Link::Subject, Rule::Work),
    group(
        "650",
        ' ',
        '0',
        classes::TOPIC,
        Link::Subject,
        Rule::Authority,
    ),
    group("651", ' ', '0', classes::PLACE, Link::Subject, Rule::Place),
    group(
        "655",
        ' ',
        '7',
        classes::GENRE_FORM,
        Link::Subject,
        Rule::Authority,
    ),
];

const LABEL: &str = "Heading";
const NAMES: &str = "http://id.loc.gov/authorities/names/n2014026339";
const RWO: &str = "http://id.loc.gov/rwo/agents/n2014026339";
const SUBJECTS: &str = "http://id.loc.gov/authorities/subjects/sh2014026339";
const GENRE: &str = "http://id.loc.gov/authorities/genreForms/gf2014026339";
const FAST: &str = "http://id.worldcat.org/fast/01351651";
const GND: &str = "https://d-nb.info/gnd/118540238";
const VIAF: &str = "http://viaf.org/viaf/102333412";
const WIKIDATA: &str = "http://www.wikidata.org/entity/Q7245";

/// A field's identifiers and the node URI each rule gives them.
struct Case {
    ids: &'static [(char, &'static str)],
    agent: Option<&'static str>,
    place: Option<&'static str>,
    authority: Option<&'static str>,
    work: Option<&'static str>,
}

impl Case {
    const fn expected(&self, rule: Rule) -> Option<&'static str> {
        match rule {
            Rule::Agent => self.agent,
            Rule::Place => self.place,
            Rule::Authority => self.authority,
            Rule::Work => self.work,
        }
    }
}

const fn case(
    ids: &'static [(char, &'static str)],
    agent: Option<&'static str>,
    place: Option<&'static str>,
    authority: Option<&'static str>,
    work: Option<&'static str>,
) -> Case {
    Case {
        ids,
        agent,
        place,
        authority,
        work,
    }
}

const CASES: &[Case] = &[
    // An id.loc.gov names $0, in any form, is the real-world object for
    // agents and places, and the authority for topics and works.
    case(
        &[('0', NAMES)],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(NAMES),
    ),
    case(
        &[('0', "https://id.loc.gov/authorities/names/n2014026339")],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(NAMES),
    ),
    case(
        &[('0', "(uri) http://id.loc.gov/authorities/names/n2014026339")],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(NAMES),
    ),
    case(
        &[('0', "(DLC)n2014026339")],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(NAMES),
    ),
    case(
        &[('0', "(DLC)n  2014026339")],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(NAMES),
    ),
    // Subject and genre/form authorities are used as given; a place takes
    // only a real-world object.
    case(
        &[('0', "(DLC)sh 2014026339")],
        Some(SUBJECTS),
        None,
        Some(SUBJECTS),
        Some(SUBJECTS),
    ),
    case(
        &[('0', "https://id.loc.gov/authorities/subjects/sh2014026339")],
        Some(SUBJECTS),
        None,
        Some(SUBJECTS),
        Some(SUBJECTS),
    ),
    case(
        &[('0', "(DLC)gf2014026339")],
        Some(GENRE),
        None,
        Some(GENRE),
        Some(GENRE),
    ),
    // A $1 real-world object, which topics read as its authority.
    case(&[('1', RWO)], Some(RWO), Some(RWO), Some(NAMES), Some(RWO)),
    case(
        &[('1', "https://id.loc.gov/rwo/agents/n2014026339")],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(RWO),
    ),
    case(
        &[('0', NAMES), ('1', RWO)],
        Some(RWO),
        Some(RWO),
        Some(NAMES),
        Some(RWO),
    ),
    // FAST, GND, and other URIs.
    case(
        &[('0', "(OCoLC)fst01351651")],
        Some(FAST),
        None,
        Some(FAST),
        Some(FAST),
    ),
    case(
        &[('0', "(DE-588)118540238.")],
        Some(GND),
        None,
        Some(GND),
        None,
    ),
    case(&[('0', VIAF)], Some(VIAF), None, Some(VIAF), Some(VIAF)),
    case(
        &[('1', WIKIDATA)],
        Some(WIKIDATA),
        Some(WIKIDATA),
        None,
        Some(WIKIDATA),
    ),
    // Once a field has a $1, an agent reads only $1 and a names $0.
    case(
        &[('1', "not a uri"), ('0', "(OCoLC)fst01351651")],
        None,
        None,
        Some(FAST),
        Some(FAST),
    ),
    // No usable identifier.
    case(&[('0', "(OCoLC)12345")], None, None, None, None),
    case(&[('0', "(DLC)dg2015060010")], None, None, None, None),
    case(&[], None, None, None, None),
];

fn record_with(group: &Group, identifiers: &[(char, &str)]) -> Record {
    let leader = Leader::from_bytes(b"00000nam a2200000 i 4500").expect("valid leader");
    let mut record = Record::new(leader);
    record.add_control_field("001", "auth-link");
    let mut title = Field::new("245", '1', '0');
    title.add_subfield_str('a', "Title");
    record.add_field(title);
    let mut field = Field::new(group.tag, group.ind1, group.ind2);
    field.add_subfield_str('a', LABEL);
    for (code, value) in identifiers {
        field.add_subfield_str(*code, value);
    }
    record.add_field(field);
    record
}

fn convert(record: &Record, link_authorities: bool) -> RdfGraph {
    marc_to_bibframe(
        record,
        &BibframeConfig::new().with_authority_linking(link_authorities),
    )
}

/// The node labelled [`LABEL`] with the group's class, checking that it is
/// attached to the graph the way the group's nodes are.
fn heading_node(graph: &RdfGraph, group: &Group) -> RdfNode {
    let rdf_type = format!("{RDF}type");
    let class = RdfNode::bf_class(group.class);
    let label = format!("{RDFS}label");
    let node = graph
        .triples()
        .filter(|t| {
            t.predicate == label
                && matches!(&t.object, RdfNode::Literal { value, .. } if value == LABEL)
        })
        .map(|t| t.subject.clone())
        .find(|s| {
            graph
                .triples()
                .any(|t| &t.subject == s && t.predicate == rdf_type && t.object == class)
        })
        .unwrap_or_else(|| panic!("{}: no {} node labelled {LABEL}", group.tag, group.class));
    let link = match group.link {
        Link::Agent => format!("{BF}{}", properties::AGENT),
        Link::Subject => format!("{BF}{}", properties::SUBJECT),
    };
    assert!(
        graph
            .triples()
            .any(|t| t.predicate == link && t.object == node),
        "{}: node is not the object of {link}",
        group.tag,
    );
    node
}

fn assert_heading_node(group: &Group, identifiers: &[(char, &str)], expected: Option<&str>) {
    let graph = convert(&record_with(group, identifiers), true);
    let node = heading_node(&graph, group);
    match expected {
        Some(uri) => assert_eq!(node, RdfNode::uri(uri), "{} {identifiers:?}", group.tag),
        None => assert!(node.is_blank(), "{} {identifiers:?}: {node:?}", group.tag),
    }
}

#[test]
fn test_identifiers_give_node_uri_by_rule() {
    for group in GROUPS {
        for case in CASES {
            assert_heading_node(group, case.ids, case.expected(group.rule));
        }
    }
}

#[test]
fn test_name_title_agent_keeps_blank_node() {
    for group in GROUPS.iter().filter(|g| g.rule == Rule::Agent) {
        assert_heading_node(group, &[('t', "Works"), ('0', NAMES)], None);
        assert_heading_node(group, &[('t', "Works"), ('1', RWO)], None);
    }
}

#[test]
fn test_setting_off_keeps_current_output() {
    for group in GROUPS {
        let identifiers: &[(char, &str)] = &[('0', NAMES), ('1', RWO), ('0', "(OCoLC)fst1")];
        let off = convert(&record_with(group, identifiers), false);
        assert!(heading_node(&off, group).is_blank(), "{}", group.tag);
        // With linking off, $0 and $1 change nothing: the graph is the one
        // the same record without them converts to.
        let without = convert(&record_with(group, &[]), true);
        assert_eq!(
            off.triples().collect::<Vec<_>>(),
            without.triples().collect::<Vec<_>>(),
            "{}",
            group.tag
        );
    }
}

#[test]
fn test_linking_is_the_default() {
    assert!(BibframeConfig::default().link_authorities);
    let group = &GROUPS[0];
    let graph = marc_to_bibframe(
        &record_with(group, &[('0', NAMES)]),
        &BibframeConfig::default(),
    );
    assert_eq!(heading_node(&graph, group), RdfNode::uri(RWO));
}

#[test]
fn test_linked_graph_serializes_and_parses() {
    let group = &GROUPS[0];
    let graph = convert(&record_with(group, &[('0', "(DLC)n 79021164")]), true);
    for format in [
        RdfFormat::NTriples,
        RdfFormat::Turtle,
        RdfFormat::RdfXml,
        RdfFormat::JsonLd,
    ] {
        let text = graph.serialize(format).expect("serialize");
        assert!(
            text.contains("http://id.loc.gov/rwo/agents/n79021164"),
            "{format}"
        );
        let parsed = RdfGraph::parse(&text, format).expect("parse");
        assert_eq!(parsed.len(), graph.len(), "{format}");
    }
}

// ---------------------------------------------------------------------------
// Reverse conversion
// ---------------------------------------------------------------------------

/// The tags whose agent or subject `bibframe_to_marc` writes back.
const RESTORED_TAGS: &[&str] = &[
    "100", "110", "111", "700", "710", "711", "600", "610", "611", "630", "650", "651", "655",
];

/// Convert `record` to BIBFRAME (through N-Triples text) and back, and
/// return the `$0` and `$1` of the first field tagged `tag`.
fn round_trip_ids(record: &Record, tag: &str) -> Vec<(char, String)> {
    let graph = convert(record, true);
    let text = graph.serialize(RdfFormat::NTriples).expect("serialize");
    let parsed = RdfGraph::parse(&text, RdfFormat::NTriples).expect("parse");
    let restored = bibframe_to_marc(&parsed).expect("bibframe_to_marc");
    let field = restored
        .get_field(tag)
        .unwrap_or_else(|| panic!("no {tag} in {restored:?}"));
    assert_eq!(field.get_subfields(&['a']), vec![LABEL], "{tag}");
    field
        .subfields
        .iter()
        .filter(|s| s.code == '0' || s.code == '1')
        .map(|s| (s.code, s.value.clone()))
        .collect()
}

fn group_for(tag: &str) -> &'static Group {
    GROUPS.iter().find(|g| g.tag == tag).expect("group")
}

fn ids(pairs: &[(char, &str)]) -> Vec<(char, String)> {
    pairs.iter().map(|(c, v)| (*c, (*v).to_string())).collect()
}

#[test]
fn test_reverse_writes_rwo_as_authority_and_rwo() {
    // A real-world object URI, made from a names $0 or from a $1, comes back
    // as both.
    for tag in RESTORED_TAGS {
        let group = group_for(tag);
        if !matches!(group.rule, Rule::Agent | Rule::Place) {
            continue;
        }
        for identifiers in [
            &[('0', NAMES)][..],
            &[('1', RWO)],
            &[('0', "(DLC)n 2014026339")],
        ] {
            assert_eq!(
                round_trip_ids(&record_with(group, identifiers), tag),
                ids(&[('0', NAMES), ('1', RWO)]),
                "{tag} {identifiers:?}"
            );
        }
    }
}

#[test]
fn test_reverse_writes_other_uris_as_0_or_place_as_1() {
    for tag in RESTORED_TAGS {
        let group = group_for(tag);
        let code = if group.rule == Rule::Place { '1' } else { '0' };
        for case in CASES {
            let Some(uri) = case.expected(group.rule) else {
                continue;
            };
            if uri == RWO {
                continue;
            }
            assert_eq!(
                round_trip_ids(&record_with(group, case.ids), tag),
                ids(&[(code, uri)]),
                "{tag} {:?}",
                case.ids
            );
        }
    }
}

#[test]
fn test_reverse_adds_nothing_for_blank_nodes() {
    let group = group_for("100");
    assert_eq!(
        round_trip_ids(&record_with(group, &[('0', "(OCoLC)12345")]), "100"),
        vec![]
    );
}

#[test]
fn test_round_trip_keeps_node_uri() {
    // Converting the restored record again gives the same node URI.
    for tag in RESTORED_TAGS {
        let group = group_for(tag);
        for case in CASES {
            let Some(uri) = case.expected(group.rule) else {
                continue;
            };
            let restored = bibframe_to_marc(&convert(&record_with(group, case.ids), true))
                .expect("bibframe_to_marc");
            let field = restored.get_field(tag).expect("field");
            let restored_ids: Vec<(char, &str)> = field
                .subfields
                .iter()
                .filter(|s| s.code == '0' || s.code == '1')
                .map(|s| (s.code, s.value.as_str()))
                .collect();
            assert_heading_node(group, &restored_ids, Some(uri));
        }
    }
}

#[test]
fn test_shared_uri_keeps_one_label_per_field() {
    // The same person as main entry and as subject: both fields name one
    // node, which carries both labels.
    let leader = Leader::from_bytes(b"00000nam a2200000 i 4500").expect("valid leader");
    let mut record = Record::new(leader);
    let mut title = Field::new("245", '1', '0');
    title.add_subfield_str('a', "Title");
    record.add_field(title);
    let mut main = Field::new("100", '1', ' ');
    main.add_subfield_str('a', "Twain, Mark,");
    main.add_subfield_str('0', "(DLC)n 79021164");
    record.add_field(main);
    let mut subject = Field::new("600", '1', '0');
    subject.add_subfield_str('a', "Twain, Mark,");
    subject.add_subfield_str('x', "Criticism and interpretation.");
    subject.add_subfield_str('0', "(DLC)n 79021164");
    record.add_field(subject);

    let restored = bibframe_to_marc(&convert(&record, true)).expect("bibframe_to_marc");
    let main = restored.get_field("100").expect("100");
    assert_eq!(main.get_subfields(&['a']), vec!["Twain, Mark,"]);
    assert_eq!(
        main.get_subfield('0'),
        Some("http://id.loc.gov/authorities/names/n79021164")
    );
    assert_eq!(
        main.get_subfield('1'),
        Some("http://id.loc.gov/rwo/agents/n79021164")
    );
    let subject = restored.get_field("600").expect("600");
    assert_eq!(subject.get_subfields(&['a']).len(), 1);
}
