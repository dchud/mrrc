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

The mapping follows the Library of Congress MARC to Dublin Core stylesheet and
crosswalk; [Format Support](../../reference/formats.md#dublin-core) lists the
fields each element reads.

## MODS

```python
# Convert to MODS XML
mods_str = record.to_mods()

# Parse from MODS XML
record = mrrc.mods_to_record(mods_xml_str)
```

The mapping follows the Library of Congress MARC 21 to MODS 3.8 mapping;
[Format Support](../../reference/formats.md#mods) lists the fields each MODS
element reads and what a round trip through MODS loses.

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

See [Format Selection Guide](../../guides/format-selection.md) for detailed recommendations.

## Next Steps

- [Reading Records](reading-records.md) - Basic record access
- [Format Support](../../reference/formats.md) - Full format reference
