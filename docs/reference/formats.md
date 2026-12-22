# Format Support

MRRC supports multiple serialization formats for MARC records. This page provides a comprehensive reference of all supported formats.

## Format Matrix

| Format | Read | Write | Python | Rust | Notes |
|--------|------|-------|--------|------|-------|
| ISO 2709 | Yes | Yes | Yes | Yes | Standard MARC binary interchange |
| JSON | Yes | Yes | Yes | Yes | Generic JSON representation |
| MARCJSON | Yes | Yes | Yes | Yes | JSON that keeps subfield order and repeated codes |
| MARCXML | Yes | Yes | Yes | Yes | MARC21 XML schema |
| CSV | - | Yes | Yes | Yes | Tabular export |
| Dublin Core | - | Yes | Yes | Yes | 15-element metadata |
| MODS | Yes | Yes | Yes | Yes | Metadata Object Description Schema |
| BIBFRAME | Yes | Yes | Yes | Yes | RDF/Linked Data (bidirectional) |

All formats are available in both Python and Rust in a default build. In Rust,
BIBFRAME is behind the `bibframe` Cargo feature, which is on by default.

CSV and Dublin Core are **write-only** (export). Both are lossy projections of
a MARC record, so MRRC emits them but does not parse them back into MARC. If you
need to turn CSV or Dublin Core into MARC, write a reader matched to your source
data — see the per-format sections below for guidance.

## Format Details

### ISO 2709 (MARC Binary)

The standard interchange format for MARC records.

**File extension**: `.mrc`

**Use cases**:

- Library system interchange (ILS, OCLC)
- Z39.50 compatible systems
- Maximum compatibility

**Python**:
```python
from mrrc import MARCReader, MARCWriter

# Reading
for record in MARCReader("records.mrc"):
    print(record.title)

# Writing
with MARCWriter("output.mrc") as writer:
    writer.write(record)
```

**Rust**:
```rust
--8<-- "doc_examples/formats.rs:iso-2709"
```

### JSON

Generic JSON representation of MARC records.

Each field's subfields are written as an object keyed by subfield code, so
`json_to_record` returns them in code order, and a code repeated within a field
keeps only its last value. Use MARCJSON when that matters.

**Python**:
```python
json_str = record.to_json()
record = mrrc.json_to_record(json_str)
```

### MARCJSON

JSON in which each field's subfields are a list, so it keeps their order and
repeated codes and converts back to MARC without loss. For the MARC-in-JSON
layout pymarc reads and writes, use `record.as_json()`.

**Python**:
```python
marcjson_str = record.to_marcjson()
record = mrrc.marcjson_to_record(marcjson_str)
```

### MARCXML

MARCXML representation following the MARC21 XML schema.

**Python**:
```python
xml_str = record.to_xml()

# Parse a single record from MARCXML
record = mrrc.xml_to_record(xml_str)

# Parse a MARCXML collection (multiple records)
records = mrrc.xml_to_records(collection_xml_str)
```

### CSV

Tabular export for spreadsheet applications.

**Direction**: write-only. CSV is a flat projection — one row per record, columns
chosen by you — with no canonical mapping back to structured MARC, so MRRC emits
CSV but does not read it. To build MARC from CSV, write a reader matched to your
column layout.

**Python**:
```python
csv_str = mrrc.record_to_csv(record)
csv_str = mrrc.records_to_csv(records)
```

### Dublin Core

Simplified 15-element metadata schema.

**Direction**: write-only. The crosswalk to Dublin Core's 15 elements is lossy —
MARC carries far more — so MRRC emits Dublin Core but does not read it back into
MARC. To import harvested Dublin Core (for example from OAI-PMH), write a
best-effort reader for your source records.

**Python**:
```python
dc_dict = record.to_dublin_core()  # element name -> list of values
dc_xml = mrrc.record_to_dublin_core_xml(record)
```

### MODS

Metadata Object Description Schema for detailed bibliographic metadata.

**Python**:
```python
mods_xml = record.to_mods()

# Parse a single MODS record, or a modsCollection
record = mrrc.mods_to_record(mods_xml)
records = mrrc.mods_collection_to_records(mods_collection_xml)
```

### BIBFRAME

BIBFRAME 2.0 RDF output for linked data applications.

**Python**:
```python
from mrrc import marc_to_bibframe, BibframeConfig

config = BibframeConfig()
config.set_base_uri("http://example.org/")
rdf_graph = marc_to_bibframe(record, config)
turtle_str = rdf_graph.serialize("turtle")
```

See the [BIBFRAME Conversion Guide](../guides/bibframe-conversion.md) for detailed usage.

## See Also

- [Format Selection Guide](../guides/format-selection.md) - Choosing the right format
- [Working with Large Files](../guides/working-with-large-files.md) - Large file handling
