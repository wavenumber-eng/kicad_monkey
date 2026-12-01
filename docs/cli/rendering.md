# PCB SVG, Toon & Design Review CLI

## `kcr pcb-svg`

Composes configured physical KiCad layers, board domain (`BOARD_SUBSTRATE`, `SOLDERMASK_FILM_*`, `BOARD_OUTLINE`, `BOARD_CUTOUTS`, `DRILLS`, `SLOTS`), Geometer 3D HLR outlines, and all 17 canonical `FabView` virtual layers (`CUTOUTS` / `VIRTUAL_CUTOUTS`, `PIN1_TOP/BOTTOM`, `DIODES_TOP/BOTTOM`, `CAPACITORS_TOP/BOTTOM`, `INDUCTORS_TOP/BOTTOM`, `RESISTORS_TOP/BOTTOM`, `ASSEMBLY_OUTLINES_TOP/BOTTOM`, `ASSEMBLY_DESIGNATORS_TOP/BOTTOM`, `PAD_LABELS_TOP/BOTTOM`) directly from `KiCadFabView` (Python) or `FabViewData` (native Rust `k3`) so rendered views never drift from Gerbers or `kcr vdoc`:

```sh
kcr pcb-svg board.kicad_pcb -o output/pcb-svg
kcr pcb-svg board.kicad_pcb --layers F.Cu,DIODES_TOP,CAPACITORS_TOP,PAD_LABELS_TOP --views layers -o output/pcb-svg
kcr pcb-svg board.kicad_pcb --embedded-only -o output/pcb-svg
```

## `kcr toon`

Shaded top/bottom illustrated PCB SVG preset built on the same `pcb-svg` compositor and inheriting `"virtual_layers"` configuration:

```sh
kcr toon board.kicad_pcb -o output/toon
kcr toon board.kicad_pcb --embedded-only -o output/toon
```

> [!NOTE] **3D Models in `pcb-svg` and `toon`**
> Both `kcr pcb-svg` and `kcr toon` (and Rust `k3`) prefer embedded `kicad-embed://` STEP/STP payloads and automatically fall back to external STEP/STP files (plus `.wrl` → `.step`/`.stp` siblings) resolved via KiCad `kicad_common.json` path variables and environment variables. Pass `--embedded-only` (or set `KCR_EMBEDDED_MODELS_ONLY=1`) for strict portable CI builds, run `kcr health project.kicad_pro --require-embedded` to audit portability, or run `kcr pcb embed-models` to embed external STEP models natively. See [Embedding 3D STEP Models](../pcb.md#embedding-3d-step-models).

## `kcr design` (`dr`)

Generates an agent-ready design-review bundle containing KiCad source metadata, schematic SVGs, PCB layer SVGs, manifest JSON, and a README.
