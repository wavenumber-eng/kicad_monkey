# Stroke widths and colours

KiCad 10.0.8 plots a schematic's strokes with the project's default line width
wherever an item has none, and the project here draws with 10 mil:

- a sheet's border of no width (`SCH_SHEET::GetPenWidth`) and its sheet pins'
  contours (`SCH_LABEL_BASE::Plot`, `GetEffectiveTextPenWidth` of the default
  pen), which lie over the border; the sheet's white background is a fill with
  a one-unit pen of its own colour (`SCH_SHEET::Plot`);
- a no-connect marker (`SCH_NO_CONNECT::GetPenWidth`);
- a notes rectangle of no width (`SCH_ITEM::GetEffectivePenWidth`), and a
  table whose border and separators have no width (`SCH_TABLE::Plot`).

A symbol's own graphics of no width keep KiCad's 6 mil symbol pen. A notes
line 1 mil wide is plotted at kicad-cli's 847 IU minimum pen
(`JOB_EXPORT_SCH_PLOT::m_minPenWidth`). The inductor L1 has black arcs that
start at its pins, which KiCad plots as chords; B1 has a 10 mil bar with a
6 mil line and a pin ending at its middle.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
