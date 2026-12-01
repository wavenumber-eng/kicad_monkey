# KiCad Monkey `2026.10.5`

Development snapshot for 2026-10-05; no publication is implied.

Python `resolve_footprint_primary_values` returns the existing string map for
authored exact `Reference`/`Value` slots. An absent key differs from an empty
value. `resolve_footprint_primary_fields` returns copies of existing `Property`
records, optionally selecting one slot. Native `PcbView` and `FootprintView`
provide corresponding effective values/fields operations returning their
existing records. No generated domain fields, application diagnostics or runtime
registry are added.

The private ordered reader follows the pinned KiCad parser: legacy `fp_text`
replaces the entire field, while an exact-name property updates the existing
field and only its authored attributes. A property visibility default changes
at source version `20230620`. Entering an effects block resets justification and
mirror; absent size in that block resolves to 1.524 mm. Unauthored font leaves
inherit from the prior field. The source constructor chain uses 50-mil (1.27 mm)
text size before an effects block; it does not consult board user text settings.
Original source rows, UUIDs and caches remain unchanged.

Python `footprint_primary_field_source` gives the winning original family/index,
and `footprint_text_source_order` exposes original property/text interleaving.
Acquisition records a private snapshot; changed source, members or ordering fail
explicitly. Native records retain immutable original source/cache ranges.
Constructed Python inputs with one declaration family are treated as explicitly
resolved records; mixed constructed families require reliable original history.
Metadata-only declarations retain scalar facts with `graphical=False`; no
constructor-only reference/value or drawable owner is synthesized.

Board and standalone plotters draw one supported effective primary and use its
actual value for glyph aliases. Board output retains the existing canonical
property priority/ordinal; winning legacy owners retain their original `fp_text`
family/index. Original property lookup uses the public origin or native range,
rather than a canonical Plotter output ordinal.

Strict APIs fail unsupported drawing history. Python callers can explicitly
collect `FootprintPrimaryFieldCapabilityError`; native recovery variants return
the existing plot document together with existing source errors. Recovery keeps
scalar facts, other supported primary fields and pads, and omits only the
unqualified drawing. Errors do not enter Plotter wire records. Invalid booleans,
malformed source and stale snapshots remain fatal. Native capability errors use
`Build`/`UnexpectedToken` without a source position; source failures retain their
ordinary phase/position.

Recognized boolean/numeric leaves across every relevant original declaration
are validated before reduction. An earlier duplicate or unsupported attribute
cannot hide a malformed later leaf or declaration through capability recovery.
The optional cache subtree retains its independently fallible source policy.
Hide and font flags accept the parser's `yes`/`no`, `true`/`false` and legacy
presence forms; modern `unlocked` requires `yes`/`no`. An inline legacy
`(at x y [angle] unlocked)` retains unlocked rotation without changing raw DTO
flags. Extra position/layer tokens are malformed source, even alongside an
unsupported style attribute.

Bounded refusals include duplicate or unsupported style attributes, property
partial placement requiring nonzero-root frame replay, unknown source-version
visibility, and an inherited prior cache without qualified original-input proof.
The reader never stamps that old cache with a later style. A latest authored
cache retains its original owner/range. These controls qualify this source-reader
slice, not whole-board import parity, every partial-history case or publication.

Behavior authority: KiCad source commit
[`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`](https://github.com/KiCad/kicad-source-mirror/tree/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e),
[parser property/legacy handling](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L5207),
[footprint field construction](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/footprint.cpp#L99),
[PCB text construction](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_text.cpp#L57),
and [base text defaults](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/common/eda_text.cpp#L94).
