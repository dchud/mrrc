# Format Support

MRRC supports multiple serialization formats for MARC records. This page provides a comprehensive reference of all supported formats.

## Format Matrix

| Format | Read | Write | Python | Rust | Notes |
|--------|------|-------|--------|------|-------|
| ISO 2709 | Yes | Yes | Yes | Yes | Standard MARC binary interchange |
| MARC-in-JSON | Yes | Yes | Yes | Yes | The JSON form pymarc reads and writes |
| MARCXML | Yes | Yes | Yes | Yes | MARC21 XML schema |
| Dublin Core | - | Yes | Yes | Yes | 15-element metadata |
| MODS | Yes | Yes | Yes | Yes | Metadata Object Description Schema |
| BIBFRAME | Yes | Yes | Yes | Yes | RDF/Linked Data (bidirectional) |

All formats are available in both Python and Rust in a default build. In Rust,
BIBFRAME is behind the `bibframe` Cargo feature, which is on by default.

Dublin Core is **write-only** (export). It is a lossy projection of a MARC
record, so MRRC emits it but does not parse it back into MARC. If you need to
turn Dublin Core into MARC, write a reader matched to your source data — see
the Dublin Core section below for guidance.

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

### MARC-in-JSON

MARC-in-JSON is the JSON form of a MARC record described in Ross Singer's
[proposal to serialize MARC in JSON](https://web.archive.org/web/20151112001548/http://dilettantes.code4lib.org/blog/2010/09/a-proposal-to-serialize-marc-in-json),
and the format pymarc, ruby-marc, marc4j, and Perl's MARC::File::MiJ read and
write. A record is an object holding the leader and a list of fields in record
order. A control field is an object mapping its tag to its value; a data field
maps its tag to its indicators and a list of one-key subfield objects, so the
order of subfields and every repeated subfield code are kept, and the record
converts back to MARC without loss:

```json
{"leader": "00000nam a2200000   4500", "fields": [{"001": "12345"}, {"245": {"ind1": "1", "ind2": "0", "subfields": [{"a": "Title"}, {"c": "Author"}]}}]}
```

MRRC writes MARC-in-JSON as pymarc does: `record.as_json()` returns the same
text as pymarc's `Record.as_json()`, and `JSONWriter` writes the same file as
pymarc's `JSONWriter`. The readers read what pymarc writes, indented or not:
one record object, or an array of them. Text that is not MARC-in-JSON raises
`mrrc.JsonError` ([E402](error-codes.md#E402)).

**Python**:
```python
json_str = record.as_json()        # json.dumps(record.as_dict()), as in pymarc
record_dict = record.as_dict()
record = mrrc.json_to_record(json_str)

# A file of records: a JSON array, as pymarc's JSONWriter writes it
with open("records.json", "w") as fh:
    writer = mrrc.JSONWriter(fh)
    for record in records:
        writer.write(record)
    writer.close(close_fh=False)

for record in mrrc.JSONReader("records.json"):
    print(record.title)
records = mrrc.parse_json_to_array("records.json")
```

**Rust**: `mrrc::json::record_to_json` writes one record, `json_to_record`
reads one record, and `json_to_records` reads an array of records (or one
record object).

### MARCXML

MARCXML representation following the MARC21 XML schema.

**Python**:
```python
xml_str = record.to_xml()

# pymarc's record_to_xml: the <record> element as bytes, without an XML
# declaration; namespace=True adds the MARCXML namespace
xml_bytes = mrrc.record_to_xml(record, namespace=True)

# Parse a single record from MARCXML
record = mrrc.xml_to_record(xml_str)

# Parse a MARCXML collection (multiple records)
records = mrrc.xml_to_records(collection_xml_str)

# pymarc's parse_xml_to_array: a path, file object, or MARCXML text;
# strict=True reads only elements in the MARCXML namespace
records = mrrc.parse_xml_to_array("records.xml", strict=True)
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
