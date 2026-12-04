# pcb_barcodes

Author native KiCad 10 `(barcode ...)` primitives (`qr`, `datamatrix`, and
`code128`) directly onto a board's silkscreen layer, verify board-margin
clearance and lossless `.kicad_pcb` round-trip, and emit Paper + Dark placement
SVGs showing the exact barcode bounding boxes and payload labels.

> **Note:** KiCad rasterizes the exact scannable QR / DataMatrix / Code128
> module bitmaps when opening the saved `.kicad_pcb`. `Fab.to_svg()` renders the
> board outline and silkscreen text, and this example overlays schematic
> placement previews at each barcode's exact coordinates and dimensions.

## What It Shows

1. Creating native KiCad 10 `Barcode` objects (`qr`, `datamatrix`, `code128`) with error-correction level and human-readable text flags
2. Validating that every barcode bounding box lies inside `Edge.Cuts`
3. Verifying lossless `.kicad_pcb` serialization and reload (`KiCadPcb.save()` → `KiCadPcb.from_file()`)
4. Rendering Paper + Dark board placement SVGs and `barcodes_report.json`

## Run

From the repository root:

```sh
uv run python examples/pcb_barcodes/pcb_barcodes.py
```

## Output

```text
examples/pcb_barcodes/output/barcodes_panel.kicad_pcb
examples/pcb_barcodes/output/barcodes_panel.svg
examples/pcb_barcodes/output/barcodes_panel_dark.svg
examples/pcb_barcodes/output/barcodes_report.json
```
