# Fabrication & Virtual Layers in Rust (`kicad-monkey-fab`)

`kicad-monkey-fab` is the pure-Rust manufacturing and virtual-layer engine for KiCad 7–11 PCBs (`MIN_SUPPORTED_PCB_KICAD_MAJOR = 7`, `#![forbid(unsafe_code)]`, no KiCad desktop runtime, no OpenCASCADE).

Every manufacturing output is generated from one normalized whole-nanometre board model (**`FabViewData`**), ensuring copper Gerbers, Excellon drills, IPC-2581B stackups, analytic SVGs, Micro-STEP solids, and all 17 virtual fab layers agree to the exact nanometre.

---

## `FabViewData` & `KiCadFab` Architecture

`FabViewData` converts a parsed `kicad_monkey_core::PcbView` into mathematical **`+Y`-up integer nanometres** (`CoordNm`), normalizing board stackup rows (`FabStackRow`), outer profile + cutouts (`FabProfile`), per-layer items (`FabLayerItems` containing `lands`, `strokes`, `areas`, including KiCad 11 ellipses and arrowheads), holes/slots (`FabHole`), drill spans (`FabDrillPair`), components (`FabComponent`), 3D model attachments (`FabBody3D`), KiCad 11 procedural extruded 3D bodies (`FabExtrudedBody`), and auxiliary origin.

**`KiCadFab`** wraps `FabViewData` with ergonomic single-call and batch exporters:

| Entry Point | Options Struct | Output |
| --- | --- | --- |
| `KiCadFab::from_pcb_file(path)` / `from_pcb_source(src, name)` / `from_pcb_view(&view, name)` | — | Constructs one normalized `FabViewData` reused across all outputs |
| `fab.to_gerbers(&GerberOptions)` | `GerberOptions` (`stem`, `x2`, `use_aux_origin`, `include_profile`, `include_silk`) | `Vec<FabFile>` (`.GTL`, `.GBL`, `.G1`…, `.GTS`, `.GBS`, `.GTP`, `.GBP`, `.GTO`, `.GBO`, `.GM1`) |
| `fab.to_nc_drill(&DrillOptions)` | `DrillOptions` (`stem`, `use_aux_origin`) | `Vec<FabFile>` (multi-span PTH/NPTH + `G85` routed oval slots) |
| `fab.to_ipc2581()` | — | Schema-valid IPC-2581 Rev B `.cvg` XML `String` |
| `fab.to_micro_step()` / `write_layer_step(&view, &LayerStepOptions)` | `LayerStepOptions` | Self-contained ISO 10303-21 Micro-STEP `String` / `LayerStepResult` |
| `fab.to_svg(&SvgOptions)` / `fab.to_layer_svgs(&SvgOptions)` | `SvgOptions` (`stem`, `bottom`, `padding_mm`, `include_silk`) | Analytic composite board SVG `String` or per-layer `Vec<FabFile>` |
| `fab.to_pnp(use_aux_origin)` / `fab.to_bom()` | `bool` | Pick-and-Place centroid CSV and grouped BOM CSV `String` |
| `fab.virtual_layer(name)` / `build_virtual_layer(&view, key)` | Per-layer option structs (`Pin1Options`, `DiodeOptions`, `CapacitorOptions`, `InductorOptions`) | `FabLayerItems` for any of the 17 virtual layers |
| `fab.write_all(out_dir, &FabAllOptions)` | `FabAllOptions` | Writes any combination of Gerbers, drill, IPC-2581B, SVGs, PnP, BOM, Micro-STEP, and virtual-layer Gerbers into `out_dir` |

### Calibration & Performance

`kicad-monkey-fab` is calibrated directly against `kicad-cli 10.0.8` + `gerbv` across all 8 unified `pcb_fab` synthetic test boards (**42/42 P1**, **6/6 P2 drills/slots**, **5/5 P3 silkscreen** — 100.0%) and 22 KiCad `>= 7` real-world boards up to 12 copper layers (**100% copper match**, **39/39 P2 drills/slots**, **189/192 P1** at mean `0.9961 / 0.9996`), running **2.4x–7.5x faster** than the Python `KiCadFabView` pipeline.

---

## All 17 Virtual Fab Layers

`ALL_VIRTUAL_LAYERS` exposes all 17 virtual layers, and `resolve_virtual_layer_key` normalizes common aliases (`BOARD_CUTOUTS`, `PIN_1_TOP`, `PIN_1_BOTTOM`, `CAPS_TOP`, `CAPS_BOTTOM`, `ASSY_OUTLINES_*`, `ASSY_DESIGNATORS_*`):

| Group | Layer Keys | Rust Customization Helpers |
| --- | --- | --- |
| **Board Cutouts** | `CUTOUTS` | `build_virtual_layer(&view, "CUTOUTS")` |
| **Pin 1 / Polarity** | `PIN1_TOP`, `PIN1_BOTTOM` | `pin1::build_pin1_layer(&view, side, &Pin1Options)` (`Pin1Override`, BGA/grid pad detection) |
| **Diodes** | `DIODES_TOP`, `DIODES_BOTTOM` | `diodes::build_diodes_layer(&view, side, &DiodeOptions)` (`DiodeOverride`, `DiodeType`, `DiodeVisibilityMode`) |
| **Passives** | `CAPACITORS_TOP`, `CAPACITORS_BOTTOM`, `INDUCTORS_TOP`, `INDUCTORS_BOTTOM`, `RESISTORS_TOP`, `RESISTORS_BOTTOM` | `passives::build_capacitors_layer_with_options`, `build_inductors_layer_with_options`, `build_resistors_layer` (`CapacitorOptions`, `InductorOptions`) |
| **Assembly** | `ASSEMBLY_OUTLINES_TOP`, `ASSEMBLY_OUTLINES_BOTTOM`, `ASSEMBLY_DESIGNATORS_TOP`, `ASSEMBLY_DESIGNATORS_BOTTOM` | `designator_fit::DesignatorFitSession` (`DEFAULT_OBLIQUE_MIN_ASPECT_RATIO`, `subtract_cutouts`, `pad_envelope`) |
| **Pad Labels** | `PAD_LABELS_TOP`, `PAD_LABELS_BOTTOM` | `build_virtual_layer(&view, "PAD_LABELS_TOP")` |

Any virtual layer's `FabLayerItems` can be rendered straight to Gerber with `render_virtual_gerber(key, &items, shift, x2)` or baked back into a KiCad source file via `bake` / `bake_footprint`.

---

## Board & Footprint `vdoc` Baking (`bake` & `bake_footprint`)

`kicad-monkey-fab` implements the same non-destructive `vdoc` baking workflow exposed by `k3 vdoc` / `kcr vdoc`, using lossless byte-range edits so untouched board and footprint syntax is preserved byte-for-byte:

### Board Baking (`bake.rs`)

- **`bake_virtual_layers_source(source, name, &BakeVirtualLayersOptions)`** (or `bake_virtual_layers_with_view` if you already constructed a `FabViewData`): cleans prior `Virtual_<KEY>` groups (`VIRTUAL_GROUP_PREFIX`) and optional legacy documentation layers (`PcbCleanOptions`), checks for user-layer collisions (`detect_user_layer_collisions`), and stamps reproducible KiCad primitives onto native `F.Fab` / `B.Fab` / `User.*` / `Eco*.User` layers.
- **`VdocLayerPreset`**:
  - `VdocLayerPreset::UserOnly` *(board default)*: all 15 board virtual layers map to dedicated named `User.1`–`User.9` layers with native `front`/`back` flip pairs (`User.6`/`7` outlines, `User.8`/`9` designators; `Eco1.User`/`Eco2.User` for `PAD_LABELS_*`), leaving `F.Fab` / `B.Fab` clean.
  - `VdocLayerPreset::FabOutlines`: outlines stay on `F.Fab` / `B.Fab`; designators move to `User.6` / `User.7`.
  - `VdocLayerPreset::Fab` *(standalone footprint default)*: `ASSEMBLY_OUTLINES_*` + `ASSEMBLY_DESIGNATORS_*` share `F.Fab` / `B.Fab`; other virtual layers go on `User.1`–`User.5` / `Eco1.User` / `Eco2.User`.
- **`DEFAULT_VDOC_PCB_LAYERS`**: defaults to all 15 board virtual layers (`CUTOUTS`, `PIN1_TOP/BOTTOM`, `DIODES_TOP/BOTTOM`, `CAPACITORS_TOP/BOTTOM`, `INDUCTORS_TOP/BOTTOM`, `RESISTORS_TOP/BOTTOM`, `ASSEMBLY_OUTLINES_TOP/BOTTOM`, `ASSEMBLY_DESIGNATORS_TOP/BOTTOM`).

### Standalone Footprint Baking (`bake_footprint.rs`)

- **`build_footprint_fab_view`** + **`bake_virtual_layers_to_footprint_source`**: wraps a standalone `.kicad_mod` inside a temporary 1-footprint `(kicad_pcb ...)` at `(0, 0, 0)` on `F.Cu` with a fixed header byte length so all pad, polarity, diode, and passive heuristics run through the exact same `FabViewData` engine, then emits native footprint-local `fp_line`, `fp_arc`, `fp_circle`, and `fp_poly` forms right before the closing parenthesis of `.kicad_mod`.
- Supports the 7 top-side footprint-applicable layers (`FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS`: `ASSEMBLY_OUTLINES_TOP`, `PIN1_TOP`, `DIODES_TOP`, `CAPACITORS_TOP`, `INDUCTORS_TOP`, `RESISTORS_TOP`, `PAD_LABELS_TOP`; defaults to 6 via `DEFAULT_FOOTPRINT_VIRTUAL_LAYERS`).

```rust
use kicad_monkey_fab::{
    BakeVirtualLayersOptions, DEFAULT_VDOC_PCB_LAYERS, VdocLayerPreset,
    bake_virtual_layers_source, default_kicad_layer_for_virtual_preset,
};

pub fn bake_board_vdoc(pcb_source: &str) -> Result<String, kicad_monkey_fab::FabError> {
    let mut opts = BakeVirtualLayersOptions::default();
    opts.layer_map = DEFAULT_VDOC_PCB_LAYERS
        .iter()
        .filter_map(|&key| {
            default_kicad_layer_for_virtual_preset(key, VdocLayerPreset::FabOutlines)
                .map(|layer| (key.to_owned(), layer.to_owned()))
        })
        .collect();
    let (updated_source, report) = bake_virtual_layers_source(pcb_source, "board", &opts)?;
    println!("Baked {} virtual layer(s)", report.layers.len());
    Ok(updated_source)
}
```

---

## Key Differences vs. Python `KiCadFabView`

`kicad-monkey-fab` is pure Rust with **no Geometer / OpenCASCADE dependency** and **no Python runtime**. Keep these deliberate differences in mind when choosing between the Rust library crate, the native `k3` CLI, and Python `kicad-monkey`:

- **3D STEP HLR outlines**: Standalone `kicad-monkey-fab` derives `ASSEMBLY_OUTLINES_*` from KiCad 11 extruded 3D bodies, native `F.Fab`/`B.Fab` artwork, or pad bounding boxes (no STEP HLR or `dnp_mode="crossout"`). In the `k3` CLI binary, `kicad-cruncher-cli` layers Geometer `2026.12.9` C0 STEP HLR on top via `outline_override`.
- **`CUTOUTS` styling**: Rust `build_virtual_layer(&view, "CUTOUTS")` emits `0.15 mm` cutout outline strokes (no 45° vector hatch or cleared `"CUTOUT"` text callout).
- **`PIN1_*` & `PAD_LABELS_*`**: Rust `PIN1_*` uses the `dot` (+ full BGA pad fill) style with `A`/`K`, `+`/`-`, and inductor markers (no `square`/`pad`/`knockout` styles); `PAD_LABELS_*` emits horizontal (`0°`) stroke labels.
- **Aliases & defaults**: Rust `resolve_virtual_layer_key` accepts `PIN_1_*`, `BOARD_CUTOUTS`, `CAPS_*`, and `ASSY_*` (not `POLARITY_*`), and `DEFAULT_VDOC_PCB_LAYERS` matches Python's 15 default board virtual layers (`VdocLayerPreset::UserOnly`).
- **Wire model**: Rust `FabViewData` uses handwritten `serde` structs rather than the Python `kicad_monkey.fab_view.a0` `msgspec` envelope.

For the complete side-by-side table, see the [Python vs. Native Rust (`kicad-monkey-fab`) Comparison](../virtual_layers.md#python-vs-native-rust-kicad-monkey-fab-parity) and the [Native Rust CLI (`k3`) Guide](../cli/k3.md).

---

## Related

- [Practical Rust Cookbook](cookbook.md) — full Gerber/Drill/IPC-2581/Micro-STEP export recipe.
- [Crate-by-Crate Reference](crates.md) — `kicad-monkey-fab` dependencies and sibling crates.
- [Virtual Fab Layers (All 17 Layers)](../virtual_layers.md) — full virtual layer reference and placement algorithms.
- [Fabrication & Enriched SVG Wire Formats](../format_contracts/fab_and_svg.md) — Gerber X2, Excellon, IPC-2581B, and Micro-STEP conventions.
