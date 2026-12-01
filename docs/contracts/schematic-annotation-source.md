# Checked schematic annotation source

`SchematicDocument::annotation_sources(SchematicAnnotationSourceLimits)` is an
additive, read-only authored-fact surface. It does not change the existing compact
parser, its opener/recovery policy, netlists, plot operations or connectivity.
The owning document must already have passed its existing opener. A later
independent field refusal is not permission to reopen otherwise rejected input.

The view indexes root local, global and hierarchical labels, true `no_connect`
markers, `directive_label` and the early KiCad7 `netclass_flag` spelling. Original
kind-relative ordinals include malformed records. The two directive spellings
remain distinct kinds. UUIDs are exact decoded authored strings, independently
checked; absent, empty, repeated and malformed identities never merge records.
The exact source form and absolute byte range remain available on every row.

`record(selector)` returns independently checked UUID, native-position/text,
angle, shape, text effects and property results. A malformed paint or UUID field
does not erase the other valid facts. Property order and duplicate property names
are preserved. The `authored_name` and `site_position` facets are independent:
bad optional text paint, a malformed anchor or an unsupported name expression
cannot erase a separately readable raw name. Empty, contextual and aggregate
names are retained without grammar/member expansion. `SchematicAnnotationShape`
is the original native token. For global/hierarchical labels its input/output/
bidirectional/tri-state/passive choices carry authored direction; directive
glyph choices do not. It grants no compiled association, declaration, netclass
target, ERC waiver or power assertion. Effects use the existing shared `KiCadTextEffects` decoder and
remain authored facts; the native text loader's visibility changes are not
silently applied to that carrier.

The immutable `SchematicNativeAnnotation` supplies checked authored text and a
native-loaded anchor under pinned KiCad **10.0.5** numeric loading: binary-double
scaling, screen-bound clamp, then native rounding. Normalization and clamping are
explicit. Missing `at` uses the native constructor's origin. Text is decoded
source spelling, without variable expansion, native `CTX_NETNAME` escaping,
trimming, neutral-model encoding or a claim of final exported net-name parity.
No native-version-header gate is invented. Existing accepted older syntax is
read under this disclosed policy; other native releases' numeric parity is not
claimed.

The authored-fact read grants **no electrical contact authority**. A consumer
must not infer contacts from the anchor, painted contour or wire containment.
Subsequent checked contact operations must independently qualify native context
and original retained selectors before producing attachments.

## Standalone native name presentation

`SchematicAnnotationSourceView::named_presentation(selector)` issues an immutable
`SchematicNamedPresentation` for an original local/hierarchical label.
`SchematicAuthoredSheetSources::entry_presentation(selector, limits)` issues the
same receipt for an original parent-side sheet entry. Queries select original
kind/row ordinals from their allocation-owned views, never names, UUIDs or
consumer-reconstructed geometry. Public authored-fact clones are not input to
these queries. The receipt has private fields and read-only accessors; it is
paint evidence only and cannot create a site, attachment, declaration or join.

This explicit KiCad10.0.5 standalone default profile provides native-IU offsets
relative to the separately qualified loaded site, readable0/90degree angle,
final horizontal/vertical alignment, checked nominal XY font sizes, effective
plot pen, separate text/contour ARGB ink, and at most6 contour points. Local
labels have no contour. Hierarchical/entry input/output/bidirectional/tri-state/
passive contours follow `SCH_HIERLABEL::CreateGraphicShape`; entries swap only
input/output artwork as native `SCH_SHEET_PIN` does. Nominal text size, not the
rendered string's measured width, determines these contours and margins. Text
effects retain face/bold/italic choices; downstream exact font availability and
glyph realization remain separate resource checks.

The checked writer-order profile requires `at` before `effects`; reversed
update order, malformed effects, unknown shape, non-quarterturn angle or
nonpositive/clamped font size refuses only this paint query. Original names,
roles, sites and independent other facets survive. `parseEDA_TEXT`'s alignment
reset and the final loaded spin determine orientation. Within one justify form,
axis tokens replay in native order (last horizontal/vertical token wins).
Repeated effects/font/size/justify or other nested fields and unknown/malformed
font/effects/justify children, including quoted structural/keyword tokens,
refuse this checked paint profile rather than
silently adopting the generic decoder's first match. Hyperlink-bearing effects
remain outside this initial paint profile. Local margins use
`round(0.15*height)+GetPenWidth()`; hierarchical/entry margins use
`round(0.15*height)+nominal_width`. Contours scale by integer `height/2`.
Explicit valid font ink/thickness wins; unspecified ink uses role colors
local#0F0F0F, hierarchical#725600 and sheet-entry#006464. The existing bounded
`is_schematic_bus_label` syntax probe selects#000084 text for supported native
vector/group spellings, without any member expansion. This is a disclosed
standalone presentation choice, not proof of the native connection graph;
aliases, project/netclass colors and arbitrary themes remain unqualified.
Contours retain role ink separately from bus text. Plot pen uses6mil default,
normal/bold auto sizing and size clipping plus the existing minimum-plot profile.

Queries enforce source bytes, list-form and scan budgets before their
proportional parsing/probe allocations; presentation work precharges8times
the selected original form bytes. Contours are bounded independently of signal
range width. Entry queries also check whole original source bytes against the
supplied cap. Resource/caller failures propagate; only local `Schematic`
paint refusals may be omitted. Native-matched controls are in the existing
`schematic_annotation_source` Rust integration file
(`kicad-monkey-core/tests/schematic_annotation_source.rs`), run with
`cargo test -p kicad-monkey-core --test schematic_annotation_source`.

## Standalone parent sheet drawings and entries

`SchematicDocument::authored_sheet_sources(limits)` returns an opaque,
allocation-owned inventory of original sheet drawings and their property/entry
rows. It opens no child, project, library or netlist. Each original sheet has
independent UUID, native-loaded position/size, raw name and document filename,
stroke/fill, properties and child entries. Property and entry ordinals/ranges
retain original order; repeated names/IDs do not merge rows. Missing optional
paint is not permission to omit an entry or fabricate a definition identity.

An entry keeps its raw authored name, input/output/bidirectional/tri-state/
passive token, angle, UUID, file position and typography independently.
`site_position` additionally applies pinned KiCad10.0.5 `SCH_SHEET_PIN::SetSide`:
0 degrees constrains X to the sheet's right edge, 90 constrains Y to its top,
180 constrains X to its left, and 270 constrains Y to its bottom. This keeps
the native electrical direction distinct from the boundary-facing arrow.
The initial checked profile requires the explicit parent `at` and `size`
fields to precede all pins, as the native writer emits them, with no later
competing frame update. Other field orderings preserve raw facts but leave the
loaded site unavailable; a consumer retains partial coverage, never (0,0) or
an unconstrained file point presented as a native site. Child discovery and
hierarchy resolution are not prerequisites to this parent-side fact.

`endpoint_contacts(document, limits, pin_context)` checks that the receipt and
any selected native pin context belong to the exact document allocation. It
issues bounded original point-map incidences between an entry's known loaded
site and an original wire/bus endpoint, junction, root annotation, another
entry or selected symbol pin. Targets retain typed original selectors; no
model UUID, signal width or child-port association is produced. Equal names
alone never create a contact. This first operation does not authorize a new
intersection, near hit, or arbitrary interior fallback. A consumer must map
each endpoint through its final actually admitted object/site/node identity;
omitted/missing targets cannot be reconstructed from rendered coordinates.

Limits use the existing source/scan/list, contact-check and contact-result
budgets. Only local `Schematic` facet failures recover; resource and caller
contract failures remain fatal. Independently unknown sites become explicit
partial model inventories, and functional limitations remain located findings.

## Pinned native annotation contacts

`pin_context_without_selections()` independently checks the view's already
bounded original root-placement inventory. It returns complete empty pin context
**only when there are no original placements**. Otherwise it returns explicitly
incomplete context with one typed issue per original placement and no issued pin
permission. This absence / incomplete read does not interpret file version,
resolve definitions, choose occurrences or qualify a pin. Thus pinless labels /
wires remain usable when the independent power initializer locally refuses an
unreadable version field. Runtime, budget and caller-contract failures must
still propagate; this is not a catch-all fallback after such failures. Child
sheet / other annotation veto context remains independently checked below.

`contacts(annotations, pin_targets, native_pin_context, wire_ordinals,
junction_ordinals)` separately authorizes native incidence. Annotation and pin
targets must be immutable handles issued from the exact same source allocation.
Pin targets must also match the context's original selector and explicit unit /
body-style selection. The context comes from the checked
[`native_pin_context`](schematic-power-source.md) operation. A consumer must
independently prove effective selection and actual admitted model hotspots;
the Source query does not admit a model object. Duplicate / foreign handles or
original wire/junction target selectors are `Contract` failures, even for an
empty annotation request.

Exact coincident propagating pins, annotation anchors, stored wire endpoints and
authored junctions are returned as original selectors. Selected `no_connect`
pins refuse propagation. A true `no_connect` marker has only native
point-map incidence and has no independent interior-wire fallback. An original
junction at the point, or a coincident label's native overlap rule, can insert
passing wires into that same point map before marker incidence. Its model
mapping remains ERC intent; the marker is not permission to introduce an
electrical bridging anchor.

For labels and directive labels, the query checks **all original** scalar wires,
buses and annotation anchors before filtering to retained targets. Under pinned
10.0.5, two or more native hit lines participate in the graph at the label point.
One label can therefore contact multiple crossing / overlapping lines without
an authored junction. A second line omitted from the model still participates
in this Source context. For the one-line fallback, any coincident native pin
(including nonpropagating `PT_NC`), other label or no-connect marker vetoes the
fallback. Bus fallback precedes scalar-wire fallback. Native child-sheet-pin
context is outside this root-only checked profile and produces a local context
refusal; no child file is discovered.

Every original junction independently inserts exact passing wires into its point
map, before label dangling/veto handling and before retained target filtering.
That authority survives even when the junction object is unretained or full
pin context is unavailable. Interior results distinguish `Junction`,
`LabelOverlap` and `LabelFallback` authority; duplicate weaker witnesses do not
create a second attachment result for the same junction-qualified wire.

The Source-owned predicate matches `SCH_LINE::HitTest(point,-1)` and
`TestSegmentHit(...,1)`: **one native IU**, independent of stroke width. It includes
the native integer squared-distance rounding for diagonal segments. It is not
a neutral-model proximity rule. Interior results identify original scalar
segment zero and an exact rational parameter for the clamped projection along
the original native line, plus a `tolerant` flag when the anchor is not exactly
on the closed segment. Consumers map this parameter only through the retained
original-piece trace; they must not run a new coordinate hit test, heal, split
or rebuild carriers.

Missing / malformed full native context, or arithmetic outside the checked
native integer profile, locally refuses interior contacts with a located issue.
Independently qualified exact point contacts survive. This intentionally
conservative profile never treats omitted context as nonexistent. Resource /
contract failures remain fatal and return no partial contact result. Source
malformation issues are also bounded output: `max_contacts` caps the combined
contacts and issues. `max_contact_checks` caps pair / line / veto work before
quadratic input can consume unbounded execution. Original list and byte
preflights still precede every selected source AST allocation.

Pinned native evidence:
[`updateItemConnectivity`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/connection_graph.cpp),
[`UpdateDanglingState`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_label.cpp),
[`SCH_LINE::HitTest`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_line.cpp),
[`TestSegmentHit`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/src/trigo.cpp),
[`GetBusesAndWires`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_screen.cpp),
and [`SEG::SquaredDistance`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/src/geometry/seg.cpp).

Every invocation has source-byte, charged scan-byte and list-form limits. A
constant-state lexer preflight counts **all list forms** before source-span or
selected AST allocation, including quoted heads and unknown wrappers. Source
bytes also bound scalar AST storage; the list ceiling is not a scalar-token
ceiling. `Schematic` errors describe local source content, while `ResourceLimit`
is fatal to the invocation and produces no partial result. Existing IO/runtime
error classes are not downgraded by this surface.

Native references: pinned
[`parseSchText`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp),
[`SCH_LABEL_BASE`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_label.cpp),
[`SCH_NO_CONNECT`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_no_connect.cpp),
and the already governed [native loading policy](schematic-power-source.md).

`no_connect_size_iu` is supplied only for native no-connect records: the pinned
KiCad 10.0.5 `SCH_NO_CONNECT` constructor uses `DEFAULT_NOCONNECT_SIZE = 48`
mil, or 12192 native IU. This qualifies the two-diagonal X geometry about the
actual site, independent of theme/project effective pen width or colour. It
supplies no contact, inferred net, project selection, or native paint defaults.
