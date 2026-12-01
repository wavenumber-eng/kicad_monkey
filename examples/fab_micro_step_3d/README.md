# fab_micro_step_3d

Export self-contained ISO 10303-21 AP242 Micro-STEP 3D CAD models directly from
`KiCadFabView` with zero OpenCASCADE, FreeCAD, or KiCad CLI runtime. The script
generates top and bottom copper alignment assemblies for `impedance_4layer.kicad_pcb`
with highlighted test points and drill rings.

## What It Shows

1. Opening `KiCadPcb.fab()` on a 4-layer board with an interior cutout and test points
2. Configuring `FabMicroStepOptions` for AP242 STEP output, drill overlays, and test-point highlighting
3. Writing pure-Python `.step` files with `Fab.to_micro_step()` and reporting `MicroStepStats`

## Input

```text
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/fab_micro_step_3d/fab_micro_step_3d.py
```

## Output

```text
examples/fab_micro_step_3d/output/impedance_4layer_top.step
examples/fab_micro_step_3d/output/impedance_4layer_bottom.step
examples/fab_micro_step_3d/output/micro_step_stats.json
```
