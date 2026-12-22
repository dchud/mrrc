# MRRC

A Rust library for MARC bibliographic records, with Python bindings.

## What MRRC Does

- Reads and writes ISO 2709 (MARC21) binary format
- Provides Python bindings with a pymarc-compatible API
- Supports multiple serialization formats (MARC-in-JSON, XML, Dublin Core, MODS, BIBFRAME)
- Handles MARC-8 and UTF-8 character encodings

## Performance

Record parsing runs in Rust, and the Python bindings release the GIL during
parsing so multi-threaded workloads parse in parallel. On a realistic corpus
the Python wrapper reads substantially faster than pymarc — both per record
and, further, through the parallel batch path — and the native Rust crate is
faster again for work that reads every field.
See [benchmarks](benchmarks/results.md) for the full three-way comparison and
how to benchmark mrrc on your own hardware and data.

## Quick Example

=== "Python"

    ```python
    from mrrc import MARCReader

    for record in MARCReader("records.mrc"):
        print(record.title)
    ```

=== "Rust"

    ```rust
    --8<-- "doc_examples/index.rs:quick-example"
    ```

## Getting Started

- [Installation](getting-started/installation.md)
- [Python Quickstart](getting-started/quickstart-python.md)
- [Rust Quickstart](getting-started/quickstart-rust.md)

## pymarc Users

MRRC's Python API is similar to pymarc but not identical. See the [migration guide](guides/migration-from-pymarc.md) for specific differences.

## Status

This library is experimental. APIs may change between versions.
