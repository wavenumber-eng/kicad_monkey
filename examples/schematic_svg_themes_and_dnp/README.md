# schematic_svg_themes_and_dnp

Lower `dnp.kicad_sch` once into Plotter IR via `schematic_to_ir()` and render
multiple themed SVGs through `render_ir_to_svg()`: default KiCad color theme,
dark blueprint theme, print-ready black-and-white
(`SCHEMATIC_SVG_BLACK_AND_WHITE_ROLE_COLORS`), and a custom high-contrast DNP
review palette — plus Plotter IR primitive statistics.

## What It Shows

1. Loading a schematic with Do-Not-Populate (`dnp`) symbols via `KiCadSchematic.from_file()`
2. Lowering once to `KiCadPlotterDocument` with `schematic_to_ir()` and counting IR records by kind
3. Rendering themed SVGs via `render_ir_to_svg()` and `KiCadSvgRenderOptions`
4. Customizing semantic color roles with `SCHEMATIC_SVG_ROLE_COLORS` and `SCHEMATIC_SVG_BLACK_AND_WHITE_ROLE_COLORS`

## Input

```text
examples/assets/projects/dnp_schematic/dnp.kicad_sch
```

## Run

From the repository root:

```sh
uv run python examples/schematic_svg_themes_and_dnp/schematic_svg_themes_and_dnp.py
```

## Output

```text
examples/schematic_svg_themes_and_dnp/output/dnp_default_color.svg
examples/schematic_svg_themes_and_dnp/output/dnp_default_color_dark.svg
examples/schematic_svg_themes_and_dnp/output/dnp_black_and_white.svg
examples/schematic_svg_themes_and_dnp/output/dnp_custom_review.svg
examples/schematic_svg_themes_and_dnp/output/schematic_ir_stats.json
```
