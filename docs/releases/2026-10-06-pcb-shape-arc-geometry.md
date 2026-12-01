# Actual PCB arc owner facts

Package version: `2026.10.6`.

Python `effective_pcb_shape_arc_geometry(start_mm, mid_mm, end_mm)` and Rust
`effective_pcb_shape_arc_geometry([PcbPoint; 3])` return primitive tuple facts:
normalized start, returned midpoint, normalized end, center, integer drawing
radius, start/end/sweep degrees and endpoint-swap state. Coordinates retain
Source X-right/Y-down integer units; input records remain unchanged.

`pcb_shape_arc_input_points` exposes only the three original parser-unit
points using the same finite-coordinate checks, rounding and Source clamp.
It does not fit a circle or calculate orientation. Consumers can therefore
apply their domain admission guards without an unrelated arc-fit dependency.

The operation follows pinned KiCad
[EDA_SHAPE acquisition and midpoint caching](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/common/eda_shape.cpp#L1119)
and its integer radius, effective angle and winding rules. Undefined Source
integer arithmetic refuses explicitly. This is the actual PCB drawing owner;
the existing seven-fact `effective_pcb_arc_geometry` SHAPE_ARC operation retains
its existing behavior and independent oracle receipts.

The separately configured
[board-outline constructor](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/convert_shape_list_to_polygon.cpp#L292)
uses returned midpoints and an approximation policy. Drawing facts alone do not
establish exact board-profile topology. No Geom primitive, validator, Source
record or canonical-profile policy changes are part of this public operation.

Qualification uses 256 exact vectors from unchanged pinned C++ owner functions,
including sixteen original/readback Yoshi triples, axes/winding/full and small
arcs. Source half-IU, minimum radius, malformed/nonfinite/undefined arithmetic,
input immutability and actual public Cruncher rendering are checked separately.
