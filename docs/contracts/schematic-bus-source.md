# Checked standalone schematic bus source

## Authored objects without electrical qualification

`SchematicDocument::authored_bus_sources(limits)` and
`authored_bus_sources_with_pin_context(limits, context)` issue the same owned,
bounded original-row receipt with a separate `authored_groups()` inventory.
These operations **do not call the vector parser**, expand members, require a
naming driver, compare ranges, or use `max_vector_width` as a drawing gate.
Their label facts retain loaded Unicode text exactly, including an empty name,
contextual expressions, groups, unsupported syntax and enormous written ranges.
`groups()` and `member_name_links()` remain empty in this authored mode; the
optional per-label `vector` fact is absent. No unknown width is fabricated.

Each authored physical group lists original bus selectors, independently
qualified label selectors and native contact sites. Stored endpoints, explicit
junctions, label incidence, scalar pin context and graphical entry veto checks
retain the authority and limitations documented below. Unknown contacts do not
authorize healing. A failure to qualify a label or electrical context does not
erase independently checked bus geometry, identity or stroke. Consumers retain
an authored bus kind and separate naming objects; they must not substitute a
generic graphic or use an absent vector as permission to scalarize a bus.

The existing `standalone_bus_sources` operations below remain optional
electrical-profile queries. An authored importer or painter must not call them
as a prerequisite to publishing or drawing a source object. Resource limits for
authored scans, record workspace and contact work still propagate as fatal
`ResourceLimit`; unsupported name grammar is not such a failure.

`SchematicDocument::standalone_bus_sources(SchematicBusSourceLimits)` is an
additive, bounded, read-only Source facet. The owning document must already have
passed its existing opener. This operation does not change that opener, compact
parser, public `parse_schematic_bus_vector`, bundle policy, legacy `BusBuilder`,
netlist naming, project loading or model semantics. It opens no child or project
file. The native behavior qualified here is pinned to KiCad **10.0.5**.

`standalone_bus_sources_with_pin_context(limits, context)` additionally accepts
the checked [`SchematicNativePinContext`](schematic-power-source.md) issued for
this exact document allocation. A foreign context is a fatal `Contract` failure,
including for empty input. Context selections remain the caller's existing
effective-occurrence responsibility. With original placements but no complete
context, electrical bus groups are locally refused; their rows and drawings
remain available. Root child sheets similarly leave native sheet-pin context
unqualified; this operation never discovers their files.

The returned `SchematicStandaloneBusSource` is opaque, immutable and cannot be
constructed by consumers. `belongs_to(document)` checks allocation ownership,
not equal source text. Consumers must retain that check and independently prove
that each target model object was actually admitted. Cloning an exposed fact
does not turn it into a new source permission or a model reference.

## Original records and independent facts

The root inventory includes buses, bus entries, scalar wires, junctions, local /
global / hierarchical labels, directive labels, early `netclass_flag` anchors,
no-connect markers, aliases, child sheets and placed symbols. Selectors are typed
family-relative original ordinals, including malformed, repeated and keyless
rows. Each row retains its exact source form and absolute byte range. UUIDs are
independently decoded verbatim: they are never normalized, used to merge rows or
invented for an alias declaration. The facet allocates no model identities.

UUID, geometry, authored stroke, literal label and explicit native GetBus-radius
results remain independent. A malformed paint or UUID field does not erase valid
geometry or sibling records. Only local `Schematic` content failures become row
results / located findings. Resource, caller-contract, runtime and programming
failures are not reclassified as content. The Source-owned selector and range,
rather than a free-form message, identify a finding's original row.

Geometry uses the existing native binary-double numeric loader: screen-bound
clamp followed by native rounding, with normalization and clamping flags.
Entries retain their original loaded position and position-plus-size endpoint,
including negative size directions. Missing position defaults to the native
origin; missing entry size defaults to native 2.54mm on each axis. Checked int32
endpoint-addition overflow is a local profile refusal. Line geometry requires
exactly two original bare `xy` roles. Quoted structural roles and competing
fields are outside this checked profile. Raw stroke remains authored data;
there is no inferred netclass/default drawing policy.

## Explicit authored alias declarations

`SchematicDocument::bus_alias_declarations(SchematicBusSourceLimits)` is a
separate, immutable original-input inventory. It selects only actual root
`bus_alias` declarations from the supplied document allocation and opens no
project, child, alias table or external file. `belongs_to(document)` checks
allocation ownership; consumers must check it before using the records.
Original kind-relative alias selectors, malformed slots, exact source forms
and absolute byte ranges survive. Neither a UUID nor geometry/style is invented.

Each record independently checks its raw decoded declaration name and ordered
decoded `member_expressions`. Whitespace, empty names/members, repeated members,
duplicate/conflicting declarations, contextual/huge-range expressions and
references participating in cycles remain exactly authored. There is no trim,
normalization, deduplication, grammar/member expansion or effective winner.
Inline bus names never synthesize a declaration. This storage query deliberately
retains decoded input spelling rather than applying native pre20210621 overbar
conversion. An original sheet container is storage ownership, not a claim of
sheet-local effective alias lookup; later compilation needs explicitly supplied
namespace/project context.

The checked structural profile follows native10.0.5 `parseBusAlias`: a bare
`bus_alias` role, authored name scalar, exactly one bare `members` form with
ordered string/atom expressions, and no competing/trailing fields. Unknown or
malformed member structure is a local `Schematic` facet refusal; the independently
readable name and sibling declarations survive. The reader does not pretend a
nested list is a decoded member string or invent a missing name. Runtime,
resource and caller failures propagate rather than becoming malformed content.

Source byte/list/depth limits are checked before span/AST allocation. A streaming
root-form pass conservatively precharges row workspace before structural spans;
selected token counts precharge AST/decoded-member workspace and work before
allocation. `max_expanded_slots` is reused as this bounded workspace/storage cap;
it does not expand declarations. `max_vector_width` is not a declaration gate.
Source and selected-form reads consume scan/work budgets, and result allocations
use checked reserve. These facts grant zero contact, compiled membership or
name-join authority. Actual adapter consumers must use governing model admission
and retain an exact original-selector-to-admitted-owner trace; no source-key row
may label an ordinal/derived model ID as a nonexistent native alias UUID.

The declaration controls live in the existing `schematic_bus_source` Rust
integration file (`kicad-monkey-core/tests/schematic_bus_source.rs`), run with
`cargo test -p kicad-monkey-core --test schematic_bus_source`.

## Fixed-vector profile

The first profile supports literal, plain fixed vectors with a nonempty ASCII
alphanumeric / `_ - + . /` prefix and two nonnegative decimal int32 bounds.
Authored first/last bounds stay distinct from ascending low/high member order.
The width is checked without allocating member strings. Native equal bounds
are not a vector; this does not restrict another model's authored width-one
vectors. Empty prefixes, native suffix forms, formatting, contextual text,
grouped / nested buses and aliases are explicit profile frontiers, not claims
that KiCad files or its broader vector grammar are invalid.

Every admitted physical group has a fixed width established by original vector
label providers. Providers must have identical prefix and normalized bounds;
opposite authored range directions may agree. An unlabelled bus never acquires
an invented width. Orphan vector labels, conflicting providers, mixed scalar /
bus contacts and incomplete native context produce located findings rather than
an apparently complete electrical group. Alias declarations are reported even
when an unrelated plain-vector group remains readable.

Bus stored endpoints join only at the same loaded coordinate. An endpoint on
another line's interior does not itself heal or split that line. Original
junctions authorize exact passing segments. Labels use the native one-IU
`SCH_LINE::HitTest(point,-1)` overlap rule; multiple hit lines can join without
a drawn junction. Single-line fallback checks the original native pin and
coincident annotation veto context. Directive anchors participate in that
context but are not invented vector-name providers. This first profile refuses
their bus incidence instead of inventing directive semantics.

Each contact retains its original selector, native point, original segment
parameter, endpoint identity when exact, authority and tolerance flag. A
tolerant contact is not permission to snap authored geometry. A consumer must
map the incidence through its governed connection operations.

## Junctions and graphical bus entries

Junction classification precedes downstream scalar admission. `Scalar` is
issued only after native GetBus absence is proved. Exact bus junctions can
authorize bus incidence; mixed, near-only or unresolved contexts are
`Unqualified`. An unreadable original bus cannot silently become an absent bus.

GetBus differs from label overlap: native `SCH_SCREEN::GetLine` uses minimum
accuracy one, and `SCH_LINE::HitTest` adds half the effective pen width for
nonnegative accuracy. The facet derives that radius only from an explicit
positive native-loaded source width. Missing / zero / negative widths leave
effective settings unresolved. A stored bus endpoint proves GetBus existence
independently of width. No native RTree candidate ordering, scene default or
project netclass is guessed. For missing/zero source widths, this raw standalone
operation additionally uses the fresh native-default, nonnegative effective-pen
profile: an exact centerline proves GetBus presence with no numerical default.
This does not qualify arbitrary project width overrides (native setters can
accept negative values), near hits, absence or candidate choice. Unknown settings
may therefore conservatively leave a distant junction unqualified.

Entry artwork is independent of electrical group admission. Valid native
endpoints remain available even for an unlabelled / omitted bus group. There
is no electrical tap, selected member, scalarization or fabricated short.
`NativeBusVeto { endpoint }` proves only that GetBus succeeds at that endpoint:
native `bus_connection_ok` prevents the entry from bridging scalar conductors
through that end. It does not identify the arbitrary chosen GetBus candidate.
`bus_line_witnesses` lists original one-IU line hits, not the stroke-aware
GetBus candidate inventory. `ElectricallyInert` proves, from complete original
point-map context, that there are not scalar occupants at both entry endpoints;
possible bus vetoes cannot create a scalar bridge. Occupancy includes original
wire endpoints, pins, annotation anchors and junction/no-connect points.

When neither proof succeeds, artwork still survives with
`UnqualifiedConnectivity` and a located finding. In particular a bus entry
between two scalar endpoint populations can propagate a scalar short natively;
drawing it as an ordinary graphic must not claim that connectivity was imported.
Malformed stroke remains an independent row refusal for the eventual painter.

`member_name_links` separately proves canonical ascending member matches to
original literal scalar local/global/hierarchical label names on the same sheet.
Labels can be remote, coexist with stronger labels, appear without an entry,
or match repeated bus groups. The link contains provider selector, scalar-label
selector and index, never an entry selector. It supplies neither final exported
names, project paths, weak ordinary pin names nor cross-sheet connectivity.

## Resource boundaries and ownership

Defaults are 32MiB original source, 64MiB charged scans, 100,000 original list
forms, depth 256, vector width 4096, 1,000,000 aggregate expanded slots and
10,000,000 work units. Width 4096 is this caller profile's allocation limit,
not KiCad format validity. Callers can lower limits. Source/list/depth checks
precede span/AST allocation; conservative per-row workspace is charged before
record / line / union / map allocation. Pin duplication is charged before
collection. Contact clones, provider membership, group-width products and
member-name links are charged before proportional allocation; names are checked
before any per-member expansion. Aggregate work covers scans, candidate tests,
union hops and label-name bytes. Overflow or exhaustion is fatal
`ResourceLimit`, never a local malformed-object warning. This does not replace
the consumer's final whole-sheet vector compilation budget.

Owning tests: `src/rs/kicad-monkey-core/tests/schematic_bus_source.rs`. They use
the public native-byte document entry point, small original synthetics and
existing checked pin selection, with no external file loading or legacy bus
builder oracle.

Pinned native references:

- [`CONNECTION_GRAPH::updateItemConnectivity`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/connection_graph.cpp#L1330),
  including point maps, label overlap, junction insertion and entry bus veto.
- [`SCH_SCREEN::GetLine`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_screen.cpp#L1302)
  and [`SCH_LINE::HitTest`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_line.cpp#L817).
- [`TestSegmentHit`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/src/trigo.cpp#L175).
- [`ParseBusVector`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/project/net_settings.cpp#L1085)
  and [`SCH_CONNECTION::ConfigureFromLabel`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_connection.cpp#L140).
- [`same-sheet strong driver matching`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/connection_graph.cpp#L2105).
