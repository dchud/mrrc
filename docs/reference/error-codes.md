# Error codes

Every error raised by mrrc carries a stable identifier (`Exxx`) and a
human-friendly slug. Match on the code rather than the exception class
name to keep handlers stable across enum restructures, and follow the
help URL to land here.

```python
import mrrc

try:
    list(mrrc.MARCReader("harvest.mrc", recovery_mode="strict",
                         validation_level="strict_marc"))
except mrrc.MrrcException as e:
    print(e.code, e.slug, e.help_url())
    # E201 invalid_indicator https://dchud.github.io/mrrc/reference/error-codes/#E201
```

```rust
--8<-- "doc_examples/error_codes.rs:match-on-code"
```

## The help URL

`err.help_url()` returns a URL anchored to this page hosted on GitHub
Pages: `https://dchud.github.io/mrrc/reference/error-codes/#Exxx`. The
site root is the constant `DOCS_BASE_URL` (`mrrc::error::DOCS_BASE_URL`
in Rust, `mrrc.exceptions.DOCS_BASE_URL` in Python); no environment
variable or setting changes it.

## Stability

Two rules, non-negotiable:

1. **Codes never get re-purposed.** A retired check leaves its docs entry
   in place pointing to a replacement.
2. **Codes never get renumbered.** URLs that users paste into chat have
   to keep resolving.

See **Adding a code** below for the procedure when introducing a new code.

## Code ranges

| Range | Phase |
|---|---|
| `E0xx` | Stream / leader |
| `E1xx` | Directory / field header |
| `E2xx` | Subfield / indicator |
| `E3xx` | Encoding |
| `E4xx` | Serialization / writer |
| `Wxxx` | Warnings (pymarc parity) |

Each range reserves ~80 slots for future growth.

## Adding a code

- Pick the next available number in the appropriate range (see **Code ranges** above).
- Add a `### Exxx — \`slug\` { #Exxx }` section to this file with the full entry
  shape (Context, Applies to, Populates, Common causes, How to recover, Python
  class).
- Add the variant's arm, with its `code` and `slug`, to `MarcError::metadata()`
  in `src/error.rs`; `code()` and `slug()` read them from there.
- Add the matching `code` / `slug` class constants on the Python exception class
  in `mrrc/exceptions.py`, and map the variant to that class in
  `src-python/src/error.rs`.
- Add a `wired = true` case for the code to `tests/error_coverage.toml`;
  `scripts/verify_error_docs.py`, which `.cargo/check.sh` runs, fails without
  one.
- Add the `(class, code, slug)` tuple to `_CODE_TABLE` in
  `tests/python/test_errors.py` so the unique-codes / unique-slugs assertions
  catch any duplicates.
- Add a `CHANGELOG.md` entry under `[Unreleased]` listing the new code.

---

## Stream / leader (E0xx)

### E001 — `record_length_invalid` { #E001 }

The leader's record-length field (bytes 0–4) is invalid: not five ASCII
digits, or claims a length below the 24-byte minimum.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`. May also populate: `source`,
`found`, `expected`.

**Common causes.** Truncated download; reader fed text instead of binary;
attempt to parse a non-MARC file by accident.

**How to recover.** Verify the input is binary MARC (file usually has a
`.mrc` extension and starts with five ASCII digits). No recovery mode
salvages the record: without a length the reader cannot tell where it
ends. Every reader raises this error, then skips through the next record
terminator (`0x1D`) and reads the record after it on the next call.

**Python class:** `mrrc.RecordLengthInvalid`.

### E002 — `leader_invalid` { #E002 }

The 24-byte leader is malformed in a way other than the record-length or
base-address fields. Two failure shapes share this code:

1. **Structural** (always fires): byte-level malformation — e.g., the
   leader is shorter than 24 bytes, or the indicator-count byte (position
   10) or subfield-code-count byte (position 11) is not an ASCII digit.
   Detected during `Leader::from_bytes` regardless of `validation_level`.
2. **MARC 21 semantics** (fires only at `validation_level="strict_marc"`):
   the leader parses cleanly but a position carries a value not in the
   MARC 21 allowed set — e.g., `record_status` (position 5) outside
   `{a, c, d, n, p}`, `record_type` (position 6) outside the documented
   set, `indicator_count` not equal to 2, `encoding_level` outside the
   allowed set, etc.

   The MARC 21 allowed-value sets at the per-position level **differ by
   reader type**. The bibliographic, authority, and holdings readers each
   apply their own format's spec at `strict_marc`:

   - **Bibliographic** (`MarcReader`): the union of positions defined in
     the MARC 21 Bibliographic Format leader — positions 5–11 and 17–19.
   - **Authority** (`AuthorityMarcReader`): the MARC 21 Authority Format
     allowed sets. Positions 7 (`bibliographic_level`), 8
     (`control_record_type`), and 19 (`multipart_level`) are
     **undefined** for authority records and accept any byte (including
     the MARC 21 fill character `|`). Position 5 accepts the wider set
     `{a, c, d, n, o, s, x}`, position 6 must be `z`, position 17 must
     be `n` or `o`, and position 18 carries the *punctuation policy*
     allowed set `{space, c, i, u}` instead of the bibliographic
     "cataloging form" set.
   - **Holdings** (`HoldingsMarcReader`): the MARC 21 Holdings Format
     allowed sets. Positions 7, 8, and 19 are undefined as for
     authority. Position 5 accepts `{c, d, n}`, position 6 accepts
     `{u, v, x, y}`, position 17 (encoding level) accepts
     `{1, 2, 3, 4, 5, m, u, z}`, and position 18 (item information in
     record) accepts `{space, i, n}`.

   A leader that is valid per one record type's format may be invalid
   per another's (e.g., `encoding_level='1'` is valid for bibliographic
   but invalid for authority).

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers. The MARC-in-JSON
readers (Python `json_to_record`, `JSONReader`, and `parse_json_to_array`;
Rust `json::json_to_record` and `json::json_to_records`) raise it for a
leader that is not 24 ASCII characters or that fails the structural check,
with `record_index` set to the record's 1-based position in the document.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset` (= 0).
May also populate: `source`. The `message` attribute describes the failed
check.

**Common causes.** Records hand-crafted in a text editor and saved in the
wrong encoding; output from non-conformant exporters; pre-2000s records
using deprecated leader values.

**How to recover.** Structural shape (1) fires before any field parsing
and is not affected by `recovery_mode`. The MARC 21 semantic shape (2)
respects `recovery_mode`: in `lenient`/`permissive` the violation is
attached to the yielded record's `record.errors` list and parsing
continues; in `strict` it raises immediately. To suppress (2) entirely,
use the default `validation_level="structural"`.

**Python class:** `mrrc.RecordLeaderInvalid`.

### E003 — `base_address_invalid` { #E003 }

The leader's base-address-of-data field (bytes 12–16) is not five ASCII
digits or claims a value below 24.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`. May also populate: `source`,
`record_control_number`, `found`, `expected`.

**Common causes.** Records written by older systems that miscalculate the
directory length; corrupted bytes 12–16 from in-flight data damage.

**How to recover.** Not recoverable; the directory boundary
can't be inferred without the base address.

**Python class:** `mrrc.BaseAddressInvalid`.

### E004 — `base_address_not_found` { #E004 }

The leader's base address of data is greater than its record length, so
the data would start past the end of the record.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`. May also populate: `source`,
`record_control_number`.

**Common causes.** Truncated input; record header damaged so the
length/base-address pair are inconsistent.

**How to recover.** See [E005](#E005) for the related truncation case.

**Python class:** `mrrc.BaseAddressNotFound`.

### E005 — `truncated_record` { #E005 }

The reader hit EOF before reading the number of bytes the leader claims
the record should contain.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`,
`expected_length`, `actual_length`. May also populate: `source`,
`record_control_number`.

**Common causes.** Network read truncated by connection drop; partially-
written file from a crashed exporter; deliberate fuzzing.

**How to recover.** `recovery_mode="lenient"` salvages whatever fields
parsed cleanly before the truncation point. `recovery_mode="strict"`
raises this error immediately.

Fewer than 24 bytes left at the end of the input, too few for a leader,
raise this error in every recovery mode, with `expected_length` 24 and
`actual_length` the number of bytes left. The readers skip whitespace
(space, tab, CR, LF) where a leader is expected, so line endings between
records or after the last record are not counted as bytes left.

**Python class:** `mrrc.TruncatedRecord` (subclass of
`mrrc.EndOfRecordNotFound`).

### E006 — `end_of_record_not_found` { #E006 }

The end-of-record byte (`0x1D`) was not found at the position the leader
implied.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`. May
also populate: `source`, `record_control_number`.

**Common causes.** Concatenated records where one was truncated mid-
stream; corrupted bytes near the end of a record; encoder bugs.

**How to recover.** `recovery_mode="lenient"` accepts the partial record
and continues reading from the next leader.

**Python class:** `mrrc.EndOfRecordNotFound`. Also catches
[E005](#E005) (`TruncatedRecord` is a subclass).

### E007 — `io_error` { #E007 }

An I/O error occurred reading from the underlying source.

**Context:** Parse-side (or anywhere I/O can fail).
**Applies to:** All readers.
**Populates:** `cause` (the underlying `std::io::Error`). May also
populate: `record_index`, `byte_offset`, `source`.

**Common causes.** File permissions; broken pipe; network read failure;
disk error.

**How to recover.** In Rust, `source()` returns the underlying
`std::io::Error`, whose `kind()` gives the I/O kind; in Python, the
`OSError` message carries that error's text. The reader ends after
reporting the error, since the source is left at an unknown point; the
next read returns the end of the input. The caller decides whether to
open the source again.

**Python class:** raised as Python's built-in `OSError` (via `IOError`)
rather than a typed mrrc class — matches pymarc behavior. Catch `OSError`
to handle alongside other I/O errors. When the source is a Python file
object, the exception its `read()` raised is raised unchanged instead,
as in pymarc: `ValueError` for a closed file, for example.

### E099 — `fatal_reader_error` { #E099 }

A fatal condition halted the reader: the per-stream recovered-error cap
was exceeded in `RecoveryMode::Lenient` or `Permissive` — see
[`MarcReader::with_max_errors`][with_max_errors].

**Context:** Parse-side, lenient/permissive only. Strict mode aborts
on the first error, so this code never fires there.
**Applies to:** `MarcReader`, `AuthorityMarcReader`, and
`HoldingsMarcReader` (`with_max_errors`, default cap 10,000); Python's
`MARCReader` (`max_errors=`, no cap by default).
**Populates:** `cap` (the configured limit), `errors_seen` (count
at the moment of the trip), and `record_index` and `byte_offset`, which
point at the record whose errors exceeded the cap. May also populate:
`source`.

**Common causes.** Feeding a pathological stream (mostly-malformed
records) through a lenient/permissive reader. Without the cap the
accumulated per-record diagnostics could exhaust memory.

**How to recover.** If the cap is a false positive for the input,
raise it (`reader.with_max_errors(n)` in Rust or `max_errors=n` in
Python, with a larger `n`, or `0` to disable). If it reflects the
actual state of the input, investigate the source — large counts of
recovered errors usually indicate upstream corruption.

After this error is raised the reader is exhausted; subsequent
`read_record()` calls return `Ok(None)`.

[with_max_errors]: https://docs.rs/mrrc/latest/mrrc/struct.MarcReader.html#method.with_max_errors

---

## Directory / field header (E1xx)

### E101 — `directory_invalid` { #E101 }

A directory entry (12 bytes: 3-byte tag + 4-byte length + 5-byte start
position) is structurally invalid: an incomplete entry, non-ASCII tag
bytes, or a non-numeric length or start. A field whose bytes extend past
the data area is [E106](#E106).

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`. May
also populate: `field_tag` (when the bad entry's tag was decodable),
`record_control_number`, `source`, `found`, `expected`.

**Common causes.** Encoder bugs; corrupted bytes; legacy records with
non-standard tag formats.

**How to recover.** `recovery_mode="lenient"` skips the bad entry and
continues parsing the rest of the directory.

**Python class:** `mrrc.RecordDirectoryInvalid`. Also catches
[E106](#E106), [E201](#E201), [E202](#E202) (subclasses).

### E105 — `field_not_found` { #E105 }

A requested field was not present in the parsed record. This is an
**accessor error**, not a parse error — it surfaces when code calls
`record.get_field_or_err("245")` and the record doesn't contain that tag.
`record.get_field("245")` returns `None` instead, and Python's
`record["245"]` raises `KeyError`, as in pymarc. Python's
`record.remove_field(field)` also raises it, as pymarc does, for a field
that is not in the record.

**Context:** Accessor (post-parse).
**Applies to:** All record types.
**Populates:** `field_tag`. May also populate: `record_control_number`,
`record_index`. **Never populates:** `byte_offset` (not a parse error).

**Common causes.** Calling `get_field_or_err` on records that don't have
the tag; programming error or assumption about input shape.

**How to recover.** Use `try/except`, check `tag in record` first, or call
`get_field`, which returns `None`.

**Python class:** `mrrc.FieldNotFound`.

### E106 — `invalid_field` { #E106 }

A field is structurally invalid in a way not covered by the more
specific [E201](#E201) / [E202](#E202) subclasses. At
`validation_level="strict_marc"`, every reader raises it for a data field
with fewer than two indicator bytes or more than two bytes before its first
subfield delimiter, for a data field holding a terminator byte before its
end, and for a control field holding a delimiter or terminator byte. At the
default `"structural"` level the readers read such a field as pymarc does:
missing indicators are blank, bytes past the second are ignored, and a
field keeps every byte but its last, so a stray terminator byte is part of
a value.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`,
`field_tag`. May also populate: `record_control_number`, `source`. The
`message` attribute carries a human-readable description of the problem.

**Common causes.** Encoder dropped indicators or a subfield delimiter;
declared field length inconsistent with actual data.

**How to recover.** `recovery_mode="lenient"` skips the bad field and
continues with the rest.

**Python class:** `mrrc.InvalidField` (subclass of
`mrrc.RecordDirectoryInvalid`).

---

## Subfield / indicator (E2xx)

### E201 — `invalid_indicator` { #E201 }

A variable-data field's indicator byte is not a valid value for the given
tag. Two failure shapes are reported under this code at
`validation_level="strict_marc"`:

1. **Byte-level**: the indicator byte is not an ASCII digit (`0`-`9`) or
   space. `expected` is `"ASCII digit (0-9) or space"`.
2. **Per-tag MARC 21 semantics**: the byte passes (1) but violates the
   per-tag rule for the field. For example, the first indicator of `245`
   (Title statement) is restricted to `0` or `1` per MARC 21; a `9` is
   byte-valid but tag-invalid. `expected` describes the tag-specific rule
   (e.g., `"'0' or '1'"`, `"blank, '0', '1', or '2'"`, `"digit 0-9"`).

The two shapes share an error code because they share a position
(`field_tag`, `indicator_position`) and a remedy (fix the indicator); they
differ only in the `expected` string.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers when
`validation_level="strict_marc"`: the byte-level shape in all three, the
per-tag shape in the bibliographic reader only, since the per-tag rules
follow the MARC 21 Bibliographic format. At the default
`validation_level="structural"` any ASCII indicator byte is accepted, as
pymarc accepts it, and this code fires only for a byte that isn't ASCII,
where pymarc fails the record.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`,
`field_tag`, `indicator_position`, `found`, `expected`. May also populate:
`record_control_number`, `source`.

**Common causes.** Source systems emitting local-use indicators;
records round-tripped through non-conformant ILSes; sloppy cataloging
from pre-2000s records.

**How to recover.** Use `validation_level="structural"` (default) to
accept any ASCII indicator byte, or `recovery_mode="lenient"` to keep the
record without the offending field.

**Python class:** `mrrc.InvalidIndicator` (subclass of
`mrrc.RecordDirectoryInvalid`).

### E202 — `bad_subfield_code` { #E202 }

A subfield code byte (immediately following a `0x1F` delimiter) is not a
printable ASCII character.

**Context:** Parse-side.
**Applies to:** Bibliographic, Authority, Holdings readers — fired
uniformly when `validation_level="strict_marc"`. At the default
`validation_level="structural"` any ASCII code byte is accepted, and a
code that isn't ASCII is read as pymarc reads it: the code is the first
ASCII character of the subfield's text with diacritics removed (`é`
becomes `e`). This code fires there only when the text has no ASCII
character, where pymarc fails the record.
**Populates:** `record_index`, `byte_offset`, `record_byte_offset`,
`field_tag`, `subfield_code` (the offending byte). May also populate:
`record_control_number`, `source`.

**Common causes.** Bytes corrupted near a subfield boundary; encoder
emitting non-ASCII codes for local-use subfields.

**How to recover.** Use `validation_level="structural"` (default) to
read the codes as pymarc does, or `recovery_mode="lenient"` to keep the
record without the offending field.

**Python class:** `mrrc.BadSubfieldCode` (subclass of
`mrrc.RecordDirectoryInvalid`).

---

## Encoding (E3xx)

### E301 — `utf8_invalid` { #E301 }

A subfield value or control field in a record decoded as UTF-8 contains
bytes that are not valid UTF-8. A record is decoded as UTF-8 when its leader
position 09 is `a`, or when the reader's `character_coding` says so (see
[Character encoding](encoding.md)).

**Context:** Parse-side (or wherever a string conversion runs).
**Applies to:** Bibliographic, authority, and holdings readers — fired
uniformly, at every validation level, when a value contains bytes that
aren't valid UTF-8 under the default `utf8_handling="strict"` (Rust:
`Utf8Handling::Strict`), as pymarc's default does. `utf8_handling="replace"`
substitutes `U+FFFD` and `"ignore"` drops the bytes; neither surfaces this
code.
**Populates:** `record_index`. May also populate: `field_tag`,
`byte_offset`, `source`, `record_control_number`. The `message` attribute
names the value (e.g., `subfield value`) and carries the underlying
`std::str::Utf8Error` description.

**Common causes.** Records cataloged in MARC-8 encoding without correct
character-coding leader byte; legacy records with embedded byte sequences
that are valid in MARC-8 but not in UTF-8.

**How to recover.** Pass `utf8_handling="replace"` to accept `U+FFFD`
substitutions, or `"ignore"` to drop the invalid bytes. Under the default
recovery mode, the field holding the bad bytes is dropped and the error
recorded on `record.errors`. Convert input to UTF-8 before parsing if you
need byte-perfect fidelity.

**Python class:** `mrrc.EncodingError`.

### E302 — `marc8_invalid` { #E302 }

A subfield value or control field in a record decoded as MARC-8 contains a
character with no mapping in the active MARC-8 character set, or an escape
sequence cut off by the end of the value.

**Context:** Parse-side (or wherever a string conversion runs).
**Applies to:** Bibliographic, authority, and holdings readers — fired
uniformly when `validation_level="strict_marc"` and a MARC-8 value doesn't
decode. At the default `validation_level="structural"` each undecodable
character becomes `U+FFFD` and this code isn't surfaced (pymarc substitutes
a space and never raises).
**Populates:** `record_index`. May also populate: `field_tag`,
`byte_offset`, `source`, `record_control_number`. The `message` attribute
says how many characters could not be decoded and in which field.

**Common causes.** A record whose leader position 09 says MARC-8 (any value
other than `a`) but whose data is UTF-8 or another encoding; MARC-8 data
damaged in transfer, such as a truncated escape sequence; bytes from a
vendor-specific character set.

**How to recover.** If the data is really UTF-8, read with
`character_coding="utf-8"` (pymarc's `force_utf8=True`), or with
`character_coding="detect"` when a file mixes MARC-8 and UTF-8 records. Set
`validation_level="structural"` to accept `U+FFFD` substitutions.

**Python class:** `mrrc.Marc8Error`, a subclass of `mrrc.EncodingError`, so
`except mrrc.EncodingError:` catches both E301 and E302.

---

## Serialization / writer (E4xx)

### E401 — `marcxml_invalid` { #E401 }

A MARCXML document failed to parse, or a `datafield` in it has an indicator
longer than one character or a subfield code that is not exactly one
character. An empty or missing indicator is read as a blank.

**Context:** Parse-side (XML parser layer).
**Applies to:** Rust `mrrc::marcxml::marcxml_to_record` /
`marcxml_to_records`; Python `mrrc.xml_to_record`, `xml_to_records`, and
`parse_xml_to_array`.
**Populates:** `cause` (the underlying `quick_xml` error). May also
populate: `record_index`. The Python `message` attribute carries the
parser's diagnostic. **Never populates:** `byte_offset` (the parser
error carries no byte position).

**Common causes.** Malformed XML (unclosed tags, invalid characters);
namespace-prefix mismatch; non-MARCXML XML where MARCXML was expected; a
`datafield` written with a two-character indicator or a subfield with a
missing or two-character `code`.

**How to recover.** Read the parser's specific error from `source()` in
Rust or `e.message` in Python (the Python exception has no `__cause__`).
The bytes can't be re-parsed without correction.

**Python class:** `mrrc.XmlError`.

### E402 — `json_invalid` { #E402 }

Text read as MARC-in-JSON is not JSON, or is JSON without MARC-in-JSON's
structure: a record with no `leader` or `fields`, a field object without
exactly one key, a value of the wrong JSON type, or an indicator or
subfield code that is not exactly one character.

**Context:** Parse-side (JSON reader).
**Applies to:** Python `mrrc.json_to_record`, `mrrc.JSONReader`, and
`mrrc.parse_json_to_array`; Rust `mrrc::json::json_to_record` and
`mrrc::json::json_to_records`. A leader that is not 24 characters or does
not parse is [E002](#E002).
**Populates:** `message`, the JSON parser's error text, which ends with
the line and column (`... at line 1 column 2`). May also populate:
`record_index`, the 1-based position of the record in the document, when
the error is inside a record. **Never populates:** `byte_offset`.

**Common causes.** Truncated JSON; mixed text encodings; JSON in another
layout where MARC-in-JSON was expected.

**How to recover.** Read the line and column from `e.message`; re-encode
the input or fix upstream.

**Python class:** `mrrc.JsonError`.

### E404 — `not_representable` { #E404 }

A writer refused a record its format cannot represent. Writers raise this
error rather than write output that would not read back as the record.

- **ISO 2709** (`MarcWriter`, `AuthorityMarcWriter`, `HoldingsMarcWriter`;
  Python `MARCWriter`, `Record.as_marc()`): the total length or base address
  of data exceeds the 5-digit limit (99999 bytes); a field is longer than the
  9999 bytes a directory entry's 4-digit length allows; a tag is not three
  ASCII characters; a control field has a tag outside 001-009, or a data
  field a tag inside it; an indicator or subfield code is not one ASCII
  byte; a tag, indicator, subfield code, or value holds a delimiter or
  terminator byte (0x1D, 0x1E, 0x1F); or a leader position holds a
  character other than ASCII or a count that does not fit its digits. The
  Rust writers also raise it for a write after `finish()`; Python's
  `MARCWriter` raises `RuntimeError` for a write after `close()`.
- **XML** (MARCXML, MODS, Dublin Core): a value holds a character XML 1.0
  does not allow, such as a C0 control character other than tab, line feed,
  and carriage return.
- **MARCXML and MARC-in-JSON** (`record_to_marcxml`, `json::record_to_json`;
  Python `Record.to_xml()`, `record_to_xml`, `as_json()`, `as_dict()`): a
  leader position holds a character other than ASCII or a length or count
  that does not fit its digits.

**Context:** Writer-side.
**Applies to:** the ISO 2709 writers, `record_to_marcxml` (Python
`Record.to_xml()`, `record_to_xml`), `json::record_to_json` (Python
`as_json()`, `as_dict()`), `record_to_mods_xml` (Python
`record_to_mods`), `record_to_dublin_core_xml`, `dublin_core_to_xml`.
**Populates:** `message`, which names the limit that was exceeded and the
actual byte count, or the offending tag, byte, or character. May also
populate: `record_index`, `record_control_number`.
**Never populates:** `byte_offset` (this fires before any bytes are written).

**Common causes.** Records with very large fields (full-text content in
505 or 520); aggregations of records with many repeated fields; values
copied from sources that hold control characters.

**How to recover.** Split an oversized record into smaller units, or use a
serialization format (MARCXML or MARC-in-JSON) that doesn't have the 5-digit
length limit. Remove or replace the bytes or characters the message names.

**Python class:** `mrrc.WriterError`.

---

## Warnings (Wxxx)

### W001 — `bad_subfield_code_warning` { #W001 }

A subfield code byte is not ASCII. pymarc emits `BadSubfieldCodeWarning`
(a `Warning` subclass) through `warnings.warn` when it reads one. mrrc
defines the class for pymarc compatibility, so code that imports or
filters it keeps working, but never emits it: mrrc reports a subfield code
byte that is not printable ASCII as [E202](#E202) at
`validation_level="strict_marc"`.

**Context:** pymarc compatibility only.
**Python class:** `mrrc.BadSubfieldCodeWarning` (a `UserWarning`, not an
exception).
