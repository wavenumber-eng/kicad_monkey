# Checked native power and pin contacts

The additive, definition-only `library_jumper_groups` operation has its own
[checked jumper-groups contract](schematic-jumper-groups.md). It reuses this
view's original-source selection, native pin helpers and limits; it does not
change existing power/contact behavior or the raw symbol carriers.

## Complete native pin context for later annotation contacts

`native_pin_context(&[(original_placement_ordinal, selection)])` issues an
immutable context from the same checked inventory/root/selected-pin rules as
`placement_pins`. Selections are explicit source-read requests, not a native
occurrence resolver. A consumer must independently prove that supplied selections
equal its existing `effective_symbol_base` result. Repeated/foreign selectors and
out-of-inventory selections remain caller `Contract` failures.

All active checked pins participate, including selected `no_connect` pins. Those
pins refuse electrical propagation but can still be native dangling-end context
for a label. Missing selection requests, locally unreadable definitions and
malformed native pins produce typed issues and private `is_complete() == false`;
an omitted placement is never silently asserted nonexistent. This token supplies
context only, and does not make a pin a model hotspot or admit any attachment.
One aggregate scan and output-row budget covers all requested placements.
Resource/runtime/contract failures return no partial context.

Pinned native evidence: `SCH_SYMBOL::GetEndPoints` in
[`sch_symbol.cpp`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_symbol.cpp)
emits selected `PIN_END` entries with the unit filter and without filtering
`PT_NC`; `SCH_PIN::ConnectionPropagatesTo` in
[`sch_pin.cpp`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_pin.cpp)
refuses `PT_NC` propagation. `TestDanglingEnds` follows graph point-map construction
before restoring the occurrence's selected unit in
[`connection_graph.cpp`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/connection_graph.cpp).

`SchematicDocument::power_sources(SchematicPowerSourceLimits)` is an additive,
borrowed Rust Source read surface. It retains exact owned source, uses existing
embedded-definition selection, opens no adjacent library/project, and changes
neither saved source nor existing compact connectivity, netlist, compilation or
rendering APIs. Native authority is KiCad10.0.5. It issues no model identity,
model reference, annotation or evaluated net name.

`parent_power(original_placement_ordinal)` reads only the selected embedded
definition and its checked root flag. The result retains the original placement
form and exact selected/root library names. This uses the same bounded root walk
and flag grammar as `placement_pins`; it does not require a readable placement
pose, selected unit/style, pin or artwork. It lets a consumer defer a source
power symbol before admitting physical components even when a later electrical
or presentation read is refused. Out-of-range placements return `None`; missing
or unqualified roots remain content failures. Classification supplies no pin,
position, name or contact permission, and consumers must not invent those facts
from a successful parent read. All source, scan, selected-record and inheritance
limits still apply.

`selection_inventory(original_placement_ordinal)` qualifies native effective
unit/style requests before `placement_pins` is called. Its `admits(selection)`
uses exactly that operation's existing domain: positive unit/style counts from
root drawing headers (including common zero headers), at least one unit/style,
and declared native body-style inventory. Those native counts are contiguous;
a sparse drawing set does not remove a numbered unit/style from the domain.
The shared checked drawing-header and body-style readers are reused; malformed
headers remain `Schematic` refusals and all root/scan/row/resource gates apply.
An out-of-range placement returns `None`. Invalid native requests such as unit0,
unit99 or style99 can thus be reported by a consumer without making a caller
contract violation. The original `placement_pins` caller `Contract` behavior is
unchanged. Inventory grants selection proof only, never pin, pose, name, artwork
or contact authority; unreadable pins still require independent qualification.

`placement_pins(original_placement_ordinal, SchematicPowerPinSelection)` reads
the actual selected definition and its root. The request supplies a positive
existing unit and body style. **Active means selected under that explicit read
request.** This is not another occurrence resolver: importers must prove the
request equals their existing `effective_symbol_base` result for the same
project/path/legacy context and match each original pin to the actual admitted
copy, selected presentation and hotspot. Common unit/style zero rows apply to
every selection. Inventory includes root drawing maxima and declared body
styles. Out-of-range placements return `None`; invalid selections are `Contract`.

Results retain selected/root names, the original placement form and active pin
records. `SchematicNativePinSelector` contains original placement, root library,
child drawing and pin ordinals. These are kind-relative source selectors, never
invented UUIDs. Absolute pin ranges address the exact document. UUID and number
are independent `Result<Option<String>>` facts: absent, authored empty and
malformed remain distinct. Identity spelling is never normalized; duplicate
UUIDs/numbers do not collapse rows. An unreadable UUID does not erase valid
role/position facts. The existing `placed_pins` operation retains all raw placed
pin rows, including inactive records; snapshots do not authorize contacts.

A checked pin issues an immutable `SchematicNativePowerPin` handle. Private
Source buffer/context/facts cannot be fabricated by editing a public carrier.
Accessors expose its selector/facts for matching. Handles are ephemeral,
nonsaved and nonserializable. Cloning retains the same context; identical text
in another owned document is foreign.

## Power and selected electrical facts

Parent kind is `Ordinary`, `Global` or `Local`, from the actual root. Bare
`(power)` means global; the pinned reader also accepts global/local suffixes.
Library-name prefixes, references, footprints and BOM flags are not authority.
Contradictory derived power flags are refused under this checked profile.
Missing roots, cycles, ambiguous flags and unsupported grammar never guess scope.

Selected type comes from the original library pin and checked placed alternate
rows. Empty/base-name selection keeps the primary role. A selected alternate
must match one unambiguous original pin/row. Number ambiguity also considers
other units of the selected style because native `UpdatePins` retains all units.
Matching/counting uses separate native-normalized library number keys (spaces
become underscores, pre20250318 tilde becomes empty), while `record.number`
retains exact source spelling and placed number selectors stay raw. This prevents
a selected no-connect alternate from disappearing behind a spelling difference.
Missing, malformed or ambiguous selected alternates refuse locally rather than
guessing native repair. Unselected alternates supply no selected role facts.
Only `NoConnect` blocks propagation; `Free` remains distinct. Visibility does
not remove an otherwise propagating passive/output pin.

| Selected pin / parent | Pin power kind | Name authority |
| --- | --- | --- |
| power_in / global parent | Global | effective symbol Value |
| power_in / local parent, visible or hidden | Local | effective symbol Value |
| hidden power_in / ordinary parent | Global | normalized library base name |
| every other selected type | Ordinary | None |

`SchematicPowerNameSource::SymbolValue` identifies authority only: effective
Value must come from the same Source occurrence resolver. `LibraryPinName` is
separately native normalized; original text remains unchanged. Native name
spaces become underscores; the pre20250318 tilde-empty transition is explicit.
Tilde names/numbers without a readable version refuse locally. Pre20210606
nontrivial tilde names/numbers require native legacy overbar conversion and are
locally refused under this profile; no unqualified converted name is published.
A selected alternate's
name never replaces the hidden legacy base-name authority.

A flagged parent with a `PowerOutput` pin has ordinary pin power kind and no
name authority. These are the facts needed for a PWR_FLAG assertion, including
`custom_pads_test:PWR_FLAG`; it is not an ERC waiver. An ordinary regulator's
output retains an ordinary parent. This API chooses neither one's model form.

Positions reuse native-loaded library points and placed poses: constituents
normalize independently before composition, retaining normalization/clamp flags.
The true pin point can differ from the artwork origin. Model geometry supplies
no permission or snapping.

## Retained-subset contact authority

`contacts(issued_pin_handles, original_wire_ordinals, original_junction_ordinals)`
qualifies only the caller's retained subset. Selectors must be unique/in range.
Handles must belong to this exact owned source and cannot mix effective
selections for one placement. Foreign/duplicate/inconsistent requests are
`Contract` errors. Typed original targets are:

- `WireEndpoint { wire_ordinal, vertex }` for a stored endpoint;
- `Junction { junction_ordinal }` for an explicit junction at that point;
- `Pin(selector)` for direct coincident propagating pairs, once in canonical order.

No unsplit-wire-interior, bare-crossing or proximity inference occurs. An
explicit junction can target its existing retained Stage3 node; that stage
separately realizes junction/passing-wire incidence. No wire splitting,
rebuilding, healing or advisory metadata is added. Relation order is independent
of subset order. Consumers resolve targets through a typed original-to-retained
trace and check actual model admission before attaching.

Malformed selected wire/junction geometry yields a typed issue with original
ordinal/range; valid sibling relations survive. Native zero-length wires are
explicit omissions. UUID/stroke/appearance do not decide contact. Omitted rows
create no hidden relation. Contract/resource failures return no partial result.

Limits are invocation policy, not saved CAD constraints: defaults32MiB source,
64MiB charged selected-text scans per call,100000 indexed/selected/pin rows
or list forms inside one selected record,128 inheritance levels and
1000000 output contacts. Numeric constituents retain their existing checked
ranges. Checked budget failures use `ResourceLimit`; content refusals use
`Schematic`; caller misuse uses `Contract`. Dense output refuses before adding
another relation. A constant-state lexer preflight enforces row ceilings before
structural span vectors allocate, including duplicate raw rows. Initialization
counts all symbol candidates at both indexed depths before path filtering;
quoted list heads count conservatively before any head text is decoded, so
unknown wrappers and alternate quoted spelling cannot bypass the row ceiling.
Initialization charges its preflight, root-version queries and both existing source-view scans;
the source-byte ceiling and scan ceiling are independent. Focused query budgets
charge each selected structural preflight/scan. Selected placement and connection
records receive an all-list-form preflight before eager existing readers run;
their scans are conservatively charged in advance. Selected pin/header ASTs
also receive an all-form preflight before tree allocation. Borrowed raw connection
forms expose no new facts or permission and leave existing record behavior intact.
Runtime/ABI/I/O failures are never
reclassified as content.

The focused suite is `tests/schematic_power_source.rs`. It checks parent/role
classification, custom PWR_FLAG, root/row ownership, UUID sibling recovery,
explicit selections, native loading, exact contacts, NC/free, malformed-source
omissions, budgets and version policy. It does not claim a fresh executable oracle.

KiCad9.0.6 accepts bare `(power)` only; suffixes are a KiCad10 reader feature.
The pinned10 reader does not gate these tokens on saved header version, so this
API adds no fabricated old-header rejection. Both use normal stored pin/endpoint
incidence. Native9 lacks10.0.5's explicit passing-wire block for unsplit junctions;
identical junction/numeric behavior across releases is not claimed.

Native authority:

- [10.0.5 pin power/name rules](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/sch_pin.cpp)
- [10.0.5 root options](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/lib_symbol.cpp)
- [10.0.5 parser](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp)
- [10.0.5 UpdatePins](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/sch_symbol.cpp)
- [10.0.5 incidence](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/connection_graph.cpp)
- [9.0.6 parser](https://gitlab.com/kicad/code/kicad/-/raw/9.0.6/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp)
- [9.0.6 incidence](https://gitlab.com/kicad/code/kicad/-/raw/9.0.6/eeschema/connection_graph.cpp)
