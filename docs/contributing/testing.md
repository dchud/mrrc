# Testing

This guide covers running the MRRC test suite.

## Quick Start

```bash
# Run all pre-push checks (~30 seconds)
.cargo/check.sh

# This runs:
# - Cargo.lock check (cargo metadata --locked)
# - rustfmt and ruff format (formatting)
# - CHANGELOG, process-label, and documentation Rust example lints
# - clippy and ruff (linting)
# - Rust library, integration, and doc tests
# - build of the Rust examples and type check of the benchmarks
# - cargo doc (documentation)
# - cargo audit (security)
# - build without default features, cargo machete (unused dependencies)
# - maturin build
# - pytest (Python tests, excluding benchmarks) and the Python examples
# - error-code documentation check (scripts/verify_error_docs.py)
# - mypy, pyright, and stubtest (type checks)
# - mkdocs build --strict (documentation site)

# Quick mode: only the lockfile check, formatting, lints, clippy, and
# Rust tests
.cargo/check.sh --quick
```

## Test Categories

### Rust Tests

```bash
# All Rust tests
cargo test

# Specific test
cargo test test_name

# Tests with output
cargo test -- --nocapture

# Documentation tests
cargo test --doc
```

### Python Tests

```bash
# All Python tests (excluding benchmarks)
uv run python -m pytest tests/python/ -m "not benchmark"

# Specific test file
uv run python -m pytest tests/python/test_unit_basic.py

# Specific test
uv run python -m pytest tests/python/test_unit_basic.py::TestRecordBasics::test_create_empty_record

# With verbose output
uv run python -m pytest -v tests/python/

# With coverage (pytest-cov is not in the project extras)
uv run --with pytest-cov python -m pytest tests/python/ -m "not benchmark" --cov=mrrc
```

### Benchmarks

```bash
# Rust benchmarks (Criterion)
cargo bench

# Python benchmarks
uv run python -m pytest tests/python/ -m benchmark
```

### Cross-library parity (pymarc)

`tests/python/test_pymarc_parity.py` compares mrrc against pymarc:
permissive iteration shape (record-vs-`None` per record) over a
mixed-quality corpus, and per-record values (the `Record` properties,
each field's `value()`, `format_field()`, and `str()`, and `as_marc()`
bytes) over `simple_book.mrc`, `1k_records.mrc`, and `field_shapes.mrc`.
It also compares field-level behavior: subfield access and deletion,
`$6` linkage and `get_linked_fields()`, tag normalization, whether a tag
makes a control field, subfield code validation, and the `Leader`
properties. pymarc comes from the `oracle` extra, so the tests run in any
environment synced with `uv sync --all-extras`:

```bash
uv run python -m pytest tests/python/test_pymarc_parity.py -q
```

Worth running when changing reader iteration, recovery-mode defaults,
anything affecting how malformed records are surfaced, or how field
text and the `Record` properties are produced. When a field shape is missing from the value
comparison, add it to `scripts/generate_field_shapes_fixture.py` and
regenerate `tests/data/field_shapes.mrc`.

`tests/python/test_pymarc_compat_accessors.py` carries a similar
pymarc-guarded parity check for the `current_exception` /
`current_chunk` accessors.

### Free-threaded Python

The `Free-threaded Python` workflow (`.github/workflows/free-threaded.yml`)
builds the extension for CPython 3.14t and 3.15t and runs the Python tests
with the GIL disabled, twice: as usual, and with every test running on four
threads at the same time ([pytest-run-parallel](https://github.com/Quansight-Labs/pytest-run-parallel)).
It does not fail the workflow or gate merges. The extension declares
`gil_used = true`, so importing it turns the GIL back on unless
`PYTHON_GIL=0` is set.

To run the same passes locally, build the extension into a separate
free-threaded environment and target directory, so the project's
`.venv` and its build cache are left alone:

```bash
uv python install 3.14t
uv venv .venv-3.14t -p 3.14t
uv pip install --python .venv-3.14t/bin/python maturin \
    -r pyproject.toml --extra test --extra oracle
VIRTUAL_ENV=$PWD/.venv-3.14t .venv-3.14t/bin/maturin develop --release --uv \
    --target-dir target/free-threaded
PYTHON_GIL=0 .venv-3.14t/bin/python -m pytest tests/python/ -m "not benchmark" --timeout=600
PYTHON_GIL=0 .venv-3.14t/bin/python -m pytest tests/python/ -m "not benchmark" --timeout=600 --parallel-threads=4
```

Under `--parallel-threads`, the threads running one test share its
fixtures and its `tmp_path`. A test that writes files gives each file a new
name, and a test that cannot run on several threads at once (syrupy
snapshots, edits to a fixture record, pymarc records shared between
threads) carries `@pytest.mark.thread_unsafe(reason=...)`, which runs it on
one thread.

## Test Fixtures

Test data is located in `tests/data/`:

| File | Description | Records |
|------|-------------|---------|
| `simple_book.mrc` | Basic bibliographic record | 1 |
| `multi_records.mrc` | Multiple records | 3 |
| `simple_authority.mrc` | Authority record | 1 |
| `simple_holdings.mrc` | Holdings record | 1 |
| `with_control_fields.mrc` | Record with 008 field | 1 |
| `field_shapes.mrc` | 6XX subdivisions, `$6`/880 linkage, `$8`, padded and empty subfields, and the fields the `Record` properties read (pymarc oracle) | 3 |

Benchmark fixtures in `tests/data/fixtures/`:

| File | Size | Records |
|------|------|---------|
| `1k_records.mrc` | 257 KB | 1,000 |
| `10k_records.mrc` | 2.5 MB | 10,000 |

## Test Organization

```
tests/
├── *.rs                        # Rust integration tests
├── doc_examples/               # Rust code shown on the documentation site
├── python/
│   ├── test_unit_basic.py      # Leader, Record, and Field basics
│   ├── test_unit_advanced.py   # Format conversion, round trips, linkage
│   ├── test_query_dsl.py       # Query DSL tests
│   ├── test_pymarc_compatibility.py  # pymarc-compatible API
│   ├── test_pymarc_parity.py   # Comparison against pymarc itself
│   ├── test_*.py               # Readers, errors, concurrency, encodings
│   └── test_benchmark_*.py     # Performance tests
└── data/
    ├── *.mrc                   # Test fixtures
    └── fixtures/               # Benchmark fixtures
```

## Writing Tests

### Rust Test Example

```rust
--8<-- "doc_examples/testing.rs:rust-test-example"
```

### Python Test Example

```python
import pytest
from mrrc import MARCReader

def test_read_simple_record():
    with open("tests/data/simple_book.mrc", "rb") as f:
        reader = MARCReader(f)
        record = next(reader)
        assert record.title is not None
```

## Rust Examples on the Documentation Site

Every Rust code block on the documentation site is compiled, except the design
proposals in `docs/design/`. The code lives in `tests/doc_examples/`, an
integration test target, and the pages include it with the
[snippets](https://facelessuser.github.io/pymdown-extensions/extensions/snippets/)
extension. When an API change breaks an example, `cargo test` and Clippy fail,
and fixing the code in `tests/doc_examples/` fixes the page.

The Rust example in `README.md` is compiled too, as a doctest: `src/lib.rs`
includes the README under `#[cfg(doctest)]`, so `cargo test --doc` builds its
`rust` blocks without making the README the crate documentation. Write it as a
complete program; rustdoc's hidden `# ` lines would show on GitHub.

**Where the code lives.** The code for `docs/<section>/<page>.md` is in
`tests/doc_examples/<page>.rs`, with hyphens in the page name written as
underscores, and `tests/doc_examples/main.rs` declares the file with
`mod <page>;`. Each code block on the page is a named section of that file: the
lines between `// --8<-- [start:<name>]` and `// --8<-- [end:<name>]`. The page
shows a section with an include line in a `rust` fence:

````markdown
```rust
;--8<-- "doc_examples/reading_records.rs:basic-reading"
```
````

Include paths are relative to `tests/`, so a page can also show a section of a
top-level test file, as the [fuzzing guide](fuzzing.md) does with
`fuzz_regressions.rs:harness`.

**Code around a section.** Only the lines between the markers appear on the
page, with their common indentation removed. The code around them supplies what
the page's prose defines. A fragment that uses a `record` (or a `leader`, a
`graph`, a `file`) sits in a function that takes it as a parameter, returning
`mrrc::Result<()>` when the fragment uses `?`. A complete program, with its own
`use` lines and `fn main`, sits in a module of its own:

```text
fn access_fields(record: Record) {
    // ;--8<-- [start:access-fields]
    use mrrc::RecordHelpers;

    println!("Title: {:?}", record.title());
    // ;--8<-- [end:access-fields]
}

mod read_records {
    // ;--8<-- [start:read-records]
    use mrrc::{MarcReader, RecordHelpers};
    use std::fs::File;

    fn main() -> mrrc::Result<()> {
        ...
    }
    // ;--8<-- [end:read-records]
}
```

Put the `use` lines a reader needs inside the section, so the code on the page
can be copied as it stands. Code outside the sections (fixtures, attributes,
helper functions) stays off the page.

**Running the examples.** `cargo test --test doc_examples` compiles every
example and runs the ones that can run against the test fixtures: fragments
that take a record are called with each record in
`tests/data/fixtures/fidelity_test_100.mrc`. Complete programs that open files
such as `records.mrc` are compiled but not run. Clippy checks the examples with
the workspace's pedantic lints; `main.rs` allows the few that page-shaped code
trips, with the reason for each.

**The lint.** `scripts/lint_doc_examples.py` runs in `.cargo/check.sh` and in
the Docs Build Check workflow. It fails when:

- a `rust` (or `rs`) fence on a page the site builds, outside `docs/design/`,
  holds anything but include lines;
- an include names a file that is not compiled (a top-level `tests/*.rs` file,
  or a `tests/doc_examples/` file declared in `main.rs`), or a section the file
  does not define;
- a section has no matching end marker;
- a file in `tests/doc_examples/` is not declared in `main.rs`;
- a section is not shown on any page.

The one exemption is `docs/design/`: its pages propose APIs that do not exist,
so their Rust sketches keep `rust` fences for syntax highlighting and are not
compiled. Elsewhere there is no exemption marker: code that is deliberately not
compilable Rust, such as a signature listing, pseudo-code, or a compiler error
message, goes in a `text` fence. With `check_paths` set in `mkdocs.yml`,
`mkdocs build` also fails on a missing file or section.

**To add or change an example:**

1. Write or edit the section in `tests/doc_examples/<page>.rs` (create the file
   and declare it in `main.rs` for a page that has no Rust code yet).
2. Put the include line in the page.
3. Run `cargo test --test doc_examples`, `python3
   scripts/lint_doc_examples.py`, and `uv run mkdocs build --strict` (all part of
   `.cargo/check.sh`), and check the page with `uv run mkdocs serve`.

## Memory safety checks

`.cargo/check.sh --memory-checks` runs the library tests and the integration
tests (including `tests/memory_safety_asan.rs`) under AddressSanitizer (ASAN)
to catch use-after-free, leaks, and heap buffer overflows, with the same
command CI runs (`-Zbuild-std` and an explicit `--target`). It needs a nightly
toolchain installed with rustup and its `rust-src` component
(`rustup component add rust-src --toolchain nightly`); known or expected
reports are suppressed via `.cargo/asan_suppressions.txt`.

Run it after changes to memory-critical code, when updating dependencies, or as
part of pre-release validation. CI runs ASAN daily via
`.github/workflows/memory-safety.yml`.

## CI Integration

Tests run automatically on:
- Every push to `main`
- Every pull request against `main`

CI workflows:
- `test.yml` - Cargo tests on Linux, macOS, and Windows
- `python-build.yml` - Python wheel builds and tests (skipped for changes that
  only touch documentation). Pull requests build four wheels: Python 3.11 and
  3.15 on Linux, and 3.12 on macOS and Windows. Pushes to `main` build Python
  3.11 to 3.15 on Linux and Windows, and 3.15 on macOS. The release workflow
  builds all five versions on every platform.
- `lint.yml` - Format and lint checks, type checks, stubtest, and MSRV
- `docs-check.yml` - Documentation Rust example lint and `mkdocs build --strict`

GitHub's macOS runners are the scarcest, and a job that waits too long for one
is cancelled ("The job was not acquired by Runner"). To need fewer of them, each
macOS wheel is built and tested in one job, where the other platforms build in
one job and test in another. A pull request runs two macOS jobs (the Test
Suite and one wheel), as does a push to `main`. Rerun a cancelled macOS job
with `gh run rerun <run-id> --failed`.

Only runs on `main` save build caches (Rust build directories, the compiler
cache used by wheel builds); pull requests restore `main`'s and save nothing,
so the repository stays under GitHub's 10 GB cache limit.

Scheduled workflows run ASAN (`memory-safety.yml`), fuzzing (`fuzz.yml`), Miri
(`miri.yml`), and coverage (`coverage.yml`).

## Troubleshooting

### Tests fail with import error

Rebuild Python bindings:
```bash
uv run maturin develop
```

### Benchmark tests are slow

Skip them for quick iteration:
```bash
uv run python -m pytest tests/python/ -m "not benchmark"
```

### Test fixtures not found

Ensure you're running from the repository root:
```bash
cd /path/to/mrrc
uv run python -m pytest tests/python/
```

## See Also

- [Development Setup](development-setup.md) - Setting up the environment
- [Architecture](architecture.md) - Understanding the codebase
