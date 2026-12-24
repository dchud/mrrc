# Benchmark Results

## pymarc, the Python wrapper, and native Rust

mrrc has two front doors — a pymarc-compatible Python API and the native Rust
crate — so the honest comparison is three-way: the mature pure-Python library,
the wrapper a Python user actually calls, and the Rust crate underneath it.
All three are measured over the same records by
`scripts/benchmark_comparison.py` (the native column via
`examples/benchmark_native`). Every figure is **median records per second**
(rec/s): the median of three runs of the harness, each itself the median of 9
repetitions. They come from a single host — an Apple M4 laptop, a working
development machine rather than a dedicated benchmark rig — so read them as
*relative* throughput, not absolute maxima. Across the three runs each cell
varied by up to about 11%, native `read` the most.

| Operation | pymarc (rec/s) | mrrc Python (rec/s) | mrrc Rust (rec/s) | Python vs pymarc | Rust vs pymarc |
|-----------|---------------:|--------------------:|------------------:|-----------------:|---------------:|
| `read` | ~31k | ~499k | ~429k | **~16×** | **~14×** |
| `read_bulk` | ~31k | ~1.77M | ~2.34M | **~58×** | **~77×** |
| `extract` | ~26k | ~115k | ~470k | **~4.4×** | **~18×** |
| `roundtrip` | ~21k | ~304k | ~384k | **~15×** | **~19×** |

- `read` — per-record iteration (`for r in reader`), no field access.
- `read_bulk` — mrrc's parallel `parse_batch_parallel` against pymarc's
  per-record read (pymarc has no batch equivalent); each library's fastest read.
- `extract` — `record.title` plus `field.value()` for every field.
- `roundtrip` — re-encode each record with `as_marc()`.

**Both speedup columns use the same pymarc baseline, but the two mrrc columns
do different work.** pymarc and mrrc (Python) both parse and hand back Python
objects, so *Python vs pymarc* is a like-for-like speedup. mrrc (Rust) parses to
Rust records and stops — it never builds Python objects. For `read_bulk`,
`extract`, and `roundtrip`, the distance between the two multipliers is the
cost of the Python binding: crossing the PyO3 boundary and materializing
`Record`/`Field` objects, not extra parsing work.

`read` runs the other way: the wrapper is faster than the native column (`~16×`
against `~14×`), because the two read records differently. The wrapper's
`MARCReader` reads records in batches of up to 200 and parses each one from a
complete in-memory buffer, releasing the GIL once per batch; the native column
uses `MarcReader::read_record`, which parses each record directly from the
file stream.

For `read_bulk` and `roundtrip` the wrapper reaches 76–79% of the native
throughput, because field handles are lazy and the bulk path is a thin shim
over the same parallel Rust parse, so a Python user gives up little. `extract`
is the exception: touching every field's value crosses the boundary per field,
so the wrapper reaches `~4.4×` against `~18×` native — pure Rust pulls about 4×
ahead. If per-field access dominates your workload and you need the most
speed, that is the case for reaching for the Rust crate directly.

pymarc remains the reference implementation: mature, flexible, pure Python. The
multipliers here reflect native parsing and the absence of per-record Python
object construction, not a verdict on pymarc — for many Python codebases the
wrapper's drop-in compatibility with it is the whole point.

Context: Apple M4 (10 cores, 24 GiB), macOS 26.7.3, Python 3.14.6, rustc 1.95, a
**release** build of mrrc 0.10.0 (measured 2026-12-23), pymarc 5.4.1, over a
2,000-record realistic fixture (`tests/data/fixtures/realistic.mrc`,
~1.1 KB/record). The build profile
matters — a debug build is several times slower, so a release build
(`maturin develop --release`, or any published wheel) is required to reproduce
these.

### Reproducing this comparison

```bash
uv sync --all-extras                 # installs pymarc (the 'oracle' extra)
uv run maturin develop --release     # release build is essential
# regenerate the realistic fixture if needed:
uv run python scripts/generate_realistic_fixture.py
# prepare the machine first (see the benchmarking guide):
.venv/bin/python scripts/benchmark_comparison.py \
    tests/data/fixtures/realistic.mrc --repeat 9 --output tmp/comparison-results.md
```

The figures above are the median of three such runs, cell by cell, on a
machine prepared as the
[benchmarking guide](../contributing/benchmarking.md#preparing-the-machine)
describes.

The harness builds and runs `examples/benchmark_native` (via `cargo run
--release`) for the native column; pass `--no-native` to drop it where a Rust
toolchain is unavailable.

The sections below describe what CI measures and the broader benchmarking setup.

## What CI measures

Two CodSpeed jobs run on pull requests and pushes to `main` that change more
than documentation (Dependabot pull requests skip them), both in simulation
mode, as jobs of one workflow (`.github/workflows/benchmarks.yml`) so that
CodSpeed reports them together:

- **Rust**: criterion benches (`benches/marc_benchmarks.rs`,
  `benches/format_benchmarks.rs`, `benches/error_handling_benchmarks.rs`)
- **Python**: pytest benchmarks (`tests/python/test_benchmark_reading.py`,
  `test_benchmark_field_access.py`, `test_benchmark_writing.py`,
  `test_memory_benchmarks.py`)

Simulation mode executes each benchmark once under Valgrind and models its
cost from instruction counts and cache behavior. The result is deterministic:
the same code produces the same number regardless of runner speed, which makes
it reliable for detecting regressions between commits. It is **not wall-clock
time** — simulation results cannot be quoted as records/second.

Parallel-throughput benchmarks are excluded from CI because Valgrind
serializes threads, so multi-threaded speedup cannot be measured under
simulation. Measure parallelism locally instead (below).

## Measuring locally

Local runs use real wall-clock time. For stable numbers: run on AC power, on
a quiet machine, and let the frameworks' warm-up and repeated rounds do their
work.

### Single-threaded

```bash
# Rust (criterion)
cargo bench --bench marc_benchmarks
cargo bench --bench error_handling_benchmarks

# Python (pytest-benchmark)
uv run maturin develop --release
uv run pytest tests/python/ -m "benchmark and not slow" --benchmark-only -v
```

### Parallel throughput

```bash
# Rust (criterion, rayon)
cargo bench --bench parallel_benchmarks

# Python (ThreadPoolExecutor and ProducerConsumerPipeline)
uv run pytest tests/python/test_benchmark_parallel.py \
    tests/python/test_benchmark_pipeline_parallel.py --benchmark-only -v
```

## Producing a citable comparison

Any published figure — especially a comparison against pymarc — must come
from a run that records:

- the date of the run
- hardware: CPU model, core count, memory
- OS name and version
- Rust toolchain version and Python version
- the exact, pinned version of every library measured (including pymarc)
- the harness used, committed to this repository
- the fixture data and its size

A multiplier without this context is not reproducible and does not belong in
the documentation.

## Test fixtures

Benchmark fixtures live in `tests/data/fixtures/`:

- `1k_records.mrc` (~257 KB) / `10k_records.mrc` (~2.5 MB) — tiny synthetic
  records (~6 fields each), from `scripts/generate_benchmark_fixtures.py`.
  Fine for regression detection, but too small for a fair speed comparison:
  per-record Python object overhead dominates and hides the parser.
- `realistic.mrc` (2,000 records, ~2.2 MB) — varied ~18-field / ~1.1 KB
  records, generated deterministically by
  `scripts/generate_realistic_fixture.py`. Used for the comparison above.

Synthetic fixtures are adequate for relative comparison. Figures intended to
describe real-world performance should also be measured against representative
library data (a real corpus).

## References

- Three-way comparison harness: `scripts/benchmark_comparison.py` (Python +
  pymarc) and `examples/benchmark_native.rs` (native Rust column)
- Rust benchmarks: `benches/marc_benchmarks.rs`, `benches/format_benchmarks.rs`,
  `benches/error_handling_benchmarks.rs`, `benches/parallel_benchmarks.rs`,
  and `benches/memory_profile.rs` (heap per record)
- Python benchmarks: `tests/python/test_benchmark_*.py`
- Memory benchmarks: `tests/python/test_memory_benchmarks.py`
- Fixture generators: `scripts/generate_benchmark_fixtures.py`,
  `scripts/generate_realistic_fixture.py`, `scripts/generate_large_fixture.py`,
  `scripts/generate_marc8_fixture.py`
- CI workflow: `.github/workflows/benchmarks.yml`
