# fab_release_package

Build a complete, variant-aware manufacturing release from `impedance_4layer.kicad_pro`
through a single `KiCadFabView` pipeline. Every fabrication deliverable—Gerber,
NC Drill, IPC-2581B, variant BOM/PnP, and DNP assembly SVGs—lowers from the same
whole-nanometre board model.

## What It Shows

1. Generating Gerber X2 with `Fab.to_gerbers(virtual_layers=..., profile_cutouts=True)` and Gerber X1 with `x2_attributes=False`
2. Emitting Excellon NC Drill files via `Fab.to_nc_drill()` and IPC-2581B XML via `Fab.to_ipc2581()`
3. Producing variant-filtered Pick-and-Place and BOM CSVs via `KiCadPcb.fab(variant=...)`, `Fab.to_pnp()`, and `Fab.to_bom()`
4. Comparing `VirtualLayerOptions(dnp_mode="crossout")` against `dnp_mode="omit"` in Paper + Dark SVGs

## Input

```text
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pro
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/fab_release_package/fab_release_package.py
```

## Output

```text
examples/fab_release_package/output/gerber_x2/
examples/fab_release_package/output/gerber_x1/
examples/fab_release_package/output/drill/
examples/fab_release_package/output/ipc2581/
examples/fab_release_package/output/variants/
examples/fab_release_package/output/bare_board_fab.svg
examples/fab_release_package/output/bare_board_fab_dark.svg
examples/fab_release_package/output/variant_NoDebug_dnp_crossout.svg
examples/fab_release_package/output/variant_NoDebug_dnp_crossout_dark.svg
examples/fab_release_package/output/variant_NoDebug_dnp_omit.svg
examples/fab_release_package/output/variant_NoDebug_dnp_omit_dark.svg
examples/fab_release_package/output/release_manifest.json
```
