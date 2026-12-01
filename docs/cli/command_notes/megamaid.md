## How It Works

`kcr megamaid` performs a **non-destructive, complete project dissection** of a `.kicad_pro`, writing every library, embedded asset, and design-review artifact into `-o <dir>` (default `./output/megamaid`) without ever modifying your source KiCad files.

It combines cleaned library extraction with full embedded-asset decoding and a complete design-review bundle:
- `symbols/` and `footprints.pretty/` — cleaned symbols and footprints (mode `internal`, with embedded STEP models preserved by default).
- `models/` — decoded STEP/STP models.
- `embedded_assets/` — every decoded embedded project asset (fonts, worksheets, images, models).
- `design_review/` — embedded D0 design-review bundle (schematic SVGs, compiled connectivity, BOM, PCB copper SVGs, manifest).
- `megamaid_manifest.json` (`kicad_cruncher.megamaid_manifest.a0`), `library_extraction.json`, and `README.md`.

## `megamaid` vs `lib-extract` vs `project-lib`

| Command | Mutates Project? | Skips Power Symbols? | Writes `embedded_assets/` & `design_review/`? | Best For |
| --- | --- | --- | --- | --- |
| **`kcr megamaid`** | No | No (keeps all symbols) | **Yes** | Archival dissection, forensics, and full review + asset snapshots |
| [`kcr lib-extract`](lib-extract.md) | No | **Yes** (drops power symbols) | No | Clean library ingestion pipelines (e.g. `lib_cruncher`) |
| [`kcr project-lib`](project-lib.md) | Optional (`--relink-sources`, table updates) | No | No | Turning a project's parts into metadata-preserving local libraries |

## Flag Semantics & Validation

1. **`--dedupe {name,fingerprint}`**:
   - `name` *(default)* deduplicates extracted symbols/footprints by name.
   - `fingerprint` deduplicates by geometric/structural content fingerprint.
2. **Embedded 3D model flags**:
   - By default, board-level embedded STEP payloads and resolvable external STEP/STP references are embedded into extracted footprints. Pass `--no-embed-models` to skip copying board-level embedded payloads, or `--no-embed-external-models` to skip resolving/embedding external STEP files.
   - Pass `--all-embedded-models` to scan the entire project and dump every embedded STEP/STP payload into `models/`.
3. **`--validate-kicad-cli` & `--kicad-cli <PATH>`**:
   - Validates the generated symbol/footprint libraries using `kicad-cli` (auto-discovered unless `--kicad-cli` is given). If validation fails, artifacts remain on disk for inspection and `kcr megamaid` exits with code `1`.
