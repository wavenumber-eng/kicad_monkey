# Board text lock acquisition

The Python board-text reader and native public board-text/graphic readers now
read the actual text value after an optional leading legacy bare `locked`
token. A quoted literal `"locked"` remains the text value. Child lock declarations
update the same editing state in authored order; malformed boolean leaves,
extra values, empty text lock clauses and misplaced bare flags explicitly fail.

This follows the pinned KiCad `parsePCB_TEXT` leading-token handling and
`parsePCB_TEXT_effects` lock branch at
[caf7377](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp#L3529).
The change adds no canonical fields and does not alter unrelated optional
boolean decoders. Original Source rows remain unchanged. Source lock acquisition
and actual Cruncher SVG literal/pose output are tested together. Python's legacy
text authoring serializer does not gain a mutable lock field in this reader slice.
