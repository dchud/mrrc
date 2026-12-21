# Reading Records (Python)

Learn to read MARC records from files and work with their contents.

## Basic Reading

Pass a filename directly for best performance—the file is read with Rust I/O, and Python's GIL is released while records are parsed:

```python
from mrrc import MARCReader

for record in MARCReader("records.mrc"):
    print(record.title)
```

You can also use a file object if needed (e.g., for network streams), though the reader then reads it through calls to its Python `read()` method:

```python
with open("records.mrc", "rb") as f:
    for record in MARCReader(f):
        print(record.title)
```

See [Threading in Python](../../guides/threading-python.md) for details on GIL behavior and multi-threaded performance.

## Reading from Memory

```python
# Read from bytes
data = open("records.mrc", "rb").read()
for record in MARCReader(data):
    print(record.title)
```

## Accessing Fields

### Dictionary-Style Access

```python
# Get first field by tag, then subfield
title = record["245"]["a"]       # First 245 field, subfield 'a'
author = record["100"]["a"]      # First 100 field, subfield 'a'

# Check if field exists
if "650" in record:
    subjects = record.get_fields("650")
```

### Get Multiple Fields

```python
# Get all fields with a tag
for field in record.get_fields("650"):
    print(field.get("a"))  # None if the field has no $a
```

## Control Fields

Control fields (001-009) contain unstructured data:

```python
# Access control field data
control_number = record.get("001")
if control_number:
    print(control_number.data)

# Or use the convenience method
control_number = record.control_field("001")
```

## Convenience Properties

MRRC provides pymarc's property shortcuts for common data (no parentheses
needed):

```python
record.title           # 245 $a and $b
record.author          # first 100, 110, or 111, as format_field() text
record.isbn            # first 020 $a, digits only
record.issn            # 022 $a
record.publisher       # 260 $b, or 264 $b with second indicator 1
record.pubyear         # $c of the same field, as cataloged ("c1985.")
record.subjects        # 6XX subject fields, as Field objects
```

```python
for subject in record.subjects:
    print(subject.format_field())   # "Cats -- Behavior -- France."
```

## Working with Subfields

```python
field = record["245"]

# Get first subfield value; raises KeyError if there is no $a
title = field["a"]

# Or get None (or a default) instead of an exception
subtitle = field.get("b")

# Get all values for a subfield code
all_a_values = field.subfields_by_code("a")

# Iterate over all subfields
for subfield in field.subfields():
    print(f"${subfield.code}: {subfield.value}")
```

## Working with Indicators

```python
field = record["245"]

# Access indicators
ind1 = field.indicator1
ind2 = field.indicator2

# Indicators affect meaning:
# 245 indicator2 = number of nonfiling characters
# "4" means skip "The " when filing
```

## Error Handling

```python
from mrrc import MARCReader

try:
    for record in MARCReader("records.mrc"):
        try:
            print(record.title)
        except Exception as e:
            print(f"Error processing record: {e}")
except FileNotFoundError:
    print("File not found")
```

### Permissive Mode

When processing files that may contain malformed records, use
`permissive=True` to get `None` for each record that fails to parse, with
the exception in `reader.current_exception`. This matches pymarc's
`permissive` flag behavior:

```python
for record in MARCReader("records.mrc", permissive=True):
    if record is None:
        continue  # skip malformed record
    print(record.title)
```

### Recovery Mode

Without `permissive=True`, the reader uses `recovery_mode="permissive"`: it
salvages the valid fields of a damaged record, yields the record, and lists
each problem in `record.errors`. `recovery_mode="lenient"` also salvages
fields, and `recovery_mode="strict"` raises on the first problem:

```python
# Recover partial data and report what was wrong
for record in MARCReader("records.mrc", recovery_mode="lenient"):
    print(f"Got {len(record.get_fields())} fields")
    for err in record.errors:
        print(f"  [{err.code}] {err}")
```

See the [error handling reference](../../reference/error-handling.md#recovery-modes-and-errors)
for details on the differences between `permissive` and `recovery_mode`.

## Complete Example

This example analyzes a MARC file to summarize the collection by language and material type:

```python
#!/usr/bin/env python3
"""Analyze a MARC file for collection statistics."""

from collections import Counter
from mrrc import MARCReader

def analyze_collection(path):
    languages = Counter()
    material_types = Counter()
    total = 0

    for record in MARCReader(path):
        total += 1

        # Language from 008 positions 35-37
        fixed = record.control_field("008")
        if fixed and len(fixed) >= 38:
            lang = fixed[35:38]
            languages[lang] += 1

        # Material type from leader
        leader = record.leader
        if leader.record_type == 'a':
            if leader.bibliographic_level == 'm':
                material_types["Book"] += 1
            elif leader.bibliographic_level == 's':
                material_types["Serial"] += 1
        elif leader.record_type == 'j':
            material_types["Music recording"] += 1
        elif leader.record_type == 'g':
            material_types["Video"] += 1
        else:
            material_types["Other"] += 1

    print(f"Total records: {total}\n")
    print("Top 5 languages:")
    for lang, count in languages.most_common(5):
        print(f"  {lang}: {count}")
    print("\nMaterial types:")
    for mat_type, count in material_types.most_common():
        print(f"  {mat_type}: {count}")

if __name__ == '__main__':
    analyze_collection("records.mrc")
```

## Next Steps

- [Writing Records](writing-records.md) - Create and modify records
- [Querying Fields](querying-fields.md) - Advanced field searching
- [Python API Reference](../../reference/python-api.md) - Full API documentation
