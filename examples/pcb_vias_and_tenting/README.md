# pcb_vias_and_tenting

Inspect a 4-layer board containing through-hole, blind (`F.Cu–In1.Cu`,
`In2.Cu–B.Cu`), and buried (`In1.Cu–In2.Cu`) vias with mixed solder-mask
tenting policies, emit split per-span Excellon NC Drill files, and compare top
and bottom solder-mask openings in Paper and Dark SVGs.

## What It Shows

1. Querying through, blind, and buried drill span pairs via `KiCadFabView.drill_pairs()` and `KiCadFabView.holes()`
2. Inspecting per-via IPC-4761 protection (`hole.via_protection.type`) alongside KiCad `Via.tenting` flags
3. Emitting separate Excellon NC Drill files for each unique drill span pair via `Fab.to_nc_drill()`
4. Visualizing untented vs. tented vias across both `TOPSOLDER` and `BOTTOMSOLDER` in Paper and Dark SVGs

## Input

```text
examples/assets/projects/via_spans/via_spans_and_tenting.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_vias_and_tenting/pcb_vias_and_tenting.py
```

## Output

```text
examples/pcb_vias_and_tenting/output/drill/
examples/pcb_vias_and_tenting/output/vias_top_copper.svg
examples/pcb_vias_and_tenting/output/vias_top_copper_dark.svg
examples/pcb_vias_and_tenting/output/vias_top_mask_openings.svg
examples/pcb_vias_and_tenting/output/vias_top_mask_openings_dark.svg
examples/pcb_vias_and_tenting/output/vias_bottom_mask_openings.svg
examples/pcb_vias_and_tenting/output/vias_bottom_mask_openings_dark.svg
examples/pcb_vias_and_tenting/output/vias_tenting_report.json
```
