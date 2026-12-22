# Format Conversion (Python)

Learn to convert MARC records between different formats.

## JSON Conversion

MRRC reads and writes MARC-in-JSON, the JSON format pymarc uses. Each field's
subfields are a list, so their order and repeated codes are kept.

```python
import mrrc

for record in mrrc.MARCReader("records.mrc"):
    # Convert to JSON (the same text pymarc's as_json() returns)
    json_str = record.as_json()
    print(json_str)

    # The same record as a dict
    record_dict = record.as_dict()

    # Parse back from JSON
    restored = mrrc.json_to_record(json_str)
```

To write many records to one file, use `JSONWriter`, which writes a JSON
array, and read the file back with `JSONReader`:

```python
with mrrc.JSONWriter(open("records.json", "w")) as writer:
    for record in mrrc.MARCReader("records.mrc"):
        writer.write(record)

for record in mrrc.JSONReader("records.json"):
    print(record.title)
```

## MARCXML Conversion

```python
# Convert to MARCXML
xml_str = record.to_xml()

# Parse back from MARCXML
restored = mrrc.xml_to_record(xml_str)

# Parse a MARCXML collection (multiple records)
records = mrrc.xml_to_records(collection_xml_str)
```

## Dublin Core

```python
# Dublin Core elements as a dict of lists: {"title": [...], "creator": [...], ...}
dc = record.to_dublin_core()

# Dublin Core XML
dc_xml = mrrc.record_to_dublin_core_xml(record)
```

## MODS

```python
# Convert to MODS XML
mods_str = record.to_mods()

# Parse from MODS XML
record = mrrc.mods_to_record(mods_xml_str)
```

## BIBFRAME Conversion

Convert MARC to BIBFRAME RDF:

```python
from mrrc import marc_to_bibframe, BibframeConfig

# Basic conversion
config = BibframeConfig()
graph = marc_to_bibframe(record, config)

# Serialize to different RDF formats
turtle = graph.serialize("turtle")
rdfxml = graph.serialize("rdf-xml")
jsonld = graph.serialize("jsonld")
```

See [BIBFRAME Conversion Guide](../../guides/bibframe-conversion.md) for details.

## Batch Conversion

```python
#!/usr/bin/env python3
"""Convert a MARC file to a MARC-in-JSON file."""

import mrrc

def convert_file(input_path):
    count = 0
    # JSONWriter writes one JSON array and closes the file when done
    with mrrc.JSONWriter(open("output.json", "w")) as writer:
        for record in mrrc.MARCReader(input_path):
            writer.write(record)
            count += 1

    print(f"Converted {count} records")

convert_file("library.mrc")
```

## Format Selection

| Format | Best For |
|--------|----------|
| ISO 2709 | Library system interchange |
| MARC-in-JSON | Web APIs, debugging, exchange with pymarc |
| MARCXML | MARCXML pipelines |
| Dublin Core | Simple metadata exchange |
| MODS | Detailed metadata crosswalks |
| BIBFRAME | Linked data applications |

See [Format Selection Guide](../../guides/format-selection.md) for detailed recommendations.

## Next Steps

- [Reading Records](reading-records.md) - Basic record access
- [BIBFRAME Conversion](../../guides/bibframe-conversion.md) - RDF conversion
- [Format Support](../../reference/formats.md) - Full format reference
