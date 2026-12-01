# Effective PCB arc geometry

Package version: `2026.10.6`.

The public Python `effective_pcb_arc_geometry(start_mm, mid_mm, end_mm)` and
Rust `effective_pcb_arc_geometry([PcbPoint; 3])` operations return seven existing
primitive facts: source integer start, midpoint, endpoint and center, radius in
integer units, normalized start angle, and signed sweep. Coordinates use the
source X-right/Y-down basis. The source records remain unchanged.

These are SHAPE_ARC primitive facts. The additive
`effective_pcb_shape_arc_geometry` operation separately describes the PCB
EDA_SHAPE owner and its integer drawing radius/midpoint/winding rules; neither
operation by itself claims the configured board-outline approximation.

The numerical implementation independently expresses the rules in KiCad commit
`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`: the
[PCB parser's integer rounding and limits](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L185),
[integer arc center with uncertainty-based snapping](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/libs/kimath/src/trigo.cpp#L343),
[source angle conversion](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/libs/kimath/include/geometry/eda_angle.h#L66),
and [arc sweep](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/libs/kimath/src/geometry/shape_arc.cpp#L905).
It is a format operation rather than a general circle-fit approximation.

Controls include the three original fractional source failures, exact 100/10 IU
snap branches, reversal and major sweeps, full circles, clustered and coincident
points, signed half-IU rounding, finite coordinate clamping, and undefined center
refusal. Zero radius stays explicit. Nonfinite authored coordinates refuse.
The operation refuses triples whose orientation products or subtraction would
overflow KiCad's signed 64-bit cross-product arithmetic, rather than returning
an angle from undefined Source arithmetic. Full circles do not require that
orientation calculation. Consumers still decide whether the returned geometry
is supported.
