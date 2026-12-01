# KiCad Stroke & Font Rendering

`kicad-monkey` bundles KiCad's authentic vector stroke glyph table (`kicad_stroke_font` / Hershey `newstroke_font`) plus optional TrueType outline rendering via `freetype-py` / `uharfbuzz`.

## Virtual Layer Text Modes

All text-bearing virtual layers (`CUTOUTS`, `PIN1_*` labels, `ASSEMBLY_DESIGNATORS_*`, `PAD_LABELS_*`) support both stroke and TrueType modes via `virtual_layers.font`:

```jsonc
{
  "virtual_layers": {
    "font": {
      "mode": "stroke",        // "stroke" | "truetype"
      "stroke_font": "default" // KiCad Stroke (Hershey) vector polylines
    }
  }
}
```

View the live specimen on the [KiCad Stroke Webfont showcase](../fonts/index.html).

## License & Provenance

The bundled stroke glyph table (`kicad_stroke_font_data.json`) and generated **KiCad Stroke** webfont package (`WOFF2`, `WOFF`, `TTF`, `OTF`) mirror only the non-CJK `U+0020–U+2BFF` range (`11,191` drawable glyphs) of **Newstroke**, originally created by **Vladimir Uryvaev** and dedicated to the public domain under **CC0-1.0** (as vendored from KiCad 10.0; separately licensed CJK ranges are deliberately excluded).

`kicad-monkey` is an independent open-source project (MIT licensed) and is not affiliated with or endorsed by the KiCad project.
