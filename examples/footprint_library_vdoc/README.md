# footprint_library_vdoc

Bake virtual documentation layers directly into standalone `.kicad_mod` library
parts so 3D HLR assembly outlines, Pin 1 dots, and polarity glyphs travel with
every footprint. This example extracts four representative parts (`U1` SOT-23-5,
`D10` SOD-123 Schottky diode, `C1` Case-A tantalum capacitor, and `R1` 0402
resistor) with their embedded 3D STEP models preserved, guards against layer
collisions, bakes the virtual layers, and renders color-coded Paper and Dark
before-and-after SVG previews.

Each SVG uses per-layer colors (`KiCadSvgRenderOptions(layer_colors=...)`) so
copper pads (`F.Cu`), silkscreen (`F.SilkS`), courtyard (`F.CrtYd`), 3D HLR
assembly outlines (`F.Fab`), Pin 1 dots (`User.2`), and polarity/passive glyphs
(`User.4`) are immediately distinguishable.

## What It Shows

1. Extracting standalone `.kicad_mod` files with embedded 3D STEP payloads preserved via `extract_footprints(..., embed_models=True)` and `write_pretty_library()`
2. Checking target layers for pre-existing graphics with `detect_footprint_layer_collisions()`
3. Baking 3D HLR assembly outlines, Pin-1 dots, and diode/capacitor/resistor symbols directly into `.kicad_mod` files with `bake_virtual_layers_to_footprint()` and `BakeFootprintVirtualLayersOptions`
4. Rendering color-coded before/after Paper + Dark footprint SVGs via `KiCadFootprint.to_svg(options=KiCadSvgRenderOptions(layer_colors=...))`

## Input

```text
examples/fab_virtual_layers/virtual_fab_layers.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/footprint_library_vdoc/footprint_library_vdoc.py
```

## Output

```text
examples/footprint_library_vdoc/output/vdoc_parts.pretty/
examples/footprint_library_vdoc/output/U1_SOT23-5_before.svg
examples/footprint_library_vdoc/output/U1_SOT23-5_before_dark.svg
examples/footprint_library_vdoc/output/U1_SOT23-5_after.svg
examples/footprint_library_vdoc/output/U1_SOT23-5_after_dark.svg
examples/footprint_library_vdoc/output/D10_D_SOD-123_P_before.svg
examples/footprint_library_vdoc/output/D10_D_SOD-123_P_before_dark.svg
examples/footprint_library_vdoc/output/D10_D_SOD-123_P_after.svg
examples/footprint_library_vdoc/output/D10_D_SOD-123_P_after_dark.svg
examples/footprint_library_vdoc/output/C1_C_TANT_A_HD_before.svg
examples/footprint_library_vdoc/output/C1_C_TANT_A_HD_before_dark.svg
examples/footprint_library_vdoc/output/C1_C_TANT_A_HD_after.svg
examples/footprint_library_vdoc/output/C1_C_TANT_A_HD_after_dark.svg
examples/footprint_library_vdoc/output/R1_R0402_0.40MM_HD_before.svg
examples/footprint_library_vdoc/output/R1_R0402_0.40MM_HD_before_dark.svg
examples/footprint_library_vdoc/output/R1_R0402_0.40MM_HD_after.svg
examples/footprint_library_vdoc/output/R1_R0402_0.40MM_HD_after_dark.svg
examples/footprint_library_vdoc/output/footprint_vdoc_report.json
```
