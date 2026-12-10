# KiCad IPC Plugin & Control Panel

The **KiCad Monkey Control Panel** adds a one-click toolbar button inside KiCad's **PCB Editor** and **Schematic Editor**. Clicking the blue monkey icon opens a compact floating Control Panel backed by a local loopback daemon (`kcr daemon`) and a live color terminal stream.

| Dark Toolbar Icon | Light Toolbar Icon |
| :---: | :---: |
| ![Phosphor-blue monkey icon for KiCad dark theme](../assets/images/plugin/monkey-dark-64.png) | ![Soft blueprint-blue monkey icon for KiCad light theme](../assets/images/plugin/monkey-light-64.png) |
| `icons-dark` (`16` / `24` / `32` / `48` / `64` px) | `icons-light` (`16` / `24` / `32` / `48` / `64` px) |

Supports the **KiCad 9+ IPC API** (`9.0`, `10.0`, `10.99`, `11.0`); verified end-to-end on **KiCad 10.0.8** and **KiCad 11 (`10.99`)** on Windows, with cross-platform launcher and state-path support for macOS and Linux.

---

## Quick Start

1. **Install `kicad-cruncher` with the `[live]` extra** (pulls in `kicad-python` / `kipy`):

   ```sh
   uv tool install --force "kicad-cruncher[live]"
   ```

2. **Install the plugin into every detected KiCad version** and verify its status:

   ```sh
   kcr plugin install
   kcr plugin status
   ```

3. **Restart KiCad completely** (close the Project Manager, PCB Editor, and Schematic Editor, then reopen KiCad). KiCad scans its user `plugins/` folder and reads `kicad_common.json` IPC API settings on startup.

4. **Click the blue monkey icon** in the **PCB Editor** (or **Schematic Editor**) toolbar. The floating Control Panel opens and connects to your active PCB.

> [!NOTE] **Using the button from Schematic Editor**
> The monkey button is registered in both the PCB and Schematic toolbars, and both open the same Control Panel targeting your currently open PCB. If you plan to run **Refresh Virtual Layers** with automatic schematic parameter syncing, save and close any open schematic sheets first so KiCad releases their `.lck` files.

### What `kcr plugin install` Configures Automatically

1. **Discovers KiCad plugin targets** across default KiCad versions (`11.0`, `10.99`, `10.0`, `9.0`, or an explicit `--kicad-version` / `--plugins-dir`).
2. **Copies the self-contained plugin bundle** (`com.wavenumber.kicad-cruncher.tools`) containing:
   - `plugin.json` (scopes `["pcb", "schematic"]`, 5-DPI `icons-dark` and `icons-light` icon sets, Python `>= 3.11` runtime declaration)
   - `main.py` (dependency-free standard-library launcher)
   - `requirements.txt` (required by KiCad 10/11's Python plugin runtime manager)
3. **Enables KiCad's IPC API by default** in `kicad_common.json` (`api.enable_server = true`, `api.interpreter_path`). The interpreter is chosen in order: an existing configured path (if valid) → KiCad's bundled Python → host Python. Pass `--skip-api-setup` to leave `kicad_common.json` untouched, or `--python-interpreter <path>` to pin a specific binary.
4. **Resolves stable host Python on Windows**: Resolves virtual-environment symlinks/junctions to a real console `python.exe` so KiCad 10/11 launches the plugin cleanly. In-place reinstalls also succeed while a background daemon is running.

Use `kcr plugin status` to inspect installed status and IPC API settings, or `kcr plugin uninstall` to remove the plugin cleanly. See [`kcr plugin`](cli/commands/plugin.md) for all flags.

---

## Quick Actions

The Control Panel provides **Quick Actions** buttons paired with a live color **Terminal** pane (with **Copy** and **Clear** controls) that streams command output and stage progress in real time.

| Action | Modifies Disk? | Undo Behavior | When to Use |
| --- | --- | --- | --- |
| **PCB Clean** | **No** (live IPC only) | Single **`Ctrl+Z`** in KiCad | Quickly declutter noisy footprint fab/user graphics and hidden-candidate `Reference`/`Value` labels without saving. |
| **Refresh Virtual Layers** | **Yes** (saves & reloads `.kicad_pcb`; syncs unlocked `.kicad_sch`) | **Clears PCB undo history**; keeps bounded `.kcr-backups/` snapshots | Generate clean, named `User.1`–`User.9` virtual documentation layers with native `front`/`back` flip pairs, footprint-owned graphics, and stamped parameters. |

### 1. PCB Clean

Runs the shared safe documentation-layer cleanup engine (`kcr pcb clean`) directly against the open PCB over pure KiCad IPC:

- **Live, undoable, zero disk writes:** Commits in a single KiCad IPC transaction. It never saves or reloads the board, preserves unsaved edits, and reverts completely with one **`Ctrl+Z`** in KiCad.
- **What it cleans:** Removes legacy **footprint** documentation graphics on `F.Fab`, `B.Fab`, `User.*`, and `*.User` (`Dwgs.User`, `Cmts.User`, `Eco1.User`, `Eco2.User`; board-level graphics are left alone by default), removes emptied `Virtual_*` groups, and hides visible `Reference` and `Value` fields on those layers without ever deleting mandatory fields. *(Live IPC cleanup leaves legacy `fp_text` fields and layer display names untouched.)*
- **Always protected:** Copper (`F.Cu`, `B.Cu`, `In*.Cu`), pads, vias, tracks, zones, 3D models, `Edge.Cuts`, silkscreen (`*.SilkS`), solder mask (`*.Mask`), paste (`*.Paste`), and courtyards (`*.CrtYd`).

### 2. Refresh Virtual Layers

> [!WARNING] **Auto-saves unsaved PCB edits and clears PCB undo history**
> **Refresh Virtual Layers** saves any unsaved PCB changes, writes updated `.kicad_pcb` data (plus unlocked sibling `.kicad_sch` sheets), and reloads the board in KiCad — which clears KiCad's in-memory undo stack. Before making any changes, it automatically writes bounded `pre-save__...` and `pre-reload__...` backups into `<board_dir>/.kcr-backups/` (auto-gitignored) and rolls back automatically if validation fails.

Clicking **Refresh Virtual Layers** runs `kcr vdoc --live --reload --stamp-params` against the open PCB:

1. **Backs up and saves unsaved edits first:** Copies the previous on-disk `.kicad_pcb` to `.kcr-backups/` (`pre-save__...`), saves any unsaved KiCad edits cleanly, and captures a fresh board snapshot.
2. **Snapshots `FabView` before cleaning:** Computes all 15 board virtual layers (including 3D STEP HLR outlines cached in `.kcr/cache/`) from the untouched board *before* cleanup runs, so parts without 3D models keep their fallback outlines.
3. **Cleans documentation layers in place:** Removes legacy `F.Fab`, `B.Fab`, and `User.*` graphics (leaving `Dwgs.User`/`Cmts.User`/`Eco*.User` untouched unless explicitly mapped as a target) and hides visible `Reference`/`Value` fields directly inside the board S-expression file — keeping untouched footprints, pads, routing, and `render_cache` blocks byte-identical.
4. **Creates and names `User.1`–`User.9` with native `front`/`back` flip pairs** *(default `user_only` preset; customizable via `<stem>.vdoc.jsonc` or `vdoc.jsonc`)*:

| KiCad Layer | Layer Type | Display Name | Virtual Layers | Ownership |
| --- | --- | --- | --- | --- |
| `User.1` | `user` | `CUTOUTS` | `CUTOUTS` | Board (`Virtual_CUTOUTS`) |
| `User.2` / `User.3` | `front` / `back` | `F.Pin1` / `B.Pin1` | `PIN1_TOP` / `PIN1_BOTTOM` | Footprint-owned |
| `User.4` / `User.5` | `front` / `back` | `F.Diodes / Capacitors / Inductors / Resistors` *(top/bottom)* | `DIODES_*`, `CAPACITORS_*`, `INDUCTORS_*`, `RESISTORS_*` | Footprint-owned |
| `User.6` / `User.7` | `front` / `back` | `F.Assembly Outlines` / `B.Assembly Outlines` | `ASSEMBLY_OUTLINES_TOP` / `BOTTOM` (3D HLR) | Footprint-owned |
| `User.8` / `User.9` | `front` / `back` | `F.Assembly Designators` / `B.Assembly Designators` | `ASSEMBLY_DESIGNATORS_TOP` / `BOTTOM` | Footprint-owned |

   Because `User.2`–`User.9` are configured as native KiCad `front`/`back` pairs and graphics are owned by their footprints, dragging a part moves its virtual graphics with it and pressing **`F`** to flip a part transfers its virtual graphics to the opposite side. `F.Fab` and `B.Fab` remain clean.

5. **Auto-stamps missing virtual parameters (`--stamp-params`):** Records KiCad Monkey's auto-detected choices as **hidden** properties on PCB footprints and unlocked sibling `.kicad_sch` symbols so you can inspect them in KiCad's Properties panel and tweak any single component (for example, changing `ASSEMBLY_OUTLINE` to `detail` on one connector or fixing a custom diode's `CATHODE_PAD`). It adds **only missing** keys and never overwrites manual edits:
   - `ASSEMBLY_OUTLINE` (`simple` / `detail` / `bounding_box`; set to `none` or `false` manually to hide)
   - `PIN1_PAD` and `PIN1_STYLE` (`dot` / `square` / `pad` / `pin_label`)
   - `DIODE_TYPE`, `CATHODE_PAD`, `ANODE_PAD`
   - `CAPACITOR_TYPE`, `POSITIVE_PAD`, `NEGATIVE_PAD`
   - `INDUCTOR_TYPE`, `INDUCTOR_POLARITY_PAD`
   - `RESISTOR_STYLE` (`zigzag` / `box`)

   Any `.kicad_sch` sheet currently open in Eeschema (holding a `~<name>.kicad_sch.lck` or same-stem `.kicad_pro.lck` lock file) is skipped with a warning so unsaved schematic edits are never overwritten.

6. **Verifies and reloads safely:** Validates the modified `.kicad_pcb` with `kicad-cli` and verifies that no authored board data changed unexpectedly, preserves a bounded `pre-reload__...` backup under `<board_dir>/.kcr-backups/`, atomically replaces the file, and reloads the board in KiCad (rolling back automatically if verification fails).

> [!NOTE] **Why Refresh Virtual Layers reloads the board**
> Neither KiCad `10.0` nor current KiCad `11` (`10.99`) exposes a `SetBoardLayerName` or `SetBoardLayerType` IPC RPC, and direct IPC `CreateItems` does not persist new child graphics inside placed footprints. Using `--live --reload` lets KiCad load custom `User.1`–`User.9` display names, native `front`/`back` flip pairs, and footprint-owned graphics cleanly. If you want a zero-reload, undoable board-level bake from the terminal instead, run `kcr vdoc --live --no-sync-sch` (or `kcr vdoc --live --stamp-params`, which pushes 2–3 IPC undo steps on the PCB and still writes unlocked sibling `.kicad_sch` files unless `--no-sync-sch` is passed).

---

## Troubleshooting

| Symptom | How to Fix |
| --- | --- |
| **Monkey icon does not appear in KiCad after install** | 1. Restart KiCad completely (close Project Manager and all editors).<br>2. Run `kcr plugin status` and verify `Plugin = installed`, `IPC API = enabled`, and `Python Interpreter` exists.<br>3. In KiCad (**Preferences → Plugins**), confirm **Enable KiCad API** is checked. |
| **"Live IPC requires `kicad-python`" error** | Reinstall with the `[live]` extra: `uv tool install --force "kicad-cruncher[live]"`. |
| **Panel shows old behavior after upgrading `kicad-cruncher`** | The background `kcr daemon` process stays alive between clicks. Read the `pid` from `daemon.json` in your OS state directory (below), stop that process (`Stop-Process -Id <pid>` on Windows or `kill <pid>` on macOS/Linux), and click the monkey icon in KiCad to start a fresh daemon. |
| **Schematic symbols were not updated by Refresh Virtual Layers** | KiCad holds a `.lck` file while a `.kicad_sch` sheet is open in Eeschema, so `vdoc` skips that sheet to protect unsaved work. Save and close Eeschema, then re-run **Refresh Virtual Layers** (or `kcr vdoc --live --reload --stamp-params`). |
| **Need to undo a Refresh Virtual Layers reload** | Close the PCB in KiCad (or revert after copying), then restore the latest `pre-reload__<board>.kicad_pcb` (post-save) or `pre-save__<board>.kicad_pcb` (pre-save) file from `<board_dir>/.kcr-backups/<timestamp>/`. |
| **`kicad-cli` validation fails or cannot find `kicad-cli`** | Ensure KiCad's `kicad-cli` is installed or pass `--reload-kicad-cli <path>` when running `kcr vdoc --live --reload` from the CLI. |
| **Panel opens in a browser tab or wrong window size** | Inspect `plugin-launch.log` in your OS state directory, verify a Chromium browser (Edge/Chrome/Brave/Vivaldi) is installed, or set `KICAD_CRUNCHER_WINDOW_SIZE=520,920`. |

---

## How It Works & Customization

Clicking the monkey button in KiCad runs `main.py`, which performs a quick handshake and exits immediately so KiCad's UI never blocks:

```text
KiCad Editor (PCB / Schematic)
   │  toolbar click (injects KICAD_API_SOCKET + KICAD_API_TOKEN)
   ▼
main.py (stdlib launcher, exits immediately)
   ├─ 1. Ensures local loopback daemon is running (`kcr daemon`, default 127.0.0.1:8765)
   ├─ 2. POST /api/v1/kicad/session  ──▶ hands off active IPC socket & token
   └─ 3. Opens floating panel window (isolated Chromium --app profile, 480×880)
            │
            ▼
KiCad Monkey Control Panel (HTML/CSS/JS)
   ├─ Auto-syncs Light / Dark theme from KiCad `appearance.app_theme`
   ├─ Quick Actions (PCB Clean, Refresh Virtual Layers)
   └─ Live Color Terminal ◀── SSE `/api/v1/jobs/{job_id}/events`
            │
            ▼
Local `kcr daemon` ──▶ KiCad IPC API (`kipy`) + `kcr vdoc` / `pcb clean`
```

### Automatic KiCad Light / Dark Theme Sync

The Control Panel reads KiCad's `appearance.app_theme` preference from `kicad_common.json`:

- **`0` (Light):** Switches the panel to high-legibility light-mode surfaces and swaps in the softer blueprint-blue monkey emblem (`/icon-light.png`).
- **`1` (Dark):** Uses KiCad-matched dark surfaces with the phosphor-blue monkey emblem (`/icon.png`).
- **`2` (Follow OS):** Tracks the operating system's `prefers-color-scheme` live.

Headings and controls render with bundled open-source **KiCad Stroke** WOFF2 webfonts served directly from `/fonts/kicad-stroke.woff2` and `/fonts/kicad-stroke-bold.woff2` with zero external CDN requests.

### Cross-Platform Floating Window Launcher

`main.py` opens the panel in a dedicated floating window using an ordered fallback chain:

1. **Chromium `--app` mode** (chromeless floating window with an isolated `panel-profile` directory so `--window-size` is respected reliably on repeated launches):
   - **Windows:** Microsoft Edge, Google Chrome, Brave, Vivaldi (`Program Files`, `Program Files (x86)`, `LOCALAPPDATA`, and `PATH`).
   - **macOS:** Google Chrome, Microsoft Edge, Brave, Chromium, Vivaldi under `/Applications` and `~/Applications`.
   - **Linux:** `google-chrome-stable`, `google-chrome`, `chromium`, `chromium-browser`, `microsoft-edge-stable`, `microsoft-edge`, `brave-browser`, `vivaldi-stable`, `vivaldi` on `PATH`, plus Snap (`/snap/bin/chromium`) and Flatpak (`/var/lib/flatpak/exports/bin/...`) exports.
2. **Firefox `--new-window`** fallback on Firefox-only systems (Windows, macOS, Linux `firefox` / `firefox-esr`).
3. **Default OS browser** (`webbrowser.open`) as a final fallback (for example, Safari-only macOS workstations).

### Launcher Environment Variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `KICAD_CRUNCHER_WINDOW_SIZE` | `480,880` | Initial `width,height` in pixels for Chromium `--app` mode. |
| `KICAD_CRUNCHER_OPEN_BROWSER_TAB` | unset | Set to lowercase `1`, `true`, or `yes` to open in a regular browser tab instead of a floating `--app` window. |
| `KICAD_CRUNCHER_DAEMON_URL` | `http://127.0.0.1:8765` *(or `daemon.json`)* | Override the local loopback daemon URL. |
| `KICAD_CRUNCHER_DAEMON_COMMAND` | auto-discovered `kicad-cruncher` / `kcr` | Explicit command line used when auto-starting the daemon. |
| `KICAD_CRUNCHER_DAEMON_STATE` | OS state dir `daemon.json` | Override path to the daemon state file (also anchors `panel-profile/` and `plugin-launch.log`). |

---

## Local Daemon (`kcr daemon`) & HTTP / SSE API

The plugin automatically launches `kcr daemon` in the background on loopback (`127.0.0.1:8765`). For security, `kcr daemon` refuses non-loopback bind addresses unless `--allow-remote-host` is explicitly passed. See [`kcr daemon`](cli/commands/daemon.md) for CLI flags.

### State & Diagnostic Log Locations

| Platform | State Directory (`daemon.json`, `panel-profile/`, `plugin-launch.log`) |
| --- | --- |
| **Windows** | `%LOCALAPPDATA%\kicad-cruncher\` |
| **macOS** | `~/Library/Application Support/kicad-cruncher/` |
| **Linux** | `${XDG_STATE_HOME:-~/.local/state}/kicad-cruncher/` |

`plugin-launch.log` retains the last 50 log lines (the last 25 plugin clicks, 2 lines per click: `invoke` + `done`) with daemon URL, IPC socket URI, and launch outcome for quick diagnostics.

### Daemon Endpoints

| Method & Path | Purpose |
| --- | --- |
| `GET /` | Serves the KiCad Monkey Control Panel UI. |
| `GET /health`, `GET /version` | Daemon health, version, and controlled dependency versions (`kicad-monkey`, `wn-geometer`). |
| `GET /icon.png`, `GET /icon-light.png` | Dark and light monkey toolbar emblems. |
| `GET /fonts/{filename}` | Bundled `kicad-stroke.woff2` / `kicad-stroke-bold.woff2` fonts. |
| `GET /api/v1/commands` | Machine-readable inventory of daemon actions and schemas. |
| `GET /api/v1/kicad/session` | Active KiCad IPC session info, open board path, dirty flag, and KiCad light/dark theme (`kicad_theme`). |
| `POST /api/v1/kicad/session` | Registers KiCad's injected `KICAD_API_SOCKET` and `KICAD_API_TOKEN` from `main.py`. |
| `POST /api/v1/jobs/pcb-clean` | Starts a streaming **PCB Clean** live IPC job (`Ctrl+Z` undoable). |
| `POST /api/v1/jobs/vdoc-refresh` | Starts a streaming **Refresh Virtual Layers** job (`kcr vdoc --live --reload --stamp-params`). |
| `GET /api/v1/jobs`, `GET /api/v1/jobs/{job_id}` | Lists jobs or fetches one job's status and structured result. |
| `GET /api/v1/jobs/{job_id}/events` | Server-Sent Events (`text/event-stream`) stream emitting `start`, `ansi`, `stage`, `result`, `error`, and `done` events plus 15 s `: keepalive` heartbeats (`?since=<seq>` supported for reconnect). |
| `POST /api/v1/pcb/layer-cleanup` | Synchronous JSON endpoint for `pcb clean` preview or apply (`kicad-ipc` [default], `live`, or `file` mode). |

---

## Related Guides

- [Installation Guide](install.md)
- [`kcr plugin` CLI Reference](cli/commands/plugin.md)
- [`kcr daemon` CLI Reference](cli/commands/daemon.md)
- [`kcr vdoc` CLI Reference](cli/commands/vdoc.md)
- [Virtual Fab Layers (All 17 Layers)](virtual_layers.md)
- [Known Limitations & KiCad 11 Compatibility](known_limitations.md)
