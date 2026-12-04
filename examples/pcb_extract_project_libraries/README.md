# pcb_extract_project_libraries

Extract portable project-local `.pretty/*.kicad_mod` footprints (preserving
embedded 3D STEP models) and `.kicad_sym` symbols from `hlr_test.kicad_pro`,
generate matching `fp-lib-table` and `sym-lib-table` files, and render SVG
previews of the extracted footprint and symbols.

## What It Shows

1. Extracting project footprints with embedded 3D models via `extract_footprints()` and `write_pretty_library()`
2. Extracting schematic symbols via `extract_symbols()` into a standalone `KiCadSymbolLib`
3. Generating `fp-lib-table` and `sym-lib-table` with `KiCadLibraryTable` and `KiCadLibraryTableEntry`
4. Rendering SVG previews of extracted library items via `KiCadFootprint.to_svg()` and `KiCadSymbolLib.to_svg()`

## Input

```text
examples/assets/projects/hlr_sot23/hlr_test.kicad_pro
```

## Run

From the repository root:

```sh
uv run python examples/pcb_extract_project_libraries/pcb_extract_project_libraries.py
```

## Output

```text
examples/pcb_extract_project_libraries/output/hlr_local.pretty/
examples/pcb_extract_project_libraries/output/hlr_local.kicad_sym
examples/pcb_extract_project_libraries/output/fp-lib-table
examples/pcb_extract_project_libraries/output/sym-lib-table
examples/pcb_extract_project_libraries/output/footprint_SOT23-5.svg
examples/pcb_extract_project_libraries/output/footprint_SOT23-5_dark.svg
examples/pcb_extract_project_libraries/output/symbol_wn-general_TPS7A2018PDBVR.svg
examples/pcb_extract_project_libraries/output/library_extraction_manifest.json
```
