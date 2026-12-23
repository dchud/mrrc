# Python API Reference

Complete Python API reference for MRRC.

!!! tip "Canonical Type Stubs"
    The file `mrrc/_mrrc.pyi` is the ground-truth type reference for the
    Python extension module. IDEs use it for autocompletion and type checking.
    If this page and the stub file disagree, the stub file is authoritative.

## Core Classes

### Record

A MARC bibliographic record: a leader and a list of fields, control and data,
in the order they were read or added, as in pymarc.

```python
from mrrc import Record, Field, Leader, Subfield

# Create a record with inline fields
record = Record(fields=[
    Field("245", indicators=["1", "0"], subfields=[
        Subfield("a", "Title"),
    ]),
])

# Or build incrementally
record = Record(Leader())
record.add_control_field("001", "123456789")
field = Field("245", "1", "0")
field.add_subfield("a", "Title")
record.add_field(field)

# The leader may be a Leader or a 24-character string, as in pymarc
record = Record(leader="00000nam a2200000 a 4500")
```

All record accessors (`title`, `author`, `isbn`, …) are read-only
properties, matching pymarc.

As in pymarc, records compare and hash by identity: `a == b` only when `a`
and `b` are the same object. To compare the content of two records, compare
their serializations, such as `a.as_marc() == b.as_marc()`.

::: mrrc.Record

**Dictionary access:**

```python
# record['xxx'] raises KeyError if tag is missing
field = record['245']      # Returns Field or raises KeyError

# Use record.get() for safe access (returns None if missing)
field = record.get('245')  # Returns Field or None
```

**Field handles:** fields obtained from a record (`record[tag]`,
`get_field`, `get_field_or_err`, `get_fields`, `fields`, iteration, the
pymarc field-list properties such as `subjects`, and the 880 linkage helpers
such as `get_linked_fields`) are live handles — every read and write goes
through to the record, so in-place edits persist, matching pymarc:

```python
record["245"].indicator1 = "1"        # persists
record["245"]["a"] = "New title /"    # persists
record["005"].data = "20260603120000.0"  # control fields too
```

Handles to the same field are distinct objects
(`record["245"] is record["245"]` is `False`) that share underlying
state — don't compare fields with `is` or `id()`.

A handle follows its field when other fields are added or removed. A
field passed to `remove_field` becomes a detached field holding the
removed content, which can be edited and added to a record again, as in
pymarc. Any other handle to a removed field raises
[`StaleFieldError`](#exceptions); re-fetch the field and retry. A handle
follows its field across at least 8,192 insertions and removals; past
that it may raise `StaleFieldError` too.

A field passed to `add_field`, `add_ordered_field`, `add_grouped_field`,
or `Record(fields=...)` becomes a handle to the field it added, so later
edits through it change the record, as in pymarc. A field that already
belongs to a record is copied instead and stays with its record.

Query results (`fields_matching`, `fields_by_indicator`,
`fields_in_range`, and related) are snapshots, not handles — edits to
them do not write back.

**Pickling and copying:** `pickle.dumps(record)` and `copy.deepcopy(record)`
keep the leader's 24 characters and every field exactly, in record order,
each field the same kind whatever its tag; `record.errors` is not pickled.
Fields and leaders pickle as well, and unpickle detached from any record.
`copy.copy` is shallow: the copy shares the record's fields, and a copied
field handle still writes through to its record.

### Field

A MARC field — both control fields and data fields use this class. As in
pymarc, the tag decides which: a tag below `010` made of digits creates a
control field, and any other tag creates a data field. `field.control_field`
(read-only) and `field.is_control_field()` say which kind a field is.

Also as in pymarc, the constructor makes a string of digits that is not three
characters long, or a tag that is not a string, into a three-digit tag:
`Field("1")`, `Field("0001")`, and `Field(1)` all have tag `"001"`, and
`Field(245)` has tag `"245"`. A tag that is still not three characters long,
such as `"1234"` or `"ab"`, raises `ValueError`; pymarc keeps it.

`field.tag` can be assigned, as in pymarc. The new tag is normalized and
checked as the constructor does, and a field from a record writes it through
to the record. The field keeps its kind, as in pymarc: a data field given a
tag below `010` stays a data field, and a control field given another tag
stays a control field. ISO 2709 cannot hold either, so `as_marc()` and
`MARCWriter` raise `WriterError` for such a record, where pymarc writes it.

A subfield code is one character. `Subfield()`, `add_subfield()`,
`field[code] = value`, and the [query classes](#query-dsl) raise `ValueError`
for a code that is not exactly one character, where pymarc stores any string;
lookups such as `field[code]`, `field.get(code)`, and `code in field` match no
subfield for such a code.

An indicator is one character. The constructor, `indicator1`, `indicator2`,
and assigning to `indicators` raise `ValueError` for a string that is not
exactly one character, where pymarc stores any string.

`field.indicators` returns an `Indicators` named tuple of `first` and
`second`, as in pymarc. It is a copy, and being a tuple it cannot be changed:
`field.indicators[0] = "1"` raises `TypeError`. To change the field, assign
`field.indicators = ("0", "4")` or set `indicator1` and `indicator2`.

Iterating a field yields its subfields in field order, as in pymarc; a control
field yields none.

```python
from mrrc import Field, Subfield

# Create a data field with indicators and subfields inline
field = Field("245", indicators=["1", "0"], subfields=[
    Subfield("a", "Main title :"),
    Subfield("b", "subtitle /"),
    Subfield("c", "by Author."),
])

# Create a control field
field = Field("001", data="12345")
print(field.control_field)  # True

# Or build incrementally
field = Field("245", "1", "0")
field.add_subfield("a", "Main title :")

# Access subfields
print(field["a"])      # "Main title :"
print(field.get("z"))  # None; field["z"] raises KeyError (no $z)
for code, value in field:
    print(f"${code} {value}")
```

::: mrrc.Field

### ControlField

A subclass of `Field` that builds a control field whatever the tag, for the
non-standard control fields some systems write, such as `FMT`. It normalizes
the tag as `Field` does. For a standard control field, `Field(tag,
data=value)` does the same.

```python
from mrrc import ControlField, Field

cf = ControlField("001", "12345")
print(cf.data)              # "12345"
print(cf.is_control_field())  # True
print(isinstance(cf, Field))  # True
print(ControlField("FMT", "BK").control_field)  # True
```

### Subfield

A subfield within a MARC field. It behaves as pymarc's `Subfield` named tuple
does: it unpacks as `code, value`, indexes as the tuple `(code, value)`,
compares and hashes as that tuple, and cannot be changed after it is created.

```python
from mrrc import Subfield

sf = Subfield("a", "value")
print(sf.code)   # "a"
print(sf.value)  # "value"
code, value = sf
print(sf[0], len(sf))           # "a" 2
print(sf == ("a", "value"))     # True
```

::: mrrc.Subfield

### Leader

The 24-byte MARC record header containing metadata.

```python
from mrrc import Leader

leader = Leader()
leader.record_type = "a"           # Language material
leader.bibliographic_level = "m"   # Monograph
leader.character_coding = "a"      # UTF-8
```

**Properties:**

| Property | Position | Description |
|----------|----------|-------------|
| `record_length` | 00-04 | Record length, a 5-digit string such as `"00714"` |
| `record_status` | 05 | Record status (n/c/d) |
| `record_type` | 06 | Type of record (a=language, c=music, etc.) |
| `bibliographic_level` | 07 | Bibliographic level (m=monograph, s=serial) |
| `control_record_type` | 08 | Type of control |
| `character_coding` | 09 | Character coding (space=MARC-8, a=UTF-8) |
| `indicator_count` | 10 | Indicator count, a 1-digit string (usually `"2"`) |
| `subfield_code_count` | 11 | Subfield code count, a 1-digit string (usually `"2"`) |
| `data_base_address` | 12-16 | Base address of data, a 5-digit string such as `"00205"` (pymarc's `base_address`) |
| `encoding_level` | 17 | Encoding level |
| `cataloging_form` | 18 | Descriptive cataloging form |
| `multipart_level` | 19 | Multipart resource record level |
| `reserved` | 20-23 | Entry map (usually "4500") |

Every property is a string, as in pymarc, and each setter takes an ASCII
string of its position's width: one character, or four for `reserved`. A
leader is 24 ASCII bytes, and the readers reject any other byte, so a
character that is not ASCII raises `mrrc.BadLeaderValue` from every setter,
from `Leader("...")`, `record.leader = "..."`, and `leader[position] = ...`,
where pymarc stores it. A string of
another length raises `mrrc.BadLeaderValue`, as in pymarc; it is also a
`ValueError`. A value that is not a string, such as an `int`, raises
`TypeError`. The four numeric positions (`record_length`, `indicator_count`,
`subfield_code_count`, and `data_base_address`) take a string of digits of
their full width, such as `leader.record_length = "00321"`, and raise
`BadLeaderValue` for one containing anything but ASCII digits, where pymarc
accepts any characters of the right length. `MARCWriter` and `as_marc()`
compute the record length and base address when they write a record.

As in pymarc, leaders compare and hash by identity; compare `str(leader)` to
compare two leaders' values.

`mrrc.get_leader_valid_values(position)`,
`get_leader_value_description(position, value)`, and
`get_leader_is_valid_value(position, value)` look up the MARC 21 values
defined for leader positions 05-09 and 17-19; `Leader.get_valid_values`,
`Leader.describe_value`, and `Leader.is_valid_value` are the same functions.
`get_leader_is_valid_value` returns `True` for a position with no defined
values.

### AuthorityRecord

A MARC authority record. Returned by [`AuthorityMARCReader`](#authoritymarcreader).

```python
from mrrc import AuthorityMARCReader, FieldNotFound

reader = AuthorityMARCReader("authorities.mrc")
record = next(reader)

print(record.heading_text())      # main heading string, or None
for tracing in record.see_from_tracings():
    print("see from:", tracing)
```

Note: `get_fields(tag)` returns `None` when no fields match (unlike
`Record.get_fields`, which returns `[]`).

::: mrrc.AuthorityRecord

```python
try:
    main = record.get_field_or_err("100")
except FieldNotFound as e:
    print(f"missing {e.field_tag} on record {e.record_control_number}")
```

### HoldingsRecord

A MARC holdings record. Returned by [`HoldingsMARCReader`](#holdingsmarcreader).

```python
from mrrc import HoldingsMARCReader

reader = HoldingsMARCReader("holdings.mrc")
record = next(reader)

for location in record.locations():       # 852 fields
    print(location)
for caption in record.captions_basic():   # 853 fields
    print(caption)
```

Note: `get_fields(tag)` returns `None` when no fields match (unlike
`Record.get_fields`, which returns `[]`).

::: mrrc.HoldingsRecord

## Reader/Writer Classes

mrrc provides a dedicated reader per MARC record type. All three share the
ISO 2709 binary format and the iteration protocol; they differ in the record
type they yield and their constructor keywords.

| Reader | Yields | Use for |
|--------|--------|---------|
| [`MARCReader`](#marcreader) | `Record` | Bibliographic records |
| [`AuthorityMARCReader`](#authoritymarcreader) | `AuthorityRecord` | Authority records |
| [`HoldingsMARCReader`](#holdingsmarcreader) | `HoldingsRecord` | Holdings records |

[`MARCWriter`](#marcwriter) writes all three record types as ISO 2709: a
`Record`, an `AuthorityRecord`, or a `HoldingsRecord`.
[`JSONReader`](#jsonreader) and [`JSONWriter`](#jsonwriter) read and write
files of MARC-in-JSON records, as pymarc's classes of the same names do.

### MARCReader

Reads MARC records from a path, bytes, or a file object. Parsing releases the GIL, so threads that each have their own reader parse in parallel.

```python
MARCReader(marc_target, to_unicode=True, force_utf8=False,
           hide_utf8_warnings=False, utf8_handling="strict",
           file_encoding="iso8859-1", permissive=False, *,
           recovery_mode=None, validation_level="structural",
           max_errors=None, character_coding=None)
```

The parameters before `*` are pymarc's, in pymarc's order and with pymarc's
defaults, so a pymarc call that passes them positionally means the same in
mrrc. The mrrc-only parameters after `*` are keyword-only.

```python
from mrrc import MARCReader

# From file path (recommended for performance)
for record in MARCReader("records.mrc"):
    print(record.title)

# From file object
with open("records.mrc", "rb") as f:
    for record in MARCReader(f):
        print(record.title)

# From bytes
data = open("records.mrc", "rb").read()
for record in MARCReader(data):
    print(record.title)
```

**Input Types:**

| Type | Description |
|------|-------------|
| `str` or `Path` | File path (pure Rust I/O, best performance) |
| `bytes` or `bytearray` | In-memory data |
| File object | Python file-like object opened in binary mode; one that reads text (such as `io.StringIO` or `open(path, "r")`) raises `TypeError` |

**Parameters:**

pymarc's parameters, positional or keyword, in this order:

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `to_unicode` | `bool` | `True` | Accepted for pymarc compatibility. mrrc always converts MARC-8 to UTF-8; passing `False` emits a warning but has no effect. |
| `force_utf8` | `bool` | `False` | pymarc's option: when `True`, decode every record as UTF-8 whatever leader position 09 says. The same as `character_coding="utf-8"`. |
| `hide_utf8_warnings` | `bool` | `False` | Accepted for pymarc compatibility, and has no effect. pymarc writes a message to stderr for each MARC-8 character it cannot map unless this is `True`; mrrc writes no such messages. It decodes an unmappable character as `U+FFFD`; under `validation_level="strict_marc"` the character is a `Marc8Error`, handled by `recovery_mode` like any other error. |
| `utf8_handling` | `str` | `"strict"` | pymarc's option for invalid UTF-8 in a record decoded as UTF-8. `"strict"` (the default, as in pymarc) makes it an E301 `EncodingError`, handled by `recovery_mode` like any other error; `"replace"` substitutes `U+FFFD`; `"ignore"` drops the bytes. |
| `file_encoding` | `str` | `"iso8859-1"` | pymarc's option naming the encoding of records whose leader does not say UTF-8. mrrc accepts only pymarc's default, `"iso8859-1"`, which selects MARC-8 decoding; any other value raises `ValueError`. mrrc decodes control fields as MARC-8 too, where pymarc decodes them as ISO 8859-1; the two agree on ASCII. |
| `permissive` | `bool` | `False` | When `True`, yields `None` for records that fail to parse instead of raising, matching pymarc's permissive behavior. |

mrrc's parameters, keyword-only:

| Parameter | Type | Default | Description |
|-----------|------|---------|-------------|
| `recovery_mode` | `str` | `None` | Controls how malformed records are handled (see below). When not given, resolves to `"permissive"` — or `"strict"` if `permissive=True` (the inner reader raises so the outer wrapper can swallow). Cannot be combined explicitly with `permissive=True` unless `"strict"`. |
| `validation_level` | `str` | `"structural"` | What counts as an error during parsing, orthogonal to `recovery_mode`. `"structural"` fires ISO 2709 structural errors and reads damaged field bytes as pymarc does (an indicator byte that isn't ASCII fires E201); `"strict_marc"` adds MARC 21 checks (leader values, indicators, subfield codes, strict MARC-8 decoding). Invalid UTF-8 follows `utf8_handling` instead. See [Validation level vs recovery mode](error-handling.md#validation-level-vs-recovery-mode). |
| `max_errors` | `int` | `None` | Cap on accumulated recovered errors in lenient/permissive mode; exceeding it raises `FatalReaderError`. `None` or `0` disables the cap. See [Capping recovered errors](error-handling.md#capping-recovered-errors-with-max_errors). |
| `character_coding` | `str` | `None` | How each record's character encoding is chosen. `"leader"` (what `None` means unless `force_utf8=True`) follows leader position 09 as pymarc does: `a` is UTF-8, any other value MARC-8. `"utf-8"` decodes every record as UTF-8. `"detect"` decodes a record as UTF-8 when its field data is valid UTF-8 with non-ASCII bytes, and otherwise follows the leader. Combining `force_utf8=True` with `"leader"` or `"detect"` raises `ValueError`. See [Character encoding](encoding.md). |

**Recovery Modes:**

Instead of skipping bad records entirely (like `permissive=True`), `recovery_mode` attempts to salvage valid fields from damaged records:

| Mode | Behavior |
|------|----------|
| `"strict"` | Raise on any malformation. |
| `"lenient"` | Salvage what can be read of a damaged record, skipping the fields that can't be; each problem goes on `record.errors`. |
| `"permissive"` | The same as `"lenient"`; the default when `recovery_mode` is not given and `permissive=False`. |

See [Recovery modes and errors](error-handling.md#recovery-modes-and-errors) for the full
default story and guidance on choosing a mode.

```python
# Skip bad records (pymarc-compatible)
for record in MARCReader("bad.mrc", permissive=True):
    if record is None:
        continue
    print(record.title)

# Salvage partial data from malformed records
for record in MARCReader("bad.mrc", recovery_mode="lenient"):
    print(f"Got {len(record.get_fields())} fields")
```

Note: `permissive=True` and `recovery_mode` other than `"strict"` cannot be
combined — they represent different error-handling strategies. Use `permissive=True`
for pymarc-compatible "skip bad records" behavior, or `recovery_mode` for mrrc's
"salvage what you can" approach.

**Closing:** `close()` closes the reader and, as in pymarc, the file object
it reads from; a file the reader opened from a path is closed too. Reading
afterwards raises `ValueError`. A `with MARCReader(...) as reader:` block
calls `close()` when it ends.

**Thread Safety:**

- NOT thread-safe - each thread needs its own reader
- GIL released during record parsing for parallelism
- Use `ThreadPoolExecutor` with separate readers per thread

### MARCWriter

Writes MARC records to files.

```python
from mrrc import AuthorityMARCReader, MARCWriter

with MARCWriter("output.mrc") as writer:
    writer.write(record)

# Authority and holdings records are written the same way
with MARCWriter("authorities-out.mrc") as writer:
    for authority in AuthorityMARCReader("authorities.mrc"):
        writer.write(authority)
```

`write()` raises `TypeError` for an object that is not a `Record`,
`AuthorityRecord`, or `HoldingsRecord`.

`close()` closes the file object the writer was given, as pymarc's does,
and so does the end of a `with` block. To read an `io.BytesIO` afterwards, call
`close(close_fh=False)`:

```python
import io

buffer = io.BytesIO()
writer = MARCWriter(buffer)
writer.write(record)
writer.close(close_fh=False)
data = buffer.getvalue()
```

::: mrrc.MARCWriter

### AuthorityMARCReader

Reads MARC **authority** records, yielding [`AuthorityRecord`](#authorityrecord). Same ISO 2709 binary format and iteration protocol as [`MARCReader`](#marcreader), with a smaller keyword set. The record source (path, bytes, or file object) is positional; `recovery_mode`, `validation_level`, `character_coding`, `force_utf8`, and `utf8_handling` are keyword-only and behave as in [MARCReader](#marcreader), including the `"permissive"` default for `recovery_mode`.

```python
from mrrc import AuthorityMARCReader

# From a path, bytes, or file object — like MARCReader
for record in AuthorityMARCReader("authorities.mrc"):
    print(record.heading_text())
```

::: mrrc.AuthorityMARCReader

### HoldingsMARCReader

Reads MARC **holdings** records, yielding [`HoldingsRecord`](#holdingsrecord). Same shape and keyword semantics as `AuthorityMARCReader` (`recovery_mode` defaults to `"permissive"`).

```python
from mrrc import HoldingsMARCReader

for record in HoldingsMARCReader("holdings.mrc"):
    for location in record.locations():
        print(location)
```

::: mrrc.HoldingsMARCReader

### JSONReader

Reads MARC-in-JSON records, yielding [`Record`](#record). The source is JSON
text, a path, or a file object, holding a JSON array of records or one record
object.

```python
from mrrc import JSONReader

for record in JSONReader("records.json"):
    print(record.title)
```

::: mrrc.JSONReader

### JSONWriter

Writes records to a text file as a JSON array of MARC-in-JSON objects, the
same text pymarc's `JSONWriter` writes.

```python
from mrrc import JSONWriter

# The writer closes the file when the with block ends
with JSONWriter(open("records.json", "w")) as writer:
    writer.write(record)
```

::: mrrc.JSONWriter

## Query DSL

Composable query objects passed to the `Record.fields_matching*` methods to
select fields by tag, indicators, tag range, or subfield value/pattern. Each
`FieldQuery` method returns a new query and leaves the one it is called on
unchanged, so chain the calls or assign the result.

```python
from mrrc import FieldQuery, SubfieldValueQuery

# Fields with tag 650 and indicator2 = "0"
q = FieldQuery().tag("650").indicator2("0")
for field in record.fields_matching(q):
    print(field)

# Fields whose subfield $a equals "History"
for field in record.fields_matching_value(
    SubfieldValueQuery("650", "a", "History")
):
    print(field)
```

### FieldQuery

::: mrrc.FieldQuery

### TagRangeQuery

::: mrrc.TagRangeQuery

### SubfieldPatternQuery

::: mrrc.SubfieldPatternQuery

### SubfieldValueQuery

::: mrrc.SubfieldValueQuery

## Format Conversion

### Record Methods

```python
# MARC-in-JSON, as pymarc writes it
json_str = record.as_json()     # json.dumps(record.as_dict(), **kwargs)
record_dict = record.as_dict()  # the record as a dict

# MARCXML
xml_str = record.to_xml()

# MODS XML
mods_str = record.to_mods()

# Dublin Core elements: a dict mapping each of the 15 element names
# to a list of values (mrrc.record_to_dublin_core_xml() returns XML)
dc_dict = record.to_dublin_core()

# Binary (ISO 2709)
marc_bytes = record.as_marc()   # returns bytes
marc_bytes = record.as_marc21() # alias
```

### Module Functions

```python
import mrrc

# Parse one MARC-in-JSON record object
record = mrrc.json_to_record(json_str)

# Parse from MARCXML
record = mrrc.xml_to_record(xml_str)

# Parse MARCXML collection (multiple records)
records = mrrc.xml_to_records(collection_xml_str)

# Parse from MODS XML
record = mrrc.mods_to_record(mods_xml)

# Parse MODS collection (multiple records)
records = mrrc.mods_collection_to_records(mods_collection_xml)

# Serialize a record: the same output as the Record methods
mods_str = mrrc.record_to_mods(record)
dc_dict = mrrc.record_to_dublin_core(record)

# MARCXML as pymarc's record_to_xml returns it: the <record> element as
# bytes, without an XML declaration (record.to_xml() returns a document)
xml_bytes = mrrc.record_to_xml(record)
xml_bytes = mrrc.record_to_xml(record, namespace=True)  # with the namespace

# Dublin Core XML, from a record or from the element dict
dc_xml = mrrc.record_to_dublin_core_xml(record)
dc_xml = mrrc.dublin_core_to_xml(dc_dict)

# Read or write an ISO 2709 file; the format comes from the extension
# (.mrc or .marc) or the format argument ("marc")
for record in mrrc.read("records.mrc"):
    print(record.title)
count = mrrc.write(records, "output.mrc")  # returns the number written

# pymarc-compatible convenience functions
records = mrrc.parse_xml_to_array(xml_str)  # also a path or file object
# bytes, paths, and binary files are decoded as the XML declaration says
# pymarc's options: only MARCXML-namespace elements, Unicode normalization
records = mrrc.parse_xml_to_array(xml_str, strict=True, normalize_form="NFC")
# MARC-in-JSON: a path, file object, or JSON text holding
# one record or an array of them
records = mrrc.parse_json_to_array("records.json")
mrrc.map_records(func, "a.mrc", "b.mrc")  # calls func on each record
```

## Constants

```python
from mrrc import (
    LEADER_LEN,           # 24
    DIRECTORY_ENTRY_LEN,  # 12
    END_OF_FIELD,         # '\x1e'
    END_OF_RECORD,        # '\x1d'
    SUBFIELD_INDICATOR,   # '\x1f'
    MARC_XML_NS,          # MARCXML namespace URI
    MARC_XML_SCHEMA,      # MARCXML schema URI
)
```

## Parallel Processing

Lower-level utilities for splitting and parsing large MARC files across threads.
Most callers should use [`MARCReader`](#marcreader) with a `ThreadPoolExecutor`;
`MARCReader` does not use these utilities.

### RecordBoundaryScanner

::: mrrc.RecordBoundaryScanner

### ProducerConsumerPipeline

::: mrrc.ProducerConsumerPipeline

### parse_batch_parallel / parse_batch_parallel_limited

Module functions that parse many records from one shared buffer in parallel
(Rayon threads on the Rust side, GIL released during parsing). Pair them with
[`RecordBoundaryScanner`](#recordboundaryscanner), which produces the
`(offset, length)` boundary list:

```python
import mrrc

data = open("records.mrc", "rb").read()

scanner = mrrc.RecordBoundaryScanner()
boundaries = scanner.scan(data)

# Parse every record in parallel against the shared buffer
records = mrrc.parse_batch_parallel(boundaries, data)

# Or stop after the first N records
first_100 = mrrc.parse_batch_parallel_limited(boundaries, data, 100)
```

Both return a list of `Record` objects, the class `MARCReader` yields. The
scanner cuts the buffer into records as `MARCReader` cuts a file, so the
records are the ones `MARCReader(data, recovery_mode="strict")` reads. They
parse in strict mode: the first record that fails to parse raises the
exception `MARCReader` raises for it, with the same `record_index` and
`byte_offset`, and a boundary outside the buffer raises `ValueError`. Both
take `MARCReader`'s `character_coding` and `utf8_handling` keyword arguments,
as does `ProducerConsumerPipeline.from_file`:

```python
records = mrrc.parse_batch_parallel(boundaries, data, character_coding="utf-8")
```

## Exceptions

```python
from mrrc import MrrcException

try:
    for record in MARCReader("bad.mrc", recovery_mode="strict"):
        pass
except MrrcException as e:
    print(f"MRRC error: {e}")
```

`MrrcException` is the base class for all mrrc errors; per-error-code subclasses
(`RecordLeaderInvalid`, `TruncatedRecord`, `FatalReaderError`, …) let you catch
specific failures, and `StaleFieldError` signals that a live field handle's
field was removed from its record (re-fetch the field from the record and
retry). `MissingLinkedFields`, as in pymarc, is
raised by `Record.get_linked_fields(field)` when `field`'s `$6` has an
occurrence number that no 880 field shares. `FieldNotFound`, as in pymarc, is
raised by `Record.remove_field()` for a field that is not in the record, and
`BadLeaderValue`, as in pymarc, by a `Leader` setter given a value that does
not fit its position.

See the [error handling reference](error-handling.md) for the full exception
hierarchy, pymarc name mapping, and guidance on choosing what to catch.

## See Also

- [Python Quickstart](../getting-started/quickstart-python.md)
- [Migration from pymarc](../guides/migration-from-pymarc.md)
- [Format Support](formats.md)
