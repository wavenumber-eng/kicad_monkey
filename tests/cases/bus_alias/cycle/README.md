# Bus alias cycle fixture

The KiCad-saved sheets of `bus_alias/project_hierarchy`, with a project alias
map in which two aliases refer to each other: `CTRL` lists `CTRL_A`, `CTRL_B`
and `CYCLE`, and `CYCLE` lists `CTRL`. Both buses carry `{CTRL}`.
`scripts/generate_bus_alias_cycle_fixture.py` derives it; only the project
name and the alias map differ from the source fixture.

KiCad looks a name up as an alias only where it is a bus group member
(`eeschema/sch_connection.cpp:184-205`). Each alias member is then configured
as a label, so a bare member name is a plain net and the aliases cannot loop;
KiCad's bus members here are `CTRL_A`, `CTRL_B` and `CYCLE`. KiCad Monkey also
expands a bare alias member as an alias. It meets `CTRL` again inside its own
expansion, keeps that repeated name as a scalar member and reports
`bus_alias_cycle`. The terminal-bearing nets `CTRL_A` and `CTRL_B` match
KiCad's across the `MEMBER_SHEET` boundary.

The board is a shell: KiCad's default board plus an
Edge.Cuts rectangle. The XML netlist in `reference_output/` is kicad-cli
10.0.8's, made on a scratch copy of `input/` by
`scripts/capture_synthetic_references.py`, which cuts its absolute source path
to the file name and empties its timestamp; `case_metadata.json` records the
command and the hashes. `output/` is ignored by git, and local editor-state
files such as `.kicad_prl` must not be committed.
