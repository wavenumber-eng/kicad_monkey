# Plotter IR & `kicad-cli` Oracle SVG

`kicad-monkey` retains the **KiCad Plotter IR** (`kicad_monkey.kicad_plotter_ir`) specifically for **schematic, symbol, footprint, and oracle-matched SVG rendering**.

## When to Use Plotter IR vs `KiCadFabView`

| Task | Recommended Engine | Why |
| --- | --- | --- |
| Gerber X2/X1, NC Drill, IPC-2581B, Micro-STEP | **`KiCadFabView` / `FabViewData`** (`pcb.fab()`, `kicad-monkey-fab`) | Exact analytic topology, padstacks, profile cutouts, and whole-nanometre `+Y`-up coordinates |
| All 17 virtual fab layers & `kcr vdoc` | **`KiCadFabView` / `FabViewData`** (`pcb.fab()`, `kicad-monkey-fab`) | Shared analytic virtual layer algorithms (cutouts, pin-1/polarity, diodes, passives, outlines, designators, pad labels) |
| **`kcr pcb-svg` & `kcr toon`** board views | **`KiCadFabView` / `FabViewData`** (Python `kcr` & Rust `k3`) | Single geometry source for physical layers, substrate/solder-mask film, drills/slots, and virtual layers — zero drift with Gerbers and `vdoc` |
| Schematic / symbol SVG & `kicad-cli` parity | **Plotter IR** (`sch.to_svg()`, `lib.to_svg()`, `render_symbol_svg(sym)`) | Mirrors KiCad's own `PLOTTER` stroke, junction, sheet, and text behavior |

```python
from kicad_monkey import KiCadSchematic

sch = KiCadSchematic.from_file("sheet.kicad_sch")
svg_text = sch.to_svg()
```
