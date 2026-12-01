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

## Hierarchical Schematics & Projects

Use `KiCadDesign.from_file("project.kicad_pro")` to resolve multi-sheet hierarchies, sheet instances, variants, and compiled netlists across an entire KiCad project.
