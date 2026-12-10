## How It Works

`kcr plugin` installs, inspects, and removes the built-in **KiCad Monkey Control Panel** IPC plugin (`com.wavenumber.kicad-cruncher.tools`) for the KiCad 9+ IPC API (`9.0`, `10.0`, `10.99`, `11.0`; verified end-to-end on KiCad 10.0.8 and KiCad 11 / `10.99`).

- **`kcr plugin list-targets`**: Discovers local KiCad user `plugins/` directories across installed KiCad versions (or an explicit `--kicad-version` / `--plugins-dir`).
- **`kcr plugin status`**: Displays a colorized status table showing whether the plugin is installed, whether KiCad's IPC API is enabled in `kicad_common.json`, and whether the configured Python interpreter exists.
- **`kcr plugin install`**: Copies the self-contained plugin bundle (`plugin.json`, `main.py`, `requirements.txt`, and 5-DPI dark/light monkey toolbar icons for `pcb` and `schematic` scopes) and enables KiCad's IPC API + stable host Python interpreter by default (use `--skip-api-setup` to opt out, or `--python-interpreter <path>` to override).
- **`kcr plugin uninstall`**: Removes the installed plugin folder from discovered or targeted KiCad plugin directories (supports `--dry-run`).

> [!TIP] **Live IPC Extra Required**
> Install `kicad-cruncher` with `uv tool install --force "kicad-cruncher[live]"` so `kicad-python` (`kipy`) is available when the Control Panel connects to KiCad. Restart KiCad once after `kcr plugin install` so the toolbar icon loads.

See the full [KiCad IPC Plugin & Control Panel Guide](../../plugin.md) for architecture, cross-platform browser launching, Quick Actions, and troubleshooting.
