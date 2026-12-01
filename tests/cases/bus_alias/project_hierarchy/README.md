# Project-level bus alias hierarchy fixture

This original KiCad 10 fixture mirrors the useful topology of KiCad's
`issue24220` QA project without copying its files. `CTRL` is declared only in
the `.kicad_pro` file and expands to `CTRL_A` and `CTRL_B`. Both members are
terminal-bearing nets connected across the `MEMBER_SHEET` hierarchy boundary.

The board is a shell: KiCad's default board plus an
Edge.Cuts rectangle. The XML netlist in `reference_output/` is kicad-cli
10.0.8's, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts its absolute source path
to the file name and empties its timestamp; `case_metadata.json` records the
command and the hashes. `output/` is ignored by git, and local editor-state
files such as `.kicad_prl` must not be committed.
