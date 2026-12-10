# `kcr version`

Print installed `kicad-cruncher` and `kicad-monkey` versions.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr version` | — | KiCad Environment, Plugin & Utilities | Python `kcr` + Native Rust `k3` | None (CLI flags only) | — |

## Usage

```sh
kcr version [-h]
```

## Native Rust CLI Equivalent (`k3`)

Available identically in both the Python `kcr` CLI and the standalone native Rust `k3` binary.

```sh
k3 version   # or k3 --version / -V
```

## How It Works

`kcr version` (and the top-level flags `kcr -V` / `kcr --version`) prints the installed `kicad-cruncher` and `kicad-monkey` package versions (plus Geometer availability when installed) to stdout and exits with code `0`.

## Python `kcr` vs Native Rust `k3`

- **Python `kcr`**: `kcr version`, `kcr -V`, and `kcr --version` all print the identical multi-line version report.
- **Native Rust `k3`**: `k3 version`, `k3 -V`, and `k3 --version` print the native binary version; `k3 --build-info` additionally prints a machine-readable JSON build-identity payload (crate versions, target triple, and build metadata) for CI provenance checks.

See the [Native Rust CLI (`k3`) Parity Guide](../k3.md) for the complete command-by-command comparison.

## Quick Examples

```sh
# Print kicad-cruncher and kicad-monkey version info
kcr version
```

## Related

- [Native Rust CLI (k3) Parity](../k3.md)
- [Rust Workspace](../../rust/index.md)
- [Installation Guide](../../install.md)
