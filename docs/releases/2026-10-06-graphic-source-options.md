# Graphic declarations and routing locks

The public `graphic_source_options` operation exposes authored net, placement,
border and text presence, and ordered unknown declaration names. Nontext shape
effects, caches and hide declarations remain richer source facts; route fields
are classified against routing syntax rather than the shape field list. These
facts let consumers bound canonical admission without reading raw syntax.

Python and native routing readers validate every authored lock declaration and
reduce them in source order. KiCad's legacy bare routing `locked` token may
appear after geometry but must precede a child declaration. Empty child forms
mean true; a child boolean updates the current value. Quoted, numeric, unknown,
extra or nested boolean operands refuse before downstream admission. This
does not change the unrelated generic boolean readers or raw source records.

Constructed Python `Segment(locked=True)` writes `(locked yes)` so its emitted
source is valid with and without a UUID. False/default output stays unchanged;
no mutable lock field is added to constructed routing arcs.

Authority: pinned KiCad parser `parseARC` and `parsePCB_TRACK`, lines 6696–6788
and 6791–6884, respectively, at commit
[`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L6696).
