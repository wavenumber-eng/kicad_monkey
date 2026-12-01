# KiCad Monkey `2026.10.6`

Development snapshot for 2026-10-06; no publication or installed cutover is implied.

The existing Python `resolve_footprint_primary_values` and
`resolve_footprint_primary_fields` operations, and native `PcbView`/`FootprintView`
operations, include the exact mandatory `Description` slot alongside Reference
and Value. Present empty differs from missing. Field copies retain the winning
original source locator/range while original declarations remain unchanged.
No domain field, source token, generated carrier or cache stamp is added.

`footprint_primary_property_name(footprint, property_index)` identifies the
standard role of an original Python property after validating source history.
Native `footprint_primary_property_name(name, file_version)` provides the same
exact-name/version rule, and standalone `FootprintView.primary_property_name`
uses its acquired source version. Names such as `description` and ` Description `
remain custom. Exact `ki_description` updates only the Description scalar before
file version 20230620; it accepts no graphical tail, preserves prior supported
field state, and does not invent a graphical owner. At modern versions it is
custom. Unknown legacy-alias version is a capability error rather than a guess.

Description property history follows the same qualified partial-update,
visibility, keep-upright and optional-cache rules as existing effective fields.
A later value does not refresh a prior cache receipt. Source integrity remains
fatal; explicit per-slot recovery can omit an unsupported drawing while retaining
its scalar and other supported owners. Board and standalone plotters select one
effective Description before realization. Library `(descr)` remains independent.

Downstream PCB import maps standard Description to existing LocalField Comment
and the optional component description scalar, including explicit empty. A
standalone Comment preview does not supply an occurrence default. Existing saved
LocalParameter Description bindings remain parameters; a source writer refuses
their standard-role collision rather than retagging them.

Python `pcb_setup_tenting` and native `PcbView.setup_tenting` independently read
actual setup declaration presence into existing optional front/back records.
Absence does not become false, nested no/yes values remain explicit, and legacy
bare front/back flags retain true. Existing effective setup boolean defaults
remain available without change. This source read does not invent a PCB rule.

Stackup material reads distinguish explicit zero dielectric constant or loss
tangent from absence. Their source writer preserves the same finite floating
point value on readback, including values with more than six decimal places.
This uses the existing roundtrip numeric handling for those two leaves; grid,
angle and other source number formatting retain their existing behavior.

Python and Rust expose `is_builtin_stroke_font_face` for the source font-name
rule: an empty name or the exact untranslated `KiCad Font` prefix selects
Newstroke. Other names remain unchanged for outline-font lookup. The operation
does not trim names, rewrite source declarations or inspect installed fonts.

Authority is KiCad commit
[`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`](https://github.com/KiCad/kicad-source-mirror/tree/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e):
[mandatory PCB fields](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_field.cpp#L170),
[exact property/legacy parser rules](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L4776),
and [inherited PCB text drawing rotation](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_text.cpp#L197).
