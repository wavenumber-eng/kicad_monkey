# CLI Quick Start (`kicad-cruncher` / `kcr`)

`kicad-cruncher` (short alias **`kcr`**) is the high-level command-line companion to `kicad-monkey`.

## Output Policy

- Output-producing commands accept `-o` / `--output <dir>`.
- When `-o` is omitted, most commands write under `./output/<command>/`. Key exceptions:
  - `kcr vdoc` edits the `.kicad_pcb`, `.kicad_mod`, or `.pretty` library **in place** (writing `.bak` backups unless `--no-backup` or `-o <path>` is passed).
  - `kcr pcb embed-models` edits the `.kicad_pcb` or `.kicad_mod` **in place** (with optional `--backup`, `--dry-run`, or `-o <path>`, and refuses writes if KiCad `.lck` lock files are present).
  - `kcr project-lib` defaults to `./local-library`.
  - `kcr design` defaults to `./output/design_review`.
  - `kcr jlc` defaults to `./output` (Python) or `./output/jlc` (native Rust `k3`).
- Python `kcr fab`, `kcr vdoc`, `kcr pcb-svg`, and `kcr toon` share one unified `"virtual_layers"` configuration block (`fab.jsonc` inheritance).

## Common Workflows

```sh
# 1. Manufacturing release package (Gerber X2, NC Drill, IPC-2581B, PnP, BOM, Micro-STEP)
kcr fab board.kicad_pcb --ipc2581 --pnp --bom --micro-step -o output/fab

# 2. Bake virtual documentation layers onto F.Fab/B.Fab & User.* (boards or .pretty libraries)
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty

# 3. Embed resolved external STEP 3D models natively (KiCad 10.0.8 format)
kcr pcb embed-models board.kicad_pcb --apply --backup

# 4. Configured PCB SVG & shaded Toon renders
kcr pcb-svg board.kicad_pcb -o output/pcb-svg
kcr toon board.kicad_pcb -o output/toon

# 5. Fast Micro-STEP 3D alignment model (zero Geometer/OCCT dependency)
kcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step
```

## Guides & Reference

- [Fabrication, `vdoc` & Micro-STEP](fab.md)
- [PCB SVG, Toon & Design Review](rendering.md)
- [Full Command Reference](commands.md)
