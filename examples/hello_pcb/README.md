# hello_pcb

Author a minimal KiCad 10 PCB from scratch with no external project files,
then render Paper and Dark SVG previews through `KiCadPcb.fab()`.

The script writes a native KiCad 10 `(barcode ...)` primitive directly into
`hello_pcb.kicad_pcb` for KiCad 10, while `FabView`'s analytic SVG preview
renders the board outline, copper tracks and vias, silkscreen text, and drills.

## What It Shows

1. Creating a fresh board with `KiCadPcb.new()` and declaring a `Net` / `NetRef`
2. Drawing a rectangular `Edge.Cuts` board outline using `GrLine` and `Stroke`
3. Placing top silkscreen `GrText` and a native KiCad 10 QR `Barcode`
4. Routing copper `Segment` tracks and through-hole `Via` primitives
5. Saving with `KiCadPcb.save()` and rendering Paper + Dark SVGs via `Fab.to_svg()`

## Run

From the repository root:

```sh
uv run python examples/hello_pcb/hello_pcb.py
```

## Output

```text
examples/hello_pcb/output/hello_pcb.kicad_pcb
examples/hello_pcb/output/hello_pcb.svg
examples/hello_pcb/output/hello_pcb_dark.svg
```
