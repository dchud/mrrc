# Format Conversion (Rust)

Learn to convert MARC records between different formats.

## Core Formats

All formats are available without feature flags:

```rust
--8<-- "doc_examples/format_conversion.rs:core-formats"
```

## Batch Conversion

```rust
--8<-- "doc_examples/format_conversion.rs:batch-conversion"
```

## Format Selection

| Format | Best For |
|--------|----------|
| ISO 2709 | Library system interchange |
| MARC-in-JSON | Web APIs, debugging, exchange with pymarc |
| MARCXML | MARCXML pipelines |
| Dublin Core | Simple metadata exchange |
| MODS | Detailed metadata crosswalks |

## Complete Example

```rust
--8<-- "doc_examples/format_conversion.rs:complete-example"
```

## Next Steps

- [Reading Records](reading-records.md) - Basic record access
- [Format Support](../../reference/formats.md) - Full format reference
