# Threading and Thread Safety in MRRC

This document covers thread safety guarantees, GIL behavior, and safe usage patterns for MRRC. For parallel processing patterns and code examples, see the [Python Concurrency Tutorial](../tutorials/python/concurrency.md).

## GIL Behavior

### What is the GIL?

The Python Global Interpreter Lock (GIL) prevents multiple threads from executing Python bytecode simultaneously. This means:
- Pure Python code cannot benefit from multi-core systems
- I/O operations can release the GIL for parallelism

### MRRC's GIL Release Policy

MRRC **releases the GIL** during:

- **Parsing**: `MARCReader` iteration and `read_record()` parse records in batches, releasing the GIL once per batch
- **Serialization for writing**: `MARCWriter.write()` / `write_record()` serialize the record to ISO 2709 bytes
- **Parallel parsing**: `parse_batch_parallel()` and `parse_batch_parallel_limited()`
- **Waiting on a pipeline**: `ProducerConsumerPipeline.next()` and iteration, while the background producer thread reads and parses without the GIL

MRRC **holds the GIL** during:

- Reading record bytes from the source (a file path, bytes, or a file object) and writing bytes to the output
- Field access and the other `Record` and `Field` methods
- Format conversions (`to_json()`, `to_xml()`, `to_marcjson()`, and the rest)
- `AuthorityMARCReader` and `HoldingsMARCReader`, which parse without releasing it
- Python exception creation, type conversions between Python and Rust, and Python object allocation

**Implication**: threads that each read their own file parse at the same time. Python code that runs on each record holds the GIL, so a workload dominated by per-record Python processing gains little from threads; use `multiprocessing` for that.

### Three-Phase GIL Management

`MARCReader` reads and parses records in batches of up to 200 records (or about 300 KB of record data), in three phases:

1. **Phase 1 (GIL Held)**: Read the batch's record bytes from the source
2. **Phase 2 (GIL Released)**: Parse the whole batch in Rust - CPU-intensive, other threads can run
3. **Phase 3 (GIL Re-acquired)**: Queue the parsed records, then hand them out one per call as Python objects, raising errors

## Thread Safety

### Is MRRC Thread-Safe?

**Yes, but with caveats:**

**Thread-safe:**

- Creating multiple `MARCReader` instances
- Each thread reading from different files
- Reading from different offsets in the same file (each thread with its own file object, positioned with `seek()`)
- Using `ProducerConsumerPipeline` (its producer thread and consumer are synchronized internally; consume each pipeline from one thread)

**Not thread-safe:**

- Sharing a single `MARCReader` or `ProducerConsumerPipeline` between threads: a call made while another thread's call is in progress raises `RuntimeError` ("Already borrowed")
- Concurrent modifications to the same `Record` object
- Concurrent writes to the same output file

### Best Practice: Thread Confinement

Each thread should have its own reader:

```python
# GOOD: Each thread has its own reader
def process_file(filename):
    reader = MARCReader(filename)  # Path: Rust reads the file; parsing releases the GIL
    while record := reader.read_record():
        process(record)
```

```python
# BAD: Sharing reader across threads
reader = MARCReader("file.mrc")
def worker():
    while record := reader.read_record():  # RuntimeError while another thread reads
        process(record)
```

## Memory Usage with Threading

### Per-Thread Overhead

- **Per-thread**: ~8 MB (OS-dependent)
- **Per-reader**: a 64 KB read buffer for a file path or 256 KB per `read()` call for a file object, plus up to one batch of parsed records (up to 200 records, or about 300 KB of record data)
- **Per-record in memory**: ~4 KB (typical)

### Preventing Memory Leaks

```python
# GOOD: Pass a path; Rust opens, reads, and closes the file
def process_file(filename):
    reader = MARCReader(filename)
    while record := reader.read_record():
        process(record)
    # Rust closes the file when the reader reaches the end or is freed

# ALSO GOOD: File object for explicit lifecycle control
def process_file(filename):
    with open(filename, 'rb') as f:
        reader = MARCReader(f)
        while record := reader.read_record():
            process(record)
    # File explicitly closed by context manager
```

## Common Gotchas

### Per-Record Work Holds the GIL

Only the batch parse runs without the GIL. Everything in the loop body,
including field access, runs with the GIL held:

```python
while record := reader.read_record():  # parse of each batch: GIL released
    title = record.title  # GIL held
    msg = f"Processing: {title}"  # GIL held
    print(msg)  # GIL held
```

Threads running this loop parse at the same time but run the loop body one at
a time, so the less Python work each record needs, the more threads help.

### Callback Complexity

Avoid callback-heavy patterns:

```python
# Complex callback chain
executor.submit(lambda: process_file('f1.mrc', callback1))

# Simpler approach
results = executor.map(process_file, ['f1.mrc', 'f2.mrc'])
```

## Debugging Concurrent Programs

### Enable Thread Logging

```python
import logging

logging.basicConfig(
    format='%(threadName)-10s %(levelname)-8s %(message)s',
    level=logging.DEBUG
)

logger = logging.getLogger()

def process_file(filename):
    logger.info(f"Processing {filename}")
    # ... process ...
    logger.info(f"Done with {filename}")
```

### Detect Deadlocks with Timeout

```python
from concurrent.futures import ThreadPoolExecutor
import signal

def timeout_handler(signum, frame):
    raise TimeoutError("Processing timed out")

signal.signal(signal.SIGALRM, timeout_handler)  # Unix only
signal.alarm(30)  # 30-second timeout

try:
    with ThreadPoolExecutor(max_workers=4) as executor:
        # list() collects the results, so map's timeout applies
        results = list(executor.map(process_file, files, timeout=5))
finally:
    signal.alarm(0)  # Cancel timeout
```

## References

- [Python Concurrency Tutorial](../tutorials/python/concurrency.md) - Parallel processing patterns and code examples
- [Performance Tuning](performance-tuning.md) - Performance tuning and benchmarks
- [Python GIL Documentation](https://docs.python.org/3/glossary.html#term-GIL)
- [Concurrent.futures Documentation](https://docs.python.org/3/library/concurrent.futures.html)
- [PyO3 Parallelism Guide](https://pyo3.rs/latest/parallelism.html)
