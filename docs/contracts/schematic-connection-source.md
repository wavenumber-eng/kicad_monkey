# Ordered schematic scalar wire and junction source

`SchematicDocument::connection_sources()` scans the exact source once. Its
borrowed wire/junction records retain original per-kind ordinals, absolute byte
ranges and text, including rows whose individual facts are malformed. Nested
unrelated forms are not sheet records. No rendering, external discovery,
electrical grouping, contact inference or model identity allocation occurs.

Every wire independently exposes checked `uuid`, two native `points`, and
optional `stroke`. Junctions independently expose `uuid`, `at`, optional
`diameter_iu` and optional `color`. A malformed presentation fact cannot erase a
readable position or UUID. Native UUID text is verbatim: absent is `None`, an
authored empty string is `Some("")`, and malformed/duplicate selectors are errors.
Whitespace is not trimmed. A scalar wire requires exactly two direct `xy` forms
inside one `pts`; each point requires exactly two numeric scalars. Extra/nested
values are errors rather than coordinates shifted into another slot.

Coordinates and widths use the existing exact decimal-to-internal-unit reader:
10,000 IU/mm, with its round-to-even conversion and checked integer range.
`SchematicWireStroke` retains optional raw width, type and RGBA. Missing width,
zero and negative values are distinct; this view does not resolve default width
or apply symbol-outline semantics. Native style tokens are `default`, `solid`,
`dash`, `dot`, `dash_dot`, and `dash_dot_dot`, with distinct enum values. An absent
stroke differs from a present empty stroke. RGBA uses integer channels 0–255 and
finite alpha 0–1; all-zero native default color remains an explicit raw color.
Unknown types or invalid shapes/ranges return source errors locally. The stroke
container accepts child forms only; a direct stray scalar is malformed, even
when recognized child settings also exist. Unknown nested forms remain in the
original source and do not supply interpreted stroke facts through this view.

`wire_geometry_index(&[original_wire_ordinal])` builds a read-only geometry index
from a caller-selected subset of these original rows. This lets an importer
exclude model-coordinate overflows before geometric queries, while keeping its
complete original identity table separate. Selectors must be in range and unique;
foreign or duplicate selectors are `Contract` errors, not malformed source rows.
Selected malformed geometry and zero-length wires appear explicitly in
`omissions()` with their original ordinal and typed reason; they create no hidden
segments or joins. Omission and query results use original source order,
independent of caller subset ordering or index partitioning.

`SchematicWireGeometryIndex::containing(point)` returns original wire ordinals
using the existing exact Source segment index and checked integer collinearity.
It adds no tolerance, rounding, snapping or endpoint/interior electrical rule.
Arithmetic errors remain typed errors rather than false containment results.
The operation does not authorize electrical contact: consumers must separately
qualify stored endpoints, authored junctions, active pin electrical eligibility
and other native source rules. An arbitrary point on a segment does not establish
a wire join merely because this geometric query succeeds.

`SchematicDocument::parse_named_for_import_read_only` is an explicit importer
opening boundary returning `SchematicImportRead { document, definition,
carrier_issues }`. It shares the strict structural/root and noncarrier parsing
pass, then recovers only typed scalar-wire and junction content failures from
the existing carrier parser. Each omitted row has kind, original per-kind
ordinal, absolute range and typed error. Other carrier errors, root/path and
structural failures, resource/runtime and programming failures remain fatal.
The retained compact carrier subset and its derived connectivity are incomplete
when issues exist; they are not a complete source connectivity oracle. Consumers
use original row views, not retained subset indexes, for locators and identities,
and report a row issue once by `(kind, ordinal)` when also querying its facts.

The returned document is always read-only, even for fully valid input. Its private
flag survives `Clone`; saving and set/upsert/remove mutations reject before no-op
returns, and private patch commit also checks the guard. Source reading and typed
views remain available. `definition()` retains strict rebuilding behavior and can
fail on recovered input. Strict document constructors, parsed-definition/cache
issuance and replay, bundle parsing and transactional mutation validation are
unchanged. This result has no serialization or cache-packet constructor. A caller
may explicitly hand its source text to a strict constructor, which validates it
again; read-only opening grants no unchecked strict-document conversion.

## Pinned KiCad10.0.5 native-loaded projection

The exact/raw queries above remain unchanged. The separate native-loaded
projection governs how the pinned native parser realizes authored numeric
constituents before contact decisions:

- `native_loaded_wire(ordinal)` retains the complete raw `source` record and
  independently checked native `points` and `width_iu`.
- `native_loaded_junction(ordinal)` retains its raw source and independently
  checked native `at` and optional `diameter_iu`.
- `native_loaded_wire_geometry_index(original_ordinals)` uses the existing exact
  Source segment index on those loaded points. Original-selector validation,
  local malformed/zero omissions and sorted original ordinals follow the raw
  index contract. Native loading may collapse a raw nonzero span; it then appears
  explicitly as a zero-length omission. `containing` expects a point projected
  through this same native policy and still grants no electrical authority.

Native position/diameter conversion follows pinned
[10.0.5 parseInternalUnits](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp):
parse the finite numeric scalar to binary `double`, multiply by10000, clamp to
±(`INT_MAX`×0.7071), then KiROUND/std::llround halfway away from zero. The
operation does not replace that binary path with exact-decimal half-away logic.
Signed ties, neighboring binary values and the native clamp are tested.
`normalized` means the parsed source value differs from its loaded IU/mm value;
`clamped` records the native range clamp separately. Values retain integer IU.
This operation explicitly models the pinned10.0.5 reader, not every native
release's loading implementation. KiCad9's older KiROUND used add/subtract-half
and cast, with different near-half and extreme-width behavior. No new source-file
version-selection policy is introduced by this Source operation.

Wire width follows the distinct native
[STROKE_PARAMS_PARSER](https://gitlab.com/kicad/code/kicad/-/raw/10.0.5/common/stroke_params.cpp)
path: binary scaling, KiROUND, then full int32 bounds, without the smaller screen
clamp. Undefined/nonfinite or out-of-long-long rounding inputs return a local
source error rather than guessing native overflow behavior. Width, diameter and
positions do not silently share different native numeric policies. Native RGBA
and style/default interpretation remain their separate typed source contracts.

`SchematicSymbolSourceView::native_loaded_pose(original_ordinal)` independently
normalizes the original placed position and reads its native quarter-turn/mirror
frame. The pinned native orientation parser casts the parsed finite double to
int before accepting0/90/180/270; any such truncation is reported by the composed
point's normalization flag. Original field order also matters: native `at`
assigns a fresh transform and overwrites an earlier valid `mirror`; a later
`mirror` applies. The projection uses original child ranges for that order and
flags an overwritten frame fact. `native_loaded_library_pin_point(&Sexp)` checks one
original pin AST from the same Source parser, with one `at x y orientation`
form and an integer pin quarter turn. It normalizes that original library point
independently and grants no role, alternate selection or model identity.

`pose.place_library_pin(point)` factors the existing Source terminal pose
operation. Library and placement constituents are loaded separately before
composition; their sum is never rounded as a substitute. It rejects foreign
out-of-loaded-range constituents as `Contract` errors and refuses undefined
int32 composed coordinates locally. Source row/range identity and the raw API,
strict parser/cache/mutation behavior remain intact.

Consumers use loaded geometry to authorize native relations, while retaining
actual model hotspot identities/geometry. A model/source point disagreement
must be located and represented through the governed deliberate attachment
mismatch boundary, or refused locally when that representation is unavailable;
the operation does not authorize moving/rekeying a model pin or silently snapping.
