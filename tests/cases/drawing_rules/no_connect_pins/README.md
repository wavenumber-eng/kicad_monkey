# No-connect pins

KiCad 10.0.8 plots a cross over the connection point of every visible pin of
type no-connect, each diagonal 15 mil (`TARGET_PIN_RADIUS`) out each way, in
the pin's colour and pen (`SCH_PIN::PlotPinType`, `PT_NC`). The symbol `NCP`
has a passive pin, two visible no-connect pins, one horizontal and one
vertical, and a hidden no-connect pin, which KiCad does not plot. It is placed
once upright and once turned a quarter. Fields are hidden.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
