## Co-Design Schematic Property Edits (`sch props`)

`kcr sch props` plans (dry-run by default) or applies (`--apply`) batch symbol property edits across one `.kicad_sch` sheet or every sheet in a `.kicad_pro` project:

- **Safe by default**: Omits file writes until `--apply` is passed, protects mandatory fields (`Reference`, `Value`, `Footprint`, `Datasheet`) from `--delete`, and checks KiCad `.lck` lock files before writing in place.
- **Machine-readable output**: Pass `--json` to receive a `kicad_cruncher.sch.props.a0` envelope listing every changed symbol, sheet, property, and old/new value.
- **Live IPC**: Pass `--live` when running against a KiCad build with schematic IPC support.
