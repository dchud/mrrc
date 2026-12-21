# BIBFRAME Conversion

Convert MARC records to BIBFRAME 2.0 RDF for linked data applications.

## What is BIBFRAME?

BIBFRAME (Bibliographic Framework) is the Library of Congress's linked data model for bibliographic description. Key differences from MARC:

| MARC | BIBFRAME |
|------|----------|
| Flat records with tagged fields | RDF graph with linked entities |
| Single record per item | Separate Work, Instance, and Item entities |
| Field-based structure (1970s design) | Linked data with URIs (modern web) |

A single MARC record typically becomes multiple BIBFRAME entities:

```
MARC Record → bf:Work (intellectual content)
           → bf:Instance (physical/digital manifestation)
           → bf:Item (specific copy)
           → Related entities (agents, subjects, identifiers)
```

## Requirements

BIBFRAME support is included in MRRC by default for both Rust and Python. No feature flags or extra installation steps are needed.

## Basic Conversion

### MARC to BIBFRAME

=== "Python"

    ```python
    from mrrc import MARCReader, marc_to_bibframe, BibframeConfig

    # Read a MARC record
    for record in MARCReader("records.mrc"):
        # Convert to BIBFRAME
        config = BibframeConfig()
        graph = marc_to_bibframe(record, config)

        # Serialize to Turtle format
        turtle = graph.serialize("turtle")
        print(turtle)
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:marc-to-bibframe"
    ```

### BIBFRAME to MARC

=== "Python"

    ```python
    from mrrc import bibframe_to_marc, RdfGraph, MARCWriter

    # Parse an RDF graph from a Turtle string
    graph = RdfGraph.parse(turtle_string, "turtle")

    # Convert back to MARC
    record = bibframe_to_marc(graph)

    # Write to file
    with MARCWriter("output.mrc") as writer:
        writer.write(record)
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:bibframe-to-marc"
    ```

## Configuration Options

`BibframeConfig` controls conversion behavior:

### Base URI

Set a base URI for generated entity URIs:

=== "Python"

    ```python
    config = BibframeConfig()
    config.set_base_uri("http://library.example.org/bibframe/")

    graph = marc_to_bibframe(record, config)
    # URIs: http://library.example.org/bibframe/work/123456
    #       http://library.example.org/bibframe/instance/123456
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:base-uri"
    ```

Without a base URI, MRRC uses blank nodes (`_:b1`, `_:b2`, ...), which is valid RDF.

### URI Patterns

When `base_uri` is set:

| Entity | Pattern | Example |
|--------|---------|---------|
| Work | `{base}work/{control-number}` | `http://example.org/work/123456` |
| Instance | `{base}instance/{control-number}` | `http://example.org/instance/123456` |
| Hub (records with a 240) | `{base}hub/{control-number}` | `http://example.org/hub/123456` |
| Item (one per 852) | `{base}item/{control-number}-{seq}` | `http://example.org/item/123456-0` |

The base URI is joined to the path as given, so end it with `/`. The control
number is the 001 value, or `unknown` when the record has no 001; `{seq}` counts
the record's 852 fields from 0. Other entities (titles, agents, subjects,
identifiers, provision activities, admin metadata) are blank nodes, except
agents and subjects identified by an authority URI (see below).

### Authority Linking

By default, an agent or subject whose MARC field carries an authority identifier
is the URI node that identifier names, instead of a blank node. The URI is
chosen as the Library of Congress converter (marc2bibframe2) chooses it. This
covers the agents of 100, 110, 111, 700, 710, 711, 800, 810, and 811 and the
subjects of 600, 610, 611, 630, 650, 651, and 655. The URI replaces only the
node's identity: its type and label are the same as for a blank node.

Each `$0`, `$1`, and `$w` value is read with surrounding space and a `(uri)`
prefix removed, and with `https://id.loc.gov/` as `http://id.loc.gov/`. A
`(DLC)` LCCN in `$0` is read as the `id.loc.gov` URI it stands for, with spaces
removed: `(DLC)n 79021164` (prefix `n`, `nb`, `nr`, or `no`) as
`http://id.loc.gov/authorities/names/n79021164`, `(DLC)sh 85026371` as
`http://id.loc.gov/authorities/subjects/sh85026371`, and `(DLC)gf2014026339` as
`http://id.loc.gov/authorities/genreForms/gf2014026339`.

Then the first of these steps that applies gives the URI:

| Node | Steps, in order |
|------|-----------------|
| Place (651) | 1. `$1` `id.loc.gov/rwo/agents/` URI. 2. `$0` `id.loc.gov/authorities/names/` URI, as the matching `id.loc.gov/rwo/agents/` URI. 3. `$1` ISNI URI, without a trailing period. 4. First `http` `$1`. |
| Topic (650), genre/form (655) | 1. `$0` `id.loc.gov/authorities/` URI. 2. `$1` `id.loc.gov/rwo/agents/` URI, as the matching `authorities/names/` URI. 3. `$0` FAST number `(OCoLC)fst01351651`, as `http://id.worldcat.org/fast/01351651`. 4. First `http` `$0` or `$w`. 5. `$0` GND number `(DE-588)118540238`, as `https://d-nb.info/gnd/118540238`, without a trailing period. 6. `$1` Homosaurus URI. |
| Agent (1XX, 7XX, 8XX), and person, organization, or meeting (600, 610, 611) | The place steps when the field has a `$1` or an `id.loc.gov/authorities/names/` `$0`, else the topic steps. |
| Work (630) | 1. First `http` `$1`. 2. `$0` FAST number. 3. First `http` `$0` or `$w`. |

So a person with the `$0` `http://id.loc.gov/authorities/names/n79021164` or
`(DLC)n 79021164` is the node `http://id.loc.gov/rwo/agents/n79021164`, while a
topic with the `$0` `(DLC)sh 85026371` is
`http://id.loc.gov/authorities/subjects/sh85026371`. A field without a usable
identifier keeps a blank node, and so does an agent whose field has `$t`: the
identifiers of a name/title field name the work.

`bibframe_to_marc()` writes each node URI back where the conversion reads it.
An `id.loc.gov/rwo/agents/` URI gives both `$0` with its
`id.loc.gov/authorities/names/` URI and `$1` with itself, since the conversion
makes it from either. Any other URI is written as `$1` in a 651, since a place
is read only from `$1`, and as `$0` in other fields. Converting the restored
record again gives the same node URIs. A `(DLC)` LCCN comes back as its
`id.loc.gov` URI, and a FAST or GND number as its FAST or GND URI.

These are the remaining differences from marc2bibframe2:

- marc2bibframe2 does not read `(DLC)` LCCNs.
- For a name/title field, marc2bibframe2 can take the agent's URI from the
  field's identifiers, which may name the work; mrrc gives the agent a blank
  node.
- marc2bibframe2 treats a 651 with `$v`, `$x`, or `$y` as a topic; mrrc keeps
  it a place.
- marc2bibframe2 reads 8XX agents without a `$1` or names `$0` with the work
  steps, which skip GND numbers; mrrc uses the topic steps.
- marc2bibframe2 keeps `https://id.loc.gov/` in 630 fields and uses an
  identifier that is not a valid IRI as given; mrrc normalizes every field
  and gives a blank node for an invalid IRI.
- marc2bibframe2 also links 880 alternate-script fields and 830 series, and
  gives nodes without an identifier a URI made from the record's URI
  (`...#Agent100-1`); mrrc does neither.

Turn linking off to keep every agent and subject a blank node:

=== "Python"

    ```python
    config = BibframeConfig()
    config.set_authority_linking(False)
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:authority-linking"
    ```

## RDF Serialization Formats

Serialize the BIBFRAME graph to different RDF formats:

=== "Python"

    ```python
    graph = marc_to_bibframe(record, config)

    # RDF/XML - W3C standard, tool compatibility
    rdf_xml = graph.serialize("rdf-xml")

    # Turtle - Human-readable, triples grouped by subject
    turtle = graph.serialize("turtle")

    # JSON-LD - JSON representation for web APIs
    jsonld = graph.serialize("jsonld")

    # N-Triples - Simple line-based, triple stores
    ntriples = graph.serialize("ntriples")
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:serialization-formats"
    ```

### Format Selection Guide

| Format | Python | Rust | Best For |
|--------|--------|------|----------|
| RDF/XML | `"rdf-xml"` | `RdfFormat::RdfXml` | RDF tool interoperability, SPARQL endpoints |
| Turtle | `"turtle"` | `RdfFormat::Turtle` | Development, debugging, human review |
| JSON-LD | `"jsonld"` | `RdfFormat::JsonLd` | Web applications, JavaScript consumption |
| N-Triples | `"ntriples"` | `RdfFormat::NTriples` | Triple store bulk loading, streaming |

## Batch Conversion

Process multiple records efficiently:

=== "Python"

    ```python
    from mrrc import MARCReader, marc_to_bibframe, BibframeConfig

    config = BibframeConfig()
    config.set_base_uri("http://library.example.org/")

    with open("output.ttl", "w") as out:
        for record in MARCReader("large_file.mrc"):
            graph = marc_to_bibframe(record, config)
            out.write(graph.serialize("turtle"))
            out.write("\n")
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/bibframe_conversion.rs:batch-conversion"
    ```

## MARC Field Mappings

Common MARC fields map to BIBFRAME as follows:

| MARC Field | BIBFRAME Property |
|------------|-------------------|
| 010 (LCCN) | bf:identifiedBy / bf:Lccn |
| 020 (ISBN) | bf:identifiedBy / bf:Isbn |
| 035 (System Control Number) | bf:identifiedBy / bf:Local |
| 100/700 (Personal Name) | bf:contribution / bf:Person |
| 110/710 (Corporate Name) | bf:contribution / bf:Organization |
| 245 (Title) | bf:title / bf:Title |
| 260/264 (Publication) | bf:provisionActivity |
| 300 (Physical Description) | bf:extent |
| 6XX (Subjects) | bf:subject |

## Limitations and Data Loss

BIBFRAME ↔ MARC conversion is not perfectly lossless. Some considerations:

### MARC → BIBFRAME

- **Preserved**: Core bibliographic data, identifiers, relationships
- **Transformed**: Flat structure becomes linked entities
- **Potentially lost**: Some local/proprietary MARC extensions

### BIBFRAME → MARC

- **Preserved**: Standard bibliographic elements
- **Potentially lost**: Rich RDF relationships that have no MARC equivalent
- **Flattened**: Multiple linked entities collapse to single record

### Best Practices for Round-Trip Fidelity

1. **Use BFLC extensions** for Library of Congress compatibility
2. **Preserve control numbers** for record matching
3. **Test with representative samples** before bulk conversion
4. **Keep original MARC** if exact preservation is required

## Troubleshooting

### Empty or Minimal Output

Check that the MARC record has required fields:

- 001 (Control Number) - Used for URI generation
- 245 (Title) - Core bibliographic data
- Leader with valid record type

### Serialization and Parsing Errors

In Python, `serialize()` and `RdfGraph.parse()` raise `ValueError` for a format
name they do not recognize. `serialize()` raises `mrrc.InvalidField` when a node
is not valid RDF, such as a minted URI that contains a space because the base
URI or the record's 001 does, and `parse()` raises `mrrc.InvalidField` when the
data is not valid RDF in the given format:

```python
import mrrc

try:
    turtle = graph.serialize("turtle")
except mrrc.InvalidField as exc:
    print(f"Cannot serialize: {exc}")
```

`bibframe_to_marc()` does not raise for a graph's content: it maps the
properties it recognizes and skips the rest.

## See Also

- [Format Support Reference](../reference/formats.md) - All supported formats
- [Library of Congress BIBFRAME](https://www.loc.gov/bibframe/) - Official specification
- [BIBFRAME Ontology](https://id.loc.gov/ontologies/bibframe.html) - Class and property definitions
