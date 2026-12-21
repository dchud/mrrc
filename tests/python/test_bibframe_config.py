"""BibframeConfig settings: authority linking and the removed settings."""

import pytest

import mrrc

PERSON = "<http://id.loc.gov/ontologies/bibframe/Person>"
TOPIC = "<http://id.loc.gov/ontologies/bibframe/Topic>"
NAME_URI = "http://id.loc.gov/authorities/names/n79021164"
RWO_URI = "http://id.loc.gov/rwo/agents/n79021164"
SUBJECT_URI = "http://id.loc.gov/authorities/subjects/sh85026371"


def _record():
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="bf-config"))
    record.add_field(
        mrrc.Field(
            "100",
            indicators=["1", " "],
            subfields=[
                mrrc.Subfield("a", "Twain, Mark,"),
                mrrc.Subfield("0", "(DLC)n  79021164"),
            ],
        )
    )
    record.add_field(
        mrrc.Field(
            "245",
            indicators=["1", "0"],
            subfields=[mrrc.Subfield("a", "Title")],
        )
    )
    record.add_field(
        mrrc.Field(
            "650",
            indicators=[" ", "0"],
            subfields=[
                mrrc.Subfield("a", "Cats."),
                mrrc.Subfield("0", SUBJECT_URI),
            ],
        )
    )
    return record


def _nodes_of_type(graph, class_uri):
    return [s for s, _, o in graph.triples() if o == class_uri]


def test_authority_linking_is_on_by_default():
    config = mrrc.BibframeConfig()
    assert config.authority_linking is True
    graph = mrrc.marc_to_bibframe(_record(), config)
    assert _nodes_of_type(graph, PERSON) == [f"<{RWO_URI}>"]
    assert _nodes_of_type(graph, TOPIC) == [f"<{SUBJECT_URI}>"]


def test_authority_linking_off_uses_blank_nodes():
    config = mrrc.BibframeConfig()
    config.set_authority_linking(False)
    assert config.authority_linking is False
    graph = mrrc.marc_to_bibframe(_record(), config)
    for class_uri in (PERSON, TOPIC):
        (node,) = _nodes_of_type(graph, class_uri)
        assert node.startswith("_:")


def test_linked_uris_round_trip_as_0_and_1():
    graph = mrrc.marc_to_bibframe(_record())
    parsed = mrrc.RdfGraph.parse(graph.serialize("turtle"), "turtle")
    restored = mrrc.bibframe_to_marc(parsed)
    assert restored["100"].get_subfields("0", "1") == [NAME_URI, RWO_URI]
    assert restored["650"].get_subfields("0", "1") == [SUBJECT_URI]


@pytest.mark.parametrize(
    "name",
    [
        "set_output_format",
        "output_format",
        "set_strict",
        "strict",
        "set_fail_fast",
        "fail_fast",
        "include_source",
    ],
)
def test_unused_settings_are_removed(name):
    assert not hasattr(mrrc.BibframeConfig(), name)


def test_repr_lists_the_settings():
    config = mrrc.BibframeConfig()
    config.set_base_uri("http://example.org/")
    assert repr(config) == (
        'BibframeConfig(base_uri="http://example.org/", '
        "authority_linking=True, include_bflc=True)"
    )
