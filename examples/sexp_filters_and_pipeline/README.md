# sexp_filters_and_pipeline

Demonstrate lossless S-expression inspection and repair using `parse_sexp()`,
`find_all_elements()`, `format_sexp()`, `normalize_unsafe_footprint_pad_sizes()`,
and `KiCadFilterPipeline` on a footprint extracted from `hlr_test.kicad_pcb`,
preserving untouched graphics and embedded 3D STEP data.

## What It Shows

1. Extracting a standalone `KiCadFootprint` from a board with `extract_footprints_from_pcb()`
2. Parsing and querying native KiCad S-expressions via `parse_sexp()`, `find_all_elements()`, and `format_sexp()`
3. Repairing malformed zero-size pads with `normalize_unsafe_footprint_pad_sizes()`
4. Running `KiCadFilterPipeline.filter_footprint()` and verifying embedded 3D models survive intact

## Input

```text
examples/assets/projects/hlr_sot23/hlr_test.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/sexp_filters_and_pipeline/sexp_filters_and_pipeline.py
```

## Output

```text
examples/sexp_filters_and_pipeline/output/original_footprint.kicad_mod
examples/sexp_filters_and_pipeline/output/unsafe_pad_footprint.kicad_mod
examples/sexp_filters_and_pipeline/output/repaired_pad_footprint.kicad_mod
examples/sexp_filters_and_pipeline/output/filtered_footprint.kicad_mod
examples/sexp_filters_and_pipeline/output/sexp_pipeline_report.json
```
