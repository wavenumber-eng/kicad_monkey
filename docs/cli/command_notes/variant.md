## Assembly Variant & DNP Edits (`variant edit`)

`kcr variant edit` previews (default) or applies (`--apply`) footprint DNP (`--dnp`) and fitted (`--fit`) state changes on a `.kicad_pcb` / `.kicad_pro` — either headless on disk (with KiCad `.lck` protection) or against an open KiCad editor via `--live --reload`.

- **Conflict guard**: Passing the same reference designator to both `--dnp` and `--fit` fails fast before mutating anything.
- **Live reload safety**: `--live --reload --apply` verifies the modified board in a version-matched headless `kicad-cli` session, saves timestamped backups under `.kcr-backups/`, and reloads KiCad cleanly.
