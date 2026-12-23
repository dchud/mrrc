# MRRC Performance Guide

Performance analysis and optimization guidance for MRRC. For parallel processing patterns, see the [Python Concurrency Tutorial](../tutorials/python/concurrency.md). For thread safety details, see [Threading in Python](threading-python.md).

## Executive Summary

- **Single-thread**: record parsing runs in Rust; the Python wrapper reads
  considerably faster than pymarc per record on a realistic corpus, and the
  native Rust crate is faster again for work that reads every field (see
  [Benchmark Results](../benchmarks/results.md))
- **Multi-thread**: GIL release during parsing lets speedup scale with core
  count
- **GIL released** automatically during parsing (no code changes needed)

## Threading Patterns

| Pattern | Best For |
|---------|----------|
| ProducerConsumerPipeline | Single large file |
| ThreadPoolExecutor | Multiple files |
| Multiprocessing | CPU-heavy per-record work |

See the [Python Concurrency Tutorial](../tutorials/python/concurrency.md) for pattern implementation details.

## Backend Strategy

All three backends read a batch of record bytes with the GIL held, then
parse the batch with the GIL released, so they perform about the same.

### File Paths

```python
reader = MARCReader('records.mrc')  # Rust file I/O, GIL released during parsing
```

Reads the file in Rust, with no calls into Python, through a 64 KB buffer.

### File Objects

```python
with open('records.mrc', 'rb') as f:
    reader = MARCReader(f)  # GIL released during parsing only
```

Calls `.read()` for 256 KB at a time with the GIL held, releases it during parsing.

### Pre-loaded Bytes

```python
with open('records.mrc', 'rb') as f:
    data = f.read()
reader = MARCReader(data)  # GIL released during parsing
```

Fast for smaller files already in memory.

## Performance Tuning

### Optimal Thread Count

```python
import os
from concurrent.futures import ThreadPoolExecutor

optimal_workers = os.cpu_count()
with ThreadPoolExecutor(max_workers=optimal_workers) as executor:
    pass
```

### File I/O Considerations

- **Binary mode required**: Always use `open(file, 'rb')`
- **File paths, file objects, or bytes**: all three parse with the GIL released
- **Local SSD recommended**: Network filesystems may degrade performance
- **Large files (>1 GB)**: Consider splitting for better parallelism

### Memory Overhead

- **Per-reader**: a 64 KB read buffer for a file path, or 256 KB per
  `.read()` call for a file object, plus one batch of up to 200 records
  (about 300 KB of record bytes)
- **Per-record**: ~4 KB (typical)

A record is freed once nothing refers to it, so a loop that does not keep
records needs only the reader's memory. Keeping 1 million records takes
about 4 GB, with one thread or several.

**Filter in Rust with the Query DSL.** When you only need a subset of a
record's fields, the [Query DSL](query-dsl.md) lets you express the match
(by indicator, tag range, subfield presence, or regex) so the filtering
runs in Rust and only the matching fields cross into Python — instead of
materializing every field as a Python object and filtering in a loop.

## Troubleshooting

### No Speedup with Multiple Threads

**Causes:**

1. Sharing single reader across threads (each thread needs its own)
2. I/O bottleneck (network filesystem, slow disk)
3. CPU-bound processing (use multiprocessing instead)

**Diagnosis:**

```python
import time
from concurrent.futures import ThreadPoolExecutor
from mrrc import MARCReader

def process_file(filename):
    count = 0
    for record in MARCReader(filename):
        count += 1
    return count

files = ['file1.mrc', 'file2.mrc', 'file3.mrc', 'file4.mrc']

# Sequential baseline
start = time.time()
sequential = sum(process_file(f) for f in files)
seq_time = time.time() - start

# Parallel execution
start = time.time()
with ThreadPoolExecutor(max_workers=4) as executor:
    parallel = sum(executor.map(process_file, files))
par_time = time.time() - start

speedup = seq_time / par_time
print(f"Sequential: {seq_time:.2f}s")
print(f"Parallel: {par_time:.2f}s")
print(f"Speedup: {speedup:.2f}x")
# Parsing runs in parallel, but reading the bytes, building the Python
# records, and the loop body hold the GIL, so the speedup is below the
# thread count.
```

### Slow Single-Thread Performance

**Solutions:**

1. Check for system load or GC pressure
2. Profile with `cProfile` to identify bottlenecks

## Benchmarking

### Simple Timing Test

```python
import time
from mrrc import MARCReader

start = time.time()
count = 0
for record in MARCReader('records.mrc'):
    count += 1
elapsed = time.time() - start

print(f"Processed {count} records in {elapsed:.2f}s")
print(f"Throughput: {count / elapsed:.0f} rec/s")
```

## Comparison: mrrc vs pymarc

mrrc parses each record in Rust and releases the GIL while doing so, so it
is faster single-threaded and threads can parse in parallel (about 1.6-1.7x
with a reader per thread, more through the parallel batch path); pymarc
parses in Python under the GIL, so threads provide no parsing parallelism. On a
realistic corpus the Python wrapper reads considerably faster than pymarc per
record, and faster still through the parallel batch path (see [Benchmark
Results](../benchmarks/results.md)). Use the timing pattern above to measure on
your own workload.

## References

- [Python Concurrency Tutorial](../tutorials/python/concurrency.md) - Parallel processing patterns
- [Threading in Python](threading-python.md) - Thread safety and GIL behavior
- [Benchmarking Results](../benchmarks/results.md) - Detailed benchmark data
- **Rust benchmarks**: `benches/marc_benchmarks.rs`
- **Python benchmarks**: `tests/python/test_benchmark_*.py`
