# Python Quickstart

Get started with MRRC in Python in 5 minutes.

## Install

```bash
pip install mrrc
```

## Read Records

```python
from mrrc import MARCReader

# Pass filename for best performance
for record in MARCReader("records.mrc"):
    print(record.title)
```

This approach reads the file with Rust I/O instead of calls to Python's `read()`. The reader releases Python's GIL while it parses records, whatever it reads from, so threads that each read their own file parse in parallel.

By default the reader salvages the valid fields of a malformed record and lists each problem in `record.errors`. Use `permissive=True` to get `None` for such records instead, as pymarc does, or `recovery_mode="strict"` to raise on the first problem. See the [error handling guide](../guides/migration-from-pymarc.md#error-handling) for details.

## Access Fields

```python
# Get a specific field; record["245"] raises KeyError if missing,
# record.get("245") returns None instead
field = record.get("245")  # Title field
if field:
    print(field["a"])  # Title proper

# Get all fields with a tag; field["a"] raises KeyError if a field has
# no $a, field.get("a") returns None instead
for field in record.get_fields("650"):
    print(field.get("a"))  # Subject heading

# Use convenience properties (not methods — no parentheses)
print(record.title)
print(record.author)
print(record.isbn)
```

## Create Records

```python
from mrrc import Record, Field, Leader, Subfield

# Build a record inline (pymarc-style)
record = Record(fields=[
    Field("245", indicators=["1", "0"], subfields=[
        Subfield("a", "My Book Title"),
        Subfield("c", "by Author Name"),
    ]),
    Field("100", "1", " ", subfields=[Subfield("a", "Author Name")]),
])

# Add a control field
record.add_control_field("001", "123456789")
```

You can also build records incrementally with `add_subfield()` and `add_field()`:

```python
field = Field("650", " ", "0")
field.add_subfield("a", "Subject heading")
record.add_field(field)
```

## Write Records

```python
from mrrc import MARCWriter

with MARCWriter("output.mrc") as writer:
    writer.write(record)
```

## Convert Formats

```python
import mrrc

# To MARC-in-JSON (the same text pymarc's as_json() returns)
json_str = record.as_json()

# To MARCXML
xml_str = record.to_xml()

# Back from MARC-in-JSON
restored = mrrc.json_to_record(json_str)
```

## Next Steps

- [Reading Records Tutorial](../tutorials/python/reading-records.md) - Detailed reading guide
- [Writing Records Tutorial](../tutorials/python/writing-records.md) - Creating and modifying records
- [Migration from pymarc](../guides/migration-from-pymarc.md) - For existing pymarc users
- [Python API Reference](../reference/python-api.md) - Full API documentation
