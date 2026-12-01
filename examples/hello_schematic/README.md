# hello_schematic

Author a KiCad 10 `.kicad_sch` schematic sheet from scratch with a `TitleBlock`,
wires, net labels, a junction dot, and banner text, then render an
oracle-calibrated SVG through the Plotter IR pipeline (`schematic_to_ir` ->
`render_ir_to_svg`).

## What It Shows

1. Creating a fresh `KiCadSchematic` and populating `TitleBlock` metadata
2. Adding schematic connectivity primitives (`SchWire`, `SchJunction`, `SchLabel`)
3. Placing formatted sheet notes with `SchText`, `Effects`, and `Font`
4. Saving a native `.kicad_sch` file with `KiCadSchematic.save()`
5. Lowering to Plotter IR via `schematic_to_ir()` and rendering SVG with `render_ir_to_svg()`

## Run

From the repository root:

```sh
uv run python examples/hello_schematic/hello_schematic.py
```

## Output

```text
examples/hello_schematic/output/hello_schematic.kicad_sch
examples/hello_schematic/output/hello_schematic.svg
```
