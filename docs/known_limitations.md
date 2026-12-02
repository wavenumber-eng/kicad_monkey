# Known Limitations & KiCad 11 Compatibility

`kicad-monkey` and `kicad-cruncher` are clear about what they read, write, and skip so your manufacturing packages and build checks do not fail quietly.

---

## Supported KiCad & Format Versions

`kicad-monkey`, `kicad-cruncher`, and the native Rust workspace target **KiCad >= 7** (KiCad 7, 8, 9, and 10, plus KiCad 11 as features freeze). Legacy KiCad 5 and KiCad 6 file formats (such as pre-UUID KiCad 5 pads and legacy `(module ...)` layouts) are not supported.

We check our output against **KiCad 10.0.8** for stable formats and **KiCad 10.99.0** (`kicad-cli`) for KiCad 11 features:

| File Kind | KiCad 10.0.8 Baseline | KiCad 11 (`10.99.0`) Coverage | Notes |
| --- | --- | --- | --- |
| **`.kicad_pcb` / `.kicad_mod`** | `20260206` | `20261031` | Checked against `kicad-cli` and `gerbv` across test boards and real multi-layer layouts up to 12 layers. |
| **`.kicad_sch`** | `20260306` | `20261130` | Sheet compilation, bus/alias expansion, netlists, and Plotter IR checked against `eeschema`. |
| **`.kicad_sym`** | `20251024` | `20261130` | Symbol library parsing, inheritance (`extends`), and targeted lossless edits. |
| **Building New Boards & Footprints in Rust** | `20241229` (`KICAD_SOURCE_VERSION_2024_12_29`) | — | `kicad-monkey-core::pcb_authoring` (`AuthoredPcb` / `AuthoredStandaloneFootprint`) expects `version == 20241229` when building new boards or footprints from scratch. |

---

## KiCad 11 Compatibility — Supported Features & Remaining Gaps

KiCad 11 adds new shapes, attributes, and file features beyond KiCad 10.

### Supported KiCad 11 Features (Checked Against `kicad-cli 10.99.0`)

- **Native ellipses & elliptical arcs (`20260508` / `20261130`)**: Supported in Python and Rust for parsing, lossless editing, Plotter IR, Gerber, and `FabView` across boards, footprints, schematics, and symbols (`gr_ellipse`, `gr_ellipse_arc`, `fp_ellipse`, `fp_ellipse_arc`, `ellipse`, `ellipse_arc`), including arrowheads on elliptical arcs.
- **Extruded 3D bodies (`(model (type extruded) ...)`, `20260410` / `20260930`)**: Parsed in Python and Rust with automatic footprint outline lookup (courtyard → fab → silkscreen → pad bounds), front/back mirroring, courtyard shrink, and XY/Z placement. Extruded bodies appear on `ASSEMBLY_OUTLINES_TOP` and `ASSEMBLY_OUTLINES_BOTTOM` in `FabView` right alongside STEP models.
- **Multi-footprint libraries, non-component pads, and linked zones**: Parses KiCad 11 `(kicad_footprint_lib ...)` multi-footprint files, `(pad ... non_component ...)`, and `(zone ... (placement ... (link ...)))` cleanly across Python and Rust.
- **Bold 1.6x stroke multiplier (`20260826`)**: Applies KiCad 11's 1.6x bold stroke width to KiCad stroke-font text in files dated `20260826` or newer, while keeping KiCad 7–10 text widths unchanged.
- **Reference image `rotate` & `opacity`, `table_cell` `knockout`, and closed filled polylines (`20260803`)**: Parses and preserves image rotation and opacity across read and write, draws knocked-out PCB table cells, and closes filled schematic and symbol polylines that omit their final closing point.
- **Escaped stacked pins & pin display (`20260622` / `20261123`)**: Handles backslash escapes (`\[ \] \, \- \\`) and alphanumeric prefix ranges in stacked pins in Python and Rust, and parses and preserves pin `number_display` and `stack_icon_on_name` attributes.
- **Pin-to-pad maps & variant `symbol_override` (`20260629` / `20260722`)**: Applies symbol `associated_footprints`, `pin_maps`, and `pin_map_override` during netlist compilation, and supports `symbol_override` in assembly variants across Python and Rust.
- **Footprint `(transform ...)` (`20260616`)**: Supports footprint translation, rotation, and scaling in Python and Rust across PCB models, Plotter IR, `FabView`, `k3`, and `vdoc`. Handles non-uniform scaling of circles and arcs into ellipses, scaled pads, oval and round drills, text, and arrowheads. (3D STEP models stay unscaled, matching KiCad.)
- **Line endings & arrowheads (`start_shape` / `end_shape`, `20260710` / `20260818`)**: Parsed, preserved on edit, and drawn in Plotter IR and `FabView` in Python and Rust. Supports all five styles (`none`, `arrow`, `arrow_open`, `circle`, `square`), automatic `5 × line_width` or custom sizing, and shortened line bodies on segments, arcs, elliptical arcs, open polylines, and Bezier curves.
- **Footprint Bezier curves (`fp_curve`)**: Supported across Python `FpCurve`, Rust `PcbView`, standalone and board Plotter IR, and Python and Rust `FabView`.

For newer KiCad 11 additions beyond the list above, compatibility falls into three tiers:

### Tier 1 — Kept Unchanged on Edit

Unrecognized blocks outside the strict checks below stay intact when you read and write a file:

- **Python preservation**: Unrecognized S-expression blocks stay on `_unknown_sexp` / `unknown_elements` and are written back unchanged.
- **Rust targeted edits**: `sexpr::apply_patches`, `PcbDocument`, `FootprintView::set_property`, and `vdoc` edit only the exact bytes that changed, leaving unknown KiCad 11 blocks, comments, and formatting untouched. Read-only views also keep unrecognized options on graphics and zones.
- **`.kicad_pro` project files**: Unrecognized JSON keys are kept as-is when reading and writing.

### Tier 2 — Strict Parse Checks (Will Error on New KiCad 11 Tokens)

In a few places, the parsers only accept known values rather than keeping unknown ones. If a newer KiCad 11 file adds an option in one of these spots, parsing **raises an error** instead of guessing at the geometry:

- **Strict Python enums**: `StrokeType`, `PadType`, `PadShape`, and `LayerType` raise an error on unrecognized tokens. *(Note: `FillType` and `SymFillType` instead fall back to `FillType.NO` and `SymFillType.NONE`.)*
- **Strict zone sub-blocks**: `(keepout ...)`, `(placement ...)`, and `(connect_pads ...)` sub-blocks with unrecognized tokens (beyond `link`, which is supported).
- **Rust `WorksheetView`**: Unrecognized top-level blocks inside `.kicad_wks` drawing sheets are rejected.
- **Building new boards and footprints from scratch in Rust**: `AuthoredPcb` and `AuthoredStandaloneFootprint` expect `version == 20241229` (`KICAD_SOURCE_VERSION_2024_12_29`) and raise an error on newer version numbers until their target format is updated.

### Tier 3 — Partial or Not Yet Supported in Models, `FabView`, or Plotter IR

These KiCad 10/11 features are only partly supported, or not yet handled everywhere:

| # | Feature Area | Current Status & Practical Impact |
| --- | --- | --- |
| **1** | **Custom DRC rules (`.kicad_dru`) & schematic/PCB constraints** | `.kicad_dru` files are not parsed or evaluated; clearance and constraint checks stay in KiCad. |
| **2** | **Schematic `rule_area` extended shapes & constraints** | Rectangular and polygonal `rule_area` outlines draw in Plotter IR; other shapes and constraint options are not yet supported. |
| **3** | **Standalone `.kicad_mod` extended items** | Standard `fp_line`, `fp_arc`, `fp_circle`, `fp_ellipse`, `fp_ellipse_arc`, `fp_rect`, `fp_poly`, and `fp_curve` are supported across Python and Rust; newer extended standalone `.kicad_mod` items (such as embedded zones or tables) are not rendered in standalone footprint IR. |
| **4** | **Non-polygon custom pad shapes in Python** | Rust reads all custom pad shapes into `PcbPadPrimitiveGeometry`, while Python's custom pad model focuses on polygons and does not yet handle every arc or non-polygon shape. |
| **5** | **Pad/via backdrill, tertiary drill, post-machining & teardrop copper in `FabView`** | Rust `PcbView` reads these fields on pads and vias, but `FabView` / `FabViewData` does not yet generate separate backdrill/tertiary drill files, post-machining passes, or teardrop copper geometry. |
| **6** | **PCB barcodes, images, dimensions, tables & `text_box`es in `FabView`; barcodes & board images in Plotter IR** | `FabView` / `FabViewData` renders copper, mask, paste, silkscreen, tracks, pads, vias, zones, and stroke/font text — not PCB barcodes, raster images, dimensions, tables, or `text_box`es. Board Plotter IR renders dimensions, tables, and `text_box`es, but does **not** yet render PCB barcodes or board raster images (images render in schematic Plotter IR only). |
| **7** | **Zone fill smoothing & new fill modes (no zone re-fill engine)** | KiCad's cached `(filled_polygon ...)` geometry goes straight into Gerbers, IPC-2581B, SVG, and STEP. `kicad-monkey` does **not** run a copper-zone re-fill or smoothing engine. |
| **8** | **Extended text `effects`, `font`, and `justify` options** | Core KiCad 7–11 text options (size, bold/italic with the KiCad 11 1.6x bold stroke multiplier, mirror, thickness, line spacing, and alignment) are supported; other newly added KiCad 11 options are not yet handled. |
| **9** | **Net chains (`net_chain`)** | KiCad 11 net-chain blocks are kept unchanged on read and write, but are not yet exposed as typed schematic or PCB objects. |

---

## 3D STEP Models & WRL-Only Models

Embedded `kicad-embed://` STEP/STP models are always preferred. When a footprint references an external STEP/STP path (or a `.wrl` path with a `.step`/`.stp` sibling), `kcr toon`, `kcr pcb-svg`, `kcr fab`, `kcr vdoc`, `k3`, and `KiCadFabView` resolve it automatically via installed KiCad `kicad_common.json` path variables, environment variables, and project-relative paths. For portable CI runs, pass `--embedded-only` on `pcb-svg`, `toon`, and footprint-mode `vdoc`, or set `KCR_EMBEDDED_MODELS_ONLY=1` to use only embedded models across Python `KiCadFabView`, `fab`, and board-mode `vdoc` as well.

Legacy `.wrl`-only models without a `.step`/`.stp` sibling are not converted to STEP and fall back to extruded body, fab, or pad outlines. Use `kcr pcb embed-models` to embed external STEP models into a `.kicad_pcb` or `.kicad_mod` in KiCad 10.0.8 native format so your project renders the same on any machine — see [Embedding 3D STEP Models](pcb.md#embedding-3d-step-models).

---

## Pure-Rust vs. Pure-Python Scope

Python (`kicad-monkey` / `kcr`) and Rust (`kicad-monkey-*` / `k3`) are completely independent implementations (pure Python and pure Rust, with no FFI bridge):

- **Shared CLI commands (`kcr` vs. `k3`)**: Ten performance-critical workflows (`bom`, `design`, `fab`/`gerbz`/`ipc2581`, `jlc`, `pcb-layer-step`, `pcb-svg`, `pnp`, `toon`, `vdoc`/`virtual-doc`, `version`) ship in both `kcr` and `k3`; formatted `.xlsx` workbooks and desktop/library utilities remain Python-only. See the [Native Rust CLI (`k3`) Guide](cli/k3.md) for the full command comparison and flag differences.
- **Virtual layers (`KiCadFabView` vs. `kicad-monkey-fab`)**: Pure-Rust `kicad-monkey-fab` omits Geometer STEP HLR outlines and uses streamlined cutout, pin-1, and pad-label styling compared to Python `KiCadFabView` (both Python and Rust include KiCad 11 extruded 3D bodies on `ASSEMBLY_OUTLINES_TOP` and `ASSEMBLY_OUTLINES_BOTTOM`). See the [Python vs. Native Rust (`kicad-monkey-fab`) Comparison](virtual_layers.md#python-vs-native-rust-kicad-monkey-fab-parity) and [Fabrication & Virtual Layers in Rust](rust/fab.md).
- **Public Rust workspace**: The public `wavenumber-eng/kicad_monkey` repository builds the six pure-Rust library and codegen crates with no external native dependencies; prebuilt `k3` binaries (`kicad-cruncher-cli`) are packaged separately.

---

## Local Desktop IPC (`kcr daemon` / `kcr plugin`)

Local IPC desktop workflows (`kcr daemon` / `kcr plugin` / `kcr kicad`) are experimental workstation helpers. Every headless manufacturing, SVG, Toon, design-review, and `vdoc` workflow runs cross-platform with no KiCad installation required.
