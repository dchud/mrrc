# Migration Guide: pymarc to mrrc

This guide helps existing pymarc users migrate to mrrc, a high-performance Rust-based MARC library with Python bindings.

## Overview

**mrrc** is a Rust-based MARC library with Python bindings, providing:

- **High performance** Rust implementation with Python convenience
- **pymarc-compatible API** - most pymarc code runs after changing the import; [Known Differences](#known-differences-from-pymarc) lists the exceptions
- **Type-safe** design with comprehensive error handling
- **Native Python integration** through PyO3 bindings with familiar data structures
- **All standard MARC operations** including reading, writing, and format conversions

## Installation

```bash
pip install mrrc
```

## Quick Start

### Before (pymarc)
```python
import pymarc

# Reading records
with open('records.mrc', 'rb') as f:
    reader = pymarc.MARCReader(f)
    for record in reader:
        print(record['245']['a'])

# Writing records
writer = pymarc.MARCWriter(open('output.mrc', 'wb'))
field = pymarc.Field('245', ['1', '0'], [pymarc.Subfield('a', 'Title')])
record = pymarc.Record()
record.add_field(field)
writer.write(record)
writer.close()
```

### After (mrrc) - pymarc-Compatible

**mrrc supports nearly identical pymarc syntax:**

```python
import mrrc

# Reading records — MARCReader takes a file path, a file object,
# or bytes. It parses records with the GIL released, so threads
# reading separate files parse in parallel.
reader = mrrc.MARCReader('records.mrc')
for record in reader:
    print(record['245']['a'])  # pymarc dictionary syntax works!
    print(record.title)        # Property access (same as pymarc)

# Writing records - inline construction (similar to pymarc)
with open('output.mrc', 'wb') as f:
     with mrrc.MARCWriter(f) as writer:
         record = mrrc.Record(fields=[
             mrrc.Field('245', indicators=['1', '0'], subfields=[
                 mrrc.Subfield('a', 'Title'),
             ]),
         ])
         writer.write(record)
```

## API Comparison

### Record Creation

| Operation | pymarc | mrrc | Same? |
|-----------|--------|------|-------|
| Create empty record | `pymarc.Record()` | `mrrc.Record()` | **Same** |
| Create with leader | `pymarc.Record(leader='...')` (a string or `Leader`) | `mrrc.Record(leader='...')` (a string or `Leader`) | **Same** |
| Add control field | `record.add_field(Field('001', data='value'))` | `record.add_control_field('001', 'value')` or `record.add_field(Field('001', data='value'))` | Similar |
| Add data field | `record.add_field(field)` | `record.add_field(field)` | **Same** |

### Field Creation

| Operation | pymarc | mrrc | Same? |
|-----------|--------|------|-------|
| Create field | `Field('245', ['1','0'], [Subfield('a', 'Title')])` | `Field('245', indicators=['1','0'], subfields=[Subfield('a', 'Title')])` (also valid in pymarc) | Similar |
| Create control field | `Field('001', data='12345')` | `Field('001', data='12345')` | **Same** |
| Short or numeric tag | `Field('1')`, `Field(1)` have tag `'001'` | `Field('1')`, `Field(1)` have tag `'001'` | **Same** |
| Control field check | `field.control_field` | `field.control_field` (read-only) | **Same** |
| Add subfield | `field.add_subfield('a', 'value')` | `field.add_subfield('a', 'value')` | **Same** |
| Add subfield at position | `field.add_subfield('a', 'value', pos=2)` | `field.add_subfield('a', 'value', pos=2)` | **Same** |
| Get subfields | `field.get_subfields('a')` | `field.get_subfields('a')` | **Same** |
| All subfields | `field.subfields` (list attribute) | `field.subfields()` (method) | Different |
| Iterate subfields | `for code, value in field:` | `for code, value in field:` | **Same** |
| Access subfield | `field['a']` | `field['a']` | **Same** |
| Missing subfield | `field['z']` raises KeyError | `field['z']` raises KeyError | **Same** |
| Safe subfield access | `field.get('z')` returns None | `field.get('z')` returns None | **Same** |

### Reading/Writing

| Operation | pymarc | mrrc | Same? |
|-----------|--------|------|-------|
| Create reader | `MARCReader(file_obj)` | `MARCReader('path.mrc')` or `MARCReader(file_obj)` | Enhanced |
| Permissive mode | `MARCReader(f, permissive=True)` | `MARCReader(f, permissive=True)` | **Same** |
| Unicode flag | `MARCReader(f, to_unicode=True)` | `MARCReader(f, to_unicode=True)` | **Same** |
| Positional arguments | `MARCReader(f, True, True)` (`to_unicode`, `force_utf8`) | `MARCReader(f, True, True)` | **Same** |
| Read record | `next(reader)` | `next(reader)` | **Same** |
| Write record | `writer.write(record)` | `writer.write(record)` | **Same** |
| Iterate | `for record in reader:` | `for record in reader:` | **Same** |
| Context manager | Manual close required | `with MARCWriter(f) as w:` | Enhanced |

### Accessing Data

| Operation | pymarc | mrrc | Same? |
|-----------|--------|------|-------|
| Get title | `record.title` | `record.title` | **Same** |
| Get field | `record['650']` | `record['650']` (first) or `record.get_fields('650')` (all) | **Same** |
| Check if field exists | `'245' in record` | `'245' in record` | **Same** |
| Get all fields | `for field in record:` | `for field in record:` | **Same** |
| Field list | `record.fields` (list attribute) | `record.fields()` (method) | Different |
| Control field data | `record['001'].data` | `record['001'].data` or `record.control_field('001')` | **Same** |
| Missing field | `record['999']` raises KeyError | `record['999']` raises KeyError | **Same** |
| Safe field access | `record.get('999')` returns None | `record.get('999')` returns None | **Same** |

## API Compatibility

**mrrc provides excellent pymarc API compatibility** with support for all major operations:

### Record Field Access - Dictionary-Style (Identical to pymarc)
```python
# Dictionary-style access works exactly like pymarc
field = record['245']                      # Get first 245 field (raises KeyError if missing)
all_fields = record.get_fields('245')      # Get all 245 fields

# Safe access with .get() (returns None if missing)
field = record.get('245')                  # Get first field, None if missing
field = record.get('999', default_field)   # With default value

# Check if field exists (identical to pymarc)
if '245' in record:
    title_field = record['245']
```

### Field Subfield Access - Dictionary-Style (Identical to pymarc)
```python
# Dictionary-style access works exactly like pymarc
title = field['a']                          # Get first 'a' subfield
if 'a' in field:
    value = field['a']

# A missing subfield raises KeyError, as in pymarc 5
try:
    value = field['z']
except KeyError:
    value = None

# get() returns None (or a default) instead of raising. When probing for
# subfields that are often absent, it is faster than catching KeyError.
value = field.get('z')                      # None if there is no $z
value = field.get('z', '')                  # '' if there is no $z

# A subfield code is one character: field['ab'] raises KeyError,
# field.get('ab') returns None, and 'ab' in field is False. Storing such a
# code (Subfield('ab', v), add_subfield('ab', v), field['ab'] = v) raises
# ValueError; pymarc stores it

# Get all values for a code
all_subfields = field.get_subfields('a')   # Get list of 'a' subfield values

# Iterate over all subfields, as in pymarc; each unpacks as (code, value)
for code, value in field:
    print(f"{code}: {value}")
for subfield in field.subfields():         # pymarc: the field.subfields attribute
    print(f"{subfield.code}: {subfield.value}")

# Get subfields as dictionary
subfield_dict = field.subfields_as_dict()
```

### Field Operations (Identical to pymarc)
```python
field.add_subfield('a', 'value')       # Identical to pymarc
field.add_subfield('a', 'val', pos=2)  # Positional insert
field.get_subfields('a')               # Get list of values - identical to pymarc
field.delete_subfield('a')             # Delete subfield by code
field.subfields_as_dict()              # Get all subfields as dict
field.subfields()                      # Get all Subfield objects (a method; an attribute in pymarc)
field.is_control_field()               # False for data fields (identical to pymarc)
field.value()                          # Stripped subfield values, space-joined
field.format_field()                   # Display text: skips $6, " -- " before 6XX $v/$x/$y/$z
```

### Record Operations (Identical to pymarc + Extensions)
```python
# Standard pymarc operations
record.add_field(field1, field2)       # Add one or more fields
record.remove_field(field1, field2)    # Remove specific field objects (see Known Differences, 6)
record.remove_fields('245', '650')    # Remove all fields with matching tags
record.add_ordered_field(field)        # Insert before the first higher tag
record.add_grouped_field(field)        # Insert before the first higher tag group (first digit)
record.add_field(field)                # Add field (accepts multiple: add_field(f1, f2, f3))
record.get_fields('650', '651')        # Get fields for multiple tags
record.get_linked_fields(field)        # 880s sharing field's $6 occurrence number;
                                       # MissingLinkedFields if there are none

# Record accessors (all are @property, matching pymarc)
record.title                           # 245 $a and $b
record.author                          # First 100/110/111, as format_field() text
record.isbn                            # ISBN in the first 020 $a, without hyphens
record.issn                            # 022 $a
record.issnl                           # 022 $l
record.issn_title                      # 222 $a and $b
record.sudoc                           # 086, as format_field() text
record.uniformtitle                    # First 130/240, as format_field() text
record.publisher                       # 260 $b, or 264 $b with second indicator 1
record.pubyear                         # $c of that field, as cataloged (str)
record.subjects                        # 6XX subject fields (list of Field)
record.addedentries                    # 7XX added entry fields (list of Field)
record.series                          # 440/490/800/810/811/830 fields (list of Field)
record.notes                           # 5XX note fields (list of Field)
record.location                        # 852 fields (list of Field)
record.physicaldescription             # 300 fields (list of Field)
record.uniform_title                   # Alias for uniformtitle
record.physical_description            # Alias for physicaldescription

# Serialization (pymarc-compatible)
record.as_marc()                       # ISO 2709 bytes
record.as_json()                       # pymarc MARC-in-JSON string
record.as_dict()                       # pymarc-compatible dict
```

For field selection beyond `get_fields(*tags)` — matching on indicators, tag
ranges, subfield presence, or a regex over subfield values — see the
[Query DSL guide](query-dsl.md). It's an mrrc extension with no pymarc
equivalent.

### Control Fields (Unified with Field)
```python
# Control fields are Field instances, as in pymarc
cf = Field('001', data='12345')
print(cf.data)                  # '12345'
print(cf.is_control_field())    # True
print(cf.control_field)         # True, pymarc's attribute; read-only in mrrc
print(isinstance(cf, Field))    # True

# As in pymarc, the tag decides the kind of field: a tag below 010 made of
# digits is a control field, with or without data; any other tag is a data
# field, and data is ignored
print(Field('001').is_control_field())             # True
print(Field('001').data)                           # None
print(Field('245', data='x').is_control_field())   # False

# As in pymarc, a string of digits that is not three characters long, or a
# tag that is not a string, becomes a three-digit tag
print(Field('1', data='x').tag)                    # '001'
print(Field(245).tag)                              # '245'

# ControlField makes a control field whatever the tag, for the
# non-standard control fields some systems write
from mrrc import ControlField
cf = ControlField('001', '12345')
print(cf.data)                  # '12345'
print(ControlField('FMT', 'BK').is_control_field())   # True
```

### Leader Access - Attribute-Based and Position-Based
```python
# Attribute-based access, matching pymarc: record.leader is an attribute,
# str(record.leader) is the 24-character leader string.
leader = record.leader
leader.record_status = 'c'          # Set record status
leader.record_type = 'a'            # Set record type
leader.bibliographic_level = 'd'    # Set bibliographic level

# pymarc's property names read and write the same positions
leader.type_of_record = 'a'         # Same position as record_type
leader.coding_scheme = 'a'          # Same position as character_coding

# Position-based access (also available for pymarc compatibility)
leader[5] = 'c'                     # Set record status at position 5
leader[6] = 'a'                     # Set record type at position 6

# Slice access to get multiple positions
record_length = leader[0:5]         # First 5 chars, e.g. '00714'
cataloging_form = leader[18]        # Get cataloging form char at position 18

# Numeric positions are zero-padded strings, as in pymarc
leader.record_length                # '00714', the same as leader[0:5]
leader.base_address = '00205'       # Assign a string of the full width

# Position and property access are automatically synchronized
leader.record_status = 'd'
assert leader[5] == 'd'             # Position-based access reflects property change
```

### Reader/Writer Interface
```python
# Reading — pass a path string or pathlib.Path, a file object, or bytes.
# Whatever the source, the reader parses records with the Python GIL
# released, so threads reading separate files parse in parallel.
reader = mrrc.MARCReader('records.mrc')
for record in reader:              # Standard iteration
    print(record.title)

with open('records.mrc', 'rb') as f:
    for record in mrrc.MARCReader(f):   # Python file object
        print(record.title)
reader = mrrc.MARCReader(marc_bytes)    # In-memory data

# Writing (identical to pymarc, with context manager support)
with open('output.mrc', 'wb') as out:
    with mrrc.MARCWriter(out) as writer:
        writer.write(record)       # Same method name as pymarc

# MARC-in-JSON files, written and read as pymarc writes and reads them
writer = mrrc.JSONWriter(open('output.json', 'w'))
writer.write(record)
writer.close()                     # Writes the closing ] and closes the file
for record in mrrc.JSONReader('output.json'):
    print(record.title)
```

## API Differences

Most pymarc code runs unchanged after the import changes. These are the
changes a port needs most often; [Known Differences](#known-differences-from-pymarc)
lists the rest.

### 1. Field Constructor
pymarc's `Field()` takes indicators and subfields as its second and third
positional arguments. mrrc's second and third positional parameters are
the two indicators, so pass `indicators=` and `subfields=` by keyword, a
form pymarc also accepts:
```python
# pymarc
field = pymarc.Field('245', ['1', '0'], [pymarc.Subfield('a', 'Title')])

# mrrc - both work
field = mrrc.Field('245', indicators=['1', '0'],
                   subfields=[mrrc.Subfield('a', 'Title')])
field = mrrc.Field('245', '1', '0', subfields=[mrrc.Subfield('a', 'Title')])
```

### 2. `fields()` and `subfields()` Are Methods {#fields-and-subfields-are-methods}
pymarc's `record.fields` and `field.subfields` are lists; mrrc's are
methods that return a new list:
```python
# pymarc
for field in record.fields:
    for subfield in field.subfields:
        print(subfield.code, subfield.value)

# mrrc
for field in record.fields():
    for subfield in field.subfields():
        print(subfield.code, subfield.value)
```
Appending to the returned lists does not change the record or field: use
`record.add_field()` and `field.add_subfield()`. As in pymarc, `for subfield
in field` iterates the subfields, and a `Subfield` unpacks as `code, value =
subfield`.

### 3. Optional: Extended Convenience Properties
mrrc extends pymarc with additional convenience names:
```python
# All pymarc properties work:
record.title               # Get title
record.author              # Get author
record.isbn                # Get ISBN

# Plus additional names:
record.uniform_title       # Same as record.uniformtitle
record.physical_description  # Same as record.physicaldescription
record.is_book()           # Check if book
record.is_serial()         # Check if serial
record.is_music()          # Check if music
```

## Other pymarc API

### Serialization Methods
```python
record.as_marc()           # ISO 2709 bytes
record.as_json()           # pymarc-compatible MARC-in-JSON
record.as_dict()           # pymarc-compatible dict
str(record)                # pymarc's text: "=LDR  ...", then one line per field
field.as_marc()            # Field-level binary (UTF-8; pymarc's takes an encoding)
field.value()              # Stripped subfield values, space-joined
field.format_field()       # Display text: skips $6, " -- " before 6XX $v/$x/$y/$z
```

### Module-Level Functions
```python
import mrrc

records = mrrc.parse_xml_to_array(xml_str)    # Also a path or file object
records = mrrc.parse_xml_to_array(xml_str, strict=True, normalize_form='NFC')
xml_bytes = mrrc.record_to_xml(record, namespace=True)  # pymarc's bytes
records = mrrc.parse_json_to_array('records.json')  # Also a file object or JSON text
mrrc.map_records(func, 'a.mrc', 'b.mrc')      # Paths or file objects
```

### Constants
```python
from mrrc import LEADER_LEN, END_OF_FIELD, END_OF_RECORD, SUBFIELD_INDICATOR
```

### Exception Hierarchy
```python
from mrrc import MrrcException
```

See the [error handling reference](../reference/error-handling.md) for the full
hierarchy and the pymarc exception name mapping.

## New Features Beyond pymarc

mrrc adds conversion to and from other formats (`record.to_xml()`,
`record.to_mods()`, `mrrc.read()`, `mrrc.write()`; see
[Format Support](../reference/formats.md) and
[Format Selection](format-selection.md)), the [Query DSL](query-dsl.md),
the record-type checks above, and the `recovery_mode` reader option
described under [Error Handling](#error-handling).

## Migration Checklist

**Minimal changes needed:**

- [ ] Replace `import pymarc` with `import mrrc`
- [ ] Pass `indicators=` and `subfields=` to `Field()` by keyword where pymarc code passes them positionally
- [ ] Call `record.fields()` and `field.subfields()` where pymarc code uses the `fields` and `subfields` attributes
- [ ] Check the remaining [Known Differences](#known-differences-from-pymarc); dictionary access, Record properties, and iterating a reader, record, or field work as in pymarc

**Optional enhancements:**

- [ ] Pass file paths to `MARCReader('file.mrc')` where pymarc code opens the file only to read it
- [ ] Use record-type checks like `record.is_book()` and `record.is_serial()`
- [ ] Update writers to use context managers: `with mrrc.MARCWriter(f) as w:` (better resource management)
- [ ] Use `record.as_marc()`, `record.as_json()`, `record.as_dict()` for serialization

## Error Handling

### Permissive Mode (pymarc-compatible)

pymarc's `MARCReader` yields `None` for records that fail to parse,
letting callers skip bad records and keep processing; pymarc 5 does this
whether or not `permissive=True` is passed. mrrc yields `None` in the same
way when `permissive=True` is passed. Without it, mrrc's default recovery
mode applies (see [Recovery Mode](#recovery-mode-mrrc-specific)):

```python
# Works the same in both pymarc and mrrc
for record in mrrc.MARCReader('records.mrc', permissive=True):
    if record is None:
        continue  # skip malformed record
    print(record.title)
```

After each iteration step, two pymarc-compatible accessors carry diagnostic
information about what was just read:

- `reader.current_chunk` — the bytes of the record that was just read from
  the source. Set on every successful chunk read, whether the parse then
  succeeded or failed. The byte count matches the record's leader-declared
  length.
- `reader.current_exception` — the typed `MrrcException` swallowed by the
  permissive read (`None` on a clean read). An error reading the source is
  raised in both libraries: the exception a file object's `read()` raised,
  unchanged, or `OSError` for a file path; mrrc raises `TypeError` for a
  file object that reads text instead of bytes.

```python
reader = mrrc.MARCReader('records.mrc', permissive=True)
for record in reader:
    if record is None:
        log.warning(
            "skipped malformed record (%d bytes): %s",
            len(reader.current_chunk) if reader.current_chunk else 0,
            reader.current_exception,
        )
        continue
    print(record.title)
```

For pymarc-equivalent error handling, use `permissive=True`. One
documented difference from pymarc:

- **`current_chunk` on byte-read errors:** When the underlying read of the
  next record's bytes fails before parsing begins (unusable record length,
  truncated stream), `current_chunk` keeps the bytes of the
  previous record, or is `None` if no record was read before, while
  `current_exception` holds the error. pymarc's `current_chunk` holds the
  partial bytes it read. For parse failures of fully-read chunks (the
  common case), `current_chunk` carries the full record bytes as pymarc
  does.

### MARCReader Arguments

`mrrc.MARCReader` takes pymarc's parameters (`to_unicode`, `force_utf8`,
`hide_utf8_warnings`, `utf8_handling`, `file_encoding`, `permissive`) in
pymarc's order and with pymarc's defaults, so a pymarc call that passes them
positionally means the same in mrrc. mrrc's own parameters
(`recovery_mode`, `validation_level`, `max_errors`, `character_coding`) are
keyword-only.

### to_unicode Flag

pymarc's `to_unicode=True` (the default) converts MARC-8 encoded records to
UTF-8. mrrc always converts MARC-8 to UTF-8 automatically — the conversion
happens in the Rust parsing layer and cannot be disabled. The `to_unicode`
kwarg is accepted for compatibility so existing scripts work unchanged.
Passing `to_unicode=False` emits a warning but has no effect.

### utf8_handling

mrrc accepts pymarc's `utf8_handling` with the same values and default. In
a record whose leader says UTF-8, `"strict"` (the default) makes invalid
UTF-8 an error, `"replace"` substitutes `U+FFFD`, and `"ignore"` drops the
bytes. Under `permissive=True`, a record rejected by `"strict"` yields
`None` with an `EncodingError` (E301) in `current_exception`, where pymarc
holds a `UnicodeDecodeError`. Under mrrc's default recovery mode the field
holding the bad bytes is dropped and the error recorded on `record.errors`,
as for any other recoverable error.

### MARC-8 Decoding and force_utf8

mrrc chooses each record's encoding the way pymarc does: leader position 09
`a` means UTF-8 and any other value means MARC-8. `force_utf8=True` decodes
every record as UTF-8 whatever the leader says, as in pymarc. For every
character in the MARC-8 tables, mrrc and pymarc produce the same text.

Differences:

- A MARC-8 character with no mapping becomes `U+FFFD`; pymarc substitutes a
  space and prints a warning to stderr. Under `validation_level="strict_marc"`
  mrrc raises `Marc8Error` (E302), a subclass of `EncodingError`.
- A character set designated into the half it isn't normally used in (Basic
  Cyrillic as G1, for example) is read correctly; pymarc substitutes spaces.
- An escape sequence immediately after `ESC s` is recognised. pymarc 5.4.1
  reads the byte after `ESC s` as a character, so it emits the rest of that
  sequence as text.

mrrc also offers `character_coding="detect"`, which reads a record as UTF-8
when its field data is valid UTF-8 containing non-ASCII bytes and otherwise
follows the leader. It suits files that mix MARC-8 records with UTF-8 records
whose leader still says MARC-8, where `force_utf8=True` would misread the
MARC-8 ones. See [Character Encoding](../reference/encoding.md#choosing-the-encoding).

### hide_utf8_warnings and file_encoding

pymarc writes a message to stderr for each MARC-8 character it cannot map
unless `hide_utf8_warnings=True`. mrrc never writes these messages, so it
accepts the flag and ignores it.

pymarc's `file_encoding` names the encoding of records whose leader does not
say UTF-8. Its default, `"iso8859-1"`, selects MARC-8 decoding for subfield
data and ISO 8859-1 for control fields. mrrc accepts only that default and
raises `ValueError` for any other value, because it decodes such records
only as MARC-8. It decodes their control fields as MARC-8 as well, which
gives the same text as pymarc for ASCII control-field data.

### Recovery Mode (mrrc-specific)

mrrc also offers a `recovery_mode` kwarg that goes beyond pymarc's permissive mode. Instead of skipping bad records entirely, recovery mode attempts to salvage valid fields from damaged records:

```python
# Attempt to recover partial data from malformed records
reader = mrrc.MARCReader('records.mrc', recovery_mode='lenient')
for record in reader:
    print(f"Got {len(record.get_fields())} fields")

# The default; handles errors the same way as 'lenient'
reader = mrrc.MARCReader('records.mrc', recovery_mode='permissive')
```

Recovery modes:
- `"permissive"` (default for the Python user surface) — salvage valid fields and yield the record with diagnostics attached on `record.errors`; a record that cannot be salvaged (an invalid leader, record length, or base address) raises its exception
- `"lenient"` — handles errors the same way as `"permissive"`
- `"strict"` — raise on any malformation

Note: `permissive=True` and `recovery_mode` other than `"strict"` cannot be combined — they represent different error-handling strategies. Use `permissive=True` for pymarc-compatible "skip bad records" behavior, or `recovery_mode` for mrrc's "salvage what you can" approach. Setting `permissive=True` without an explicit `recovery_mode` implicitly pairs it with `recovery_mode="strict"` so the pymarc-shape combo (inner raises, outer wrapper swallows) works without surprise.

mrrc's Python default matches the pymarc / marc4j / libmarc convention: a fresh `mrrc.MARCReader(file)` iterates past per-record defects rather than aborting on the first one. The trade-off is real: per-record defects live on `record.errors` rather than raising, and a record that cannot be salvaged raises its exception where pymarc yields `None` (pass `permissive=True` to get `None`). If you control the input and quality matters more than throughput, pass `recovery_mode="strict"` explicitly to make defects loud. See [A gentle case for choosing strict when feasible](../reference/error-handling.md#a-gentle-case-for-choosing-strict-when-feasible).

### Exception class names

mrrc keeps the same class names pymarc uses, so most `except` clauses
work after a port with only the import line changing:

```python
# pymarc
from pymarc import MARCReader, RecordDirectoryInvalid
# mrrc — same names, different package
from mrrc import MARCReader, RecordDirectoryInvalid
```

The full pymarc↔mrrc class-name mapping, the names mrrc deliberately
omits (and why), and the per-variant attribute reference live in the
[Error handling reference](../reference/error-handling.md). Two
porting-specific notes worth inlining here:

**Base class rename.** `from pymarc import PymarcException` fails at
import; replace with `from mrrc import MrrcException`, or alias on
import:

```python
from mrrc import MrrcException as PymarcException
```

**`FatalReaderError` catches different things.** mrrc derives the
fatal record-level classes (`RecordLengthInvalid`, `TruncatedRecord`,
`EndOfRecordNotFound`) from `MrrcException` (`TruncatedRecord` through
`EndOfRecordNotFound`), not from `FatalReaderError` as pymarc does. A
port writing `except FatalReaderError:` to catch a malformed-record
error won't catch what it expects. Two pymarc-compatible recipes:

```python
# Enumerate the four classes by name (matches what pymarc's
# `except FatalReaderError:` would have caught)
try:
    record = next(reader)
except (RecordLengthInvalid, TruncatedRecord, EndOfRecordNotFound,
        FatalReaderError):
    ...

# Or catch the mrrc base (broader — catches every typed mrrc error)
try:
    record = next(reader)
except MrrcException:
    ...
```

See [Known hierarchy divergences from pymarc](../reference/error-handling.md#known-hierarchy-divergences-from-pymarc)
in the reference for the rationale.

**Capping recovered errors with `max_errors`.** mrrc's `MARCReader` accepts a `max_errors=N` kwarg that caps the total number of `record.errors` entries accumulated across a `lenient` / `permissive` stream. The read that recovers the (N+1)-th error raises `mrrc.FatalReaderError` (E099) instead of yielding that record. pymarc has no equivalent. Pass `max_errors=0` (or omit the kwarg) to disable the cap. See [Capping recovered errors with `max_errors`](../reference/error-handling.md#capping-recovered-errors-with-max_errors).

## Known Differences from pymarc

1. **Record constructor**: mrrc's first positional parameter is the leader, where pymarc's is `data`, the bytes of a record to decode; pass the leader as `leader=` to write code that works in both. The leader may be a string or a `Leader` in both, and both set leader positions 10-11 to `22` and 20-23 to `4500`. With no leader, mrrc's `Record()` has the leader `00000nam a2200000   4500`, where pymarc's is blank apart from those positions (`          22        4500`)
2. **Writing sets leader position 09 in the output only**: mrrc's writers and `as_marc()` write UTF-8 and put `a` at leader position 09 of the written record, leaving `record.leader` unchanged; pymarc's `as_marc()` (with the default `to_unicode=True`) sets position 09 of `record.leader` itself
3. **Removing fields while iterating a record**: `for field in record` iterates handles taken before the loop, and each follows its field as others are removed, so a loop that removes fields visits every field. pymarc's loop skips the field after each one it removes. Removing the fields of a `get_fields()` list one at a time works the same in both
4. **`fields()` and `subfields()` are methods**: pymarc's `record.fields` and `field.subfields` are lists (see [API Differences](#fields-and-subfields-are-methods)); iterating a record or a field works as in pymarc
5. **Field handles, not shared objects**: fields obtained from a record are live handles — in-place edits persist exactly as in pymarc, but each lookup returns a distinct handle object (`record['245'] is record['245']` is `False`), so don't compare fields with `is` or `id()`
6. **A removed field's handles raise**: handles follow their field when other fields are added or removed, as pymarc's field objects do, and, as in pymarc, a field passed to `remove_field` stays usable once removed: it holds the removed content and can be edited and added to a record again. Other handles to a removed field raise `mrrc.StaleFieldError`, as do handles to fields removed by tag, where pymarc's field objects stay usable apart from the record. Removing a field again raises `mrrc.FieldNotFound` in both. A handle follows its field across at least 8,192 insertions and removals; past that it may raise `StaleFieldError`
7. **Leader numeric positions hold digits**: `record_length`, `base_address`, `indicator_count`, and `subfield_code_count` are strings as in pymarc, but assigning one takes a string of ASCII digits of the position's width and raises `mrrc.BadLeaderValue` for any other string; pymarc raises `BadLeaderValue` only for a string of the wrong width (both raise `TypeError` for an `int`)
8. **Subfield codes and indicators are one character**: `Subfield()`, `add_subfield()`, and `field[code] = value` raise `ValueError` for a code that is not exactly one character, including `''`; pymarc stores any string as a code (and `field['ab'] = v` raises `KeyError` there when the field has no `$ab`). Lookups give pymarc's results for a field with no such subfield: `field['ab']` raises `KeyError`, `field.get('ab')` returns `None`, and `'ab' in field` is `False`. Likewise `Field()`, `indicator1`, `indicator2`, and assigning to `indicators` raise `ValueError` for an indicator that is not exactly one character, where pymarc stores any string. Reading MARCXML, `xml_to_record`, `xml_to_records`, and `parse_xml_to_array` raise `mrrc.XmlError` for a subfield `code` that is not exactly one character and an `ind1` or `ind2` longer than one character, and read an empty or missing indicator as a blank; pymarc keeps a longer indicator or code as written and an empty indicator as `''`, drops a subfield whose `code` is empty, and raises `KeyError` for a subfield with no `code`
9. **Tags are three characters**: `Field()` normalizes a tag as pymarc does (`'1'` and `1` become `'001'`), but a tag that is still not three characters long, such as `'1234'`, `'ab'`, or `None`, raises `ValueError`; pymarc keeps it as given (or as `str()` of the value). Assigning `field.tag` normalizes and checks the tag the same way, where pymarc stores the value as given; in both, the field keeps its kind
10. **`control_field` is read-only**: pymarc lets code assign `field.control_field`, after which its methods treat the field as the other kind; mrrc raises `AttributeError`, since the tag decides the kind of field when it is created
11. **Malformed `$6` linkage in `get_linked_fields`**: for a field with no `$6` (or an empty one), mrrc returns an empty list, where pymarc returns the 880 fields that also have no `$6`; and an 880 field whose `$6` has no hyphen matches nothing in mrrc, where pymarc raises `IndexError` for every field of that record. mrrc's `get_linked_field`, `get_original_field`, and `get_field_pairs`, which pymarc does not have, match occurrence numbers the same way
12. **Control fields without data**: `Field('001')` has `data` of `None` in both libraries. mrrc writes such a field with empty data, and `data` reads `''` once it is added to a record; pymarc writes the text `None`
13. **`field.as_marc()` takes no encoding**: it returns UTF-8 bytes; pymarc's `as_marc(encoding)` requires the encoding argument
14. **Records that fail to parse**: pymarc yields `None` for them. mrrc does so with `permissive=True`; without it, mrrc yields the fields it can salvage with the errors on `record.errors`, and raises for a record it cannot salvage (see [Error Handling](#error-handling))
15. **Encoding**: invalid UTF-8 and MARC-8 characters with no mapping are handled as described under [utf8_handling](#utf8_handling) and [MARC-8 Decoding and force_utf8](#marc-8-decoding-and-force_utf8)
16. **Reading past damaged records**: after a `RecordLengthInvalid` or `EndOfRecordNotFound`, pymarc ends the iteration. mrrc goes on to the next record: for a record length that is not five digits or is less than 24, it skips through the next record terminator (`0x1D`)
17. **Whitespace between and after records**: mrrc skips spaces, tabs, CRs, and LFs where a leader is expected, so line endings between records or after the last one are not read as records. pymarc reads them as the start of a record: whitespace between records yields `None` with an error such as `EndOfRecordNotFound` and ends the iteration, so every record after it is lost, and whitespace after the last record yields `None` with `TruncatedRecord` in `current_exception` when it is fewer than five bytes and `RecordLengthInvalid` otherwise
18. **Trailing bytes too few for a leader**: fewer than 24 bytes after the last record, other than whitespace, raise `TruncatedRecord` in mrrc. pymarc gives `TruncatedRecord` when fewer than five bytes remain or the first five read as a number, and `RecordLengthInvalid` otherwise
19. **Record length format**: mrrc reads a record length only from five ASCII digits, and raises `RecordLengthInvalid` for anything else in leader bytes 0-4. pymarc converts those bytes with `int()`, which also accepts forms such as `" 0150"`, `"+0150"`, and `"0_150"`
20. **JSON that is not MARC-in-JSON**: `JSONReader`, `parse_json_to_array`, and `json_to_record` raise `mrrc.JsonError` for text that is not JSON or not shaped as MARC-in-JSON, and `mrrc.RecordLeaderInvalid` for a leader that is not 24 characters, when the reader is created. pymarc raises `json.JSONDecodeError` for text that is not JSON, raises `KeyError` for a record with no leader only when iteration reaches that record, and reads some wrong shapes, such as a data field with no `subfields`, as a control field. mrrc reads a field whose value is a string as a control field and one whose value is an object as a data field, whatever its tag, as its MARCXML reader does; pymarc decides by the tag, so it drops the value of a string under a tag of 010 or above and the subfields of an object under a tag below 010
21. **Writers refuse output their format cannot represent**: mrrc's writers raise `mrrc.WriterError` for a record ISO 2709, XML, or MARC-in-JSON cannot hold, where pymarc writes output that does not read back. `as_marc()` and `MARCWriter` raise it for a delimiter or terminator byte (0x1D, 0x1E, 0x1F) in a tag, indicator, subfield code, or value, and for a field whose tag does not fit its kind: a data field tagged 001-009, or a control field tagged 010 or above (such as `FMT` from MARCXML), which ISO 2709 reads back as the other kind. They, `as_json()`, `as_dict()`, `to_xml()`, and `record_to_xml` raise it for a leader character outside ASCII; `to_xml()`, `record_to_xml`, `record_to_mods`, and the Dublin Core XML writers raise it for a character XML 1.0 does not allow, such as a C0 control character other than tab, line feed, and carriage return. pymarc writes those bytes into the record or the XML, so its record reads back with different fields and its XML is rejected by XML parsers
22. **A field that belongs to another record is copied when added**: `add_field`, `add_ordered_field`, `add_grouped_field`, and `Record(fields=...)` make the field passed in the record's own, as pymarc does, unless it already belongs to a record (this one or another); then the record gets a copy, and edits through the field change only the record it came from. In pymarc the two records share one field object
23. **A leader belongs to one record**: `record.leader = other.leader` gives `record` a copy, where pymarc shares one leader object between the two records. `Record(leader=other.leader)` copies it in both. A `Leader` no record has yet becomes the new record's leader in mrrc, so later edits through it change the record; pymarc's constructor copies it
24. **Leader characters are ASCII**: `Leader("...")`, `record.leader = "..."`, `leader[position] = ...`, and every leader property setter raise `mrrc.BadLeaderValue` for a character that is not ASCII, since the readers reject such a byte; pymarc stores it
25. **`Subfield` is not a tuple**: it unpacks, indexes, compares, and hashes as the tuple `(code, value)`, as pymarc's `Subfield` named tuple does, but `isinstance(subfield, tuple)` is `False`, it has no `_replace`, `_asdict`, or `_fields`, and it cannot be pickled or deep-copied (fields and records can). Its `repr()` is `<Subfield code=a value=b>` and its `str()` is `$ab`, where pymarc's are `Subfield(code='a', value='b')`
26. **Fields compare by content**: `field == other` compares the tag and the indicators and subfields, or a control field's data, where pymarc's `Field` has no `__eq__` and `==` compares identity. So `list.remove(field)`, `field in fields`, and `record.remove_field()` given a field from elsewhere match any field with the same content
27. **pymarc names mrrc does not have**: `XMLWriter` (write `record_to_xml(record)` for each record inside a `<collection>` element), `TextWriter` (`str(record)` gives a record's text), `MARCMakerReader`, `RawField`, `marc8_to_unicode` (the readers decode MARC-8 themselves), and pymarc's lower-level XML helpers `parse_xml`, `map_xml`, `XmlHandler`, and `record_to_xml_node`
28. **Authority and holdings records**: pymarc has no classes for them; its `MARCReader` returns a `Record` for any record type, and so does mrrc's, with the pymarc behavior this guide describes. mrrc's `AuthorityMARCReader` and `HoldingsMARCReader` return `AuthorityRecord` and `HoldingsRecord`, which are not pymarc-shaped: their fields are not subscriptable (`field['a']`), `get_fields()` needs a tag, `record['100']` and `remove_field()` are missing, and their `Leader` lacks pymarc's property names. Use `MARCReader` for pymarc-compatible code
29. **`record_to_xml` writes control fields first**: the MARCXML schema requires every `controlfield` before every `datafield`, so mrrc's `record_to_xml()` writes them in that order, as `to_xml()` does. pymarc writes every field in record order, so for a record with a control field after a data field (as `add_field()` makes when it appends a 001 after a 245) its output does not match the schema. For a record already in that order, the bytes are the same as pymarc's

## Getting Help

- **Documentation**: See class docstrings in Python (IDE autocomplete available)
- **Type hints**: Full `.pyi` stub file provides IDE support
- **Examples**: See test files for comprehensive examples
- **Issues**: Report bugs at https://github.com/dchud/mrrc/issues

## Contributing

We welcome contributions! The project is structured as:
- `src/`: Core Rust MARC library
- `src-python/`: PyO3 bindings (the compiled `mrrc._mrrc` extension)
- `mrrc/`: Python wrapper and type stubs
- `tests/`: Integration tests

To build locally:
```bash
uv sync --all-extras
uv run maturin develop
```
