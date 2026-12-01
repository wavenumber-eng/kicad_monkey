## How It Works

`kcr project-lib` (aliases `project-library`, `project-local-lib`, `local-library`) extracts all symbols, footprints, metadata, and embedded 3D STEP models used by a `.kicad_pro` into a **metadata-preserving project-local library** under `-o <dir>` (default `./local-library` — **not** `./output/project-lib`).

By default, it writes:
- `<output>/<stem>/` — project-local symbol library (customize via `--symbol-library-dir` / `--symbol-library-name`).
- `<output>/<stem>.pretty/` — project-local footprints with board-level and external STEP models embedded into each `.kicad_mod` (customize via `--footprint-library-dir` / `--footprint-library-name`; suppress model embedding via `--no-embed-models` / `--no-embed-external-models`).
- `project_lib_manifest.json` (`kicad_cruncher.project_lib_manifest.a0`), `library_extraction.json`, and `README.md`.
- Updates project-local `sym-lib-table` and `fp-lib-table` (unless `--no-update-library-tables` is passed).
- Optionally writes `source_relink.json` (`--relink-dry-run`) or rewrites schematic/PCB library links in place (`--relink-sources`), and optionally embeds resolved external STEP models directly into the project `.kicad_pcb` (`--embed-board-models`).

## Conflict & Flag Interaction Rules

1. **`--relink-dry-run` vs `--relink-sources` (mutually exclusive)**:
   - `--relink-dry-run` computes and writes `source_relink.json` without editing any `.kicad_sch` or `.kicad_pcb` file.
   - `--relink-sources` rewrites schematic and PCB symbol/footprint references to point at the newly extracted project-local libraries.
2. **`--relink-sources` + `--no-update-library-tables` -> exit code `2`**:
   - Hard error! Relinking schematics and PCBs to new local library nicknames without registering those nicknames in `sym-lib-table`/`fp-lib-table` would break KiCad resolution. Remove `--no-update-library-tables` or switch to `--relink-dry-run`.
3. **`--repair-cache-links` requires a relink flag -> exit code `2`**:
   - Passing `--repair-cache-links` without either `--relink-dry-run` or `--relink-sources` fails immediately with exit code `2`.
4. **`--embed-board-models` inherits dry-run state from `--relink-dry-run`**:
   - When `--embed-board-models` is set alongside `--relink-dry-run`, board STEP embedding also runs in **dry-run** mode (no `.kicad_pcb` write). Without `--relink-dry-run`, it runs [`embed-models`](pcb.md#kcr-pcb-embed-models) in apply mode (subject to KiCad `.lck` lock checks) using `<output>/models` as an extra search directory when present.
5. **`--include-models` vs `--all-embedded-models`**:
   - By default, decoded STEP files are embedded inside extracted `.kicad_mod` footprints without writing loose `.step` files to `models/`. Passing `--include-models` or `--all-embedded-models` writes decoded STEP/STP files into `<output>/models/`.
6. **`--validate-kicad-cli`**:
   - Runs `kicad-cli` library validation against the generated libraries (and in `--relink-sources` apply mode, runs a before/after schematic ERC library-hygiene gate). Any validation failure returns exit code `1` even though artifacts were written.
