# Overlapping symbols

KiCad 10.0.8 plots the fields and pins of a symbol that overlaps another
symbol a second time, over the first (`SCH_SCREEN::Plot`, "overplot the pins
and symbols"), so its schematic plot holds those texts twice. U1 and U2
overlap, and so do U3 and the ground symbol on its GND pin; a second ground
symbol overlaps nothing. Fields, pin names and pin numbers are visible.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
