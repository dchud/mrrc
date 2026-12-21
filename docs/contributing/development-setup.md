# Development Setup

This guide covers setting up a local development environment for MRRC.

## Prerequisites

- **Rust** via [rustup](https://rustup.rs/) — `rust-toolchain.toml` in the
  repo root pins the contributor toolchain version, and rustup
  auto-installs it on first `cargo` invocation. See [Rust
  Toolchain](#rust-toolchain) below for why you should not use Homebrew's
  `rust` package. (The library's published MSRV, for downstream
  consumers of the crate itself, is in `Cargo.toml` → `rust-version` and
  is separate from the contributor toolchain.)
- **Python** 3.11+ (`.python-version` selects 3.14 for the development
  virtual environment; uv downloads it if it is not installed)
- **maturin** 1.0+ (for building Python bindings; installed by
  `uv sync --all-extras`)
- **uv** for Python package management (`.cargo/check.sh` runs the Python
  tools through `uv run`)
- **cargo-audit** and **cargo-machete** for the full `.cargo/check.sh`
  (`cargo install cargo-audit cargo-machete --locked`)

## Rust Toolchain

The repo pins a specific Rust version in `rust-toolchain.toml`. If you
use rustup, this is transparent — rustup reads the file and installs the
pinned toolchain on first use. No manual version selection needed.

**Do not install Rust via Homebrew** (`brew install rust`). Homebrew's
rust package is a standalone compiler install and does not respect
`rust-toolchain.toml`. You will silently drift from CI and see lint or
test failures locally that don't reproduce in CI (or vice versa). If you
currently have brew rust installed, uninstall it and use rustup instead:

```bash
brew uninstall rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

After that, any `cargo` command run in the repo root will trigger rustup
to install the pinned toolchain automatically.

## Quick Setup

```bash
# Clone the repository
git clone https://github.com/dchud/mrrc.git
cd mrrc

# Create the virtual environment and install the test, dev (maturin,
# linters, type checkers), docs, benchmark, and oracle (pymarc) extras
uv sync --all-extras

# Build and install the Python package in development mode
uv run maturin develop

# Verify installation
uv run python -c "import mrrc; print('MRRC installed successfully')"
```

## Building

### Rust Library

```bash
# Debug build
cargo build

# Release build (optimized)
cargo build --release

# Build documentation
cargo doc --open
```

### Python Bindings

```bash
# Development build (debug, fast iteration)
uv run maturin develop

# Release build (optimized)
uv run maturin develop --release

# Build wheels for distribution
uv run maturin build --release
```

## Running Tests

See [Testing](testing.md) for comprehensive test documentation.

```bash
# Full pre-push checks (fmt, lints, clippy, ruff, docs, audit, build,
# Rust and Python tests, type checks, docs site build)
.cargo/check.sh

# Quick checks (fmt, lints, clippy, ruff, Rust tests — skips docs, audit,
# maturin build, Python tests, and type checks)
.cargo/check.sh --quick

# Rust tests only
cargo test

# Python tests only
uv run python -m pytest tests/python/ -m "not benchmark"
```

## Git Hooks

The repository includes optional git hooks in `.githooks/` that enforce
local checks before pushing. To enable them:

```bash
git config core.hooksPath .githooks
```

This activates a **pre-push hook** that runs `.cargo/check.sh` before
every push, preventing code from reaching CI that would fail basic
formatting, linting, or test checks. The push is blocked if any check
fails (bypass with `git push --no-verify` if needed).

This setting is local to your clone and does not affect other
contributors.

## IDE Setup

### VS Code

Recommended extensions:
- **rust-analyzer** - Rust language support
- **Python** - Python language support
- **Even Better TOML** - TOML file support

### PyCharm / IntelliJ

- Enable Rust plugin
- Configure Python interpreter to use virtual environment
- Set `mrrc/` as a source root for Python

## Project Structure

```
mrrc/
├── src/                    # Rust source code
├── src-python/             # Python bindings (PyO3)
├── mrrc/                   # Python package (installed)
├── tests/                  # Test suites
│   ├── python/            # Python tests
│   └── data/              # Test fixtures
├── examples/               # Example code
├── docs/                   # Documentation
├── benches/                # Rust benchmarks
├── scripts/                # Benchmark, fixture, and lint scripts
├── fuzz/                   # cargo-fuzz targets (separate workspace)
└── .cargo/                 # check.sh (local CI script) and cargo-audit config
```

## Code style

- **Formatting:** `cargo fmt`.
- **Linting:** clippy clean (`cargo clippy --all --all-targets -- -D warnings`); the
  workspace enables the pedantic group.
- **Documentation:** every public item carries a doc comment, and public functions
  include a doc-comment example.
- **Error handling:** return `Result<T>` and use `?`; avoid `unwrap()`/`expect()` in
  library code.

### Doc comment template

````rust
--8<-- "doc_examples/development_setup.rs:doc-comment-template"
````

## Common Tasks

### Adding a New Feature

1. Implement in Rust (`src/`)
2. Add Python bindings (`src-python/src/`), the Python re-export or wrapper
   (`mrrc/__init__.py`), and the type stub (`mrrc/_mrrc.pyi`)
3. Write tests (Rust unit tests + Python integration tests)
4. Update documentation
5. Run `.cargo/check.sh` before committing

### Updating Python Bindings

1. Modify `src-python/src/*.rs`
2. Run `uv run maturin develop` to rebuild
3. Test with `uv run python -m pytest tests/python/`

## Troubleshooting

### maturin develop fails

Verify your toolchain matches `rust-toolchain.toml`:

```bash
rustup show active-toolchain   # should match the pinned version
rustc --version                 # should match the pinned version
```

If rustup hasn't installed the pinned toolchain yet, running any
`cargo` command in the repo root will trigger it automatically. If that
fails, install the pinned version manually (substitute the version from
`rust-toolchain.toml`):

```bash
rustup toolchain install 1.95.0
```

### Python import fails after rebuild

Try reinstalling:
```bash
uv run maturin develop --release
```

## Next Steps

- [Testing](testing.md) - Running the test suite
- [Architecture](architecture.md) - Understanding the codebase
- [Release Procedure](release-procedure.md) - How releases are made
