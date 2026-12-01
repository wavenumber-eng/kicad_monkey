# Development snapshot for 2026-10-06

`kicad-monkey` remains at `2026.10.6`.

Python `KiCadPcb.grid_origin_mm` reads the authored setup grid datum as an
optional pair in source millimetres. Missing declarations return `None`; an
authored `(grid_origin 0 0)` returns `(0.0, 0.0)`. Every declaration must contain
exactly two finite, unquoted numeric coordinates. Python and native Source
readers retain the final valid declaration in authored order, and malformed
earlier declarations remain fatal. Original source rows stay unchanged.

This follows the pinned KiCad parser's `T_grid_origin` branch: it reads two board
coordinates, calls `SetGridOrigin`, and requires the closing parenthesis on each
declaration. See [the pinned Source parser](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L2830).
Existing auxiliary-origin defaults and unrelated pair readers are unchanged.

Focused Python/native controls cover presence, zero, source order, invalid
arity/types/nonfinite values, and source immutability. An actual Cruncher
source-write/parse/SVG control consumes the same public Source record.
