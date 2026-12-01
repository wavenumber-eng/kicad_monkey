# Texts of several lines

KiCad 10.0.8 plots a text of several lines line by line (`SCH_TEXT::Plot`,
`SCH_TEXTBOX::Plot`, at `EDA_TEXT::GetLinePositions`), so its schematic plot
holds one text per line. The page has texts of two and three lines justified
left, centred and right, one turned a quarter, one with an empty line, and a
text box that wraps its words; and two texts of one line each, one grid step
apart, which are two texts. All are in KiCad's stroke font.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
