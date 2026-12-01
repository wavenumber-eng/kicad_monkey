# footprint_library_vdoc

Bake virtual documentation layers directly into standalone `.kicad_mod` library
parts so assembly outlines, Pin 1 dots, and polarity glyphs travel with every
footprint. This example extracts four representative parts from the showcase
board, guards against `User.*` layer collisions, and renders before-and-after
Paper and Dark SVG previews.

## What It Shows

1. Extracting standalone `.kicad_mod` files into a `.pretty` library with `extract_footprints_from_pcb()`
2. Checking target `User.*` layers for pre-existing graphics with `detect_footprint_layer_collisions()`
3. Baking 3D HLR assembly outlines, Pin-1 dots, diode/capacitor/resistor symbols directly into `.kicad_mod` files with `bake_virtual_layers_to_footprint()` and `BakeFootprintVirtualLayersOptions`
4. Rendering before/after Paper + Dark footprint SVGs via `KiCadFootprint.to_svg()`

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
examples/footprint_library_vdoc/output/*_before.svg
examples/footprint_library_vdoc/output/*_after.svg
examples/footprint_library_vdoc/output/footprint_vdoc_report.json
```
