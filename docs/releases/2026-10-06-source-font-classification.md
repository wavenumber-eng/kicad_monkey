# Source font classification, 2026-10-06

The public Python and Rust `is_builtin_stroke_font_face` helper classifies
exact empty font names and names beginning with the untranslated `KiCad Font`
keyword. Other source names retain their exact spelling, including whitespace
and case. It neither rewrites source records or plot operations nor checks
installed fonts. The package remains at the existing calendar version
`2026.10.6`.

This follows pinned KiCad `caf7377e9cb6fa1535ec3596dcb8c99bf44a996e`
[FONT::GetFont](https://raw.githubusercontent.com/KiCad/kicad-source-mirror/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/common/font/font.cpp)
and its
[nontranslated keyword](https://raw.githubusercontent.com/KiCad/kicad-source-mirror/caf7377e9cb6fa1535ec3596dcb8c99bf44a996e/include/font/kicad_font_name.h).
Host outline-font lookup failures may fall back inside KiCad; this helper makes
no environment-dependent fallback claim.
