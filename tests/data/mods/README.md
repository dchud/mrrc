# MODS Conformance Data

MARCXML records and the output of the Library of Congress stylesheet
`MARC21slim_MODS3-8_XSLT1-0.xsl` (MARCXML to MODS 3.8) for them.
`tests/mods_lc_conformance.rs` compares mrrc's MODS with this output without
running the stylesheet; its module documentation lists the adjustments the
comparison makes. `tests/mods_roundtrip_fixtures.rs` also round-trips the
records in `marc-input/` through MODS.

The other files here are the inputs and reference output of the reverse
direction (`tests/mods_conformance_tests.rs`): MODS documents
(`NAME.xml`), the output of LC's `MODS3-8_MARC21slim_XSLT1-0.xsl` (MODS to
MARCXML) for each (`NAME_reference.xml`), and that stylesheet.

## Files

| Path | Contents |
|------|----------|
| `MARC21slim_MODS3-8_XSLT1-0.xsl` | LC's MARCXML to MODS 3.8 stylesheet, with one change: its `xsl:include` names the local `MARC21slimUtils.xsl` instead of the loc.gov URL |
| `MARC21slimUtils.xsl` | LC's utility templates, unchanged |
| `marc-input/hand-built.xml` | 7 records written for these tests, one per group of mapped fields: the uniform title, title parts, and subjects of a record whose MODS lost them; titles and names; origin information (with a 334 mode of issuance) and physical description; notes; identifiers, classification, and subjects; related items and locations; and alternate scripts (880), linked and unlinked |
| `marc-input/fixtures.xml` | The first record of 5 of mrrc's test fixtures |
| `mods-output/NAME.xml` | The stylesheet's output for `marc-input/NAME.xml` |

`tests/data/lc-books-2016/` and `tests/data/lc-materials-2016/` hold Library
of Congress catalog records and the stylesheet's output for them.

## Sources

Downloaded on 2026-12-21:

| File | URL | Last-Modified | SHA-256 as downloaded |
|------|-----|---------------|-----------------------|
| `MARC21slim_MODS3-8_XSLT1-0.xsl` | <https://www.loc.gov/standards/mods/v3/MARC21slim_MODS3-8_XSLT1-0.xsl> | 2026-09-09 | `320b3e6dabcfc81800d710edd3d3ae532b6cf51146335693becbda6213984969` |
| `MARC21slimUtils.xsl` | <https://www.loc.gov/standards/marcxml/xslt/MARC21slimUtils.xsl> | 2008-04-08 | `cb630d96bf90b429a8d8e68832442628e638322c2c40c457e3ace40c93034092` |

The stylesheet's newest change log entry is "Revision 1.174 - digitalOrigin
add born digital, 506$u and 540u 2025/03/28". The mapping it follows is LC's
[MARC 21 to MODS 3.8 mapping](https://www.loc.gov/standards/mods/mods-mapping.html).

## How the Inputs Were Made

`marc-input/hand-built.xml` was written for these tests.

`marc-input/fixtures.xml` holds the first record of each of these files in
`tests/data/fixtures/`: `fidelity_test_100.mrc`, `large_records.mrc`,
`realistic.mrc`, `realistic_marc8.mrc`, `1k_records.mrc`.

Each record was read with mrrc, written with mrrc's MARCXML writer, and
indented two spaces per level with Python's `xml.etree.ElementTree.indent`.

## How the Outputs Were Made

With `xsltproc` from macOS (libxml 20913, libxslt 10135), in this directory:

```bash
for name in fixtures hand-built; do
  xsltproc MARC21slim_MODS3-8_XSLT1-0.xsl marc-input/$name.xml > mods-output/$name.xml
done
```

To add a record, add it to a file in `marc-input/` and run the command again.
