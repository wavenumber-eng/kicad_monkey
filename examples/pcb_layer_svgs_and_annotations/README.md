# pcb_layer_svgs_and_annotations

Query `KiCadFabView` directly (`layers()`, `holes()`, `components()`, `nets()`),
round-trip its portable JSON snapshot (`to_json()` / `from_json()`), emit one
SVG per board layer via `Fab.to_layer_svgs()`, and render annotated top
inspection (`pad_labels` + `origin_marker`) and mirrored bottom views in both
Paper and Dark themes.

## What It Shows

1. Querying `KiCadFabView.layers()`, `KiCadFabView.holes()`, `KiCadFabView.components()`, and `KiCadFabView.nets()`
2. Serializing and reloading portable FabView JSON via `KiCadFabView.to_json()` and `KiCadFabView.from_json()`
3. Emitting individual per-layer SVGs with `Fab.to_layer_svgs()`
4. Rendering annotated top SVGs (`annotations=[{"kind": "pad_labels"}, {"kind": "origin_marker"}]`) and mirrored bottom SVGs (`mirror=True`) in Paper + Dark themes via `Fab.to_svg()`

## Input

```text
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_layer_svgs_and_annotations/pcb_layer_svgs_and_annotations.py
```

## Output

```text
examples/pcb_layer_svgs_and_annotations/output/board_top_annotated.svg
examples/pcb_layer_svgs_and_annotations/output/board_top_annotated_dark.svg
examples/pcb_layer_svgs_and_annotations/output/board_bottom_mirrored.svg
examples/pcb_layer_svgs_and_annotations/output/board_bottom_mirrored_dark.svg
examples/pcb_layer_svgs_and_annotations/output/layers/
examples/pcb_layer_svgs_and_annotations/output/fabview_summary.json
```
