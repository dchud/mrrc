"""Errors raised by RdfGraph methods and the BIBFRAME conversion functions."""

import pytest

import mrrc

NT = '<http://example.org/s> <http://example.org/p> "x" .\n'


@pytest.mark.parametrize("name", ["bogus", "", "xml", "n3"])
def test_serialize_unknown_format_raises_value_error(name):
    graph = mrrc.RdfGraph.parse(NT, "ntriples")
    with pytest.raises(ValueError, match="Unknown RDF format"):
        graph.serialize(name)


@pytest.mark.parametrize("name", ["bogus", "", "xml", "n3"])
def test_parse_unknown_format_raises_value_error(name):
    with pytest.raises(ValueError, match="Unknown RDF format"):
        mrrc.RdfGraph.parse(NT, name)


@pytest.mark.parametrize(
    "name", ["TURTLE", "ttl", "text/turtle", "nt", "json-ld", "rdfxml"]
)
def test_format_names_and_aliases_are_accepted(name):
    graph = mrrc.RdfGraph.parse(NT, "ntriples")
    assert mrrc.RdfGraph.parse(graph.serialize(name), name).triples() == (
        graph.triples()
    )


@pytest.mark.parametrize(
    ("data", "fmt"),
    [
        ("<a> <b> .", "ntriples"),
        ("@prefix", "turtle"),
        ("{", "jsonld"),
        ("<rdf:RDF", "rdf-xml"),
    ],
)
def test_parse_malformed_rdf_raises_invalid_field(data, fmt):
    with pytest.raises(mrrc.InvalidField) as excinfo:
        mrrc.RdfGraph.parse(data, fmt)
    assert not isinstance(excinfo.value, ValueError)


def test_serialize_invalid_node_raises_invalid_field():
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="has space"))
    config = mrrc.BibframeConfig()
    config.set_base_uri("http://example.org/")
    graph = mrrc.marc_to_bibframe(record, config)
    with pytest.raises(mrrc.InvalidField, match="Invalid URI"):
        graph.serialize("turtle")


def test_non_string_arguments_raise_type_error():
    graph = mrrc.RdfGraph()
    with pytest.raises(TypeError):
        graph.serialize(None)
    with pytest.raises(TypeError):
        mrrc.RdfGraph.parse(None, "turtle")


def test_bibframe_to_marc_accepts_any_graph():
    record = mrrc.bibframe_to_marc(mrrc.RdfGraph.parse(NT, "ntriples"))
    assert isinstance(record, mrrc.Record)
    assert isinstance(mrrc.bibframe_to_marc(mrrc.RdfGraph()), mrrc.Record)
