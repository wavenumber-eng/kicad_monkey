# `kcr kicad`

Discover installed KiCad versions, inspect running processes and live IPC sessions, check preferences, and launch or stop KiCad applications.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr kicad` | — | KiCad Environment, Plugin & Utilities | Python `kcr` | None (CLI flags only) | — |

## Usage

```sh
kcr kicad [-h] <kicad-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr kicad installs` | Discover installed KiCad releases and executables on this workstation. |
| `kcr kicad launch` | Launch a KiCad application executable with optional project path and passthrough arguments. |
| `kcr kicad live` | Connect to KiCad's IPC API and report the open PCB path, project, dirty state, enabled layers, and matching kicad-cli executable. |
| `kcr kicad prefs` | Inspect KiCad config, documents, plugin roots, and IPC API settings. |
| `kcr kicad running` | List currently running KiCad-family processes with PID, version, and executable path. |
| `kcr kicad stop` | Preview (dry-run by default) or terminate matching running KiCad processes. |

### `kcr kicad installs`

Discover installed KiCad releases and executables on this workstation.

```sh
kcr kicad installs [-h] [--version VERSION] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` | Filter installs by KiCad major.minor version or <flavor>:<version> (e.g., 10.0, kicad-x:10.99) |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.installs.a0) |

### `kcr kicad launch`

Launch a KiCad application executable with optional project path and passthrough arguments.

```sh
kcr kicad launch [-h] [--version VERSION]
    [--app {kicad,pcbnew,eeschema,kicad-cli}]
    [--exe EXE] [--project PROJECT] [--new]
    [--dry-run] [--json]
    ...
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `args` | Additional arguments forwarded to the KiCad executable (prefix with --) |

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` | Select a specific installed KiCad version or <flavor>:<version> (e.g., 10.0, kicad-x:10.99) |
| `--app` `APP` | KiCad application executable to launch (default: kicad). Choices: `kicad`, `pcbnew`, `eeschema`, `kicad-cli`. |
| `--exe` `EXE` | Explicit executable path (overrides --version/--app discovery) |
| `--project` `PROJECT` | Path to a .kicad_pro project or design file to open |
| `--new` | Pass KiCad --new so the project manager does not reload the previous project (valid with --app kicad only) |
| `--dry-run` | Print the resolved command line without launching the process |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.launch.a0) |

### `kcr kicad live`

Connect to KiCad's IPC API and report the open PCB path, project, dirty state, enabled layers, and matching kicad-cli executable.

```sh
kcr kicad live [-h] [--ipc-socket SOCKET] [--ipc-timeout MS]
    [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--ipc-socket` `SOCKET` | Explicit KiCad IPC socket path |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.live.a0) |

### `kcr kicad prefs`

Inspect KiCad config, documents, plugin roots, and IPC API settings.

```sh
kcr kicad prefs [-h] [--version VERSION]
    [--open {config,documents,plugins}] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` | Filter preference roots by KiCad version or <flavor>:<version> (e.g., 10.0, kicad-x:10.99) |
| `--open` `OPEN_TARGET` | Open the selected KiCad directory in the system file manager. Choices: `config`, `documents`, `plugins`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.prefs.a0) |

### `kcr kicad running`

List currently running KiCad-family processes with PID, version, and executable path.

```sh
kcr kicad running [-h] [--version VERSION]
    [--app {kicad,pcbnew,eeschema,kicad-cli}]
    [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` | Filter processes by KiCad version or <flavor>:<version> (e.g., 10.99, kicad-x:10.99) |
| `--app` `APP` | Filter processes to one KiCad executable. Choices: `kicad`, `pcbnew`, `eeschema`, `kicad-cli`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.running.a0) |

### `kcr kicad stop`

Preview (dry-run by default) or terminate matching running KiCad processes.

```sh
kcr kicad stop [-h] [--version VERSION]
    [--app {kicad,pcbnew,eeschema,kicad-cli}]
    [--all] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` | Filter processes by KiCad version or <flavor>:<version> (e.g., 10.99, kicad-x:10.99) |
| `--app` `APP` | Filter processes to one KiCad executable. Choices: `kicad`, `pcbnew`, `eeschema`, `kicad-cli`. |
| `--all` | Terminate all matching KiCad processes instead of printing a dry run |
| `--json` | Emit machine-readable JSON (kicad_cruncher.kicad.stop.a0) |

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

## Quick Examples

```sh
# List locally discovered KiCad installations and executables
kcr kicad installs
```

```sh
# Inspect resolved KiCad 3D model path variables from kicad_common.json and environment
kcr kicad prefs
```

```sh
# Preview which running KiCad processes would be stopped (dry-run by default)
kcr kicad stop
```

## Related

- [KiCad IPC Plugin & Control Panel](../../plugin.md)
- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [Installation Guide](../../install.md)
- [kcr version](version.md)
