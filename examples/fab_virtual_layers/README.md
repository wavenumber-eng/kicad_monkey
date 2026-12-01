# Analytic `KiCadFabView` & Virtual Fab Layers (34-Part Real KiCad 10 Showcase)

This runnable showcase exercises `KiCadFabView` and the virtual fabrication layer suite on `virtual_fab_layers.kicad_pcb` — a real **92.71 × 56.39 mm** KiCad 10 board (`virtual_fab_layers.kicad_pro`, `virtual_fab_layers.kicad_sch`, `virtual_fab_layers.kicad_pcb`) with **34 footprints**, **24 embedded 3D STEP models (`kicad-embed://`)**, and **7 interior board cutouts** (large rectangular cutout, concave/composite cutout + circular hole, and four narrow horizontal/vertical slots including intersecting slots that boolean-union seamlessly).

## Board Inventory

- **ICs (3D STEP embedded)**: `U1` (`OPA333AIDBVR`, SOT-23-5), `U2` (`LPC865M201JBD64/0E`, **45°-rotated LQFP-64**), and `U3` (`MCXA156VMP`, **64-ball BGA `A1`..`H8`**).
- **Connectors**: `J1` (Micro-USB SMD), `J2` / `J3` / `J4` (vertical, right-angle, and straddle-mount USB-C connectors with 3D STEP models), `J5` (right-angle SMA THT with 3D STEP), `J6` (`1x5` THT header), and `J7` (Tag-Connect SWD pads).
- **Diodes & LEDs (11 parts)**: colour-coded Kingbright 0603 LEDs (`D1` yellow, `D2` red, `D4` blue, `D5` green), multi-pad RGB LEDs (`D3`, `D6`), 3-pin SOT-23 switching diode (`D7`, `BAL99-7`), **45°-rotated SMB TVS diode (`D8`, `SMBJ100A`)**, standard rectifier (`D9`, `1N4148W-13-F`), Schottky (`D10`, `1N5819HW-7-F`), and Zener (`D11`, `BZT52C5V6-7-F`).
- **Passives**: polarized tantalum (`C1`, `10µF`), aluminum electrolytic (`C2`, `100µF`), ceramic MLCC (`C3`, `1µF`), power inductors (`L1`, `L2`), and a **45°-rotated 0402 resistor (`R1`, `10kΩ`)**.
- **Fiducials & Test Points**: `FID1`–`FID4` (1 mm fiducials), `TP1` (THT miniature test point with 3D STEP), `TP2`, and `TP3` (SMT test points).

## What This Example Demonstrates

1. **Real 3D STEP HLR Assembly Outlines & Fitted Designators**: Projects all 24 embedded `kicad-embed://` STEP models via Geometer HLR onto `ASSEMBLY_OUTLINES_TOP` and fits component designators cleanly inside each outline (including horizontal framing on 45°-rotated square LQFP-64 `U2` vs 45°-aligned designators on elongated 45° parts `D8` and `R1`).
2. **Composite SVG rendering (`fab.to_svg`)**: Combines physical copper, drills, board profile, 7 hatched interior cutouts, 3D HLR assembly outlines, and shaded virtual layers (`CUTOUTS`, `PIN1_TOP`, `DIODES_TOP`, `CAPACITORS_TOP`, `INDUCTORS_TOP`, `RESISTORS_TOP`, `ASSEMBLY_OUTLINES_TOP`, `ASSEMBLY_DESIGNATORS_TOP`, and `PAD_LABELS_TOP`).
3. **Per-Component Overrides (`DiodeOverride`, `InductorOverride`)**: Demonstrates adding `anode_pad="1"` / `cathode_pad="3"` on 3-pin SOT-23 `D7`, Schottky bar styling on `D10`, and winding-start dot polarity on `L2` without modifying the source `.kicad_pcb`.
4. **Unified Gerber X2, Excellon NC Drill, and IPC-2581B lowering** from the exact same `KiCadFabView` instance.
5. **Idempotent native KiCad baking (`bake_virtual_layers` / `kcr vdoc`)** emitting native KiCad `GrLine`/`GrArc`/`GrCircle`/`GrPoly` primitives grouped under `Virtual_<LAYER_KEY>`.

## Running Locally

```sh
python fab_virtual_layers.py
```

To regenerate all documentation SVGs from `virtual_fab_layers.kicad_pcb`:

```sh
python render_showcase_svgs.py
```

See the full [Virtual Fab Layers Guide](../../docs/virtual_layers.md) and [Fab & KiCadFabView Guide](../../docs/fab.md) for every option dataclass and field.
