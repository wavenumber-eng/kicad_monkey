# KiCad Cruncher CLI (`kcr`)

`kicad-cruncher` (short alias **`kcr`**) is the command-line companion to `kicad-monkey` for headless KiCad automation. It bundles manufacturing releases (Gerber X2/X1, Excellon NC drill, IPC-2581B, Micro-STEP, BOM/PnP/JLCPCB), virtual documentation baking (`vdoc`), 3D-projected PCB SVG and Toon rendering, structured design-review bundles, library extraction, 3D STEP embedding, PCB/schematic/variant co-design, and KiCad workstation helpers into one consistent CLI.

## Install & Entry Points

```sh
uv tool install kicad-cruncher
uv tool update-shell
kcr version
```

Installing `kicad-cruncher` provides two identical Python entry points:
- **`kcr`** — short primary alias (`kcr fab`, `kcr vdoc`, `kcr pcb-svg`, `kcr toon`, `kcr dr`, …)
- **`kicad-cruncher`** — full CLI name

> [!NOTE] **Native Rust CLI (`k3`)**
> Twelve core commands (`fab`, `vdoc`, `bom`, `pnp`, `jlc`, `pcb-layer-step`, `step`, `glb`, `pcb-svg`, `toon`, `design`, `version`) also ship in the standalone zero-Python Rust binary **`k3`** (`kicad-cruncher-cli`), sharing the same JSONC configs and output schemas. See the [Native Rust CLI (`k3`) Guide](k3.md) for the full command comparison and flag-level differences.

## CLI Workflow Map

| Guide | Commands Covered | Typical Use |
| --- | --- | --- |
| [Fabrication, `vdoc` & Micro-STEP](fab.md) | [`fab`](commands/fab.md) (`gerbz`, `ipc2581`), [`vdoc`](commands/vdoc.md), [`bom`](commands/bom.md), [`pnp`](commands/pnp.md), [`jlc`](commands/jlc.md), [`pcb-layer-step`](commands/pcb-layer-step.md), [`step`](commands/step.md), [`glb`](commands/glb.md) | Analytic Gerber X2/X1, NC drill, IPC-2581B, virtual-layer baking into boards or `.pretty` libraries, BOM/PnP/JLCPCB tables, Micro-STEP alignment models, and full 3D board STEP/GLB assemblies |
| [PCB SVG, Toon & Design Review](rendering.md) | [`pcb-svg`](commands/pcb-svg.md), [`toon`](commands/toon.md), [`design`](commands/design.md) (`dr`) | Composable physical + virtual PCB SVGs, shaded 3D Toon board renders, and structured D0 design-review bundles |
| [Native Rust CLI (`k3`) Guide](k3.md) | All 12 dual-runtime commands + 11 Python-only commands | Exact comparison of `kcr` vs `k3` flags, output formats, and config inheritance |
| [Full Command Reference](commands.md) | All 23 `kcr` commands including [`step`](commands/step.md), [`glb`](commands/glb.md), [`plugin`](commands/plugin.md), [`daemon`](commands/daemon.md), [`project`](commands/project.md), [`project-lib`](commands/project-lib.md), [`health`](commands/health.md), [`megamaid`](commands/megamaid.md), [`lib-extract`](commands/lib-extract.md), [`pcb`](commands/pcb.md), [`sch`](commands/sch.md), [`variant`](commands/variant.md), [`kicad`](commands/kicad.md), [`version`](commands/version.md) | One dedicated page per command with live options, annotated JSONC configs, and conflict/priority rules |

## Configuration Files (JSONC)

Config-driven commands accept commented JSONC (`//`, `/* ... */`, trailing commas) that can be committed right alongside your `.kicad_pro` and `.kicad_pcb`:

| Config File | Schema | Commands | Discovery & Auto-Creation | Starter Command |
| --- | --- | --- | --- | --- |
| **`fab.jsonc`** | `kicad_cruncher.fab_config.a0` | `fab`, `gerbz`, `ipc2581` *(inherited read-only by `vdoc`, `pcb-svg`, `toon`)* | Sibling `<pcb_dir>/fab.jsonc`; auto-creates unless `--dry-run` (`--config` errors if missing) | `kcr fab --init-config --config fab.jsonc` |
| **`<stem>.vdoc.jsonc`** *(or `vdoc.jsonc`)* | `kicad_cruncher.vdoc_config.a0` | `vdoc` (`virtual-doc`) | Boards: `<stem>.vdoc.jsonc` -> `vdoc.jsonc` -> auto-create (unless `--dry-run` or `--live`). Footprints: `<root>/vdoc.jsonc` -> `<parent>/vdoc.jsonc` -> defaults (never auto-creates) | `kcr vdoc --init-config --config vdoc.jsonc` |
| **`bom.config`** | `kicad_cruncher.bom.config.a0` | `bom`, `pnp`, `jlc` | **`./bom.config` in CWD** (not beside input). `bom` auto-creates in config mode; `pnp` and `jlc` never auto-create | `kcr bom --write-config bom.config` |
| **`pcb-layer-step.jsonc`** | `kicad_cruncher.pcb_layer_step.config.a0` | `pcb-layer-step` | `<input_dir>/pcb-layer-step.jsonc` (or `--config`); auto-creates if missing | `kcr pcb-layer-step --init-config --config pcb-layer-step.jsonc` |
| **`board-3d.jsonc`** | `kicad_cruncher.board_3d.config.a0` | `step`, `glb` | `<input_dir>/board-3d.jsonc` (or `--config`); created on demand via `--write-config` | `kcr step --write-config board-3d.jsonc` |
| **`<stem>.pcb.svg.config`** *(or `pcb.svg.config`)* | `kicad_cruncher.pcb_svg.config.a0` | `pcb-svg` | `<stem>.pcb.svg.config` -> `pcb.svg.config` -> auto-creates with generated board `components` | Auto-created on first `kcr pcb-svg` run |
| **`toon.config`** | `kicad_cruncher.pcb_svg.config.a0` | `toon` | `<board_dir>/toon.config` (or `--config`); auto-creates with resolved preset + theme | `kcr toon --write-config toon.config` |
| **`project-create.jsonc`** | `KiCadProjectCreateOptions` | `project create` | Explicit `--config` only (never auto-discovers) | `kcr project create --emit-config project-create.jsonc` |
| **`pcb.clean.config`** | `kicad_cruncher.pcb.clean.config.a0` | `pcb clean` | Explicit `--config` only (never auto-discovers) | `kcr pcb clean --write-config pcb.clean.config` |

Python `kcr fab`, `kcr vdoc`, `kcr pcb-svg`, and `kcr toon` share one unified `"virtual_layers"` configuration block through sibling `fab.jsonc` inheritance.

## Output & Write Policy

- Output-producing commands accept `-o` / `--output <dir>` and default to `./output/<command>/`, with five intentional exceptions:
  - [`kcr vdoc`](commands/vdoc.md) edits the `.kicad_pcb`, `.kicad_mod`, or `.pretty` library **in place** (writing `.bak` backups unless `--no-backup` or `-o <path>` is passed).
  - [`kcr pcb embed-models`](commands/pcb.md#kcr-pcb-embed-models) edits the `.kicad_pcb` or `.kicad_mod` **in place by default** (pass `--dry-run`, `--backup`, or `-o <path>`; refuses in-place writes if KiCad `.lck` lock files exist). Conversely, [`kcr pcb clean`](commands/pcb.md#kcr-pcb-clean) is **dry-run/plan by default** and requires `--apply`.
  - [`kcr project-lib`](commands/project-lib.md) defaults to `./local-library`.
  - [`kcr design`](commands/design.md) defaults to `./output/design_review`.
  - [`kcr bom`](commands/bom.md) (config mode) and [`kcr jlc`](commands/jlc.md) default to `./output` + `{Command}` template (so `jlc` writes to `./output/jlc`, matching native Rust `k3 jlc`).

## Common Workflows

```sh
# 1. Manufacturing release package (Gerber X2, NC Drill, IPC-2581B, PnP, BOM, Micro-STEP)
kcr fab board.kicad_pcb --ipc2581 --pnp --bom --micro-step -o output/fab

# 2. Bake virtual documentation layers onto F.Fab/B.Fab & User.* (boards or .pretty libraries)
kcr vdoc board.kicad_pcb --dry-run
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty

# 3. Audit 3D model portability and embed external STEP models natively (KiCad 10.0.8 format)
kcr health project.kicad_pro --require-embedded --fail-on-issues
kcr pcb embed-models board.kicad_pcb --backup

# 4. Configured PCB SVG, shaded Toon renders, and structured design review
kcr pcb-svg board.kicad_pcb -o output/pcb-svg
kcr toon board.kicad_pcb --side top --theme green -o output/toon
kcr dr project.kicad_pro -o output/review

# 5. Fast Micro-STEP 3D alignment model & full populated 3D STEP / GLB (+ optional HTML viewer)
kcr pcb-layer-step board.kicad_pcb --layer B.Cu -o output/pcb-layer-step
kcr step board.kicad_pcb -o output/step
kcr glb board.kicad_pcb --compression draco --html -o output/glb

# 6. BOM, Pick-and-Place, and JLCPCB upload bundle
kcr bom project.kicad_pro -o output
kcr pnp project.kicad_pro -o output
kcr jlc project.kicad_pro -o output
```

## Related

- [Installation Guide](../install.md)
- [KiCad IPC Plugin & Control Panel](../plugin.md)
- [FabView & Writers Guide](../fab.md)
- [Virtual Fab Layers](../virtual_layers.md)
- [Rust Workspace & Crates](../rust/index.md)
