# Authored schematic documentation reads

`SchematicDocument::documentation_sources(SchematicDocumentationSourceLimits)`
provides original root documentation forms through
`schematic_documentation_source`. This is an authored-source operation, separate
from plotter records, electrical contacts, font measurement and model geometry.
It reads text, text boxes, polylines, rectangles, circles, arcs, Beziers, images,
editing groups, tables and rule-area wrappers. Nested symbol drawings and sheet
children do not become root documentation objects.

`selectors()` retains file order, with original kind-relative ordinals including
malformed rows. `reader().record(selector)` uses an indexed lookup and one
aggregate charged read session. UUIDs are decoded exactly; missing, empty and
repeated keys do not collapse. Exact original source forms and absolute byte
ranges remain available. Unknown selectors return no row.

Each row independently reads UUID, literal text, geometry, effects, stroke,
fill, group and functional flags. Direct child forms are selected before AST
parsing: a malformed/overflowing font field does not erase a readable UUID,
text or coordinate. Ambiguous repeated child blocks refuse that facet. Content
refusals have `SourceBundleErrorKind::Schematic`; resource, contract and other
failures propagate immediately from the operation rather than masquerading as
an optional facet refusal. A structurally unreadable row can fail as a row;
adjacent indexed rows remain addressable.

`reader.root_uuid_inventory()` supplies a separate bounded identity-only read
over **all original root child forms**, including wires, placements, annotations,
unknown authored heads and unreadable/omitted documentation. It exposes exact
root-child ordinal/range/head and independent exact UUID results before kind,
geometry or importer admission filters. Nested UUIDs are not root items. Unkeyed
forms remain charged but need no output row. An unreadable UUID facet remains
visible; it cannot be treated as proof of a unique retained member. This grants
no source role, group eligibility, geometry or permission to include a whole
carrier. Consumers compare original exact native keys for ambiguity first, then
resolve only genuinely unique keys to actual admitted members. Root form/list,
token, scan and aggregate row bounds apply before vectors/ASTs; repeated reads
stay charged in the same reader session.

The explicit native identity exception is a `rule_area`: pinned10.0.5
[`parseSchRuleArea`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp#L4158)
adopts its polyline's UUID as the rule-area root UUID. The inventory therefore
reads that effective root identity under a checked single-bare-polyline profile,
retaining the original wrapper ordinal/range/head and emitting no separate child
root. Missing child UUID stays absent. Geometry, paint and functional flag values
are not decoded for this identity read; their refusal must not hide an original
occurrence before membership filtering. This supplies identity only, without
complete native object acceptance, closed-boundary geometry, drawing or area-rule
permission.

Multiple/unsupported shape or wrapper-child profiles, an unsupported outer UUID,
quoted native role/UUID keywords, or unreadable/duplicate child UUIDs refuse only
that UUID facet as `Schematic`. They never fall back to a direct wrapper UUID or
invent a first/last winner outside the checked profile. Such evidence remains in
the inventory so a consumer can refuse unqualified membership while independent
raw geometry/paint and sibling rows stay readable. Existing nested symbol and
other child UUID scopes remain separate; ordinary and unknown root heads retain
their prior direct-UUID behavior. Existing preallocation/list/token/row/scan
budgets charge the additional selected-child read, including malformed/repeated
requests. Contract/Resource errors stay outer failures.

`reader.native_rule_area_outline(original_rule_area_selector)` separately
qualifies the selected closed graphical boundary. The pinned10.0.5
`parseSchRuleArea` forces its polyline closed, and
[`SCH_RULE_AREA::Plot`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_rule_area.cpp#L110)
includes the closing edge even for an unfilled outline. The returned original
wrapper and child forms retain their absolute ranges; the child's ordinal is its
original direct-child position within the wrapper, not another root occurrence.
Points remain in loaded +Y-down coordinates and original order, including
authored adjacent duplicates and a repeated closing point. Closure is implicit;
the Source operation never appends a fabricated authored vertex.

This selected-geometry profile requires bare `rule_area`/`polyline`/`pts`/`xy`
keywords, native numeric pairs, one selected nonempty polyline and no competing
known shape. Empty points provide no qualified native `Outline(0)` in this
profile. Empty, ambiguous and unsupported boundaries refuse locally as
`Schematic`; the general raw row remains readable. Native
[`SetClosed`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/include/geometry/shape_line_chain.h#L269)
has no minimum distinct-vertex, simple-polygon or nonzero-area requirement, and
this operation imposes none. Point-only, duplicate, two-vertex, collinear and
self-crossing sequences remain qualified selected point facts. A consumer's
target representation refusal is a separate profile limitation. The returned
original sequence is before native's first/last storage merge; it is not a claim
that the final native point vector preserves a repeated closing vertex.
UUID, stroke/fill and functional wrapper values are deliberately independent.
An unsupported outer UUID or unrelated wrapper extension cannot erase the
selected boundary or grant it identity/functional authority. This is not complete
native object acceptance, paint/theme, visibility, fill scheduling, population,
simulation, netclass or region-membership permission. Consumers must not use it
as a compile mask or infer electrical participation from its geometry.

Existing aggregate row/list/token/scan/point bounds charge every request,
including malformed and repeated reads; candidate limits precede AST/output
allocation. Wrong-kind selectors are `Contract`, an absent kind-relative
ordinal returns no result, and Resource/Contract failures remain outer errors.
This profile does not alter raw record geometry, effective-root identity or
paint-class reads, and it does not claim other KiCad release parity.

`reader.root_paint_inventory()` is a separate bounded read of every original
root child, with its exact ordinal/range, independent UUID result and typed
`native_class` facet. Headers, editing groups and unknown roots have no class;
they do not acquire a paint slot. A known bare root keyword identifies its
pinned10.0.5 native object class without authorizing geometry, complete native
object acceptance, visibility, electrical role or model admission. Quoted
keywords refuse the native class facet while independent UUID facts survive.
Source symbols retain the symbol class regardless of whether an adapter later
admits a component, named power host or power-driving directive.

The exceptional root polyline classification reads checked native numeric
points: exactly two points load as a notes-layer line, more than two as a shape,
and fewer than two refuse locally. Original duplicate points count: native
`SCH_SHAPE::AddPoint` allows duplicates. This facet requires bare `pts`/`xy`
keywords and numeric values, separately from the more general authored read.
It supplies no replacement geometry. Root and selected-point list/token/row,
scan and point caps precede output/span/AST allocation; malformed and repeated
reads remain charged. Source resource/contract failures are never optional
class refusals. The previous identity-only inventory remains unchanged.

`SchematicDocumentationNativePaintClass::fixed_rank()` supplies a relative bottom-to-top profile,
not native enum integers. It extracts images first and junctions last; other
classes follow the descending native type comparison. Within native line type,
notes precede bus, then wire, following descending native layer IDs. A group has
no drawable slot. This grants no native tie order: pinned native comparison has
no equal-type/layer tie-break. Consumers must disclose their deterministic tie
policy and preserve actual retained member maps, a complete host permutation,
template/title exceptions and the junction projection boundary. Single model
keys do not recreate native global background/foreground passes, overlapping
symbol field/pin redraw, DNP overplot or table cell/border scheduling.

Pinned evidence is the root dispatch and polyline conversion in
[`parseSchScreen`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp#L2933),
[`SCH_SHAPE::AddPoint`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_shape.cpp#L429),
the relative
[`KICAD_T`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/include/core/typeinfo.h#L141)
and
[`SCH_LAYER_ID`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/include/layer_ids.h#L419)
orders, and
[`SCH_SCREEN::Plot`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_screen.cpp#L922).

Geometry coordinates are loaded under the disclosed KiCad **10.0.5** binary
numeric policy already used by scalar source reads: millimetres to 100-nm IU,
screen-bound clamp and native rounding. Loaded points remain in the native
sheet **+Y-down** frame and explicitly disclose normalization/clamping. They
are not model coordinates. Angles are named `authored_angle_degrees`, including
negative and full-turn values. This first read does **not** claim native final
text pose: free text applies `KeepUpright`, whereas text boxes use separate
angle/legacy-start/end rules. Missing positions/margins remain absent; no
constructor default, legacy margin, effective box size or final visibility is
invented here. A text box exposes authored `at`, legacy `start`/`end`, `size` and
four margins separately. Rectangle corner radius remains a raw authored scalar,
distinct from loaded circle radius. Pinned native reconstruction is a separate
qualified operation before a consumer relies on those native default rules.

`KiCadTextEffects` retains authored typography, justification, hide and hyperlink
facts. Stroke width is raw authored millimetres; default/zero/negative and absent
remain distinct. Stroke type is the authored token, not the old-file effective
polyline style (native `<=20211123` can override a present stroke to dash).
Fill tokens retain hatch/background intent; this API does not replace it with
derived paint or resolve theme defaults.

Groups expose exact source member UUID **keys**, never model references or
inferred membership. Duplicate/unresolved keys are retained for the consumer's
actual admitted-object resolution. Source `locked` is authored-only and grants
no native support or model locking claim. Rule areas expose their one checked
child shape/UUID and separate population/simulation flags; reading a boundary
does not grant permission to apply those functional flags.

Image/table values are private immutable, source-bound lazy handles exposing
their original selector/form/path. Image payload/header reads are separately
qualified below. Tables still supply no cell/span/border or expansion authority.
In particular native images `<=20230121` adjust scale after successful image
decoding, using decoded PPI; an encoded header alone is not native-load parity.

Defaults cap source bytes at 32 MiB, charged scans at 128 MiB, all list forms at
100,000, aggregate scanned tokens at 2,000,000, rows at 100,000, output points at
100,000 and group members at 100,000. Whole-input lexical preflight precedes
structural span-vector allocation, including quoted heads and malformed rows.
Selected child preflight precedes each AST allocation. Reader scan/token/row/
point/member charges accumulate across malformed and repeated reads; callers
drain one reader session. Point/member candidate counts are checked before
output vectors. Payload and expansion caps will belong to their later image/
table operations, not to an implicit eager parse of this view.

## Pinned free-text object pose

`reader.native_text_pose(original_text_selector)` separately reads original
free-text position/angle, without depending on font/paint readability. It
implements the **10.0.5** constructor origin/zero-angle defaults and
[`parseSchText`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp#L4616)
visibility reset. Its `angle_degrees` is the native horizontal/vertical result
of [`EDA_ANGLE::KeepUpright`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/src/geometry/eda_angle.cpp#L21),
with the exact 45/135/225/315 boundaries. The authored angle remains separate.
The returned location is the loaded object anchor in +Y-down, **not** a glyph
baseline, text extent, font placement, theme paint or text-box frame.

Native normalization keeps repeated double additions/subtractions in source
order. Its aggregate work ceiling is 4,096 steps per reader session; exhausted
work or stagnant floating-point progress returns `ResourceLimit` rather than
hanging or silently replacing native boundary rounding with `fmod`. Wrong-kind
requests are caller `Contract` errors. Text boxes and image/table pose remain
separate operations; this method grants no permission for them.

## Bounded image bytes and header placement approximation

`reader.image_data(&original_image_handle)` checks source-buffer identity,
selector ownership and the original range before reading the selected payload.
It returns exact base64-decoded file bytes, a checked header facet, and a
separate `header_placement` facet. Unreadable header, pose, scale or file version
is a local `Schematic` refusal of that facet; the bytes and independent readable
facts survive. Malformed base64/data syntax refuses the payload read. Contract,
resource and programming failures remain fatal. No image bytes are discovered
from caller strings, another document, metadata or external files.

The header reader supports the existing PNG/JPEG/BMP header profile. It does
**not** decode pixels, check every format field/CRC, prove native wx acceptance,
or authorize glyph/plot geometry. A header can be readable even when a native
decoder would reject the image. Importers using this useful approximation must
emit a material native decode/PPI/pose-fidelity warning and must not claim native
frame or pixel parity. Native decoding and frame parity remain a later gate.

The separately named placement approximation requires an explicit checked
native-loaded center, positive finite scale (absent scale uses 1), positive
header dimensions and checked positive i64-nanometre extents. It uses horizontal
header PPI for both axes, falling back to **300** when absent or <=1. The vertical
header resolution is retained independently; it does not silently change the
placement axes. The original u32 file version is read once per reader session;
for `<=20230121` the approximation multiplies scale by header PPI/300. This is a
**header-derived compatibility approximation**, not evidence of decoded PPI.
Extent conversion uses rounded nanometres, not a claim about native integer
bitmap bounding boxes or the decoder's physical-resolution normalization.

Pinned native evidence is
[`parseImage`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp#L3600),
[`BITMAP_BASE::updatePPI`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/bitmap_base.cpp#L103)
and
[`REFERENCE_IMAGE`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/reference_image.cpp).
Those implementations consume successful native decoding, use horizontal
resolution for both axes and apply the old-format adjustment after loading.
The header-only profile deliberately names its narrower evidence.

Defaults additionally cap encoded chunk bytes at 16 MiB per image, decoded
file bytes at 12 MiB per image and 24 MiB per reader, header pixels at 64 Mi
per image, and aggregate estimated RGBA bytes at 256 MiB per reader. Encoded
chunk-length and decoded-length upper bounds are checked **before** concatenation
and base64 output allocation, including malformed chunks. Quoted escape decoding
can shorten the bound. Header dimensions are checked before a consumer can
request raster work. Estimated RGBA accounting uses 4 bytes/pixel; it does not
bound a codec's total memory use, and no raster is allocated here.
Repeated reads accumulate decoded/raster/row/scan/token charges. Selected data
has lexical/list preflight and is never parsed into an eager payload AST.

## Pinned root text-box frame and margin constituents

`reader.native_text_box_frame(original_text_box_selector)` reads the checked
**10.0.5** root text-box profile separately from raw authored geometry. The
original last `start`/`at` position wins; `at` supplies its stored angle even
when a later legacy `start` replaces the position. An explicit `end` takes
precedence over `size`; otherwise the endpoint is position plus size. Missing
position uses constructor origin, while missing both endpoint/size refuses the
frame. Undefined native int32 addition is locally refused. The body corners
remain in native +Y-down and are **not rotated** by text angle. The angle stays
raw, with no free-text KeepUpright or invented quarter-turn normalization.

Frame corners and angle do not depend on readable paint/margins. The returned
`effects` and `margins` are independent checked facets: unreadable present
values refuse that facet, preserving an otherwise readable body. They do not
substitute native defaults after a refusal. Resource/contract failures remain
fatal. These are selected native object facts, not proof of complete native
object acceptance, font resolution, glyph baseline, wrapping or plot parity.

Root box effects use constructor left/top justification only when the whole
effects block is absent. A present effects block resets default justification
to center/middle; native schematic mirror tokens are ignored. Text size follows
native binary IU loading and `EDA_TEXT::SetTextSize` safety clamping to
0.001–250 mm. The normalized IU dimensions remain explicit beside the useful
shared text-effects values. Visibility follows authored hide for boxes; it is
not subject to free text's later visibility reset.
Native effects additionally require bare keyword/boolean tokens and numeric
NUMBER tokens, rather than inheriting the older shared decoder's quoted-number
coercions. Bare flags and empty `(bold)`/`(italic)`/`(hide)` lists use native true
defaults; explicit bare yes/no retain their actual values. The authored shared
decoder remains unchanged. Unknown native attributes refuse only the effects
facet, preserving independently checked body/explicit-margin facts.
The native-only justification list contains final per-axis state after ordered
replacement (for example left/right becomes right), with ignored mirror removed;
the original authored token list remains available from the separate raw facet.

Explicit left/top/right/bottom margins retain native loaded IU and normalization
flags. Absent margins use the root `LAYER_NOTES` legacy rule: independently round
half the **raw** stored stroke width and three quarters of the loaded text
height, then add. Constructor stroke width is zero if no stroke block exists.
A present stroke block starts at the parser's 6-mil width even when its width
child is absent. Negative raw width and native text-size safety clamping are
included; no effective project/netclass pen width is guessed. This operation
does not apply the different `LAYER_DEVICE` symbol-box margin rule.

Pinned evidence is the existing
[`parseSchTextBoxContent`/`parseEDA_TEXT`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp),
[`SCH_TEXTBOX` constructor/defaults](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_textbox.h#L34),
[`GetLegacyTextMargin`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_textbox.cpp#L75)
and
[`EDA_TEXT::SetTextSize`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/eda_text.cpp#L487).
All selected fields share the reader's existing row/point/list/token/scan caps;
no unbounded table expansion or native font/raster allocation is performed.

## Original table structure and cell constituents

`reader.table_structure(original_table_handle)` reads independent original UUID,
present column count, column-width/row-height entries, border and separator
controls, and indexed private cell handles. The table handle must belong to this
exact Source allocation/path/original selector/range. Header keywords must be
bare. Present counts use the supported signed int32 integer-token profile;
absent count/dimensions stay absent, and provided nonpositive values remain
visible. Dimension entries use the existing native numeric IU loader. This is
not a valid-grid claim: no constructor count, missing dimension padding, row
count, cell frame or normalization is inferred.

Border `external`/`header` and separator `rows`/`cols` are independent checked
optional bare yes/no facts; their raw authored stroke is a separate facet.
Malformed stroke cannot erase readable booleans. Omitted blocks/fields remain
absent. This operation does not resolve native default/effective widths, colors,
border endpoints or callback order. Checked border geometry is a separate gate.

The cell inventory includes every immediate original child form in `cells`,
before UUID, span, geometry or paint filtering. Handles are private and immutable,
with exact Source allocation/path, parent-table selector/range, original cell
ordinal and absolute child range. `selector()` is descriptive source evidence;
it grants no independent root/model identity or group eligibility. Missing or
empty cells refuses that facet while independent table facts survive. Repeated
ambiguous blocks refuse locally rather than inventing a native overwrite rule.

`reader.table_cell(cell_handle)` checks exact Source/parent ownership without
rescanning every sibling. It returns independent original UUID, authored text,
span, native box frame/effects/margins, raw stroke/fill and flags. UUIDs retain
exact spelling, including repeated values in one or different tables. Unknown
child heads preserve UUID evidence but refuse native cell text/span/frame;
they do not disappear and do not acquire a guessed native cell role. Invalid
paint or span cannot erase independently readable UUID/frame facts.

Pinned10.0.5 cells inherit root `LAYER_NOTES` text-box construction, with raw
constructor stroke zero and initial spans1/1. The accepted root-box constituent
operation is reused exactly: actual stored cell frames survive even when table
dimensions disagree. No implicit `Normalize` or grid repair occurs. Absent span
returns the constructor1/1; provided signed integer spans remain explicit.
`native_plot_suppressed` means only the proved `SCH_TABLECELL::Plot` gate that
either span is less than one. It does not validate span/grid membership or
establish authored-hide/native-Plot visibility equivalence. Native cell Plot
suppresses individual outlines; cell fill and table foreground borders remain
separate paint concerns. Table ROW/COL/ADDR/CELL/expression evaluation, glyph
layout, editing semantics and border geometry are not supplied by these reads.

Defaults cap candidate cells at10,000 per table and10,000 indexed cells per
reader session, and candidate dimension scalar tokens at20,000 per session.
All cell candidates, including unknown/malformed heads, are counted before
cell span/handle vectors. Every dimension token, including malformed/nested
candidates, is counted before selected AST/output vectors. Repeated structure
reads accumulate these charges. Cell subreads use the existing aggregate
row/point/list/token/scan bounds; they do not reissue cell handles or reset the
session. The global all-list/token preflight precedes structural vectors and
selected ASTs. Resource and caller-contract failures propagate; only checked
content refuses a local facet. No raster, expanded model carrier or table border
segment is allocated by these operations.

Pinned evidence is
[`parseSchTable`/`parseSchTableCell`/`parseSchTextBoxContent`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp#L4939),
the actual
[`SCH_TABLECELL` constructor](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_tablecell.cpp#L33)
and
[`Plot` span gate](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_tablecell.cpp#L322).

## Checked table border geometry

`reader.table_border_geometry(original_table_handle)` rereads actual Source
facts under the same ownership and aggregate budgets. Its conservative profile
requires an explicit positive column count, at least one complete row, and
nonnegative spans that do not extend outside the stored row-major inventory.
Missing counts, ragged inventories, unknown cell roles, unreadable frame/span or
raw stroke constituents and undefined int32 bounding-box arithmetic refuse the
border read locally. Independently readable table/cell facts remain available.
No placeholders, frames, row heights or column widths are repaired or padded.

The operation follows pinned10.0.5 `DrawBorders`, using the **first** cell's
stored angle for every cell's corner sequence. Native repeated-addition angle
normalization uses the existing reader-owned step/progress cap; this profile
accepts exact normalized0/90/180/270 only. Other cells' text angles do not replace
that border angle. Each cell's normalized stored rectangle bounds are inflated
by integer `max(0, raw cell stroke width)/2`, preserving native floor division
independently from legacy text margins. Checked corner arithmetic stays in
defined int32 endpoint range; extended native box sizes may exceed int32.
Native-loaded clamp/normalization is disclosed; no effective
pen width or model coordinate supplies these bounds.

The typed output retains original parent-bound cell selectors, native-IU
endpoints, border/separator stroke class, cause and actual callback ordinal.
Callbacks retain vertical column/row order, horizontal row/column order, then
external top/right/bottom/left order, including duplicate or zero-length
segments. Column-span zero or exact table-column ending suppresses a vertical
callback; row-span rules independently suppress horizontal callbacks. A whole
cell's Plot suppression therefore does not erase unrelated axis-specific border
callbacks. The header flag also selects first-row vertical separators and the
first horizontal separator when ordinary separators are disabled. External
callbacks additionally require nonnegative raw border width. Negative border
width does **not** suppress interior header callbacks.

Returned border/separator width profiles follow the accepted binary native
stroke loader (`llround` then int32 clamp), independently of the screen-point
clamp. Both native constructor and present-stroke-without-width defaults are
6mil1524IU, with separate provenance flags; explicit zero/negative remain exact.
Authored style/color remains a separate typed raw fact. This is a native table
domain-geometry operation, not a plot-command stream or permission to substitute
GFX ink semantics. Native table Plot resolves raw zero widths and minimum pens,
including negative interior widths, through runtime settings. Theme colors,
native effective paint, cell expressions, text layout and global Plot parity
remain unqualified.

Defaults additionally cap actual returned callbacks at25,000 per reader session.
An allocation-free walk counts and charges the immutable qualified grid before
reserving the exact output vector; the second walk preserves the same native
order. Resource/caller failures propagate, and count disagreement is a strict
contract invariant. Repeated reads retain all cell, scan, row, point, token,
angle and callback charges. The bounded private checked-cell vector has the
already-qualified cell inventory ceiling; no raster/model expansion is created.

Primary pinned evidence is
[`SCH_TABLE::DrawBorders`/`Plot`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_table.cpp#L325),
[`EDA_SHAPE::getBoundingBox`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/eda_shape.cpp#L1262),
[`GetCornersInSequence`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/eda_shape.cpp#L1668)
and the existing qualified native box stroke-width and angle-normalization owners.
[`BOX2`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/include/math/box2.h#L42)
uses extended size arithmetic independently from its endpoint coordinate type.
