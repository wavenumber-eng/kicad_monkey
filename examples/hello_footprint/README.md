# hello_footprint

Author a clean 8-pin SMD SOIC-8 `KiCadFootprint` from scratch with rounded
rectangular pads, fabrication outline, courtyard, silkscreen Pin-1 bar, and
properties, then save `.kicad_mod` and render Paper + Dark SVG previews.

## What It Shows

1. Creating a `KiCadFootprint` with `Property` fields (`Reference`, `Value`)
2. Authoring SMD `Pad` primitives with `PadType.SMD`, `PadShape.ROUNDRECT`, and `roundrect_rratio`
3. Adding `F.Fab`, `F.CrtYd`, and `F.SilkS` geometry via `FpLine` and `Stroke`
4. Saving `.kicad_mod` with `KiCadFootprint.save()` and rendering Paper + Dark SVGs via `KiCadFootprint.to_svg()`

## Run

From the repository root:

```sh
uv run python examples/hello_footprint/hello_footprint.py
```

## Output

```text
examples/hello_footprint/output/hello_soic8.kicad_mod
examples/hello_footprint/output/hello_soic8.svg
examples/hello_footprint/output/hello_soic8_dark.svg
```
