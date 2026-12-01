# Global labels

KiCad 10.0.8 plots a global label's text past its flag and an outline round
it (`SCH_GLOBALLABEL::GetSchematicTextOffset`, `CreateGraphicShape`): a box
round the shown text's box (`EDA_TEXT::GetTextBox`), its margin the label
size ratio of the height, pointed at the anchor for input, bidirectional and
tri-state flags and at the far end for output and the last two, turned by the
label's spin. A label stored at 180 degrees and justified right is plotted
horizontal, its text to the left of the anchor. The page has one global label
of each flag shape at each spin, one larger, one with an overbar, and one
global and one local label whose stored names hold the `{slash}` escape that
KiCad shows as `/` (`UnescapeString`). Each global label's Intersheetrefs
field is hidden.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
