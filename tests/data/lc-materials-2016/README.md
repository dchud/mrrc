# Library of Congress Catalog Records of Many Types

62 bibliographic records from six Library of Congress MARC Distribution
Services files of 2016 (public domain): maps, music, serials, visual
materials, computer files, and books. With them is the output of LC's MODS and
OAI Dublin Core stylesheets for them. `tests/mods_lc_conformance.rs` and
`tests/dublin_core_lc_conformance.rs` compare mrrc's conversions with these
outputs without running the stylesheets, and
`tests/mods_roundtrip_fixtures.rs` round-trips the records through MODS.

## Files

| Path | Contents |
|------|----------|
| `records.xml` | The 62 records, MARCXML |
| `mods.xml` | The output of `tests/data/mods/MARC21slim_MODS3-8_XSLT1-0.xsl` (MARCXML to MODS 3.8) for `records.xml` |
| `oai-dc.xml` | The output of `tests/data/dublin-core/MARC21slim2OAIDC.xsl` (MARCXML to OAI Dublin Core) for `records.xml` |

## Sources

LC's MDSConnect files, listed at <https://www.loc.gov/cds/products/marcDist.php>
and downloaded on 2026-12-21 from
`https://www.loc.gov/cds/downloads/MDSConnect/FILE`:

| File | Last-Modified | Records | SHA-256 |
|------|---------------|---------|---------|
| `BooksAll.2016.part01.utf8.gz` | 2019-06-21 | 250,000 | `e7643ca45459604e6a2958d2c825037e4aa179d454030bf09acb6b863d3e59d0` |
| `Computer.Files.2016.part01.utf8.gz` | 2019-06-21 | 10,631 | `0d3f106fb6d39280cebdfc53c5bb86f133bb7ab3a2ea49a0e7263d8fa53c282f` |
| `Maps.2016.part01.utf8.gz` | 2019-06-21 | 314,751 | `b86081fce9fd926ed4cab321739522ac9a4b815d329fd10fa25da18d25b155ac` |
| `Music.2016.part01.utf8.gz` | 2019-06-21 | 290,000 | `be8d646a8863b80eef3b565636a452a27a1d1141f2c5c7d48c1f4486817ac0ff` |
| `Serials.2016.part01.utf8.gz` | 2019-06-21 | 120,000 | `be17959975f2bb9b8ba0cdca0c048a4503c92084f88d97f537fd7c731cf0768c` |
| `Visual.Materials.2016.part01.utf8.gz` | 2019-06-21 | 235,617 | `b19fe4f13b3e3f1b90eace9a8a83b86187878db1a43ccee7579d097fdb87177f` |

`records.xml` holds these records, in this order, by position in each file
(counting from 1; one record of the Maps file does not parse, and it is
counted):

- `BooksAll.2016.part01.utf8.gz`: 59411, 109089, 118206, 162046, 189148,
  195988, 205015, 207871
- `Computer.Files.2016.part01.utf8.gz`: 465, 2630, 10448
- `Maps.2016.part01.utf8.gz`: 15959, 29971, 120449, 129929, 177954, 210018,
  218274, 244638, 245282, 282672, 303657
- `Music.2016.part01.utf8.gz`: 2095, 16167, 16365, 28605, 37515, 43434,
  46362, 79020, 173215, 205371, 216702, 234714, 237715
- `Serials.2016.part01.utf8.gz`: 5708, 16624, 16829, 21506, 21507, 25793,
  28025, 31126, 42100, 46004, 47396, 51887, 77081, 103335, 110042
- `Visual.Materials.2016.part01.utf8.gz`: 15064, 114489, 148219, 167728,
  189386, 203640, 207730, 209185, 225841, 225845, 233342, 235602

## How the Records Were Chosen

From every record of the six files, records were added one at a time, each
the one that adds the most features not yet covered by `tests/data/lc-books-2016/`
and the records already chosen. The features are leader/06-07 and leader/18
values; tags; 008/06, 22, and 23 values by type; indicator pairs and subfield
codes by tag; the tags and script codes of 880 fields; and repeated subfield
codes. Each leader/06-07 value and each of the tags below counts 1,000 times as
much as any other feature, and the choice stopped when every one of them that
the files hold was covered:

```text
001 003 005 006 007 008 010 015 016 017 020 022 023 024 025 026 027 028 030
032 033 034 035 036 037 038 040 041 042 043 044 045 046 047 048 050 052 082
100 130 210 240 242 245 250 254 255 256 257 260 261 262 263 264 265 300 306
310 321 334 336 337 338 340 341 344 345 346 347 348 350 351 352 353 362 370
377 380 382 383 384 385 386 490 500 501 502 504 505 506 507 508 510 511 513
515 516 518 520 521 522 524 525 530 532 533 534 536 538 540 541 544 545 546
547 550 555 556 561 563 580 581 583 585 586 587 588 600 610 630 647 648 650
651 653 655 656 662 700 710 720 760 762 765 767 770 772 773 774 775 776 777
780 785 786 787 800 852 856 906 923 925 953 955 985 991
```

The files hold none of 023, 026, 334, 341, 348, 353, 377, 383, 384, 532,
587, 647, or the 9XX tags in the list. Together with `tests/data/lc-books-2016/`
the records cover 45 leader/06-07 values and 183 tags; 7 records have 880
fields, and every 001 has leading or trailing spaces, as LC's control numbers
do.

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
