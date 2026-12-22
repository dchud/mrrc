# Dublin Core Conformance Data

MARCXML records and the output of the Library of Congress stylesheet
`MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core) for them.
`tests/dublin_core_lc_conformance.rs` compares mrrc's Dublin Core conversion
with this output without running the stylesheet; its module documentation
lists the adjustments the comparison makes.

## Files

| Path | Contents |
|------|----------|
| `MARC21slim2OAIDC.xsl` | LC's stylesheet, with one change: its `xsl:import` names the local `MARC21slimUtils.xsl` instead of the loc.gov URL |
| `MARC21slimUtils.xsl` | LC's utility templates, unchanged |
| `marc-input/hand-built.xml` | 21 records written by hand: every element the stylesheet writes, each Leader/06 value with a type, Leader/07 `c`, 008 variants (missing, short, fill characters, blank language), empty values, XML escaping, non-ASCII text, and the fields only LC's crosswalk maps |
| `marc-input/lc-records.xml` | 15 records from LC: the 2 in `tests/data/loc_collection.marcxml` and 13 from the test data of LC's converter [marc2bibframe2](https://github.com/lcnetdev/marc2bibframe2) (v3.0.0, CC0) |
| `marc-input/fixtures.xml` | 10 records from mrrc's test fixtures |
| `oai-dc-output/NAME.xml` | The stylesheet's output for `marc-input/NAME.xml` |

## Sources

Downloaded on 2026-12-21:

| File | URL | Last-Modified | SHA-256 as downloaded |
|------|-----|---------------|-----------------------|
| `MARC21slim2OAIDC.xsl` | <https://www.loc.gov/standards/marcxml/xslt/MARC21slim2OAIDC.xsl> | 2010-11-19 | `86bec2ef2c7810adfda68aa724a7d1b1abbb6e24d6256f00ded1774389a0a976` |
| `MARC21slimUtils.xsl` | <https://www.loc.gov/standards/marcxml/xslt/MARC21slimUtils.xsl> | 2008-04-08 | `cb630d96bf90b429a8d8e68832442628e638322c2c40c457e3ace40c93034092` |

The newest entry in the stylesheet's change log reads "Fixed 530 Removed
type="original" from dc:relation 2010-11-19 tmee".

## How the Inputs Were Made

`marc-input/hand-built.xml` is written by hand.

`marc-input/lc-records.xml` and `marc-input/fixtures.xml` hold the records
listed below (positions count from 1), each read with mrrc, written with
mrrc's MARCXML writer, and indented two spaces per level with Python's
`xml.etree.ElementTree.indent`. The records were picked to cover the MARC
fields the conversion reads, the leader types, and records with and without
an 008. Records with no leader were given the leader
`00000nam a2200000 a 4500`.

The inputs are indented with one subfield per line on purpose: for a field it
copies whole (1XX and 7XX names, 655), the stylesheet writes the MARCXML text
of the field, so the whitespace between subfield elements separates the
subfield values in its output.

`lc-records.xml`, with marc2bibframe2 paths under its `test/data/`:

- `collection.xml`: 1, 2
- `ConvSpec-LDR/marc.xml`: 2, 3, 5
- `ConvSpec-760-788-Links/marc.xml`: 3
- `ConvSpec-1XX,6XX,7XX,8XX-names/marc.xml`: 2
- `ConvSpec-5XX/marc.xml`: 1
- `ConvSpec-3XX/marc.xml`: 1
- `ConvSpec-250-270/marc-process8.xml`: 9
- `marc.xml`: 1
- `ConvSpec-648-662/marc.xml`: 1
- `ConvSpec-240andX30-UnifTitle/marc.xml`: 4
- `tests/data/loc_collection.marcxml` in mrrc: 1, 2

`fixtures.xml`:

- `tests/data/field_shapes.mrc`: 3
- `tests/data/fixtures/10k_records.mrc`: 4
- `tests/data/fixtures/fidelity_test_100.mrc`: 1
- `tests/data/fixtures/large_records.mrc`: 25
- `tests/data/fixtures/realistic.mrc`: 1
- `tests/data/fixtures/realistic_marc8.mrc`: 1
- `tests/data/multi_records.mrc`: 2
- `tests/data/music_score.mrc`: 1
- `tests/data/simple_book.mrc`: 1
- `tests/data/with_control_fields.mrc`: 1

## How the Outputs Were Made

With `xsltproc` from macOS (libxml 20913, libxslt 10135), in this directory:

```bash
for name in fixtures hand-built lc-records; do
  xsltproc MARC21slim2OAIDC.xsl marc-input/$name.xml > oai-dc-output/$name.xml
done
```

To add a record, add it to a file in `marc-input/` and run the command again.
