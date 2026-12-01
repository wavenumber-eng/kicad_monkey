# Pin text placement

Pin names and numbers where a KiCad 10.0.8 schematic plot puts them
(`SCH_PIN::PlotPinTexts`). Two symbols with the same six pins, in all four
directions: `BESIDE` draws its names beside the pins (`pin_names` offset 0),
names above or left and numbers below or right; `INSIDE` draws its names
inside the body and its numbers above or left. Each is placed at every quarter
turn and with both mirrors. The project's default line is 10 mil, the pen
KiCad plots pin text with, and its text offset ratio is the default 0.15.
Fields are hidden.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
