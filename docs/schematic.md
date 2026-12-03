# Schematics & Symbol Libraries

`KiCadSchematic` and `KiCadSymbolLib` provide typed read/write access to `.kicad_sch` and `.kicad_sym` files.

```python
from kicad_monkey import KiCadSchematic, KiCadSymbolLib

sch = KiCadSchematic.from_file("top.kicad_sch")
for sym in sch.symbols:
    print(sym.reference, sym.value, sym.lib_id)

lib = KiCadSymbolLib.from_file("parts.kicad_sym")
for part in lib.symbols:
    print(part.name, len(part.pins))
```

## Supported Features (KiCad 7–11)

- **Multi-sheet hierarchies & symbol libraries**: Reads and edits `.kicad_sch` sheets and `.kicad_sym` libraries (including symbol inheritance via `extends`) without disturbing untouched formatting.
- **KiCad 11 shapes, images & text**: Supports ellipses and elliptical arcs (`ellipse`, `ellipse_arc`), arrowheads (`start_shape`/`end_shape`), rotated and semi-transparent schematic images with PNG pixel-density (`pHYs`) scaling, 1.6× bold stroke widths (`20260826+`), and auto-closed filled polylines.
- **Stacked pins, variants & custom properties**: Draws all five KiCad 11 stacked-pin display modes (`all`, `first`, `first_and_icon`, `first_and_count`, `icon_only`) plus `stack_icon_on_name`, applies `pin_maps` / `symbol_override` and schematic `rule_area` variant overrides (`dnp`, `exclude_from_sim`, `in_bom`), and preserves `(custom_property ...)` and `net_chain` entries.

## Hierarchical Schematics & Projects

Use `KiCadDesign.from_file("project.kicad_pro")` to resolve multi-sheet hierarchies, sheet instances, variants, and compiled netlists across an entire KiCad project.
