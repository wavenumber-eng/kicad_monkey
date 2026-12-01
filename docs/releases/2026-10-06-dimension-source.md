# Dimension source measurement

Development snapshot for 2026-10-06; package version remains 2026.10.6.

`Dimension.resolved_measurement_mm()` and the public
`resolved_dimension_measurement_mm()` operation resolve aligned and orthogonal
measurements after KiCad integer board-unit conversion. Aligned distances use
KiCad integer rounding; orthogonal measurements use the selected axis. Center
and leader drawing annotations return no measurement. Other families remain
outside this bounded operation.

The original integer orientation remains in the source record. Its effective
value is clamped to horizontal or vertical, and the same value controls source
measurement and plotting. Every acquired orientation declaration requires one
unquoted integer; malformed earlier declarations cannot be hidden by a later
valid declaration. The original source records and text remain unchanged.

Override values preserve absence and explicit empty strings. Every override
declaration must contain one scalar; the last valid source value wins across
format stanzas, and malformed earlier values still refuse. Other format-field
ordering remains outside this correction.

Native `PcbView::dimension_text(index)` reads actual nested dimension text through
the existing authored text decoder, including pose, effects and source ranges.
It requires the selected dimension family and a valid index.

The rules follow the pinned KiCad
[dimension parser](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L4660)
and [dimension geometry](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_dimension.cpp#L889).

This source operation does not create canonical dimensions or establish a CAD
inverse for portable dimension records.
