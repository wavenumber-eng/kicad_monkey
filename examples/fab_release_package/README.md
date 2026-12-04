# fab_release_package

Build a manufacturing release package from the open-source 6-layer
**ThunderScope Rev 5.3** oscilloscope PCB through a single `KiCadFabView`
pipeline. Every deliverable (Gerber X2, Gerber X1, Excellon NC Drill,
IPC-2581B, Pick-and-Place CSV, BOM CSV, and 3D STEP HLR assembly drawings)
lowers from the same whole-nanometre board model.

ThunderScope Rev 5.3 includes 1,022 footprints (990 fitted, 32
Do-Not-Populate parts), 6 copper layers (`F.Cu` through `B.Cu`), 9 interior
board cutouts, and embedded 3D STEP models for its BNC jacks, RF relays, EMI
shield cans, FPGA BGA, ADC QFN, and passives, projected to 2D assembly outlines
through `AssemblyHlrCache`.

## What It Shows

1. Generating Gerber X2 with `Fab.to_gerbers(virtual_layers=..., profile_cutouts=True)` and legacy Gerber X1 with `x2_attributes=False`
2. Emitting Excellon NC Drill files via `Fab.to_nc_drill()` and IPC-2581B XML via `Fab.to_ipc2581()`
3. Producing Pick-and-Place and grouped BOM CSVs via `Fab.to_pnp()` and `Fab.to_bom()`
4. Projecting embedded 3D STEP models to 2D HLR assembly outlines with an in-memory `AssemblyHlrCache` and comparing `VirtualLayerOptions(dnp_mode="crossout")` against `dnp_mode="omit"` across 32 DNP parts in Paper + Dark SVGs

## Input & Hardware License

```text
examples/assets/projects/thunderscope_rev5_3/Thunderscope_Rev5.3.kicad_pcb
```

Uses the open-source **ThunderScope Rev 5.3** hardware design by
**EEVengers** (`https://github.com/EEVengers/ThunderScope`, commit
`df2b845927f9`), licensed under **CERN-OHL-P-2.0**. The full unmodified license
text and upstream provenance notice are bundled in
`examples/assets/projects/thunderscope_rev5_3/LICENSE` and `SOURCE.md`.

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
examples/fab_release_package/output/assembly/
examples/fab_release_package/output/bare_board_fab.svg
examples/fab_release_package/output/bare_board_fab_dark.svg
examples/fab_release_package/output/assembly_dnp_crossout.svg
examples/fab_release_package/output/assembly_dnp_crossout_dark.svg
examples/fab_release_package/output/assembly_dnp_omit.svg
examples/fab_release_package/output/assembly_dnp_omit_dark.svg
examples/fab_release_package/output/release_manifest.json
```
