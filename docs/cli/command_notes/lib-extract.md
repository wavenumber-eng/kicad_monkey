## How It Works

`kcr lib-extract` (alias `kcr library-extract`) produces a lean, **non-destructive library-ingestion bundle** under `-o <dir>` (default `./output/lib-extract`) tailored for downstream library catalog tools such as `lib_cruncher`.

It shares the exact extraction engine and model/validation flags with [`kcr megamaid`](megamaid.md), with three intentional differences:
- **Skips power symbols** (`GND`, `+3V3`, `VCC`, etc.) so catalog ingestion only receives real component symbols.
- **Omits `embedded_assets/` and `design_review/`** to keep output trees compact and fast.
- Writes `lib_extract_manifest.json` (`kicad_cruncher.lib_extract_manifest.a0`), `library_extraction.json`, `symbols/`, `footprints.pretty/`, `models/`, and `README.md`.

## When to Pick `lib-extract` vs `megamaid` vs `project-lib`

- Use **`kcr lib-extract`** when feeding cleaned symbols, footprints, and embedded STEP models into a shared library catalog (`lib_cruncher`).
- Use [`kcr megamaid`](megamaid.md) when you also want `embedded_assets/` and a full `design_review/` bundle alongside the libraries.
- Use [`kcr project-lib`](project-lib.md) when you want to keep libraries inside the project (`./local-library`), update `sym-lib-table`/`fp-lib-table`, and optionally relink schematic/PCB references.

## Flag Semantics & Validation

1. **`--dedupe {name,fingerprint}`**: choose name-based *(default)* or structural fingerprint deduplication for internal extraction.
2. **Embedded 3D model controls**: `--no-embed-models` skips copying board-level embedded STEP payloads into extracted `.kicad_mod` files; `--no-embed-external-models` skips resolving/embedding external STEP/STP files; `--all-embedded-models` writes every embedded STEP/STP payload found in the project into `models/`.
3. **`--include-asset-scan`**: appends the full project asset/model scan into `library_extraction.json`.
4. **`--validate-kicad-cli` & `--kicad-cli <PATH>`**: validates generated libraries via `kicad-cli`; returns exit code `1` on validation failure while keeping written files on disk.
