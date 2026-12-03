## How It Works

`kcr kicad` is a workstation helper for inspecting local KiCad installations, finding or stopping running KiCad processes, launching KiCad apps, and discovering `kicad_common.json` preferences and resolved 3D model search paths (`KICAD10_3DMODEL_DIR`, custom `env_vars`, and `extra_3d_search_dirs`).

Running `kcr kicad` with no subcommand prints help to stderr and exits with code `2`.

Every subcommand supports `--json` to emit a stable, versioned JSON object to stdout:

| Subcommand | Purpose | JSON Schema (`--json`) |
| --- | --- | --- |
| `kcr kicad installs` | List locally discovered KiCad versions, install roots, and executables | `kicad_cruncher.kicad.installs.a0` |
| `kcr kicad running` | List running `kicad`, `pcbnew`, `eeschema`, and `kicad-cli` processes | `kicad_cruncher.kicad.running.a0` |
| `kcr kicad live` | Inspect live KiCad IPC sessions and open documents | `kicad_cruncher.kicad.live.a0` |
| `kcr kicad launch` | Launch a KiCad desktop app or `kicad-cli` (supports `--dry-run`) | `kicad_cruncher.kicad.launch.a0` |
| `kcr kicad stop` | Preview (default) or terminate (`--all`) running KiCad processes | `kicad_cruncher.kicad.stop.a0` |
| `kcr kicad prefs` | Inspect KiCad preference dirs, API status, lib tables, and 3D model paths | `kicad_cruncher.kicad.prefs.a0` |

## Subcommand Rules & Conflict Guards

1. **`launch --new` requires `--app kicad`**:
   - Passing `--new` with `--app pcbnew`, `--app eeschema`, or `--app kicad-cli` fails immediately with exit code `1` because only the top-level `kicad` launcher accepts `--new`.
2. **Multi-install ambiguity in `launch`**:
   - When multiple KiCad versions are installed on the machine (e.g. `9.0` and `10.0`), `kcr kicad launch` refuses to guess which binary to start — pass `--version <VER>` (e.g. `--version 10.0`) or an explicit `--exe <PATH>`.
   - Extra arguments intended for the launched KiCad executable can be forwarded after `--`.
3. **`stop` is dry-run by default**:
   - Running `kcr kicad stop` prints matching PIDs (`Would stop: ...`) and **never kills any process** until you explicitly pass `--all` (optionally scoped by `--version` and/or `--app`). This is especially handy before running in-place [`kcr pcb embed-models`](pcb.md#kcr-pcb-embed-models) when KiCad holds `.lck` lock files.
4. **`prefs --open` requires disambiguation on multi-install machines**:
   - Passing `--open <target>` (`config`, `documents`, `plugins`) when more than one KiCad profile version is discovered fails with exit code `1` until you select one profile with `--version <VER>`.
5. **3D model path diagnostics**:
   - `kcr kicad prefs` surfaces the exact `model_dir_vars`, `kicad_common.json` `env_vars`, and `extra_3d_search_dirs` used by [`kcr pcb embed-models`](pcb.md#kcr-pcb-embed-models), [`kcr pcb-svg`](pcb-svg.md), [`kcr toon`](toon.md), and [`kcr health`](health.md).
