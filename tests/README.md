# KiCad Monkey Tests

This suite follows the shared corpus model (ADR-002, 2026-11-15 amendment):
- persistent file-backed fixtures come from `WN_TEST_CORPUS/kicad`; there is no
  package archive or fallback, and an unset `WN_TEST_CORPUS` is an error
- real-world projects are the `kicad/real_world/<key>/` case folders, collected
  through `kicad_monkey.testing.corpus.real_world_cases()`
- synthetic cases are in git at `tests/cases/<topic>/<case>/`, found through
  `WN_KICAD_SYNTHETICS` (default: that folder) with
  `kicad_monkey.testing.synthetics.synthetic_case()`; see
  [docs/testing.md](../docs/testing.md)
- `input/`, `reference_output/`, and `output/` are the standard case buckets
- `output/` is transient
- the corpus is read-only; copy inputs to a temporary folder before kicad-cli
  or anything else writes next to them

`tests/rack.py` is a thin delegating wrapper to the installed `wn-rack` CLI. It
is not a local fork of the rack framework.

## Quick Start

```powershell
cd kicad_monkey
uv sync --group dev
$env:WN_TEST_CORPUS = 'C:\path\to\wn_test_corpus'
uv run python tests/rack.py list
```

Moving the corpus, for example to a network share, changes only
`WN_TEST_CORPUS`.

Run a stratum:

```powershell
uv run python tests/rack.py run L1_parsing
```

Regenerate the manifest-driven SVG review page:

```powershell
uv run python tests/generate_manifest_svg_review.py
```

Generate the downstream KiCad CLI vs IR SVG comparison report:

```powershell
uv run python tests/generate_cli_svg_comparison.py
```

## Strata

- `L0_foundation`: S-expression parsing and low-level syntax behavior
- `L1_parsing`: core parsing, round-trip, and shared-corpus readiness
- `L2_tools`: extraction, splitting, merging, indexing
- `L3_rendering`: SVG and 2D rendering
- `L4_applications`: higher-level workflows and external-tool validation

## Lanes

KiCad follows the shared lane model:
- `fast`: default smoke/structural lane
- `full`: broader routine-validation lane
- `strict`: heavier or stricter validation lane

The early KiCad strata are still converging on how much data each lane should cover, but the lane names are fixed now.

## Corpus Layout

Examples:
- `${WN_TEST_CORPUS}/kicad/real_world/<key>/{input,reference_output}`
- `${WN_TEST_CORPUS}/kicad/common/board/input`
- `${WN_TEST_CORPUS}/kicad/common/footprints/input`
- `${WN_TEST_CORPUS}/kicad/common/reference_symbols/input`
- `${WN_TEST_CORPUS}/kicad/common/reference_schematics/input`
- `${WN_TEST_CORPUS}/kicad/common/reference_worksheets/input`
- `${WN_TEST_CORPUS}/kicad/pcb_roundtrip_features/input`

Whole-board tests over real-world cases run over every case (or every case
with the file they need) and assert only what holds for any board; a pinned
count survives only when kicad-cli's references supply it.

Generated visual-review outputs belong under the owning stratum's ignored
`output/<domain>/` tree. The corpus is read-only runtime input.

Real-world `projects/*_assembly` entries are assembly-procedure documentation
projects. They are valid schematic SVG/IR cases, but their PCB files are
intentionally empty/header-only and are not useful `board_svg` review cases.
