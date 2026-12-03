## How It Works

`kcr project create` scaffolds a clean KiCad project (`.kicad_pro` + top-level `.kicad_sch`, optional embedded `.wks` worksheet, optional `sym-lib-table`/`fp-lib-table`, and optional blank `.kicad_pcb`) via CLI flags, a JSONC config file, or an interactive `--tui` form — all sharing the same `KiCadProjectCreateOptions` model. `kcr project vars` inspects and prints project text variables (`kicad_cruncher.project.vars.a0`).

Running `kcr project` with no subcommand prints help to stderr and exits with code `2`.

## Config Discovery (`project-create.jsonc`)

- **Explicit `--config <FILE.jsonc>` only**: `kcr project create` **never** auto-discovers or auto-creates a config file on a normal run.
- **`--emit-config [FILE.jsonc]`**: writes a commented starter template (default `./project-create.jsonc`) and exits `0` immediately.

```jsonc
{
  "name": "My First Project",        // Required non-empty project name & file stem
  "directory": ".",                  // Parent folder (writes to <directory>/<name>/ by default)
  "page_size": "D",                  // A4..A0 | A..E | USLetter | USLegal | USLedger
  "sheet_name": "",                  // Title-block title (defaults to name when empty)
  "worksheet": null,                 // Optional .wks drawing sheet path
  "embed_worksheet": true,           // true = embed into schematic; false = reference by path
  "create_pcb": false,               // true = also create a blank .kicad_pcb
  "create_lib_tables": true,         // Create empty sym-lib-table / fp-lib-table
  "create_subdirectory": true,       // false = write directly into directory (no <name>/ subfolder)
  "revision": "",
  "company": "",
  "date": "",                        // e.g. "2026-06-22"
  "comments": [],                    // Up to 9 title-block comment lines
  "text_variables": {},              // e.g. { "REV": "A" } -> ${REV} in KiCad
  "symbol_libraries": [],            // [{"name": "WN", "uri": "${KIPRJMOD}/WN.kicad_sym"}]
  "footprint_libraries": []          // [{"name": "WN", "uri": "${KIPRJMOD}/WN.pretty"}]
}
```

## Precedence & Conflict Rules

1. **Front-end precedence ladder (highest wins)**:
   1. `--emit-config [FILE.jsonc]` — writes the template and **exits `0`**; all creation flags are ignored.
   2. `--config <FILE.jsonc>` — loads every option strictly from the JSONC file and **ignores all CLI flags** (`--name`, `--size`, `--with-pcb`, `--tui`, etc.).
   3. `--tui` — opens the Textual interactive form **pre-populated from any CLI flags you passed** (falling back to plain `stdin` prompts if `textual` is not installed). Cancelling the form exits `0` without writing files.
   4. Plain CLI flags — `--name` is **required** (missing `--name` exits with code `2`).
2. **Strict config validation**:
   - Unknown keys in `--config` fail immediately with exit code `1` (`unknown config keys: ...`).
   - Missing or empty `"name"` fails with exit code `1`.
3. **`create_lib_tables: false` exception**:
   - Setting `create_lib_tables: false` (or `--no-lib-tables`) suppresses empty library tables, **except** when explicit `symbol_libraries` / `--symbol-lib` or `footprint_libraries` / `--footprint-lib` entries are provided — in that case the corresponding table is always created so the declared libraries are registered.
4. **Repeatable key=value syntax**:
   - `--text-var` requires `NAME=VALUE` (non-empty `NAME`).
   - `--symbol-lib` and `--footprint-lib` require `NICK=URI` (both non-empty).
