# Placed-symbol field placement

Placed-symbol fields where a KiCad 10.0.8 schematic plot puts them
(`SCH_FIELD::Plot`: centred on `GetBoundingBox()`, the text box carried by the
symbol's transform). One symbol is placed sixteen times: at every quarter
turn, with each mirror, and a quarter turn with each mirror, once with its
fields stored horizontal and once stored vertical. Each has a reference
justified left and bottom, a value justified right and top and a centred
custom field. Pin names and numbers are hidden.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
