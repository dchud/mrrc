//! Authority URIs for agents and subjects, read from subfields `$0`, `$1`,
//! and `$w`.
//!
//! With [`BibframeConfig::link_authorities`](super::BibframeConfig) set, the
//! converter identifies an agent or subject by the URI these functions find
//! instead of a blank node. The rules follow the Library of Congress
//! converter marc2bibframe2 (its `generateUriFrom0`, `generateUriFrom1`, and
//! `generateUri` templates), with two additions: a `(DLC)` LCCN in `$0` is
//! read as the `id.loc.gov` URI it stands for, and a field with `$t` gives
//! its agent no URI.

use oxrdf::NamedNode;

use crate::record::Field;

use super::namespaces::{LC_NAMES, LC_SUBJECTS};

/// Library of Congress genre/form terms authority namespace.
const LC_GENRE_FORMS: &str = "http://id.loc.gov/authorities/genreForms/";
/// Library of Congress real-world object namespace for agents.
const LC_RWO_AGENTS: &str = "http://id.loc.gov/rwo/agents/";
/// FAST (Faceted Application of Subject Terminology) namespace.
const FAST: &str = "http://id.worldcat.org/fast/";
/// GND (Gemeinsame Normdatei) namespace.
const GND: &str = "https://d-nb.info/gnd/";

/// How a field's identifiers become the URI of the node it describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UriRule {
    /// Agents of name fields (1XX, 7XX, 8XX) and the people, organizations,
    /// and meetings of 600, 610, and 611: [`UriRule::RealWorldObject`] when
    /// the field has a `$1` or an `id.loc.gov` names `$0`, else
    /// [`UriRule::Authority`].
    Agent,
    /// Places (651): the real-world object, from `$1` or from an
    /// `id.loc.gov` names `$0` (marc2bibframe2's `generateUriFrom1`).
    RealWorldObject,
    /// Topics (650) and genre/form terms (655): the authority, from `$0`
    /// (marc2bibframe2's `generateUriFrom0`).
    Authority,
    /// Works (630): the first `$1` URI, FAST number, or `$0`/`$w` URI
    /// (marc2bibframe2's `generateUri`).
    Work,
}

/// The URI that identifies the entity `field` describes, or `None` when its
/// identifiers give none.
///
/// Each `$0`, `$1`, and `$w` value is first normalized: surrounding space
/// and a `(uri)` prefix are removed, `https://id.loc.gov/` becomes
/// `http://id.loc.gov/`, and a `(DLC)` LCCN in `$0` (spaces removed)
/// becomes its URI: `id.loc.gov/authorities/names/` for the prefixes `n`,
/// `nb`, `nr`, and `no`, `authorities/subjects/` for `sh`, and
/// `authorities/genreForms/` for `gf`. Then, by [`UriRule`], the first
/// matching step wins:
///
/// - Real-world object: a `$1` `id.loc.gov/rwo/agents/` URI; an
///   `id.loc.gov/authorities/names/` `$0`, rewritten to
///   `id.loc.gov/rwo/agents/`; an ISNI `$1` without a trailing period; the
///   first `http` `$1`.
/// - Authority: an `id.loc.gov/authorities/` `$0`; a `$1`
///   `id.loc.gov/rwo/agents/` URI, rewritten to `authorities/names/`; a FAST
///   number `(OCoLC)fst<digits>` in `$0`, as `id.worldcat.org/fast/<digits>`;
///   the first `http` `$0` or `$w`; a GND number `(DE-588)<id>` in `$0`, as
///   `d-nb.info/gnd/<id>` without a trailing period; a Homosaurus `$1`.
/// - Work: the first `http` `$1`; a FAST number in `$0`; the first `http`
///   `$0` or `$w`.
///
/// An agent whose field has `$t` gets no URI: the identifiers of a
/// name/title field name the work. A result that is not a valid IRI is
/// dropped.
pub(crate) fn authority_uri(field: &Field, rule: UriRule) -> Option<String> {
    let ids = Identifiers::of(field);
    let uri = match rule {
        UriRule::Agent => {
            if field.subfields.iter().any(|s| s.code == 't') {
                return None;
            }
            if ids.one.is_empty() && ids.first_0_containing(NAMES_PATH).is_none() {
                ids.authority()
            } else {
                ids.real_world_object()
            }
        },
        UriRule::RealWorldObject => ids.real_world_object(),
        UriRule::Authority => ids.authority(),
        UriRule::Work => ids.work(),
    }?;
    NamedNode::new(uri.as_str()).is_ok().then_some(uri)
}

const NAMES_PATH: &str = "id.loc.gov/authorities/names/";
const RWO_AGENTS_PATH: &str = "id.loc.gov/rwo/agents/";

/// A field's normalized `$0`, `$1`, and `$w` values, in field order.
struct Identifiers {
    zero: Vec<String>,
    one: Vec<String>,
    /// `$0` and `$w` values together.
    zero_or_w: Vec<String>,
}

impl Identifiers {
    fn of(field: &Field) -> Self {
        let mut ids = Self {
            zero: Vec::new(),
            one: Vec::new(),
            zero_or_w: Vec::new(),
        };
        for subfield in &field.subfields {
            match subfield.code {
                '0' => {
                    let value = normalize_0(&subfield.value);
                    ids.zero_or_w.push(value.clone());
                    ids.zero.push(value);
                },
                '1' => ids.one.push(normalize(&subfield.value)),
                'w' => ids.zero_or_w.push(normalize(&subfield.value)),
                _ => {},
            }
        }
        ids
    }

    fn first_0_containing(&self, needle: &str) -> Option<&str> {
        self.zero
            .iter()
            .find(|v| v.contains(needle))
            .map(String::as_str)
    }

    fn first_1_containing(&self, needle: &str) -> Option<&str> {
        self.one
            .iter()
            .find(|v| v.contains(needle))
            .map(String::as_str)
    }

    /// The first `$0` FAST number as a FAST URI.
    fn fast(&self) -> Option<String> {
        self.zero
            .iter()
            .find_map(|v| v.strip_prefix("(OCoLC)fst"))
            .map(|digits| format!("{FAST}{digits}"))
    }

    /// The first `http` `$0` or `$w` value.
    fn first_http_0_or_w(&self) -> Option<String> {
        self.zero_or_w
            .iter()
            .find(|v| v.starts_with("http"))
            .cloned()
    }

    /// marc2bibframe2's `generateUriFrom0`.
    fn authority(&self) -> Option<String> {
        if let Some(uri) = self.first_0_containing("id.loc.gov/authorities/") {
            return Some(uri.to_string());
        }
        if let Some(uri) = self.first_1_containing(RWO_AGENTS_PATH) {
            return Some(uri.replacen("rwo/agents/", "authorities/names/", 1));
        }
        if let Some(uri) = self.fast() {
            return Some(uri);
        }
        if let Some(uri) = self.first_http_0_or_w() {
            return Some(uri);
        }
        if let Some(id) = self.zero.iter().find_map(|v| v.strip_prefix("(DE-588)")) {
            return Some(format!("{GND}{}", id.strip_suffix('.').unwrap_or(id)));
        }
        self.first_1_containing("homosaurus.org/v")
            .map(str::to_string)
    }

    /// marc2bibframe2's `generateUriFrom1`.
    fn real_world_object(&self) -> Option<String> {
        if let Some(uri) = self.first_1_containing(RWO_AGENTS_PATH) {
            return Some(uri.to_string());
        }
        if let Some(uri) = self.first_0_containing(NAMES_PATH) {
            return Some(uri.replacen("authorities/names/", "rwo/agents/", 1));
        }
        if let Some(uri) = self.first_1_containing("isni.org/isni/") {
            return Some(uri.strip_suffix('.').unwrap_or(uri).to_string());
        }
        self.one.iter().find(|v| v.starts_with("http")).cloned()
    }

    /// marc2bibframe2's `generateUri`, for a field without `$t`.
    fn work(&self) -> Option<String> {
        self.one
            .iter()
            .find(|v| v.starts_with("http"))
            .cloned()
            .or_else(|| self.fast())
            .or_else(|| self.first_http_0_or_w())
    }
}

/// `value` without surrounding space or a `(uri)` prefix, with
/// `https://id.loc.gov/` as `http://id.loc.gov/`.
fn normalize(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix("(uri)").map_or(value, str::trim_start);
    match value.strip_prefix("https://id.loc.gov/") {
        Some(rest) => format!("http://id.loc.gov/{rest}"),
        None => value.to_string(),
    }
}

/// A `$0` value [`normalize`]d, with a `(DLC)` LCCN as its URI.
fn normalize_0(value: &str) -> String {
    lccn_uri(value).unwrap_or_else(|| normalize(value))
}

/// The `id.loc.gov` URI for a `(DLC)<lccn>` value.
fn lccn_uri(value: &str) -> Option<String> {
    let lccn: String = value
        .trim()
        .strip_prefix("(DLC)")?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let digits_start = lccn.find(|c: char| c.is_ascii_digit())?;
    let (prefix, digits) = lccn.split_at(digits_start);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let namespace = match prefix {
        "n" | "nb" | "nr" | "no" => LC_NAMES,
        "sh" => LC_SUBJECTS,
        "gf" => LC_GENRE_FORMS,
        _ => return None,
    };
    Some(format!("{namespace}{lccn}"))
}

/// The `$0` and `$1` values that restore an agent or subject identified by
/// `uri`, each in a subfield the conversion reads it back from. An
/// `id.loc.gov/rwo/agents/` URI gives both its authority URI as `$0` and
/// itself as `$1`, since the conversion makes it from either. Any other URI
/// gives itself as `$1` for a place (`place`), which is read only from `$1`,
/// and as `$0` otherwise.
pub(crate) fn identifier_subfields(uri: &str, place: bool) -> Vec<(char, String)> {
    match uri.split_once(RWO_AGENTS_PATH) {
        Some((_, id)) => vec![
            ('0', format!("{LC_NAMES}{id}")),
            ('1', format!("{LC_RWO_AGENTS}{id}")),
        ],
        None => vec![(if place { '1' } else { '0' }, uri.to_string())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(subfields: &[(char, &str)]) -> Field {
        let mut field = Field::new("100", '1', ' ');
        field.add_subfield_str('a', "Heading");
        for (code, value) in subfields {
            field.add_subfield_str(*code, value);
        }
        field
    }

    fn uri(rule: UriRule, subfields: &[(char, &str)]) -> Option<String> {
        authority_uri(&field(subfields), rule)
    }

    const NAMES: &str = "http://id.loc.gov/authorities/names/n79021164";
    const RWO: &str = "http://id.loc.gov/rwo/agents/n79021164";

    #[test]
    fn test_lccn_maps_by_prefix() {
        let cases = [
            ("(DLC)n79021164", NAMES),
            ("(DLC)n  79021164", NAMES),
            (
                "(DLC)nb2001012345",
                "http://id.loc.gov/authorities/names/nb2001012345",
            ),
            (
                "(DLC)nr 92000001",
                "http://id.loc.gov/authorities/names/nr92000001",
            ),
            (
                "(DLC)no2015000001",
                "http://id.loc.gov/authorities/names/no2015000001",
            ),
            (
                "(DLC)sh 85026371",
                "http://id.loc.gov/authorities/subjects/sh85026371",
            ),
            (
                "(DLC)gf2014026339",
                "http://id.loc.gov/authorities/genreForms/gf2014026339",
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(lccn_uri(value).as_deref(), Some(expected), "{value}");
        }
        for value in ["(DLC)2001012345", "(DLC)dg2015060010", "(DLC)sj96004895x"] {
            assert_eq!(lccn_uri(value), None, "{value}");
        }
    }

    #[test]
    fn test_normalize() {
        assert_eq!(
            normalize(" (uri) https://id.loc.gov/x "),
            "http://id.loc.gov/x"
        );
        assert_eq!(normalize("https://example.org/x"), "https://example.org/x");
    }

    #[test]
    fn test_agent_names_0_becomes_rwo() {
        for value in [
            NAMES,
            "https://id.loc.gov/authorities/names/n79021164",
            "(uri)http://id.loc.gov/authorities/names/n79021164",
            "(DLC)n 79021164",
        ] {
            assert_eq!(
                uri(UriRule::Agent, &[('0', value)]).as_deref(),
                Some(RWO),
                "{value}"
            );
        }
    }

    #[test]
    fn test_agent_1_wins_over_0() {
        assert_eq!(
            uri(UriRule::Agent, &[('0', NAMES), ('1', RWO)]).as_deref(),
            Some(RWO)
        );
        assert_eq!(
            uri(
                UriRule::Agent,
                &[
                    ('0', "(OCoLC)fst00000001"),
                    ('1', "http://www.wikidata.org/entity/Q42")
                ]
            )
            .as_deref(),
            Some("http://www.wikidata.org/entity/Q42")
        );
    }

    #[test]
    fn test_agent_unusable_1_gives_no_uri() {
        // marc2bibframe2 reads only $1 (and a names $0) once a $1 is present.
        assert_eq!(
            uri(
                UriRule::Agent,
                &[('1', "not a uri"), ('0', "(OCoLC)fst00000001")]
            ),
            None
        );
    }

    #[test]
    fn test_agent_isni_drops_trailing_period() {
        assert_eq!(
            uri(
                UriRule::Agent,
                &[('1', "https://isni.org/isni/0000000121212121.")]
            )
            .as_deref(),
            Some("https://isni.org/isni/0000000121212121")
        );
    }

    #[test]
    fn test_agent_without_1_uses_authority_rule() {
        let cases = [
            ("(OCoLC)fst01351651", "http://id.worldcat.org/fast/01351651"),
            ("(DE-588)118540238", "https://d-nb.info/gnd/118540238"),
            ("(DE-588)118540238.", "https://d-nb.info/gnd/118540238"),
            ("http://viaf.org/viaf/123", "http://viaf.org/viaf/123"),
        ];
        for (value, expected) in cases {
            assert_eq!(
                uri(UriRule::Agent, &[('0', value)]).as_deref(),
                Some(expected),
                "{value}"
            );
        }
    }

    #[test]
    fn test_authority_step_order() {
        // An id.loc.gov authority wins over a FAST number given first.
        assert_eq!(
            uri(
                UriRule::Authority,
                &[('0', "(OCoLC)fst00000001"), ('0', "(DLC)sh 85026371")]
            )
            .as_deref(),
            Some("http://id.loc.gov/authorities/subjects/sh85026371")
        );
        // FAST wins over another URI given first.
        assert_eq!(
            uri(
                UriRule::Authority,
                &[('0', "http://example.org/x"), ('0', "(OCoLC)fst00000001")]
            )
            .as_deref(),
            Some("http://id.worldcat.org/fast/00000001")
        );
        // A $1 RWO URI stands for its authority.
        assert_eq!(
            uri(UriRule::Authority, &[('1', RWO)]).as_deref(),
            Some(NAMES)
        );
        // Other $1 URIs are not used, except Homosaurus.
        assert_eq!(
            uri(UriRule::Authority, &[('1', "http://example.org/x")]),
            None
        );
        assert_eq!(
            uri(
                UriRule::Authority,
                &[('1', "https://homosaurus.org/v3/homoit0000001")]
            )
            .as_deref(),
            Some("https://homosaurus.org/v3/homoit0000001")
        );
    }

    #[test]
    fn test_real_world_object_ignores_other_0() {
        assert_eq!(
            uri(UriRule::RealWorldObject, &[('0', "(DLC)n 79021164")]).as_deref(),
            Some(RWO)
        );
        assert_eq!(
            uri(UriRule::RealWorldObject, &[('0', "(OCoLC)fst00000001")]),
            None
        );
    }

    #[test]
    fn test_work_rule() {
        assert_eq!(
            uri(UriRule::Work, &[('0', "(DLC)n 79021164")]).as_deref(),
            Some(NAMES)
        );
        assert_eq!(
            uri(UriRule::Work, &[('0', "(OCoLC)fst00000001")]).as_deref(),
            Some("http://id.worldcat.org/fast/00000001")
        );
        assert_eq!(
            uri(
                UriRule::Work,
                &[('0', NAMES), ('1', "http://example.org/w")]
            )
            .as_deref(),
            Some("http://example.org/w")
        );
    }

    #[test]
    fn test_name_title_agent_gets_no_uri() {
        let mut f = field(&[('t', "Works"), ('0', NAMES)]);
        assert_eq!(authority_uri(&f, UriRule::Agent), None);
        f.subfields.retain(|s| s.code != 't');
        assert_eq!(authority_uri(&f, UriRule::Agent).as_deref(), Some(RWO));
    }

    #[test]
    fn test_invalid_iri_gives_no_uri() {
        assert_eq!(
            uri(UriRule::Authority, &[('0', "http://example.org/has space")]),
            None
        );
        assert_eq!(uri(UriRule::Authority, &[('0', "(OCoLC)12345")]), None);
    }

    #[test]
    fn test_identifier_subfields() {
        for place in [false, true] {
            assert_eq!(
                identifier_subfields(RWO, place),
                vec![('0', NAMES.to_string()), ('1', RWO.to_string())]
            );
        }
        let other = "http://www.wikidata.org/entity/Q60";
        assert_eq!(
            identifier_subfields(other, false),
            vec![('0', other.to_string())]
        );
        assert_eq!(
            identifier_subfields(other, true),
            vec![('1', other.to_string())]
        );
    }
}
