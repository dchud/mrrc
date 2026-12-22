# Format Selection Guide

This guide helps you choose the right serialization format for your MARC data based on your use case.

## Quick Decision Tree

```
What's your primary goal?
│
├─ Exchange with other library systems?
│  └─ ISO 2709 (.mrc) - Universal compatibility
│
├─ Build a REST API?
│  └─ MARC-in-JSON - Human-readable, read and written by pymarc and others
│
├─ Metadata crosswalks?
│  ├─ Simple metadata? → Dublin Core (15-element standard)
│  ├─ Detailed bibliographic? → MODS (bidirectional read/write)
│  └─ Import from MODS? → MODS read (crosswalk import)
│
└─ Long-term archival?
   └─ ISO 2709 or MARCXML - Wide tool support
```

## Format Comparison

| Format | Speed | Size | Compatibility | Best For |
|--------|-------|------|---------------|----------|
| **ISO 2709** | Fast | Compact | Universal | Library system interchange |
| **MARC-in-JSON** | Medium | Large | pymarc, ruby-marc, marc4j | Web APIs, JSON that converts back to MARC |
| **XML** | Slow | Very Large | Universal | MARCXML systems |
| **Dublin Core** | Fast | Medium | Universal | Simple metadata exchange |
| **MODS** | Medium | Large | Good | Detailed metadata crosswalks |

> **Dublin Core** is a write-only (export) format: MRRC emits it but does not
> parse it back into MARC, because it is a lossy projection of a record. See its
> profile below for the rationale and how to read such data.

## Detailed Format Profiles

### ISO 2709 (MARC Binary)

**Use when:**
- Exchanging with traditional library systems (ILS, OCLC, etc.)
- Maximum compatibility is required
- Working with existing MARC workflows

**Avoid when:**
- Building modern web APIs
- Need for human-readable output
- Integrating with linked data systems

```python
# Reading
with open("records.mrc", "rb") as f:
    for record in mrrc.MARCReader(f):
        print(record.title)

# Writing
with open("output.mrc", "wb") as f:
    with mrrc.MARCWriter(f) as writer:
        writer.write(record)
```

### MARC-in-JSON

**Use when:**
- Building web APIs that need human-readable responses
- Debugging or inspecting records
- JavaScript frontend integration
- Exchanging JSON with pymarc, ruby-marc, marc4j, or MARC::File::MiJ

**Avoid when:**
- Bandwidth is limited
- Processing millions of records
- Need binary efficiency

MARC-in-JSON keeps each field's subfields as a list, in order and with
repeated codes, so a record converts back to MARC without loss. MRRC writes it
as pymarc does. See [MARC-in-JSON](../reference/formats.md#marc-in-json) for
the layout.

```python
# Single record
json_str = record.as_json()
restored = mrrc.json_to_record(json_str)

# A file of records (a JSON array); the writer closes the file
with mrrc.JSONWriter(open("records.json", "w")) as writer:
    for record in records:
        writer.write(record)
records = mrrc.parse_json_to_array("records.json")
```

### BIBFRAME

**Use when:**
- Building linked data applications
- Publishing bibliographic data as RDF
- Integrating with SPARQL endpoints or triple stores
- Following Library of Congress modernization initiatives

**Avoid when:**
- Simple record exchange between library systems
- Need for compact binary format
- Systems that only support traditional MARC

```python
from mrrc import marc_to_bibframe, BibframeConfig

config = BibframeConfig()
config.set_base_uri("http://library.example.org/")
graph = marc_to_bibframe(record, config)

# Serialize to Turtle, RDF/XML, JSON-LD, or N-Triples
turtle = graph.serialize("turtle")
```

See the [BIBFRAME Conversion Guide](bibframe-conversion.md) for details.

### Dublin Core

**Use when:**
- Simple metadata exchange across systems
- OAI-PMH harvesting
- Need 15-element standard metadata

**Write-only:** MRRC exports Dublin Core but does not read it. The 15-element
crosswalk is lossy, so to import harvested Dublin Core into MARC, write a
best-effort reader for your source records. The mapping follows the Library of
Congress MARC to Dublin Core stylesheet and crosswalk; see
[Format Support](../reference/formats.md#dublin-core) for the fields each
element reads.

```python
dc = record.to_dublin_core()  # dict: element name -> list of values
dc_xml = mrrc.record_to_dublin_core_xml(record)
```

### MODS

**Use when:**
- Detailed metadata crosswalks (bidirectional)
- Digital library applications
- Need richer metadata than Dublin Core
- Importing MODS records into MARC workflows

```python
# Convert to MODS XML
mods_xml = record.to_mods()

# Parse from MODS XML
record = mrrc.mods_to_record(mods_xml)
```

The conversion follows the Library of Congress MARC 21 to MODS 3.8 mapping. A
round trip through MODS keeps the mapped fields but not field order, most
indicators, or fields the mapping does not cover;
[Format Support](../reference/formats.md#mods) gives the details.

## Use Case Recommendations

### Library System Integration

**Recommended:** ISO 2709

Traditional library systems universally support ISO 2709. Use it for:
- OCLC WorldCat submissions
- ILS data migration
- Z39.50 compatible systems

### Web Application Backend

**Recommended:** MARC-in-JSON

For APIs serving web or mobile clients, MARC-in-JSON gives readable records
that clients can send back to be converted to MARC without loss.

### Linked Data / BIBFRAME

mrrc does not convert to BIBFRAME. Run the Library of Congress converter
[marc2bibframe2](https://github.com/lcnetdev/marc2bibframe2) on mrrc's MARCXML
output.

### Metadata Crosswalks

**Recommended:** Dublin Core or MODS

- Dublin Core for simple, widely-supported metadata
- MODS for detailed bibliographic description

### Archival / Preservation

**Recommended:** ISO 2709 or MARCXML

- ISO 2709 for maximum future compatibility with library systems
- MARCXML for XML tool support and human readability

## Next Steps

- [Format Conversion Tutorial](../tutorials/python/format-conversion.md) - Python format conversion examples
- [Working with Large Files](working-with-large-files.md) - Large file handling
