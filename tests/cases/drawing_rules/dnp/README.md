# Parts not fitted (DNP)

KiCad 10.0.8 plots a symbol marked do-not-populate faded and crossed out
(`SCH_SYMBOL::Plot`, `SCH_SCREEN::Plot`):

- every colour of the part, its body, its body fill, its pins and their names
  and numbers and its fields, explicit colours included, is made grey
  (`COLOR4D::Desaturate`, HSL lightness) and then mixed half toward the
  paper (`COLOR4D::Mix( bg, 0.5 )`): the symbol red 840000 plots as 9B9B98;
- a cross is drawn corner to corner of the body's box (its graphics, with
  their pens, and its pins' inner ends) grown toward the pins
  (`SCH_SYMBOL::PlotDNP`): across by 0.6 of how far the pins and their
  dangling-end rings (15 mil, `TARGET_PIN_RADIUS`) pass the body across, at
  least 0.3 of how far they pass it up and down; then up and down by 0.6 of
  that, at least 0.3 of the growth across. Its pen is 18 mil
  (3 × `DEFAULT_LINE_WIDTH_MILS`) in `LAYER_DNP_MARKER` DC090D.

R1 and R2 are one resistor upright and turned; C1 is a capacitor turned a
quarter; U1 is a mirrored buffer with a body fill, pin names and numbers, a
clock and an inverted pin, and a blue value. R3 is fitted and keeps its
colours.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
