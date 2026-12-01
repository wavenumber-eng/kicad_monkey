# `kcr plugin`

usage: kcr plugin [-h] <plugin-action> ...

**Runtime:** Python `kcr`

> [!NOTE] Experimental local KiCad IPC plugin installer paired with `kcr daemon`.

## Usage

```sh
kcr plugin [-h] <plugin-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr plugin install` | usage: kcr plugin install [-h] [--plugins-dir PLUGINS_DIR] [--kicad-version KICAD_VERSION] [--dry-run] [--create-default] [--best-effort] [--enable-api] [--skip-api-setup] [--python-interpreter PYTHON_INTERPRETER] [{kcr-tools}] |
| `kcr plugin list-targets` | usage: kcr plugin list-targets [-h] [--plugins-dir PLUGINS_DIR] [--kicad-version KICAD_VERSION] [--create-default] |
| `kcr plugin status` | usage: kcr plugin status [-h] [--plugins-dir PLUGINS_DIR] [--kicad-version KICAD_VERSION] [{kcr-tools}] |
| `kcr plugin uninstall` | usage: kcr plugin uninstall [-h] [--plugins-dir PLUGINS_DIR] [--kicad-version KICAD_VERSION] [--dry-run] [{kcr-tools}] |

### `kcr plugin install`

```sh
kcr plugin install [-h] [--plugins-dir PLUGINS_DIR]
                                     [--kicad-version KICAD_VERSION]
                                     [--dry-run] [--create-default]
                                     [--best-effort] [--enable-api]
                                     [--skip-api-setup]
                                     [--python-interpreter PYTHON_INTERPRETER]
                                     [{kcr-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` |  |
| `--kicad-version` `KICAD_VERSION` |  |
| `--dry-run` |  |
| `--create-default` |  |
| `--best-effort` |  |
| `--enable-api` |  |
| `--skip-api-setup` |  |
| `--python-interpreter` `PYTHON_INTERPRETER` |  |

### `kcr plugin list-targets`

```sh
kcr plugin list-targets [-h] [--plugins-dir PLUGINS_DIR]
                                          [--kicad-version KICAD_VERSION]
                                          [--create-default]
```

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` |  |
| `--kicad-version` `KICAD_VERSION` |  |
| `--create-default` |  |

### `kcr plugin status`

```sh
kcr plugin status [-h] [--plugins-dir PLUGINS_DIR]
                                    [--kicad-version KICAD_VERSION]
                                    [{kcr-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` |  |
| `--kicad-version` `KICAD_VERSION` |  |

### `kcr plugin uninstall`

```sh
kcr plugin uninstall [-h] [--plugins-dir PLUGINS_DIR]
                                       [--kicad-version KICAD_VERSION]
                                       [--dry-run]
                                       [{kcr-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` |  |
| `--kicad-version` `KICAD_VERSION` |  |
| `--dry-run` |  |

## Examples

```sh
# Inspect local KiCad IPC plugin installation status
kcr plugin status
```

## Related

- [kcr daemon](daemon.md)
