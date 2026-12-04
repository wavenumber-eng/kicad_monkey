# sexp_filters_and_pipeline

Demonstrate lossless S-expression inspection, targeted pad-size repair, and
full `KiCadFilterPipeline` cleanup on a footprint extracted from
`hlr_test.kicad_pcb`.

The script contrasts two distinct workflows:

1. **Targeted AST repair (`normalize_unsafe_footprint_pad_sizes`)** — repairs
   only the malformed zero-width pad while leaving every untouched graphic and
   token intact (`repaired_pad_footprint.kicad_mod`).
2. **Full cleanup (`KiCadFilterPipeline.filter_footprint`)** — normalizes
   unsafe pads and applies the pipeline's standard layer/formatting filters
   (`filtered_footprint.kicad_mod`).

## What It Shows

1. Extracting a standalone `KiCadFootprint` from a board with `extract_footprints_from_pcb()`
2. Parsing, querying, and formatting native KiCad S-expressions via `parse_sexp()`, `find_all_elements()`, `build_sexp()`, and `format_kicad_sexp()`
3. Repairing malformed zero-size pads losslessly with `normalize_unsafe_footprint_pad_sizes()`
4. Running `KiCadFilterPipeline.filter_footprint()` and comparing line/pad/model counts in `sexp_pipeline_report.json`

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
