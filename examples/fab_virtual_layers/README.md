# fab_virtual_layers

Exercise `KiCadFabView` and the complete virtual fabrication layer suite on
`virtual_fab_layers.kicad_pcb` — a real **92.71 × 56.39 mm** KiCad 10 board
with **34 footprints**, **24 embedded 3D STEP models (`kicad-embed://`)**, and
**7 interior board cutouts** (rectangular, composite/circular, and intersecting
slots).

The showcase projects all 24 embedded STEP models via Geometer HLR onto
`ASSEMBLY_OUTLINES_TOP`, fits designators inside each outline, renders Paper and
Dark composite and focused virtual-layer SVGs, lowers Gerber X2 / Excellon NC
Drill / IPC-2581B from the same view, and verifies idempotent native KiCad
`User.*` baking (`vdoc`).

## What It Shows

1. **Real 3D STEP HLR Assembly Outlines & Fitted Designators**: Projects all 24 embedded `kicad-embed://` STEP models via `AssemblyOutlineLayerOptions` and `AssemblyDesignatorLayerOptions` (cached in-memory with `AssemblyHlrCache`).
2. **Composite & Focused SVG Rendering (`Fab.to_svg`)**: Combines physical copper, drills, board profile, 7 hatched interior cutouts, 3D HLR assembly outlines, and shaded virtual layers (`CUTOUTS`, `PIN1_TOP`, `DIODES_TOP`, `CAPACITORS_TOP`, `INDUCTORS_TOP`, `RESISTORS_TOP`, `ASSEMBLY_OUTLINES_TOP`, `ASSEMBLY_DESIGNATORS_TOP`, and `PAD_LABELS_TOP`) in Paper and Dark themes.
3. **Per-Component Overrides (`DiodeOverride`, `InductorOverride`)**: Configures anode/cathode pads on 3-pin SOT-23 `D7`, Schottky bar styling on `D10`, and winding-start dot polarity on `L2` without modifying the source `.kicad_pcb`.
4. **Unified Gerber X2, Excellon NC Drill, and IPC-2581B Lowering**: Calls `Fab.to_gerbers()`, `Fab.to_nc_drill()`, and `Fab.to_ipc2581()` from the exact same `KiCadFabView`.
5. **Idempotent Native KiCad Baking (`KiCadPcb.bake_virtual_layers`)**: Writes native KiCad primitives grouped under `Virtual_<LAYER_KEY>` using `BakeVirtualLayersOptions`.

## Board Inventory

- **ICs (3D STEP embedded)**: `U1` (`OPA333AIDBVR`, SOT-23-5), `U2` (`LPC865M201JBD64/0E`, 45°-rotated LQFP-64), and `U3` (`MCXA156VMP`, 64-ball BGA `A1`..`H8`).
- **Connectors**: `J1` (Micro-USB SMD), `J2` / `J3` / `J4` (vertical, right-angle, and straddle-mount USB-C connectors with 3D STEP models), `J5` (right-angle SMA THT with 3D STEP), `J6` (`1x5` THT header), and `J7` (Tag-Connect SWD pads).
- **Diodes & LEDs (11 parts)**: color-coded 0603 LEDs (`D1`, `D2`, `D4`, `D5`), multi-pad RGB LEDs (`D3`, `D6`), 3-pin SOT-23 switching diode (`D7`), 45°-rotated SMB TVS diode (`D8`), standard rectifier (`D9`), Schottky (`D10`), and Zener (`D11`).
- **Passives & Test Points**: tantalum (`C1`), electrolytic (`C2`), ceramic (`C3`), power inductors (`L1`, `L2`), 45°-rotated 0402 resistor (`R1`), fiducials (`FID1`–`FID4`), and test points (`TP1`–`TP3`).

## Input

```text
examples/fab_virtual_layers/virtual_fab_layers.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/fab_virtual_layers/fab_virtual_layers.py
```

To regenerate the full set of documentation guide SVGs under `assets/images/virtual_layers/`:

```sh
uv run python examples/fab_virtual_layers/render_showcase_svgs.py
```

## Output

```text
examples/fab_virtual_layers/output/virtual_fab_layers.svg
examples/fab_virtual_layers/output/virtual_fab_layers_dark.svg
examples/fab_virtual_layers/output/virtual_cutouts.svg
examples/fab_virtual_layers/output/virtual_cutouts_dark.svg
examples/fab_virtual_layers/output/virtual_pin1.svg
examples/fab_virtual_layers/output/virtual_pin1_dark.svg
examples/fab_virtual_layers/output/virtual_diodes.svg
examples/fab_virtual_layers/output/virtual_diodes_dark.svg
examples/fab_virtual_layers/output/virtual_passives.svg
examples/fab_virtual_layers/output/virtual_passives_dark.svg
examples/fab_virtual_layers/output/virtual_pad_labels.svg
examples/fab_virtual_layers/output/virtual_pad_labels_dark.svg
```

See the full [Virtual Fab Layers Guide](../../docs/virtual_layers.md) and [Fab & KiCadFabView Guide](../../docs/fab.md) for every option dataclass and field.
