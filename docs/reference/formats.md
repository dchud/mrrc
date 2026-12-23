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

All formats are available in both Python and Rust.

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
# bytes, paths, and binary files are decoded by the XML declaration's
# encoding; strict=True reads only elements in the MARCXML namespace
records = mrrc.parse_xml_to_array("records.xml", strict=True)
```

### Dublin Core

Simplified 15-element metadata schema.

**Direction**: write-only. The crosswalk to Dublin Core's 15 elements is lossy —
MARC carries far more — so MRRC emits Dublin Core but does not read it back into
MARC. To import harvested Dublin Core (for example from OAI-PMH), write a
best-effort reader for your source records.

**Mapping**: MRRC follows the Library of Congress stylesheet
`MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core) for every field the
stylesheet reads: the same fields, the same subfields, and the same order of
values. It adds the fields that LC's
[MARC to Dublin Core crosswalk](https://www.loc.gov/marc/marc2dc.html) maps and
the stylesheet does not read, plus 264 as the counterpart of 260; their values
come after the stylesheet's in each element. Where the crosswalk and the
stylesheet disagree, MRRC follows the stylesheet: every name field is a
creator, so `contributor` is always empty, and 786 is a relation only.

| Element | From the stylesheet | Added from the crosswalk |
|---------|---------------------|--------------------------|
| title | 245 `$a $b $f $g $h $k` | 246, same subfields |
| creator | 100, 110, 111, 700, 710, 711, 720, all subfields | |
| type | Leader/06 and /07, 655 all subfields | |
| publisher | 260 `$a $b` | 264 (second indicator 1) `$a $b` |
| date | 260 `$c` | 008/07-10 (four-digit year), 260 `$g`, 264 (second indicator 1) `$c` |
| language | 008/35-37 | 041 language codes, 546 |
| format | 856 `$q` | 340 |
| description | 500-599 except 506, 530, 540, 546, first `$a` | |
| subject | 600, 610, 611, 630, 650, 653 `$a $b $c $d $q` | 050, 060, 080, 082 `$a` |
| coverage | 752 `$a $b $c $d` | 651 `$a`, 662 `$a`-`$h`, 751 `$a` |
| relation | 530 `$a $b $c $d $u`; 760-787 `$o $t` | |
| identifier | 856 `$u`; 020 `$a` as `URN:ISBN:...` | 022 `$a` as `URN:ISSN:...`; 024 `$a` |
| rights | 506 `$a`, 540 `$a` | |
| source | | 534 `$t` |

Each field gives one value, the listed subfields joined by single spaces with
the cataloging punctuation kept, except that each 260 `$c`, 856 `$q`, and
classification `$a` is a value of its own, and 041 gives one value per language
code not already listed. Where a field repeats the subfield, the description,
identifier, rights, and source values take the first. The leader gives up to
three type values: `collection` (Leader/07 `c`), `manuscript` (Leader/06 `d`,
`f`, `p`, `t`), and a resource type such as `text`, `cartographic`, `notated
music`, or `sound recording`. Fields outside the table, such as 001 and 300, are
not mapped.

MRRC's output differs from the stylesheet's in four ways: it writes no empty
elements; it writes each leader type as its own value, where the stylesheet
runs them together (`collectionmanuscripttext`); it writes each 520 and 521
description once, where the stylesheet writes them twice; and it joins the
subfields of a creator or 655 with single spaces, where the stylesheet copies
the whitespace of its MARCXML input. The records the conformance tests compare
with the stylesheet's output are in `tests/data/dublin-core/`.

The elements come in the stylesheet's order, as in the table: title, creator,
type, publisher, date, language, format, description, subject, coverage,
relation, identifier, and rights, then contributor and source, which the
stylesheet does not write. The XML output and the keys of the Python dict both
follow this order.

**Python**:
```python
dc_dict = record.to_dublin_core()  # element name -> list of values
dc_dict = mrrc.record_to_dublin_core(record)  # the same dict
dc_xml = mrrc.record_to_dublin_core_xml(record)  # RDF/XML: rdf:RDF, dc:*
```

### MODS

Metadata Object Description Schema for detailed bibliographic metadata.

**Direction**: read and write. The reader is the inverse of the writer for
every element the writer produces.

**Mapping**: MRRC writes MODS 3.8 following the Library of Congress
[MARC 21 to MODS 3.8 mapping](https://www.loc.gov/standards/mods/mods-mapping.html)
and its stylesheet `MARC21slim_MODS3-8_XSLT1-0.xsl`:

| MODS element | MARC fields |
|--------------|-------------|
| titleInfo | 130, 210, 240, 242, 245, 246, 730, 740 (with `$n` and `$p` as part number and name) |
| name | 100, 110, 111, 700, 710, 711, 720 (with roles from `$e`, `$j`, `$4`) |
| typeOfResource, genre | Leader/06-07, 008, 047, 336, 655 |
| originInfo | 008, 044, 250, 260, 264, 310, 321, 334 |
| language | 008/35-37, 041 |
| physicalDescription | 008, 245 `$h`, 256, 300, 337, 338, 351, 856 `$q` |
| abstract, tableOfContents, targetAudience | 520, 505, 008/22 and 521 |
| accessCondition, note | 506, 540; 245 `$c`, 362, and the 5XX notes |
| subject | 043, 600, 610, 611, 630, 648, 650, 651, 653 |
| classification | 050, 060, 080, 082, 084, 086 |
| location | 852, 856 |
| relatedItem | 490/440, 510, 534, 7XX with `$t`, 730 and 740 with second indicator 2, 760-787, 8XX, 856 with second indicator 2 |
| identifier | 010, 020, 022, 024, 028, 035, 037, 856 handles |
| recordInfo | Leader/18, 001, 003, 005, 008/00-05, 040 |

880 fields become parallel elements that share an `altRepGroup` with the
field they link to. Not mapped: 007, 033, 034, 045, 046, 255, 340, 344, 656,
662, and 752.

**Round trips**: MARC to MODS and back keeps the mapped fields, but MODS does
not carry everything. A round trip loses field order; most indicators; the
subfield boundaries of text the mapping joins into one element, such as a 300
or a note; trailing ISBD punctuation and the brackets of a general material
designation; which identifier subfields share a field; and every field the
mapping does not cover. A second 1XX comes back as a 7XX; in a record without a
1XX, the first added name whose role is creator comes back as the 1XX; and the
260 fields of a record come back as one 260.

**Differences from LC's stylesheet**: MRRC writes no empty elements; writes
the 008 date even when 260 or 264 gives the same date, and 264 with second
indicator 4 as `copyrightDate`, as the mapping does; writes 086
classifications, which the stylesheet drops; keeps the last character of a 730
title; puts each 130 and 240 `$s` in the uniform title once and writes 041
`$j`, as the mapping does; writes a 100 or 700 with a first indicator other
than 0, 1, or 3, which the stylesheet drops; writes each 880 of a related item
as its own `relatedItem`, where the stylesheet nests it in its linked field's;
and writes a 740 or 856 with second indicator 2 only as a related item. The
`mrrc::mods` module documentation lists every difference. The conformance tests
compare MRRC's output with the stylesheet's for the records in
`tests/data/mods/`, `tests/data/lc-books-2016/`, and
`tests/data/lc-materials-2016/`.

**Python**:
```python
mods_xml = record.to_mods()

# Parse a single MODS record, or a modsCollection
record = mrrc.mods_to_record(mods_xml)
records = mrrc.mods_collection_to_records(mods_collection_xml)
```


## See Also

- [Format Selection Guide](../guides/format-selection.md) - Choosing the right format
- [Working with Large Files](../guides/working-with-large-files.md) - Large file handling
