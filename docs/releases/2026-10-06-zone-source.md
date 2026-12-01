# Zone Source facts — 2026.10.6

Development snapshot for 2026-10-06.

Parsed keepouts follow KiCad defaults: omitted pads and footprints remain
allowed; tracks, vias and copper pours remain denied. Constructed records keep
their existing defaults.

Placement records retain explicit `enabled` presence. Every declaration uses
strict unquoted yes/no grammar, and valid later declarations and selectors
replace earlier values in Source order. Source writeback preserves absence and
exact selector strings. Ambiguous or malformed placement cannot silently become
an explicitly disabled rule area.

The rules follow pinned KiCad
`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`,
`PCB_IO_KICAD_SEXPR_PARSER::parseZONE`.

Both Source readers validate every keepout restriction as an unquoted
allowed/not_allowed atom and apply valid updates in authored order. Repeated
keepout stanzas reset omitted pads/footprints to the pinned defaults; repeated
placement stanzas explicitly refuse unqualified history instead of silently
selecting a first stanza.

Zone records retain optional connect_pads mode and finite clearance updates.
Absent mode remains absent, including after writeback; no/yes/thru_hole_only
and clearance declarations follow Source order. Filled polygon island values
use the local maybe-absent boolean grammar, preserving explicit false. Unknown,
quoted, extra-arity and repeated unqualified island forms refuse acquisition.

The native AuthoredZone fragment emitter accepts explicit actual layer/net
catalogues and delegates to existing Source field, identity, finite-coordinate
and resource-limit validation. It proves local references and zone emission;
other board families and complete source identity closure remain the caller's
responsibility.

The Source board-text fragment emitter also requires an explicit actual layer
catalogue and keeps current cache, field, identity and limit validation. The
bounded knockout inverse recovers glyph/counter contours only from a unique
background rectangle proven by the current Source margin. It reuses the
forward knockout operation and first checks exact ordered integer regions.
If only the whole-region sequence differs, it accepts the same exact complete
regions with the same multiplicity. Each outer remains bound to its ordered
holes, and native glyph grouping stays valid; coordinates, hole membership and
hole order must still match. Malformed, ambiguous or stale style/background
inputs refuse. This inverse-only rule does not reorder retained canonical
arrays, regenerate a font, add cache authority, refresh a receipt, or retain a
new archive field.
