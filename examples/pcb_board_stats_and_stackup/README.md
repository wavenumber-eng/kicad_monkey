# pcb_board_stats_and_stackup

Inspect two 4-layer KiCad 10 boards (`impedance_4layer.kicad_pcb` and
`via_spans_and_tenting.kicad_pcb`) using `KiCadPcb` and `KiCadFabView`,
extracting board outline dimensions, copper stackup layers, pad/track/via/net
counts, through/blind/buried drill spans, and via tenting metadata into a clean
JSON report.

## What It Shows

1. Loading boards with `KiCadPcb.from_file()` and computing `Edge.Cuts` bounds via `KiCadPcb.get_bounds()`
2. Opening the analytic fabrication model with `KiCadPcb.fab()` and `Fab.view()`
3. Inspecting stackup rows via `KiCadFabView.stackup()` and copper layers via `KiCadFabView.layers()`
4. Reporting plated/non-plated holes, drill-span pairs (`KiCadFabView.drill_pairs()`), and via tenting via `KiCadFabView.holes()`

## Input

```text
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pcb
examples/assets/projects/via_spans/via_spans_and_tenting.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_board_stats_and_stackup/pcb_board_stats_and_stackup.py
```

## Output

```text
examples/pcb_board_stats_and_stackup/output/board_stats.json
```
