# Standalone footprint custom-property source acquisition

Date-version remains `2026.10.5`.

Python exports `resolve_standalone_footprint_parameters(KiCadFootprint)` and
`is_standalone_footprint_custom_property(name, *, file_version)`. Native
`FootprintView::custom_parameters()` returns the same exact string map; the
crate exports `is_standalone_footprint_custom_property(name, file_version)` for
source/target representability checks. These are source operations over existing
records, with no new source contract token or serialized carrier.

Acquisition preserves exact spelling, case, surrounding spaces and empty values.
KiCad reuses an existing field by exact name, so the last declaration supplies
the current custom value. Scalar and graphical properties have the same source
ownership classification; graphical appearance does not invent library ownership
for board occurrences. Python accepts only the actual standalone source class
and validates source order/snapshot before reading values.

`Reference`, `Value`, `Description`, `Datasheet` and retired `Footprint` are
standard fields, rather than user attributes. `ki_fp_filters` is always a
reserved source field. Before file version `20230620`, `ki_keywords`,
`ki_locked`, `ki_description`, `Sheetfile`, `Sheet file`, `Sheetname` and
`Sheet name` are system metadata; at newer versions they follow the parser's
ordinary custom-field path. There is no generic reserved-prefix classifier.

An empty property collection and a collection containing only exact all-version
standard/reserved names need no guessed version. Other acquisition needs a
positive version from the original source. Missing/zero source version is an
explicit capability outcome, not permission to trust a default-filled DTO.
Stale or changed acquired source facts remain fatal. The pure name classifier
always requires an explicit positive source/target version.

These rules follow pinned KiCad source
[`caf7377e9cb6fa1535ec3596dcb8c99bf44a996e` PCB_FIELD::IsMandatory](https://raw.githubusercontent.com/KiCad/kicad-source-mirror/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_field.cpp#L170)
and [property parsing](https://raw.githubusercontent.com/KiCad/kicad-source-mirror/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L4776).
No Description-to-Comment binding change, component-value inheritance, text
defaulting or source-version migration is introduced.
