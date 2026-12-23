# Working with Large Files

This guide covers large file handling and memory optimization for processing
MARC collections.

## Overview

MARC collections can range from hundreds to millions of records. MRRC provides
several strategies for efficient processing:

| Strategy                     | Memory     | Speed  | Use Case           |
| ---------------------------- | ---------- | ------ | ------------------ |
| **Iterator (default)**       | O(1)       | Good   | Most workloads     |
| **Batch loading**            | O(n)       | Good   | Analytics, sorting |
| **ProducerConsumerPipeline** | O(buffer)  | Best   | Large single files |
| **Parallel file processing** | O(workers) | Best   | Multiple files     |

## Iterator-Based Processing

The default reader processes one record at a time, using constant memory
regardless of file size.

### Python

```python
import mrrc

# Memory-efficient: the reader holds at most one batch of parsed records
# (up to 200 records, or about 300 KB of record data) at a time
for record in mrrc.read("large_file.mrc"):
    process(record)
```

### Rust

```rust
--8<-- "doc_examples/working_with_large_files.rs:iterator-processing"
```

## When to Load All Records

Sometimes you need all records in memory:

- Sorting by field values
- Cross-record analysis
- Building indexes

### Python

```python
# Caution: loads entire file into memory
records = list(mrrc.read("file.mrc"))

# Better: use generator with filter
def filter_books(path):
    for record in mrrc.read(path):
        if record.is_book():
            yield record

books = list(filter_books("file.mrc"))
```

When the per-record work is field selection — pulling just the fields that
match some criteria — express it with the [Query DSL](query-dsl.md) so the
filtering stays in Rust during the streaming pass instead of walking every
field in Python.

### Rust

```rust
--8<-- "doc_examples/working_with_large_files.rs:load-all-records"
```

## ProducerConsumerPipeline (Python)

For maximum throughput when processing a single large file, use the
`ProducerConsumerPipeline`. It runs a background producer thread that reads and
parses records, while the main thread processes them.

### Basic Usage

```python
from mrrc import ProducerConsumerPipeline

# Create pipeline with default config
pipeline = ProducerConsumerPipeline.from_file('large_file.mrc')

# Process records as they become available
while record := pipeline.next():
    process(record)
```

The pipeline yields `Record` objects, the class `mrrc.read()` and `MARCReader`
return. It cuts the file into records as `MARCReader` does, parses them in
strict mode, and keeps them in file order, so it yields the records
`MARCReader(path, recovery_mode="strict")` yields. A record that fails to parse
raises the exception that reader raises for it, with the same class and
positions, when the consumer reaches it; the next call continues with the
record after it. An error reading the file raises `OSError` and ends the
stream. `from_file` raises `FileNotFoundError` for a missing file. It takes a `str` or
`pathlib.Path`, and `MARCReader`'s `character_coding` and `utf8_handling`
keyword arguments.

### Configuration Options

```python
from mrrc import ProducerConsumerPipeline

# Custom configuration via from_file parameters
pipeline = ProducerConsumerPipeline.from_file(
    'large_file.mrc',
    buffer_size=1024*1024,    # File I/O buffer size (default: 512 KB)
    channel_capacity=8         # Parsed batches buffered, one per chunk (default: 4)
)
```

### Performance Characteristics

Pipeline benefits increase with file size: the producer thread reads and
parses while the main thread processes records, and the records in each chunk
are parsed in parallel across cores, so larger files amortize the pipeline's
startup cost over more records. Measure the
difference on your own files with the timing pattern in the
[performance guide](performance-tuning.md).

### Memory Considerations

```python
# Each channel slot holds one parsed batch — the records from a single
# buffer_size file chunk — so buffered memory grows with
# channel_capacity * (records per chunk) + buffer_size. The defaults
# (channel_capacity=4, buffer_size=512 KB) keep a few chunks in flight.

# Reduce memory for constrained environments: smaller chunks (smaller
# batches) and fewer batches buffered.
pipeline = ProducerConsumerPipeline.from_file(
    'large_file.mrc',
    buffer_size=64*1024,     # 64KB I/O buffer -> smaller chunks -> smaller batches
    channel_capacity=2       # fewer batches buffered
)
```

## Batch Processing

For operations that benefit from batching (database inserts, bulk API calls),
process records in chunks.

### Python

```python
def batch_generator(path, batch_size=1000):
    """Yield batches of records."""
    batch = []
    for record in mrrc.read(path):
        batch.append(record)
        if len(batch) >= batch_size:
            yield batch
            batch = []
    if batch:
        yield batch

# Process in batches
for batch in batch_generator("large_file.mrc"):
    insert_into_database(batch)
```

### Rust

```rust
--8<-- "doc_examples/working_with_large_files.rs:batch-processing"
```

## Parallel File Processing

When processing multiple files, parallelize at the file level.

### Python with ThreadPoolExecutor

```python
from concurrent.futures import ThreadPoolExecutor
import mrrc

def process_file(path):
    """Process a single file. Called in thread pool."""
    count = 0
    for record in mrrc.read(path):
        # Process record
        count += 1
    return count

files = ["file1.mrc", "file2.mrc", "file3.mrc", "file4.mrc"]

# Sequential baseline
total = sum(process_file(f) for f in files)

# Parallel: parsing runs without the GIL, so the threads parse at the same time
with ThreadPoolExecutor(max_workers=4) as executor:
    results = list(executor.map(process_file, files))
    total = sum(results)
```

### Rust with Rayon

```rust
--8<-- "doc_examples/working_with_large_files.rs:parallel-file-processing"
```

## Record Boundary Scanner (Rust)

For advanced parallel processing within a single file, use the boundary scanner
to cut the file into records as `MarcReader` does, then parse them in parallel.
`parse_batch_parallel_with_options` takes the reader's settings, such as its
character coding, as a `ParseOptions`.

```rust
--8<-- "doc_examples/working_with_large_files.rs:record-boundary-scanner"
```

## Format Considerations

Different formats have different characteristics for processing large files.

### Best for Large Files

| Format       | Why                                         |
| ------------ | ------------------------------------------- |
| **ISO 2709** | Self-delimiting records, efficient scanning |

### Requires Buffering

| Format   | Why                               |
| -------- | --------------------------------- |
| **JSON** | Must parse complete object        |
| **XML**  | Parsed from one complete string   |

## Memory Profiling

Monitor memory usage to ensure streaming is working correctly.

### Python

```python
import tracemalloc

tracemalloc.start()

count = 0
for record in mrrc.read("large_file.mrc"):
    count += 1

current, peak = tracemalloc.get_traced_memory()
print(f"Processed {count} records")
print(f"Current memory: {current / 1024 / 1024:.1f} MB")
print(f"Peak memory: {peak / 1024 / 1024:.1f} MB")

tracemalloc.stop()
```

Expected output for streaming (current and peak memory stay near zero whatever
the record count):

```
Processed 10000 records
Current memory: 0.0 MB
Peak memory: 0.0 MB
```

`tracemalloc` counts only memory allocated through Python's allocator: the
Python object for each record, not the field data, which Rust allocates. A
loop that keeps records still shows growth, one Python object per record kept.
To see the whole process, including Rust allocations, check its resident
memory instead (for example `resource.getrusage(resource.RUSAGE_SELF).ru_maxrss`).

If peak memory grows with record count, check for:

- Accumulating records in a list
- Growing data structures
- Unclosed file handles

## Best Practices

### Do

- Use iterators for sequential processing
- Process records as you read them
- Use `ProducerConsumerPipeline` for large single files
- Parallelize at the file level for multiple files
- Set appropriate buffer sizes for your memory constraints

### Don't

- Load all records into memory unless necessary
- Create intermediate lists during filtering
- Ignore memory usage during development
- Use threading for CPU-bound work in Python (use multiprocessing instead)

## Troubleshooting

### High Memory Usage

1. Check for list accumulation:

   ```python
   # Bad: accumulates all records
   records = [r for r in mrrc.read("file.mrc")]

   # Good: process one at a time
   for record in mrrc.read("file.mrc"):
       process(record)
   ```

2. Check for closures capturing records:

   ```python
   # Bad: closure captures record
   results = []
   for record in reader:
       results.append(lambda: process(record))  # Captures all records!
   ```

### Slow Processing

Consider `ProducerConsumerPipeline` for large files.

### Pipeline Not Faster

- Ensure processing is the bottleneck (not I/O)
- Check CPU utilization during processing
- Try adjusting `buffer_size` and `channel_capacity` parameters
- For I/O-bound work, pipeline may not help

## Next Steps

- [Threading in Python](threading-python.md) - Thread safety and patterns
- [Performance Tuning](performance-tuning.md) - Detailed optimization
- [Format Selection](format-selection.md) - Choose optimal formats
