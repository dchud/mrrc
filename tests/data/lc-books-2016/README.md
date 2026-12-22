# Library of Congress Catalog Records

50 bibliographic records from the Library of Congress MARC Distribution
Services file Books All 2016 (public domain), and the output of LC's MODS and
OAI Dublin Core stylesheets for them. `tests/mods_lc_conformance.rs` and
`tests/dublin_core_lc_conformance.rs` compare mrrc's conversions with these
outputs without running the stylesheets, and
`tests/mods_roundtrip_fixtures.rs` round-trips the records through MODS.

## Files

| Path | Contents |
|------|----------|
| `records.xml` | The 50 records, MARCXML |
| `mods.xml` | The output of `tests/data/mods/MARC21slim_MODS3-8_XSLT1-0.xsl` (MARCXML to MODS 3.8) for `records.xml` |
| `oai-dc.xml` | The output of `tests/data/dublin-core/MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core) for `records.xml` |

## How the Records Were Chosen

The records come from `BooksAll.2016.part01.utf8.gz`, an LC MDSConnect file
listed at <https://www.loc.gov/cds/products/marcDist.php> and served at
<https://www.loc.gov/cds/downloads/MDSConnect/BooksAll.2016.part01.utf8.gz>
(Last-Modified 2019-06-21; SHA-256
`e7643ca45459604e6a2958d2c825037e4aa179d454030bf09acb6b863d3e59d0`), by
position in that file (counting from 1): 580, 15722, 36780, 38115, 52847,
53703, 56686, 59731, 61087, 63407, 68380, 68399, 68897, 68966, 70848, 74507,
78806, 84565, 85803, 90207, 99608, 112187, 121741, 136154, 143468, 153702,
156312, 162328, 163415, 170238, 182766, 185836, 188252, 196084, 200496,
202464, 205032, 207365, 207380, 214408, 219699, 219966, 223778, 223967,
225478, 233285, 236412, 237315, 237670, 246144.

They were picked from a sample of 439 of the file's 250,000 records, drawn to
include records with 880, 6XX, 7XX, series, 5XX, and 76X-78X fields. From the
sample, records were added one at a time, each the one that adds the most
features not yet covered: leader/06-07 and leader/18 values; control field
tags; 008/06, 008/22, and 008/23 values; data field tags, indicator pairs, and
subfield codes by tag; the tags of 880 fields and their script codes; and
repeated subfield codes. 17 of the records have 880 fields, and every 001 has
leading and trailing spaces, as LC's control numbers do.

Each record was read with mrrc, written with mrrc's MARCXML writer, and
indented two spaces per level with Python's `xml.etree.ElementTree.indent`.
The Dublin Core stylesheet copies some fields as their MARCXML text, so the
indentation separates their subfield values in its output.

## How the Outputs Were Made

With `xsltproc` from macOS (libxml 20913, libxslt 10135), in this directory:

```bash
xsltproc ../mods/MARC21slim_MODS3-8_XSLT1-0.xsl records.xml > mods.xml
xsltproc ../dublin-core/MARC21slim2OAIDC.xsl records.xml > oai-dc.xml
```

`tests/data/mods/README.md` and `tests/data/dublin-core/README.md` give the
source of each stylesheet.
