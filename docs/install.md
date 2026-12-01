# Installation

`kicad-monkey` and `kicad-cruncher` target **Python 3.11 – 3.14** on Windows, macOS, and Linux.

## Python Library

```sh
uv add kicad-monkey
# or
pip install kicad-monkey
```

## CLI (`kicad-cruncher` / `kcr`)

```sh
uv tool install kicad-cruncher
# or inside a project
uv add kicad-cruncher
kcr --version
```

## Rust Crates

The Rust crates are developed in the repository workspace and consumed directly via git or path dependencies (they are not published to crates.io):

```toml
[dependencies]
kicad-monkey-core = { git = "https://github.com/wavenumber-eng/kicad_monkey.git", tag = "v2026.11.30" }
kicad-monkey-fab = { git = "https://github.com/wavenumber-eng/kicad_monkey.git", tag = "v2026.11.30" }
kicad-monkey-svg = { git = "https://github.com/wavenumber-eng/kicad_monkey.git", tag = "v2026.11.30" }
```

Verify your toolchain (Rust 1.95+, Edition 2024) from a checkout with:

```sh
cargo test --workspace
cargo doc --no-deps --workspace --open
```
