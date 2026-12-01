# `kcr kicad`

usage: kcr kicad [-h] <kicad-action> ...

**Runtime:** Python `kcr`

## Usage

```sh
kcr kicad [-h] <kicad-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr kicad installs` | usage: kcr kicad installs [-h] [--version VERSION] [--json] |
| `kcr kicad launch` | usage: kcr kicad launch [-h] [--version VERSION] [--app {kicad,pcbnew,eeschema,kicad-cli}] [--exe EXE] [--project PROJECT] [--new] [--dry-run] [--json] ... |
| `kcr kicad prefs` | usage: kcr kicad prefs [-h] [--version VERSION] [--open {config,documents,plugins}] [--json] |
| `kcr kicad running` | usage: kcr kicad running [-h] [--version VERSION] [--app {kicad,pcbnew,eeschema,kicad-cli}] [--json] |
| `kcr kicad stop` | usage: kcr kicad stop [-h] [--version VERSION] [--app {kicad,pcbnew,eeschema,kicad-cli}] [--all] [--json] |

### `kcr kicad installs`

```sh
kcr kicad installs [-h] [--version VERSION] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` |  |
| `--json` |  |

### `kcr kicad launch`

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
| `args` |  |

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` |  |
| `--app` `APP` |  |
| `--exe` `EXE` |  |
| `--project` `PROJECT` |  |
| `--new` | Pass KiCad --new so the project manager does not reload the previous project |
| `--dry-run` |  |
| `--json` |  |

### `kcr kicad prefs`

```sh
kcr kicad prefs [-h] [--version VERSION]
                                  [--open {config,documents,plugins}] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` |  |
| `--open` `OPEN_TARGET` |  |
| `--json` |  |

### `kcr kicad running`

```sh
kcr kicad running [-h] [--version VERSION]
                                    [--app {kicad,pcbnew,eeschema,kicad-cli}]
                                    [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` |  |
| `--app` `APP` |  |
| `--json` |  |

### `kcr kicad stop`

```sh
kcr kicad stop [-h] [--version VERSION]
                                 [--app {kicad,pcbnew,eeschema,kicad-cli}]
                                 [--all] [--json]
```

#### Options

| Flag | Description |
| --- | --- |
| `--version` `VERSION` |  |
| `--app` `APP` |  |
| `--all` | Terminate all matching KiCad processes instead of printing a dry run |
| `--json` |  |

## Examples

```sh
# List locally discovered KiCad installations and executables
kcr kicad installs
```

```sh
# Inspect resolved KiCad 3D model path variables from kicad_common.json and environment
kcr kicad prefs
```

## Related

- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [Installation Guide](../../install.md)
- [kcr version](version.md)
