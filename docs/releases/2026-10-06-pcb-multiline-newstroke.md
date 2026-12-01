# PCB multiline Newstroke

Development snapshot for 2026-10-06; package version remains 2026.10.6.

The public Rust `realize_newstroke_multiline_a0` operation accepts the existing
Newstroke request and limits and returns the existing output. It splits literal
newlines into ordered lines, including empty and trailing lines, and delegates
glyph geometry and style to the existing engine. The existing
`realize_newstroke_a0` single-line behavior is unchanged.

PCB baseline placement follows pinned KiCad integer board units, vertical
justification and rotation. Interline pitch uses the stroke font's 1.68 metric
and 0.9583 legacy adjustment. Tab stops use four base-width columns and restart
their column counter at each actual markup run. Text bytes, markup nodes,
polylines and points share cumulative ceilings across the entire block.
The primary authority is KiCad
[`EDA_TEXT::GetLinePositions`](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/common/eda_text.cpp)
and
[`STROKE_FONT::GetTextAsGlyphs`](https://github.com/KiCad/kicad-source-mirror/blob/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/common/font/stroke_font.cpp).

The canonical PCB consumer admits default automatic multiline Newstroke layouts
only: zero margins, no custom spacing, visible overflow and justification that
agrees with the placement anchor. Named fonts, wrapping, clipping and contrary
layouts retain their existing boundaries. Canonical origins or font dimensions
outside the qualified Source integer domain refuse derivation rather than being
silently clamped. The owning Source operation itself preserves parser clamp
rules and explicitly refuses undefined integer intermediates.

Fresh qualified builtin board blocks retain semantic text, layout, style,
placement and layer facts and use normal runtime realization. They do not retain
generated glyph caches. Saved canonical caches and named-font source caches are
unchanged. Unknown nested effects/font declarations and quoted flag lookalikes
remain visible in the existing Source option facts and cannot enter this fresh
archive-free subset.

Exact baseline, tab and markup-run cursor controls accompany consumer guard and
Source inverse tests. This release does not claim browser SVG glyph fidelity or
support for every multiline layout.
