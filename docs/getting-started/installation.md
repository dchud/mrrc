# Installation

## Python

**Requirements**: Python 3.11+

```bash
pip install mrrc
```

Or with uv:

```bash
uv add mrrc
```

### Verify Installation

```python
import mrrc
print("MRRC installed successfully")
```

### Supported Platforms

Pre-built wheels are available for:

| Platform | Architectures |
|----------|---------------|
| Linux | x86_64, aarch64, i686 |
| macOS | x86_64 (Intel), arm64 (Apple Silicon) |
| Windows | x64 |

The Linux wheels need glibc 2.17 or later, except i686, which needs glibc 2.28 or later. On
other systems pip builds mrrc from the source distribution, which needs a Rust toolchain.

## Rust

**Requirements**: Rust 1.88+ (the crate's declared MSRV, `rust-version` in `Cargo.toml`)

Add to your `Cargo.toml`:

```toml
[dependencies]
mrrc = "0.10"
```

Or with cargo:

```bash
cargo add mrrc
```

All formats (ISO 2709, MARC-in-JSON, XML, Dublin Core, MODS) are included. No feature flags are needed.

## Building from Source

### Python

```bash
git clone https://github.com/dchud/mrrc.git
cd mrrc
uv sync --all-extras
uv run maturin develop --release
```

### Rust

```bash
git clone https://github.com/dchud/mrrc.git
cd mrrc
cargo build --release
```

## Troubleshooting

### Python: "No matching distribution found"

Ensure you're using a supported Python version (3.11-3.15) and platform.

## Next Steps

- [Python Quickstart](quickstart-python.md)
- [Rust Quickstart](quickstart-rust.md)
