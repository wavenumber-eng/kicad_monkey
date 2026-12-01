# Ordered schematic symbol source

`SchematicDocument::symbol_sources()` scans the owned source once and returns a
borrowed `SchematicSymbolSourceView`. Exact placed/library forms retain absolute
byte ranges and ordinals among their sibling record kind. They are source
selectors, not native IDs or model references. The view opens no additional file.

Selected embedded definitions use `lib_name` before `lib_id`, with exact authored
names before basename aliases. Definition text is returned before inheritance
flattening. Names, bodies, fields and pins must not be recovered from rendering.
Native numeric `lib_id` tokens are accepted with their original lexical spelling
(for example `001` or `1e3`). Malformed or ambiguous authored selectors return
local errors rather than becoming an absent library or optional pin selector.
`library_symbol_source_for_key` exposes that same indexed source lookup for an
authored inheritance selector. Exact authored names win over basename aliases;
duplicate exact names retain the first source row. It returns the original form,
name, ordinal and range without extracting, flattening or rewriting identities.

Placed fields expose native schematic-grid positions, authored angles, existing
`KiCadTextEffects`, visibility/private/show-name flags, key and value. Their
coordinates remain in the source sheet frame; owner-local conversion is a
consumer operation. Each field result carries its ordinal/range independently,
so one malformed display does not discard neighboring fields. Effects ranges
are also absolute document ranges. Visibility reflects hide flags, not a claim
that every private or zero-size field is drawn in every editing context.

`SchematicPlacedField::effective_frame` supplies a checked geometry-only field
frame for a native quarter-turn/mirrored parent and authored 0/90 text. It follows
KiCad 9/10 `SCH_FIELD::GetDrawRotation` and the alignment vectors of
`GetBoundingBox`: a 90/270 parent toggles horizontal/vertical readable axes;
horizontal/vertical flip flags describe the transformed text box's alignment.
Native text angle +90 reads upward (SVG projection -90). Native field glyphs
remain unmirrored. This operation measures no fonts, changes no position,
publishes no drawing and promises no downstream glyph-composition behavior.
Unsupported parent/field axes or mirror selectors return a local source error.

## Explicit placed-field native text size

`view.placed_fields_with_native_text_size(placed_ordinal)` adds an independent
`text_size` facet beside each original `SchematicFieldRecord`. Ordinals, absolute
property ranges and the raw `field` projection are retained. It reads the immutable
original property syntax, never a caller-mutated `SchematicPlacedField` or rendering
metadata. The existing `placed_fields` API and source bytes are unchanged. An absent
placement returns an empty vector, as with `placed_fields`.

The disclosed loading profile is **KiCad10.0.5**. Bare `property`/`effects`/`font`/
`size` roles and exactly two native NUMBER arguments authorize an explicit size.
All effects/font/size assignments replay in original order: the last actual size
wins, and a later effects/font block without size leaves it unchanged. Every
earlier assignment is checked, so a later valid size cannot hide invalid syntax.
No explicit size returns `Ok(None)`; no settings-free constructor size is inferred.
`SCH_FIELD` can inherit the parent's schematic default text size.

Stored arguments are height then width. Native `parseDouble` uses `NeedNUMBER`
and `fast_float::from_chars(skip_white_space|general)`: quoted numbers and a leading
plus are refused; an exponent's own plus is valid. The new facet checks original
numeric token kinds, finite binary64 conversion and nonzero decimal underflow to
zero. Overflow/underflow failures never become a fabricated zero. Raw metadata's
more permissive numeric decoding remains unchanged and supplies no authority for
these native facts.

Native DSN separators are ASCII space, tab, LF, CR and NUL. The broader Source
lexer's VT/FF and Unicode whitespace gaps do not authorize native token boundaries.
Quoted Unicode values and skipped line-comment text remain unchanged; this is a
new-facet check, not a restriction on the raw lexer or unrelated Unicode content.

Each explicit binary64 value uses the owning `schematic_native_load::loaded_number`
arithmetic: multiply by10000IU/mm, clamp to the schematic screen bound
`+/- (INT_MAX*0.7071)`, then round ties away from zero. Native field
`SetTextSize(enforceMin=true)` subsequently clamps each axis to10..2500000IU,
equivalently1000..250000000nm at100nm/IU. Returned `width_iu`/`height_iu`,
`coordinate_clamped`, `safety_clamped` and `normalized` describe the final explicit
assignment. They do not change glyph family, pen, position, angle, hidden/private
state, content or parameter identity, or qualify any other raw effect.

Malformed selected size content is a row-local `Schematic` facet failure; other
rows remain queryable. Concrete resource/contract failures escape the whole query,
including source-parser resource errors. Source scans are per placement/property,
not a repeated full-placement scan per field. The new result storage is fallibly
reserved; this adds no global reader strictness or source work-cap policy.

Primary authority, all at tag10.0.5:

- [parser](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp): `parseSchField`, `parseEDA_TEXT`, `parseInternalUnits`;
  [declaration](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.h): minimum enforcement defaults true.
- [EDA_TEXT implementation](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/eda_text.cpp): `SetTextSize` (unity plotting scale exception is outside ordinary fields);
  [constants](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/include/eda_text.h): `TEXT_MIN_SIZE_MM`/`TEXT_MAX_SIZE_MM`.
- [field constructor](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_field.cpp): parent settings can replace the initial size;
  [units](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/include/base_units.h): `SCH_IU_PER_MM` and `mmToIU`;
  [rounding](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/libs/kimath/include/math/util.h): `KiROUND`.
- [native decimal conversion](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/dsnlexer.cpp): `parseDouble`;
  [fast_float grammar](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/thirdparty/fast_float/include/fast_float/ascii_number.h) and
  [conversion range](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/thirdparty/fast_float/include/fast_float/parse_number.h).

This additive Rust Source query changes no Python/raw reader behavior and makes no
cross-version or native font/pixel-parity claim. Owning Rust integration controls
use independent native syntax, arithmetic constants and source-preservation facts.

Placed pins remain ordered individual records, including duplicate numbers,
duplicate or absent UUIDs, inactive-unit/style pins and unmatched records. No
number-to-UUID map or matching authority is implied. Native KiCad consumes
distinct raw pin records by number when updating library pins; typed matching
and authored-versus-generated identity handling belong to a separate operation.
Each `SchematicPinRecord` also has independent `uuid` and `number` projections,
each a `Result<Option<String>, SourceBundleError>`. A missing selector is
`Ok(None)`, an authored empty string is `Ok(Some(""))`, and malformed, ambiguous or
nontext authored data is `Err`. UUID spelling is never normalized. A malformed
number or alternate cannot erase a separately readable UUID, and a bad UUID does
not erase its number. No missing/unreadable number becomes a fabricated empty
string. Number validation requires one leading string/atom selector; extra or
late scalars are malformed. The existing aggregate `pin` projection retains its
compatibility behavior, which may be more permissive than that checked number
selector. Consumers choose the independent facts for partial-record recovery;
the source view never invents a match or model identity.

`SchematicDefinition::effective_symbol_base` resolves one existing placed record
using the existing modern project/path and legacy reference/unit selection.
Omitted addresses use native root defaults (`/{root UUID}`, `/`). Callers may
explicitly supply occurrence addresses; adjacent project/sheet discovery never
occurs. An ambiguous record returns an error locally, leaving other ordinals
queryable. Out-of-range queries return `None`.

Modern `body_style` and legacy `convert` are source-order aliases: the last
authored declaration supplies the effective style. This follows KiCad 10.0.5's
`parseSYMBOL` calls to `SetBodyStyle`.

This API selects only the base design. Named assembly variants remain available
in the parsed source but are not projected by this operation. In particular,
historical variant `in_bom` inversion before file version 20260306 is not treated
as an ordinary positive boolean by this base-only API. A later named-variant
operation must qualify that version boundary before exposing effective values.
