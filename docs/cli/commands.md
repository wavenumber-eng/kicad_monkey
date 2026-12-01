# `kcr` Full Command Reference

Complete one-page-per-command reference generated directly from `kicad_cruncher._cli.build_parser()`. Both `kicad-cruncher` and `kcr` invoke the same Python CLI; commands marked **Python + Rust** also ship in the standalone native Rust `k3` binary.

## Fabrication & Manufacturing Outputs

Analytic Gerber X2/X1, Excellon NC drill, IPC-2581B, virtual documentation baking, BOM, PnP, JLCPCB, and 3D alignment STEP.

| Command | Aliases | Runtime | Summary |
| --- | --- | --- | --- |
| [`kcr fab`](commands/fab.md) | `gerbz`, `ipc2581` | Python + Rust | Generate analytic fabrication outputs directly from KiCadFabView: Gerber X2/X1, Excellon NC drill, IPC-2581 Rev B, Pi... |
| [`kcr vdoc`](commands/vdoc.md) | `virtual-doc` | Python + Rust | Clean legacy documentation-layer artwork (shared with `kcr pcb clean`) and bake canonical FabView virtual layers (CUT... |
| [`kcr bom`](commands/bom.md) | — | Python + Rust | Generate Bill of Materials (BOM) from KiCad .kicad_sch or .kicad_pro files. CSV/XLSX formats include parameters as co... |
| [`kcr pnp`](commands/pnp.md) | — | Python + Rust | Generate Pick-and-Place (PnP) from KiCad .kicad_pro or .kicad_pcb files. Includes all component parameters. Config-dr... |
| [`kcr jlc`](commands/jlc.md) | — | Python + Rust | Generate a JLCPCB BOM XLSX and CPL XLSX from one KiCad .kicad_pro or .kicad_pcb file. The command reuses the BOM/PnP... |
| [`kcr pcb-layer-step`](commands/pcb-layer-step.md) | — | Python + Rust | Generate a STEP model for one selected KiCad PCB layer. The default is a bottom-copper fixture-alignment model with h... |

## PCB Visualization & Design Review

Configured PCB SVG views, shaded Toon renders, and agent-first design review bundles (available in both Python `kcr` and native Rust `k3`).

| Command | Aliases | Runtime | Summary |
| --- | --- | --- | --- |
| [`kcr pcb-svg`](commands/pcb-svg.md) | — | Python + Rust | Generate configured A0 KiCad PCB SVG design views and optional layer outputs from .kicad_pcb or .kicad_pro files. The... |
| [`kcr toon`](commands/toon.md) | — | Python + Rust | Generate top/bottom KiCad Toon SVGs with board-aware model clipping using Python Monkey. |
| [`kcr design`](commands/design.md) | `design-review`, `dr` | Python + Rust | Generate a clean, agent-first KiCad design review bundle (D0 layout) from .kicad_pro or .kicad_sch files. Emits revie... |

## Projects, Libraries & Assets

Project scaffolding, health checks, local library relinking, asset extraction, 3D model embedding, and PCB cleanup.

| Command | Aliases | Runtime | Summary |
| --- | --- | --- | --- |
| [`kcr project`](commands/project.md) | — | Python | KiCad project workflows. Use `project create` to scaffold a new project. |
| [`kcr project-lib`](commands/project-lib.md) | `project-library`, `project-local-lib`, `local-library` | Python | Extract symbols, footprints, metadata, and embedded STEP models from a KiCad project into metadata-preserving project... |
| [`kcr health`](commands/health.md) | — | Python | Scan a KiCad project for local assets, embedded model references, external STEP/STP references, and missing model pay... |
| [`kcr megamaid`](commands/megamaid.md) | — | Python | Extract cleaned symbols, footprints, metadata, embedded STEP models, all decoded embedded project assets, design JSON... |
| [`kcr lib-extract`](commands/lib-extract.md) | `library-extract` | Python | Extract cleaned symbols, footprints, metadata, and embedded STEP models from a KiCad project into a non-destructive l... |
| [`kcr pcb`](commands/pcb.md) | — | Python | — |

## KiCad Environment & Utilities

Local KiCad installation inspection, experimental local IPC daemon/plugin workflows, and version reporting.

| Command | Aliases | Runtime | Summary |
| --- | --- | --- | --- |
| [`kcr kicad`](commands/kicad.md) | — | Python | — |
| [`kcr daemon`](commands/daemon.md) | — | Python | — |
| [`kcr plugin`](commands/plugin.md) | — | Python | — |
| [`kcr version`](commands/version.md) | — | Python + Rust | — |
