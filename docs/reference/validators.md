# Validators

mrrc ships four named validator types alongside its main parsing
machinery. Two of them — `IndicatorValidator` and
`RecordStructureValidator` — also run automatically inside the parser
when `validation_level="strict_marc"`; the other two are user-callable
helpers that the parser does not invoke for you.

This page documents each validator's intended use, error surface, and
relationship (if any) to the orthogonal `validation_level` axis. For
the broader axis, see [Validation level vs recovery
mode](error-handling.md#validation-level-vs-recovery-mode).

## Two roles for a validator

Validators in mrrc fill one of two roles:

- **Format-semantic** — a check that belongs to "is this a valid MARC 21
  record at all?" Examples: per-tag indicator rules from MARC 21,
  leader-byte semantics. mrrc runs these automatically at
  `validation_level="strict_marc"`. They're **also** exposed as public
  validator types, so you can call them directly on records you've
  built yourself or want to re-check.
- **Content/heuristic** — a check that inspects the *contents* of
  fields rather than the record's structural conformance. Examples:
  an ISBN checksum, a heuristic estimate of whether a record's data
  bytes match its declared encoding. mrrc never runs these
  automatically — they're opt-in.

## Format-semantic (auto-run at `strict_marc`)

### `IndicatorValidator`

Per-tag MARC 21 indicator rules — e.g., `245` first indicator must be
`0` or `1`, `100` first indicator must be `0`/`1`/`3`,
`130` first indicator is the digit count of nonfiling characters
(`0`-`9`).

When `validation_level="strict_marc"`, the bibliographic reader checks
both the universal byte rule (must be ASCII digit or space) and the
per-tag semantic rule for every data field. The authority and holdings
readers check only the byte rule: the per-tag rules are those of the
Bibliographic format, and the Authority and Holdings formats define
different indicators for many of the same tags (authority 500 is a
see-also tracing whose first indicator is `0`, `1`, or `3`; bibliographic
500 is a general note with no indicators). Violations surface as
[E201 `invalid_indicator`](error-codes.md#E201) with an `expected:`
string that names the per-tag rule.

You can also call it directly:

```rust
--8<-- "doc_examples/validators.rs:indicator-validator"
```

```python
import mrrc

# The Python wrapper does not re-export IndicatorValidator;
# trigger per-tag checks via validation_level="strict_marc".
reader = mrrc.MARCReader("records.mrc", validation_level="strict_marc")
```

The rule table follows the MARC 21 Format for Bibliographic Data and
applies to bibliographic records. It accepts only the values that format
defines; values MARC 21 marks obsolete are rejected. It covers 68 tags:

| Tags | First indicator | Second indicator |
|---|---|---|
| 010, 020, 030, 035, 040, 300, 500, 501, 502, 504, 508, 525, 530, 533, 538, 546, 547, 550, 552, 562, 563, 580 | blank | blank |
| 024 | `0`-`4`, `7`, `8` | blank, `0`, `1` |
| 028 | `0`-`6` | `0`-`3` |
| 037, 260 | blank, `2`, `3` | blank |
| 100, 800 | `0`, `1`, `3` | blank |
| 110, 111, 810, 811 | `0`, `1`, `2` | blank |
| 130 | `0`-`9` | blank |
| 240, 245 | `0`, `1` | `0`-`9` |
| 264 | blank, `2`, `3` | `0`-`4` |
| 490 | `0`, `1` | blank |
| 505 | `0`, `1`, `2`, `8` | blank, `0` |
| 506, 541, 561, 583, 588 | blank, `0`, `1` | blank |
| 511 | `0`, `1` | blank |
| 520, 521 | blank, `0`-`4`, `8` | blank |
| 522, 524, 556, 567, 581, 586 | blank, `8` | blank |
| 526 | `0`, `8` | blank |
| 535 | `1`, `2` | blank |
| 555, 565 | blank, `0`, `8` | blank |
| 600 | `0`, `1`, `3` | `0`-`7` |
| 610, 611 | `0`, `1`, `2` | `0`-`7` |
| 650 | blank, `0`, `1`, `2` | `0`-`7` |
| 651 | blank | `0`-`7` |
| 655 | blank, `0` | `0`-`7` |
| 700 | `0`, `1`, `3` | blank, `2` |
| 710, 711 | `0`, `1`, `2` | blank, `2` |
| 740 | `0`-`9` | blank, `2` |
| 830 | blank | `0`-`9` |
| 856 | blank, `0`-`4`, `7` | blank, `0`-`4`, `8` |

Blank is a space in the record; `IndicatorValidator` also accepts `#`
for blank. Tags without an entry, such as the obsolete 570 and 840, are
accepted regardless of indicator value.

### `RecordStructureValidator`

MARC 21 leader-byte semantics — `record_status ∈ {a, c, d, n, p}`,
`record_type ∈ {a, c, d, e, f, g, i, j, k, m, o, p, r, t, v, z}`,
`bibliographic_level`, `encoding_level`, `cataloging_form`,
`indicator_count == 2`, `subfield_code_count == 2`, etc.

When `validation_level="strict_marc"`, the parser runs
`validate_leader` automatically after the structural leader checks
(E001/E003/E004) pass; the authority and holdings readers run
`validate_leader_authority` and `validate_leader_holdings`, which apply
those formats' allowed values. Violations surface as
[E002 `leader_invalid`](error-codes.md#E002) — the same code as the
structural shape, distinguished by message.

You can also call it directly:

```rust
--8<-- "doc_examples/validators.rs:record-structure-validator"
```

`validate_record` and `validate_directory_structure` are not invoked
by the parser — they're complete-record checks (e.g., "001 is
present", "directory size would fit a five-digit base address"). Use
them after building a record programmatically and before writing it.

## Content/heuristic (opt-in only)

### `IsbnValidator`

ISBN-10 and ISBN-13 checksum verification. `validate` picks the check
by length after ignoring dashes and spaces, and `normalize` removes the
dashes and spaces.

```rust
--8<-- "doc_examples/validators.rs:isbn-validator"
```

This validator inspects subfield *contents*, not record structure.
mrrc deliberately does not run it during parsing: a 020 with a bad
checksum is a data-quality issue, not a MARC-format issue. Run it
yourself when ISBN integrity matters for your pipeline.

### `EncodingValidator`

Detects MARC-8 data whose leader declares UTF-8: after such a record
is decoded as UTF-8, its MARC-8 escape sequences survive as literal ESC
(0x1B) characters, and the validator counts the values (control field
values and subfield values) that hold them.
The declared encoding follows the readers' rule for leader position 09
(`a` is UTF-8, any other value MARC-8).

```rust
--8<-- "doc_examples/validators.rs:encoding-validator"
```

The validator works on decoded values, so it can't detect UTF-8 data
whose leader declares MARC-8: the reader has already decoded that as
MARC-8. Read such files with `character_coding="detect"` instead, which
checks each record's bytes before decoding. mrrc doesn't run the
validator during parsing; run it yourself when investigating suspect
records or auditing a corpus.

E301 (`utf8_invalid`) and E302 (`marc8_invalid`) are the encoding
errors wired into the parser: they fire when a value's bytes don't
decode in the record's encoding, E301 under the default
`utf8_handling="strict"` and E302 under `validation_level="strict_marc"`.
`EncodingValidator` catches a case they don't: MARC-8 escape sequences
in text that is otherwise valid UTF-8, such as ASCII switched into
subscripts or Greek.

## See also

- [Error handling](error-handling.md) — `validation_level` vs
  `recovery_mode`, per-record diagnostics.
- [Error codes](error-codes.md) — full reference for each `Exxx`.
