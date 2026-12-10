# `kcr plugin`

Install, inspect, or remove the KiCad IPC toolbar plugin and configure KiCad IPC API settings.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr plugin` | — | KiCad Environment, Plugin & Utilities | Python `kcr` | None (CLI flags only) | [KiCad IPC Plugin & Control Panel](../../plugin.md) |

## Usage

```sh
kcr plugin [-h] <plugin-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr plugin install` | Install the KiCad IPC toolbar plugin, write its launcher config, and enable the KiCad IPC API. |
| `kcr plugin list-targets` | List discovered KiCad user plugin directories across installed KiCad versions. |
| `kcr plugin status` | Report installed plugin status, configured runtime, and KiCad IPC API settings for each target. |
| `kcr plugin uninstall` | Remove the installed KiCad IPC plugin from discovered or selected plugin directories. |

### `kcr plugin install`

Install the KiCad IPC toolbar plugin, write its launcher config, and enable the KiCad IPC API.

```sh
kcr plugin install [-h] [--plugins-dir PLUGINS_DIR]
    [--kicad-version KICAD_VERSION]
    [--dry-run] [--create-default]
    [--best-effort] [--enable-api]
    [--skip-api-setup]
    [--python-interpreter PYTHON_INTERPRETER]
    [{kicad-cruncher-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name. Choices: `kicad-cruncher-tools`. |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` | Override the target KiCad plugins directory directly |
| `--kicad-version` `KICAD_VERSION` | Target a specific KiCad major.minor version (e.g. 10.0, 10.99, 11.0) |
| `--dry-run` | Preview install targets and file actions without writing to disk |
| `--create-default` | Create the default KiCad plugin directory if none exists yet |
| `--best-effort` | Continue installing to remaining targets if one target fails |
| `--enable-api` | Enable KiCad IPC API and configure Python interpreter (default) |
| `--skip-api-setup` | Skip updating KiCad IPC API settings in kicad_common.json |
| `--python-interpreter` `PYTHON_INTERPRETER` | Explicit Python interpreter path to record for KiCad IPC API execution |

### `kcr plugin list-targets`

List discovered KiCad user plugin directories across installed KiCad versions.

```sh
kcr plugin list-targets [-h] [--plugins-dir PLUGINS_DIR]
    [--kicad-version KICAD_VERSION]
    [--create-default]
```

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` | Override the target KiCad plugins directory directly |
| `--kicad-version` `KICAD_VERSION` | Target a specific KiCad major.minor version (e.g. 10.0, 10.99, 11.0) |
| `--create-default` | Include the default KiCad plugin directory even if it does not exist yet |

### `kcr plugin status`

Report installed plugin status, configured runtime, and KiCad IPC API settings for each target.

```sh
kcr plugin status [-h] [--plugins-dir PLUGINS_DIR]
    [--kicad-version KICAD_VERSION]
    [{kicad-cruncher-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name. Choices: `kicad-cruncher-tools`. |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` | Override the target KiCad plugins directory directly |
| `--kicad-version` `KICAD_VERSION` | Target a specific KiCad major.minor version (e.g. 10.0, 10.99, 11.0) |

### `kcr plugin uninstall`

Remove the installed KiCad IPC plugin from discovered or selected plugin directories.

```sh
kcr plugin uninstall [-h] [--plugins-dir PLUGINS_DIR]
    [--kicad-version KICAD_VERSION]
    [--dry-run]
    [{kicad-cruncher-tools}]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `plugin_name` | Built-in plugin package name. Choices: `kicad-cruncher-tools`. |

#### Options

| Flag | Description |
| --- | --- |
| `--plugins-dir` `PLUGINS_DIR` | Override the target KiCad plugins directory directly |
| `--kicad-version` `KICAD_VERSION` | Target a specific KiCad major.minor version (e.g. 10.0, 10.99, 11.0) |
| `--dry-run` | Preview plugin files that would be removed without deleting them |

## How It Works

`kcr plugin` installs, inspects, and removes the built-in **KiCad Monkey Control Panel** IPC plugin (`com.wavenumber.kicad-cruncher.tools`) for the KiCad 9+ IPC API (`9.0`, `10.0`, `10.99`, `11.0`; verified end-to-end on KiCad 10.0.8 and KiCad 11 / `10.99`).

- **`kcr plugin list-targets`**: Discovers local KiCad user `plugins/` directories across installed KiCad versions (or an explicit `--kicad-version` / `--plugins-dir`).
- **`kcr plugin status`**: Displays a colorized status table showing whether the plugin is installed, whether KiCad's IPC API is enabled in `kicad_common.json`, and whether the configured Python interpreter exists.
- **`kcr plugin install`**: Copies the self-contained plugin bundle (`plugin.json`, `main.py`, `requirements.txt`, and 5-DPI dark/light monkey toolbar icons for `pcb` and `schematic` scopes) and enables KiCad's IPC API + stable host Python interpreter by default (use `--skip-api-setup` to opt out, or `--python-interpreter <path>` to override).
- **`kcr plugin uninstall`**: Removes the installed plugin folder from discovered or targeted KiCad plugin directories (supports `--dry-run`).

> [!TIP] **Live IPC Extra Required**
> Install `kicad-cruncher` with `uv tool install --force "kicad-cruncher[live]"` so `kicad-python` (`kipy`) is available when the Control Panel connects to KiCad. Restart KiCad once after `kcr plugin install` so the toolbar icon loads.

See the full [KiCad IPC Plugin & Control Panel Guide](../../plugin.md) for architecture, cross-platform browser launching, Quick Actions, and troubleshooting.

## Quick Examples

```sh
# Install the KiCad Monkey IPC plugin into all detected KiCad installs and enable the IPC API
kcr plugin install
```

```sh
# Inspect installed plugin state, IPC API enablement, and configured Python interpreter
kcr plugin status
```

```sh
# Target a specific KiCad version or preview without writing
kcr plugin install --kicad-version 10.0 --dry-run
```

```sh
# Remove the installed plugin
kcr plugin uninstall
```

## Related

- [KiCad IPC Plugin & Control Panel](../../plugin.md)
- [kcr daemon](daemon.md)
- [kcr vdoc](vdoc.md)
- [kcr pcb](pcb.md)
