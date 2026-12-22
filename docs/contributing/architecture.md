# MRRC Architecture

This document describes the architecture of the MRRC library and key design decisions.

## Overview

MRRC is a Rust library for reading, writing, and manipulating MARC bibliographic records with Python bindings via PyO3. The library is organized into three main components:

1. **Core Rust Library** - Pure Rust MARC record parsing and manipulation
2. **Python Wrapper** - PyO3 bindings providing Python access with GIL release for concurrency
3. **Benchmarking Infrastructure** - Comprehensive performance testing and profiling

## Core Architecture

### Record Types

MRRC supports three MARC record types:

- **Bibliographic Records** - Standard library catalog records (type 'a', 'c', 'm', etc.)
- **Authority Records** - Subject headings and name authority data (type 'z')
- **Holdings Records** - Physical item location and enumeration data (types 'x', 'y', 'v', 'u')

All record types share common infrastructure through the `MarcRecord` trait,
which only these three types can implement.

### Data Structure

A MARC record consists of:

1. **Leader** - 24-byte header with metadata
2. **Control Fields** (001-009) - A tag and a value, with no indicators or subfields
3. **Data Fields** (010+) - Variable-length fields with indicators and subfields

Each record type holds its leader and one list of fields, control fields
and data fields together, in record order: the order of the input when a
record is read, and the order of insertion when it is built. Writers keep
that order, except MARCXML, which writes control fields first. Finding
fields by tag walks the list. The ISO 2709 readers and Python's `Field`
constructor decide the kind of field from its tag: a tag of three digits
below `010` is a control field. A tag (`mrrc::Tag`) stores its three
characters inline, without a heap allocation.

### Parser Architecture

The three ISO 2709 readers (`MarcReader`, `AuthorityMarcReader`, and
`HoldingsMarcReader`) share one parse function in
`src/iso2709_skeleton.rs`, which takes each record through these steps:

```
ISO 2709 Binary Format
    ↓
Leader Parser (24 bytes, including the record length)
    ↓
Record Body Read (the rest of the record's bytes)
    ↓
Directory Parser (field tags, offsets, and lengths)
    ↓
Field Parser (control fields vs data fields)
    ↓
Subfield Parser (for data fields with indicators)
    ↓
Character Decoder (MARC-8 or UTF-8)
    ↓
Record Object
```

The readers (the streaming readers, the Python `MARCReader` backends, and
`ProducerConsumerPipeline`) cut their input into records by the same rules,
which `iso2709::frame_record` states: skip whitespace where a leader is
expected, take the record length from the leader, and, when that length
cannot be used, skip through the next 0x1D record terminator.
`RecordBoundaryScanner`, used with the Rayon parser pool, finds record
boundaries by scanning for the 0x1D terminator instead. All of them parse
each record's bytes with the same function.

## Python Wrapper Architecture

For a higher-level overview of how the Rust and Python code relate, how
maturin and PyO3 fit in, and what builds what, see
[Project Layout](project-layout.md).

### GIL Release Strategy: Three-Phase Model

`MARCReader` reads records in three phases. The phases run once per batch
of records (see [Batched Reader](#batched-reader-optimization)), when
`__next__` or `read_record()` finds no parsed record waiting:

```
Phase 1: Read bytes (GIL held)
   ↓
Phase 2: Parse bytes (GIL RELEASED) ← Concurrent work happens here
   ↓
Phase 3: Convert to Python object (GIL re-acquired)
```

**Phase 1 (GIL held):**
- Read the batch's raw record bytes from the source, one record at a time, using the record length in each leader
- Python file object: via its `read()` method, in 256 KB chunks
- File path: via Rust `std::fs::File` with a 64 KB buffer (no Python calls)
- Bytes: sliced out of the buffer already in memory (no I/O)
- Duration: Short

**Phase 2 (GIL released):**
- Parse every record in the batch to a MARC structure (CPU-intensive work)
- Uses one `py.detach()` call per batch to release the GIL
- Reports parse errors as Rust `MarcError` values, which hold no Python objects
- Parses from the owned record bytes read in Phase 1
- **Result: Multiple threads can parse concurrently**

**Phase 3 (GIL re-acquired):**
- Queue the batch's parsed records and errors in source order
- Each `__next__` takes one from the queue and converts a `MarcError` or `ParseError` to a Python exception, or moves the Rust `Record` into a Python `PyRecord` without copying its fields
- Return to caller; the `mrrc.Record` wrapper builds its `Leader` on the first read of `record.leader`, and field objects as fields are read
- Duration: Short (one Python object per record)

`AuthorityMARCReader` and `HoldingsMARCReader` do not use this model: they
read and parse one record at a time with the GIL held.

### Why GIL Release Matters

The Python GIL (Global Interpreter Lock) serializes all Python bytecode execution. Without GIL release during parsing:

**Without GIL Release (pymarc, which parses in Python)**:
```
Thread 1: Read bytes (GIL) → Parse (GIL) → Convert (GIL)
Thread 2: Waiting... → Waiting... → Waiting...
Result: Threading provides no speedup (1.0x)
```

**With GIL Release (mrrc)**:
```
Thread 1: Read (GIL) → Parse (GIL RELEASED) → Convert
Thread 2:                Read (GIL) → Parse (GIL RELEASED) → Convert
Result: Threads parse in parallel
```

The key insight: parsing is CPU-intensive but doesn't need Python objects, so releasing the GIL enables true parallelism.

**Single-threaded benefit:** Even without multiple threads, Rust parsing is simply faster than interpreted Python parsing.

**Multi-threaded benefit:** With explicit `ThreadPoolExecutor`, the GIL release enables concurrent parsing across threads, with speedup scaling with core count.

### ReaderBackend

The unified reader supports multiple input types through `ReaderBackend`
(`src-python/src/backend.rs`), which chooses a backend from the Python
object passed to the reader:

| Input | Backend | How record bytes are read |
|-------|---------|---------------------------|
| `str` or `pathlib.Path` | `RustFile` | Buffered Rust file I/O |
| `bytes` | `PyBytesBuffer` | Sliced out of the `bytes` object, with no copy of the whole buffer |
| `bytearray` and other buffers | `OwnedBytes` | From an in-memory copy made at construction |
| Object with `.read()` | `PythonFile` | Python `.read()` in large chunks, sliced into records in Rust |

**Advantages**:

- **Automatic Detection**: Input type determined at construction
- **Per-Input Reading**: Each backend reads its input type directly: Rust file I/O, slices of a `bytes` object, or chunked `.read()` calls
- **File Objects**: Any object with a `.read()` method works; the GIL is held while `.read()` runs
- **No Python Calls for Paths and Bytes**: File paths and bytes are read in Rust without calling Python code, but the GIL is held while they are read, and every record becomes a Python object in Phase 3

**Performance Impact**:

- File path: Rust file I/O; Phase 1 makes no Python calls
- Bytes: No I/O; Phase 1 copies each record's bytes out of the `bytes` object
- File object: Requires GIL for `.read()` (one call per 256 KB chunk), but Phase 2 still releases it

### Batched Reader (Optimization)

Every `MARCReader` backend feeds the same batched reader
(`src-python/src/batched_reader.rs`), which releases the GIL once per batch
instead of once per record:

```
Without batching (N records):
  FOR i = 1 to N:
    Read 1 record (GIL held) → Release GIL → Parse → Re-acquire GIL

With batching (N records, up to 200 per batch):
  FOR each batch:
    Read up to 200 records (GIL held)
    Release GIL → Parse every record in the batch → Re-acquire GIL
    Serve the parsed records, one per __next__ (GIL held)
```

A batch ends at 200 records, or with the record that takes the batch past
300,000 bytes. Result: about N/200 GIL releases instead of N (more when
records are large).

### Owned Record Bytes

Phase 1 reads each record's bytes into an owned `Vec<u8>`, so the Phase 2
parse borrows nothing from Python objects while the GIL is released. The
parser and the reader's `current_chunk` (the pymarc-compatible accessor for
the raw bytes) share that buffer through an `Arc`, so it is not copied
again until `current_chunk` is read.

## Error Handling

### ParseError

Reading a record's bytes from the source (Phase 1) reports errors as
`ParseError` (`src-python/src/parse_error.rs`). It holds a
`ParseErrorKind` (invalid record, record boundary error, truncated record,
invalid record length, I/O error, a `read()` that returned text instead
of bytes, raised as `TypeError`, or the exception a file object's `read()`
raised, kept to be raised again unchanged) and boxed positional context
(record index, byte offsets, source name, and the bytes near the error).
Parsing (Phase 2) reports errors as the core crate's `MarcError`, which
holds no Python objects. Both become Python exceptions in Phase 3:
`ParseError::to_py_err` returns the `read()` exception or the `TypeError`
as they are and converts every other `ParseError` to a `MarcError`, and
every `MarcError` goes through the same mapping to typed Python exceptions
(`src-python/src/error.rs`), so callers see one exception hierarchy.

**Why Errors Wait for Phase 3**
- Building a typed Python exception calls the exception class in the `mrrc` module, which requires the GIL
- `MarcError` can be created during Phase 2 (GIL released)
- Conversion to a Python exception waits for Phase 3 (after GIL re-acquired)

## Thread Safety

### One Reader per Thread

A reader reads one stream from one position, so readers are not shared
between threads: each thread creates its own. The
[threading guide](../guides/threading-python.md) shows the patterns.

## Concurrency Model

### Two APIs for Different Use Cases

#### Standard MARCReader (Sequential - No Multi-Threading Benefit)

```python
from mrrc import MARCReader

# Simple sequential reading
reader = MARCReader("records.mrc")
for record in reader:
    process(record)
```

**Performance:**
- ✅ Single-threaded: parsing runs at Rust speed
- ❌ Multi-threaded: sharing one reader provides no parallelism (and adds contention)
- **Use when:** Sequential processing or single-file reads

#### ProducerConsumerPipeline (High-Performance Single-File Multi-Threading)

```python
from mrrc import ProducerConsumerPipeline

# Background producer thread reads file and parses with Rayon
pipeline = ProducerConsumerPipeline.from_file('large_file.mrc')

for record in pipeline:
    process(record)
```

**Performance:**
- Scales with CPU core count (sub-linearly: thread management and memory
  bandwidth take their share)

**How it works:**
- Background producer thread reads file in 512 KB chunks
- Bounded channel provides backpressure (a few parsed batches, one per file chunk)
- Rayon parses batches in parallel on all CPU cores
- Producer runs without GIL, eliminating contention

**Use when:** Processing a single large MARC file with maximum throughput from available cores

## Performance Characteristics

### Throughput

Throughput depends on hardware and workload; see
[Benchmark Results](../benchmarks/results.md) for how to measure it. Parallel
modes scale with core count because parsing happens outside the GIL.

### Memory Usage

| Scenario | Memory | Notes |
|----------|--------|-------|
| Per reader | One batch | Up to 200 records or about 300 KB of record bytes, read ahead and parsed together, plus a 64 KB read buffer (file path) or 256 KB chunk buffer (file object); a `bytearray` source is copied whole |
| Per record (Rust heap) | About 3.7 KB | A record of 18 fields (`realistic.mrc`), measured by `cargo bench --bench memory_profile`; about 1.2 KB at 6 fields, 40 KB at 190 fields |

### GIL Contention

| Phase | GIL Status | Duration | Notes |
|-------|-----------|----------|-------|
| Phase 1 | Held | Short | Read bytes only |
| Phase 2 | Released | Long | Parsing (CPU-bound) |
| Phase 3 | Held | Short | Convert to Python |

## Character Encoding

### MARC-8 Support

MARC-8 is a legacy encoding with:
- Basic Latin (ASCII)
- ANSEL Extended Latin with diacritical marks
- Greek, Cyrillic, Arabic, Hebrew scripts
- East Asian support (Chinese, Japanese, Korean)
- Combining characters with Unicode NFC normalization

### UTF-8 Support

Modern MARC records use UTF-8 (detected from leader position 9).

### Automatic Detection

Character set detected from MARC leader, as pymarc does:
- Position 9: 'a' = UTF-8, any other value = MARC-8
- Decoder selected automatically; the readers' `character_coding` option
  can instead decode every record as UTF-8 (`"utf-8"`) or detect UTF-8 in
  records whose leader says MARC-8 (`"detect"`)
- Invalid UTF-8 is an error (E301) with context by default; the
  `utf8_handling` option replaces or drops it instead
- A MARC-8 character with no mapping becomes U+FFFD, or an error (E302)
  under `validation_level="strict_marc"`

The ISO 2709 writers write UTF-8 and set leader position 9 to 'a'.

## Format Conversions

### Supported Formats

- **ISO 2709**: Binary MARC
- **JSON**: Generic field-based representation; each data field's subfields
  are one object keyed by code, so subfield order and repeated codes are
  not kept
- **MARCJSON**: A JSON array of the leader and the fields, each field in
  MARC-in-JSON's field shape (Python's `Record.as_json()` writes pymarc's
  MARC-in-JSON object instead)
- **MARCXML**: The Library of Congress MARC 21 XML schema
- **CSV**: Tabular export for spreadsheets
- **Dublin Core**: Simplified 15-element metadata
- **MODS**: Metadata Object Description Schema
- **BIBFRAME**: RDF/Linked Data (bidirectional conversion)

### Conversion Approach

Formats differ in direction and in what a round trip keeps (see
[Format Support](../reference/formats.md)):

1. **ISO 2709, MARCJSON, MARCXML**: Serializer and deserializer; a record
   read back has the same fields and subfields (MARCXML puts control fields
   first)
2. **JSON**: Serializer and deserializer; subfield order and repeated
   subfield codes are lost
3. **MODS, BIBFRAME**: Serializer and deserializer for a different data
   model, so a round trip keeps only the data the mapping covers;
   round-trip tests check what is kept
4. **CSV, Dublin Core**: Serializer only (lossy export)

## Testing

### Test Categories

1. **Unit Tests**: Individual components (parsers, builders, queries)
2. **Integration Tests**: End-to-end workflows (read → process → write)
3. **Compatibility Tests**: pymarc compatibility, including parity tests that compare mrrc's results with pymarc's (`tests/python/test_pymarc_*.py`)
4. **Performance Tests**: Benchmarking with Criterion.rs and pytest-benchmark
5. **Encoding Tests**: MARC-8, UTF-8, multilingual records

### Test Fixtures

Located in `tests/data/`:
- `simple_book.mrc` - Basic bibliographic record
- `multi_records.mrc` - Multiple records in one file
- `simple_authority.mrc` - Authority record
- `simple_holdings.mrc` - Holdings record
- `with_control_fields.mrc` - Record with 008 field
- `music_score.mrc` - Notated music record (type 'c')
- `field_shapes.mrc` - Field shapes the pymarc parity tests compare
- `loc_collection.marcxml` - MARCXML collection
- `error_fixtures/`, `mods/`, `bibframe-baselines/`, `fuzz-regressions/` -
  Malformed records per error code, MODS samples, BIBFRAME baselines, and
  fuzzer-found inputs

### Benchmark Fixtures

Located in `tests/data/fixtures/` ([Benchmarking](benchmarking.md#rust-criterion-benchmarks)
describes each one and the script that builds it):
- `1k_records.mrc` (257 KB), `5k_records.mrc`, `10k_records.mrc` (2.5 MB) -
  Short records of about 6 fields
- `realistic.mrc` - 2,000 records of about 18 fields with real-length text
- `realistic_marc8.mrc` - 1,000 realistic records in MARC-8
- `large_records.mrc`, `very_large_records.mrc` - Records of 150-250 and
  800-1,000 fields

## Key Design Principles

1. **Rust-Idiomatic**: Uses iterators, Result types, ownership patterns
2. **Zero-Copy Where Possible**: Efficient memory usage for large workloads
3. **Format Flexibility**: Multiple serialization formats out of box
4. **Compatibility**: Maintains data fidelity with pymarc
5. **Performance**: Parsing runs with the GIL released, so threads parse concurrently
6. **Safety**: The core library has no `unsafe` code (the workspace denies `unsafe_code`); the bindings use `unsafe` only to call `Python::assume_attached()` in methods that already hold the GIL

## References

**Performance & Benchmarking:**

- [Performance Tuning Guide](../guides/performance-tuning.md) - Usage patterns and tuning
- [Benchmarking Results](../benchmarks/results.md) - Detailed performance data
- [Performance FAQ](../benchmarks/faq.md) - Quick Q&A about speedups

**Guides:**

- [Threading in Python](../guides/threading-python.md) - Thread safety and GIL behavior

**External References:**

- [MARC Standard](https://www.loc.gov/marc/)
- [ISO 2709](https://en.wikipedia.org/wiki/MARC_standards)
- [PyO3 Documentation](https://pyo3.rs/)
