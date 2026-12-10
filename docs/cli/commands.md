# `kcr` Full Command Reference

One dedicated page per core `kcr` command, built directly from the live `kcr` CLI parser and paired with configuration, option priority, and flag rules. Both `kicad-cruncher` and `kcr` invoke the same Python CLI; commands marked **Python + Rust** also ship in the standalone native Rust `k3` binary (see the [Native Rust CLI (`k3`) Guide](k3.md)).

## Fabrication & Manufacturing Outputs

Analytic Gerber X2/X1, Excellon NC drill, IPC-2581B, virtual documentation baking, BOM, PnP, JLCPCB, alignment Micro-STEP, and full 3D board STEP/GLB.

| Command | Aliases | Runtime | Config | Summary |
| --- | --- | --- | --- | --- |
| [`kcr fab`](commands/fab.md) | `gerbz`, `ipc2581` | Python + Rust | `fab.jsonc` | Emit Gerber X2/X1, Excellon NC drill, IPC-2581B, PnP, BOM, Micro-STEP, and 17 virtual fab layers. |
| [`kcr vdoc`](commands/vdoc.md) | `virtual-doc` | Python + Rust | `<stem>.vdoc.jsonc` or `vdoc.jsonc` | Clean documentation layers and bake virtual layers into boards, footprints, or .pretty libraries. |
| [`kcr bom`](commands/bom.md) | — | Python + Rust | `./bom.config` in the current working directory | Generate normalized raw, grouped, and JLCPCB Bills of Materials (CSV, JSON, XLSX) with variant support. |
| [`kcr pnp`](commands/pnp.md) | — | Python + Rust | Optional `./bom.config` in the current working directory | Export variant-aware Pick-and-Place centroid tables (CSV, JSON, JLC CPL) in mm or mils. |
| [`kcr jlc`](commands/jlc.md) | — | Python + Rust | Optional `./bom.config` in the current working directory | Generate ready-to-upload JLCPCB BOM and CPL workbooks in millimetres. |
| [`kcr pcb-layer-step`](commands/pcb-layer-step.md) | — | Python + Rust | `<input_dir>/pcb-layer-step.jsonc` | Export self-contained ISO 10303-21 Micro-STEP copper and outline alignment models. |
| [`kcr step`](commands/step.md) | — | Python + Rust | `board-3d.jsonc` beside the input | Export a populated KiCad PCB to an AP242 or AP214 3D STEP assembly via Geometer. |
| [`kcr glb`](commands/glb.md) | — | Python + Rust | `board-3d.jsonc` beside the input | Export a populated KiCad PCB to binary glTF 2.0 (plain or Draco, textured or geometry, optional HTML viewer). |

## PCB Visualization & Design Review

Configured PCB SVG views, shaded Toon renders, and structured design review bundles (available in both Python `kcr` and native Rust `k3`).

| Command | Aliases | Runtime | Config | Summary |
| --- | --- | --- | --- | --- |
| [`kcr pcb-svg`](commands/pcb-svg.md) | — | Python + Rust | `<stem>.pcb.svg.config` or `pcb.svg.config` | Render configured multi-layer assembly, diode, and virtual-layer PCB SVGs. |
| [`kcr toon`](commands/toon.md) | — | Python + Rust | `<board_dir>/toon.config` | Render shaded 3D-illustrated PCB Toon SVGs with soldermask themes and optional assembly labels. |
| [`kcr design`](commands/design.md) | `design-review`, `dr` | Python + Rust | — | Generate reproducible design-review bundles (schematic/PCB SVGs, compiled graph, netlist, manifest). |

## Projects, Libraries & Assets

Project scaffolding, health checks, local library relinking, asset extraction, 3D model embedding, PCB/schematic co-design, and variants.

| Command | Aliases | Runtime | Config | Summary |
| --- | --- | --- | --- | --- |
| [`kcr project`](commands/project.md) | — | Python | Explicit `--config <FILE.jsonc>` only | Scaffold a new KiCad project (`create`) or inspect project text variables (`vars`). |
| [`kcr project-lib`](commands/project-lib.md) | `project-library`, `project-local-lib`, `local-library` | Python | — | Extract project-local symbol/footprint libraries and optionally relink schematic/board references. |
| [`kcr health`](commands/health.md) | — | Python | — | Run a read-only audit of project assets, missing footprints, and embedded vs. external 3D models. |
| [`kcr megamaid`](commands/megamaid.md) | — | Python | — | Build a non-destructive project dissection bundle (libraries, models, embedded assets, design review). |
| [`kcr lib-extract`](commands/lib-extract.md) | `library-extract` | Python | — | Extract non-power symbols and footprints from a project into clean reusable libraries. |
| [`kcr pcb`](commands/pcb.md) | — | Python | Explicit `--config <FILE>` | PCB co-design & maintenance: `clean`, `embed-models`, `inspect`, `props`, `rules`, `focus`, and `place-silk`. |
| [`kcr sch`](commands/sch.md) | — | Python | — | Schematic co-design utilities: plan and apply batch symbol property/visibility edits (`props`). |
| [`kcr variant`](commands/variant.md) | — | Python | — | Inspect and edit KiCad board DNP/fitted assembly variant states (`edit`) on disk or via live reload. |

## KiCad Environment, Plugin & Utilities

Local KiCad installation inspection, IPC plugin installation, floating Control Panel daemon, preference discovery, and version reporting.

| Command | Aliases | Runtime | Config | Summary |
| --- | --- | --- | --- | --- |
| [`kcr plugin`](commands/plugin.md) | — | Python | — | Install, inspect, or remove the KiCad IPC toolbar plugin and configure KiCad IPC API settings. |
| [`kcr daemon`](commands/daemon.md) | — | Python | — | Run the local loopback HTTP/SSE Control Panel daemon for the KiCad IPC plugin. |
| [`kcr kicad`](commands/kicad.md) | — | Python | — | Inspect local KiCad installs, live IPC sessions (`live`), preferences, and running processes. |
| [`kcr version`](commands/version.md) | — | Python + Rust | — | Print installed `kicad-cruncher` and `kicad-monkey` versions. |
