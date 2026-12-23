# Concurrency (Python)

Learn to process MARC records in parallel using Python.

## Quick Reference

| What You're Doing | Approach | Parallelism |
|-------------------|----------|-------------|
| [Reading a single file](#reading-a-single-file) | File path + sequential | None (but GIL-friendly) |
| [Processing multiple files](#processing-multiple-files) | ThreadPoolExecutor | One file per thread |
| [Processing one large file](#processing-a-large-file) | ProducerConsumerPipeline | Parsing batches across cores |

## Why Concurrency?

MRRC releases Python's GIL while it parses records, so threads can parse at
the same time. How far that goes depends on the approach. Threads that each run
their own reader hand every record back to Python with the GIL held, so on a
10-core laptop they reach about 1.7x at two threads and stay near 1.6x beyond
that (see the [thread-scaling
measurement](../../contributing/benchmarking.md#parallel-throughput-wall-clock)).
`parse_batch_parallel` parses whole batches across cores in Rust and reads a
realistic corpus about 3.6x as fast as one reader (see [Benchmark
Results](../../benchmarks/results.md)). Parallelism is opt-in: the default
reader stays single-threaded.

## Reading a Single File

For single-file processing, pass file paths directly, so Rust reads the file instead of calls to Python's `read()`. Parsing releases the GIL whatever the reader reads from:

```python
from mrrc import MARCReader

# Recommended: file path (read with Rust I/O)
for record in MARCReader("records.mrc"):
    print(record.title)
```

Avoid file objects when possible—the reader reads them through calls to their Python `read()` method:

```python
# Slower: file object (read through Python calls)
with open("records.mrc", "rb") as f:
    for record in MARCReader(f):
        print(record.title)
```

Use file objects only when needed (e.g., network streams, custom I/O).

## Processing Multiple Files

When you have many files to process, use `ThreadPoolExecutor` to read them in parallel:

```python
from concurrent.futures import ThreadPoolExecutor
from mrrc import MARCReader

def process_file(path):
    """Process a single MARC file."""
    count = 0
    for record in MARCReader(path):
        if record.title:
            count += 1
    return count

# Process files in parallel (one thread per file)
files = ["file1.mrc", "file2.mrc", "file3.mrc", "file4.mrc"]
with ThreadPoolExecutor(max_workers=4) as executor:
    results = list(executor.map(process_file, files))

print(f"Total records: {sum(results)}")
```

Each thread gets its own reader, and the GIL is released during parsing, so the threads parse in parallel.

## Processing a Large File

When you have a single large file, use `ProducerConsumerPipeline` to parallelize parsing:

```python
from mrrc import ProducerConsumerPipeline

# Explicit opt-in: the pipeline's internal parsing scales to available
# CPU cores (rayon's default thread pool)
pipeline = ProducerConsumerPipeline.from_file("large_file.mrc")

# Process records (arrives in order)
for record in pipeline:
    print(record.title)
```

The pipeline yields `Record` objects, the class `MARCReader` yields. It reads
the file into records as `MARCReader` does and parses in strict mode: a record
that fails to parse raises its exception (such as `RecordLengthInvalid`) when
the loop reaches it.

The pipeline parallelizes parsing across cores by splitting work:

1. **Producer thread**: Reads record bytes from disk
2. **Parser threads**: Parse bytes into records in parallel (GIL released)
3. **Consumer**: Receives parsed records in original order

## Thread Safety

**Safe patterns:**

- Create one reader per thread
- Use file paths for maximum parallelism
- Use `ThreadPoolExecutor` for multi-file processing
- Use `ProducerConsumerPipeline` for single large files

**Unsafe patterns:**

- Sharing a `MARCReader` across threads
- Passing file objects between threads
- Modifying the same `Record` from multiple threads

## Complete Example

```python
#!/usr/bin/env python3
"""Process MARC files in parallel."""

from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from mrrc import MARCReader

def extract_titles(path):
    """Extract all titles from a MARC file."""
    titles = []
    for record in MARCReader(path):
        if title := record.title:
            titles.append(title)
    return path.name, titles

def main():
    # Find all .mrc files
    marc_files = list(Path("data").glob("*.mrc"))
    print(f"Found {len(marc_files)} MARC files")

    all_titles = {}

    # Process in parallel
    with ThreadPoolExecutor(max_workers=4) as executor:
        futures = {executor.submit(extract_titles, f): f for f in marc_files}

        for future in as_completed(futures):
            filename, titles = future.result()
            all_titles[filename] = titles
            print(f"{filename}: {len(titles)} titles")

    total = sum(len(t) for t in all_titles.values())
    print(f"Total: {total} titles from {len(marc_files)} files")

if __name__ == "__main__":
    main()
```

## Choosing an Approach

| Approach | Best For |
|----------|----------|
| Sequential (file path) | Simple scripts, small files |
| ThreadPoolExecutor | Multiple files |
| ProducerConsumerPipeline | One large file |

With the GIL, separate readers on threads gain about 1.6-1.7x; the batch
parsers gain more. Measure on your own files — see the [performance
guide](../../guides/performance-tuning.md).

## Next Steps

- [Reading Records](reading-records.md) - Basic record access
- [Threading Guide](../../guides/threading-python.md) - GIL behavior and advanced patterns
- [Performance Tuning](../../guides/performance-tuning.md) - Optimization tips
