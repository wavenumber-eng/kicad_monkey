# Junctions beside buses

A junction joins a wire's end to the middle of another wire, 50 mm below a bus
of no width. KiCad 10.0.8 plots it as a wire junction (`SCH_JUNCTION::Plot`):
a bus of no width takes its pen from its net class, or KiCad's 12 mil default
while connectivity is dirty (`SCH_LINE::GetPenWidth`), and `GetBus` reaches no
farther from it than one unit plus half that pen (`SCH_SCREEN::GetLine`,
`SCH_LINE::HitTest`). The dot's diameter is the Default net class's 6 mil wire
width six times over (`SCHEMATIC_SETTINGS::GetJunctionSize`), not the
project's 10 mil default line.

The board is a shell: KiCad's default board plus an Edge.Cuts rectangle. The
SVG plots in `reference_output/` are kicad-cli 10.0.8's, with and without the
drawing sheet, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts the plot date from each
`<title>`; `case_metadata.json` records the commands and the hashes. The
viewer's KiCad look check compares the page with them
(`viz/tests/sve_gpu/apps/schematic`).
