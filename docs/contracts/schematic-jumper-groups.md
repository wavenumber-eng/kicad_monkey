# Checked embedded symbol jumper groups

`SchematicPowerSourceView::library_jumper_groups(selected_library_key)` is an
additive Rust-only Source operation. It reads the exact original document held
by `SchematicDocument`, never a caller-mutated `SchematicDefinition`, raw metadata,
external library, project setting or derived connectivity graph. Existing raw
and Python APIs are unchanged. The query supplies no model identity, synthetic
wire, selected mux function, fitted-state policy or compiled netlist.

## Issued facts and correspondence

The optional immutable `SchematicLibraryJumperGroups` receipt borrows the Source
view (its decoded library-name table) and document. Missing selected keys return
`None`. `selected()` and `root()` expose original `SchematicLibrarySource` forms:
names, kind-relative library ordinal and absolute byte range. `groups()` returns
`SchematicJumperGroupRecord` rows in original block/list order. Each row has
`block_ordinal`, `group_ordinal`, exact absolute `source_range`, and a
`Result<SchematicNativeJumperGroup, SourceBundleError>`.

Qualified groups have private data. `raw_members()` retains decoded original
strings, including repetitions. `members()` contains the unique qualified pin
members in first-authored-member order; this is a deterministic readout, not a
claim about native set iteration order. Each immutable `SchematicJumperPin`
exposes its original `SchematicJumperPinSelector` (library/drawing/pin ordinals),
absolute pin `source_range()`, decoded `raw_pin_number()` and loaded native
`number()`. UUIDs and displayed numbers are not unique selectors. Identical,
absent or repeated pin UUIDs never collapse original rows.

Consumers must join the root name/ordinal and drawing/pin selectors to actual
retained model pins. A missing, omitted, ambiguous or differently bound target
does not permit guessed membership. A source-number normalization is explicit:
it is not permission to rewrite a terminal designation or pin label. The
consumer must refuse an unsupported correspondence locally. No query input
accepts a caller-authored pin/member carrier as electrical authority.

## Pinned native meaning and initial profile

Authority is KiCad **10.0.5**, independently of a file's generator version:

- [`parseLibSymbol`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp),
  `jumper_pin_groups` branch 424–455, appends every block to a vector of sets.
  Members require quoted `DSN_STRING` tokens. Exact decoded duplicates collapse;
  group strings are not trimmed, case-folded or space-normalized.
- [`LIB_SYMBOL`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/lib_symbol.cpp)
  copy construction 279–280 copies groups and duplicate-number policy.
  `Flatten` 551–704 starts with the root and does not override its jumper groups
  from derived definitions. Accordingly this operation returns **root** groups;
  derived declarations neither append to nor replace them. Missing parents,
  ambiguous `extends` forms and cycles are content refusals; no parent is guessed.
  The native parent-name `{slash}` replacement is retained, without trimming.
- [`CONNECTION_GRAPH::updateSymbolConnectivity`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/connection_graph.cpp)
  1209–1273 iterates **every** explicit group and all pairs of resolved members.
  [`SCH_SYMBOL::GetPin`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_symbol.cpp)
  1598–1607 chooses the first exact loaded-number match, ignoring missing numbers.
  This initial transcode requires a complete unique original-number lookup;
  missing/ambiguous members are an explicit profile refusal, not a claim that
  native files containing a missing member are inherently invalid.

Actual binding groups require exactly one unit and one body style. Common unit
or style zero is admitted. A second unit/style or unqualified drawing inventory
refuses binding groups rather than selecting the first placement or rewriting
a cached shared copy according to occurrence state. A no-group definition does
not parse its pins or enforce these additional profile restrictions.

Empty groups, singleton groups, and repeated members collapsing to a singleton
are native-valid no-ops. They return `is_noop() == true` and **no issued pin
selectors**, including a singleton name not found in the pin inventory. Empty
blocks emit no rows. No-ops do not require pin/unit/style qualification. They
must not cause a model binding update or be reported as malformed content.

For binding groups, each member must have one checked original pin with known
bare native roles/shape, a supported loaded number and no declared alternates.
NoConnect members and alternate-dependent members are outside this first
definition-only transcode profile. Native's explicit group loop itself has no
pin-role filter; the refusal is conservative and makes no contrary claim.
`SCH_PIN::GetType` and `ConnectionPropagatesTo` in
[`sch_pin.cpp`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/eeschema/sch_pin.cpp)
311–329,1681–1684 show why role/alternate effects cannot be inferred away.
No occurrence pose, alternate selection or geometry is required or invented.

Existing checked native pin-text rules are reused: `SCH_PIN::SetNumber`
643–653 replaces ASCII spaces with underscores, and the existing version-gated
tilde policy remains. This normalization applies to original **pin numbers**;
group strings stay exact. There is no arbitrary punctuation expansion or trim.

## Syntax and decoding boundary

Consumed library/drawing/pin/number/extends/block role keywords must be bare.
Library/drawing/parent names require a native SYMBOL token: bare atoms or quoted
strings, never a bare numeric token. Quoted numeric names remain valid.
The new facet validates native DSN ASCII separators instead of trusting the
broader raw Source lexer. Unicode inside literal strings and source line
comments is retained. Raw getters remain permissive under their own contracts.

Native [`DSNLEXER`](https://gitlab.com/kicad/code/kicad/-/blob/10.0.5/common/dsnlexer.cpp)
decodes escapes into bytes before `FromUTF8`. The generic Source tree decoder
instead constructs Unicode scalars for hex/octal escapes. This facet admits
literal UTF-8 and demonstrated ASCII escapes (`\"`, `\\`, named ASCII control
escapes, and nonzero ASCII hex/octal values). It refuses non-ASCII byte escapes,
NUL, literal line breaks and unqualified escape classes before granting member
authority. In particular `"\xC3\xA9"` must not incorrectly select a literal
`Ã©` pin when native decoding would yield `é`.

The same check applies to original selected/root library names, drawing names,
inheritance-key tokens and pin-number tokens. A generic-decoder alias must never
select a different original definition or pin. An unknown loaded pin
number prevents proof of complete unique lookup and refuses binding groups;
an independently known number with a bad pin role refuses only groups targeting
it. An unsupported group-member string refuses that group while valid siblings
remain. The operation does not repair or replace the global parser/decoder.

## Local content and strict resources

Malformed individual groups yield row-local `Schematic` errors. A structurally
malformed block has one refusal row covering its original block range and
`group_ordinal == 0`; that row grants no group identity or membership. Independent
blocks survive. A missing/unqualified selected root is an outer `Schematic`
refusal because no effective declaration set can be established.

Every non-content failure is outer: resource/contract/runtime failures return
no partial receipt. There is no catch-and-stringify programming fallback.
The existing `SchematicPowerSourceLimits` apply without changed defaults:

- `max_source_bytes`, `max_scan_bytes`, `max_inheritance_depth` bound original
  input, cumulative scans/comparison bytes and inheritance work;
- `max_pin_rows` bounds **combined** groups, member tokens and original pin rows;
  a lexer preflight counts anonymous groups/member tokens before block/group AST
  allocation (ordinary form-count preflight alone is insufficient);
- `max_contacts` also bounds every new member-deduplication and original
  number-candidate comparison, including unsuccessful matches. Unknown-number
  inventory state is computed once, not rescanned per group.

New output vectors/strings use fallible reservations and checked counts. Existing
bounded Source scanning/parsing/native helpers retain their owning behavior.
The original pin inventory is prepared at most once per query and only when a
binding group needs it. No-group/no-op paths do not allocate an expanded graph.

Owning integration target: `schematic_jumper_source` (eleven tests), including
original-selector/raw-projection isolation, inheritance/append/set/no-op cases,
independent content refusals, byte-escape aliases, native whitespace/roles,
multi-unit/no-group fast path and caller-lowered resource controls. Root owns
native execution; documentation of these controls is not a runtime pass claim.
