# pcb_barcodes_and_vias_matrix

Inspect a 4-layer board with through, blind, and buried via spans, add native
KiCad 10 QR and DataMatrix barcodes, and emit split per-span Excellon NC Drill
files.

The native KiCad 10 `(barcode ...)` primitives are authored directly into the
saved `.kicad_pcb`, while the `FabView` SVG previews showcase copper routing
alongside solder-mask tenting vs. untented via openings.

## What It Shows

1. Authoring native KiCad 10 QR and DataMatrix `Barcode` objects on `F.SilkS`
2. Inspecting through/blind/buried drill spans via `KiCadFabView.drill_pairs()` and `KiCadFabView.holes()`
3. Emitting split per-span Excellon drill files with `Fab.to_nc_drill()`
4. Rendering Paper + Dark copper/barcode and solder-mask opening SVGs with `Fab.to_svg()`

## Input

```text
examples/assets/projects/via_spans/via_spans_and_tenting.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_barcodes_and_vias_matrix/pcb_barcodes_and_vias_matrix.py
```

## Output

```text
examples/pcb_barcodes_and_vias_matrix/output/via_spans_with_barcodes.kicad_pcb
examples/pcb_barcodes_and_vias_matrix/output/drill/
examples/pcb_barcodes_and_vias_matrix/output/via_barcodes_top.svg
examples/pcb_barcodes_and_vias_matrix/output/via_barcodes_top_dark.svg
examples/pcb_barcodes_and_vias_matrix/output/via_mask_openings.svg
examples/pcb_barcodes_and_vias_matrix/output/via_mask_openings_dark.svg
examples/pcb_barcodes_and_vias_matrix/output/vias_barcodes_report.json
```
