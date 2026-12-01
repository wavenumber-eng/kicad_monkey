# Known Limitations & KiCad 11 Compatibility

`kicad-monkey` and `kicad-cruncher` are engineered to be honest about format boundaries so you never hit silent corruption in production manufacturing or CI pipelines.

---

## Supported KiCad Versions & Baseline Format Versions

`kicad-monkey`, `kicad-cruncher`, and the native Rust workspace target **KiCad >= 7** (KiCad 7, 8, 9, and 10, plus KiCad 11 as features freeze). Legacy KiCad 5 and KiCad 6 file formats (such as pre-UUID KiCad 5 pads and legacy `(module ...)` layouts) are intentionally out of scope.

Calibration and oracle verification target **KiCad 10.0.8** baseline S-expression format versions:

| File Kind | KiCad 10.0.8 Baseline Version | Notes |
| --- | --- | --- |
| **`.kicad_pcb` / `.kicad_mod`** | `20260206` | Actively calibrated against `kicad-cli 10.0.8` + `gerbv` across synthetics and real boards up to 12 layers. |
| **`.kicad_sch`** | `20260306` | Hierarchical schematic compilation, bus/alias expansion, and Plotter IR calibrated against `eeschema` 10.0.8. |
| **`.kicad_sym`** | `20251024` | Symbol library parsing, inheritance (`extends`), and targeted lossless edits. |
| **Rust Fresh Typed Authoring** | `20241229` (`KICAD_SOURCE_VERSION_2024_12_29`) | `kicad-monkey-core::pcb_authoring` (`AuthoredPcb` / `AuthoredStandaloneFootprint`) currently validates `version == 20241229` when constructing fresh boards/footprints from scratch. |

---

## KiCad 11 Compatibility — Three Clear Tiers

KiCad 11 introduces new S-expression tokens and primitives on top of the KiCad 10 baseline. Rather than making vague "best-effort" claims, compatibility falls into three clear tiers:

### Tier 1 — Preserved via Lossless Passthrough

Unknown forms outside the strict parse boundaries below survive round-trip edits intact:

- **Python claim-on-parse passthrough**: Unrecognized S-expression subforms are retained on `_unknown_sexp` / `unknown_elements` and re-emitted without stripping.
- **Rust byte-range patching**: `sexpr::apply_patches`, `PcbDocument`, `FootprintView::set_property`, and `vdoc` baking splice exact byte ranges and leave every untouched byte — including unknown top-level KiCad 11 forms, comments, and formatting — completely unmodified. Structural views also retain `extra_declarations` and `unmodeled_fill_settings`.
- **`.kicad_pro` JSON passthrough**: Unrecognized project JSON keys are preserved verbatim across read/write cycles.

### Tier 2 — Strict Parse Boundaries (Will Error on New KiCad 11 Tokens)

In a few places, parsers validate against closed token sets rather than falling back to passthrough. If a KiCad 11 file introduces a new enum variant or subform in one of these spots, parsing will **raise an error** instead of silently misinterpreting geometry:

- **Closed Python enums (strict error)**: `StrokeType`, `PadType`, `PadShape`, and `LayerType` raise an error on unrecognized tokens. *(Note: `FillType` and `SymFillType` instead silently coerce unrecognized tokens to `FillType.NO` / `SymFillType.NONE` — lossy coercion rather than an error or lossless passthrough.)*
- **Strict zone sub-blocks**: `(keepout ...)`, `(placement ...)`, and `(connect_pads ...)` sub-blocks with unrecognized tokens.
- **Rust `WorksheetView`**: Unknown top-level forms inside `.kicad_wks` drawing sheets are rejected.
- **Rust fresh typed PCB/footprint authoring**: `AuthoredPcb` and `AuthoredStandaloneFootprint` enforce `version == 20241229` (`KICAD_SOURCE_VERSION_2024_12_29`); passing a newer version fails validation until authoring bumps its target baseline.

### Tier 3 — Partial or Not Yet Modeled at Typed Object-Model, `FabView`, or Plotter IR Level

The following KiCad 10/11 features are partially supported or not yet lowered across all typed models, fabrication geometry, or Plotter IR paths:

| # | Feature Area | Current Status & Practical Impact |
| --- | --- | --- |
| **1** | **KiCad 11 footprint affine `(transform ...)` (`20260616`)** | Python `KiCadPcb` reads and writes native `(transform (translate X Y) (rotate A) (scale SX SY))` via `FootprintTransform` and supports unit-scale footprint-owned `vdoc` baking. Non-unit-scale footprint baking, version-gated child scaling/rotation in Plotter IR / `FabView`, and Rust `PcbView` `(transform ...)` decoding are still in progress. |
| **2** | **KiCad 11 stroke line endings / arrowheads (`start_shape` / `end_shape`)** | Untyped/ignored in rendering and fabrication; strokes lower without arrowhead or cap shapes. |
| **3** | **KiCad 11 native extruded 3D bodies** | Embedded and external STEP/STP models project via Geometer; native extruded 3D body primitives are not yet parsed. |
| **4** | **Custom DRC rules (`.kicad_dru`) & schematic/PCB constraints** | `.kicad_dru` files are not parsed or evaluated; clearance/constraint checks remain KiCad's domain. |
| **5** | **Schematic `rule_area` non-rect/poly shapes & constraint tokens** | Basic rectangular/polygonal `rule_area` outlines render in Plotter IR; extended shapes and constraint tokens are not modeled. |
| **6** | **Footprint Bezier curves (`fp_curve`) & standalone `.kicad_mod` extended items** | Standard `fp_line`/`fp_arc`/`fp_circle`/`fp_rect`/`fp_poly` are supported; `fp_curve` Beziers and newer extended standalone items are not fully lowered across all paths. |
| **7** | **Custom pad non-polygon / arc primitives in Python** | Rust `PcbPadCustomPrimitive` records typed `PcbPadPrimitiveGeometry`, while Python's custom pad model focuses on polygon primitives and does not lower all non-polygon/arc custom pad primitives. |
| **8** | **Pad/via backdrill, tertiary drill, post-machining & teardrop copper in `FabView`** | Rust `PcbView` parses these metadata fields on pads/vias, but `FabView` / `FabViewData` does not yet emit separate backdrill/tertiary drill files, post-machining passes, or teardrop copper geometry. |
| **9** | **PCB barcodes, images, dimensions, tables & `text_box`es in `FabView`; barcodes & board images in Plotter IR** | `FabView` / `FabViewData` lowers copper, mask, paste, silkscreen, tracks, pads, vias, zones, and stroke/font text — not PCB barcodes, raster images, dimensions, tables, or `text_box`es. Board Plotter IR lowers dimensions, tables, and `text_box`es, but does **not** yet lower PCB barcodes or board raster images (images are lowered in schematic Plotter IR only). |
| **10** | **Zone fill smoothing & new fill modes (no zone re-fill engine)** | KiCad's cached `(filled_polygon ...)` geometry is lowered verbatim into Gerbers, IPC-2581B, SVG, and STEP. `kicad-monkey` does **not** run a copper-zone re-fill or smoothing engine. |
| **11** | **Extended text `effects` / `font` / `justify` tokens** | Core KiCad 7–10 text sizing, bold/italic, mirror, thickness, line spacing, and justification are supported; newly added KiCad 11 `effects`/`font`/`justify` tokens are not yet modeled. |

---

## 3D STEP Models & WRL-Only Models

Embedded `kicad-embed://` STEP/STP payloads are always preferred. When a footprint references an external STEP/STP path (or a `.wrl` path with a `.step`/`.stp` sibling), `kcr toon`, `kcr pcb-svg`, `kcr fab`, `kcr vdoc`, `k3`, and `KiCadFabView` resolve it automatically via installed KiCad `kicad_common.json` path variables, environment variables, and project-relative paths. For strict portable CI runs, pass `--embedded-only` on `pcb-svg`, `toon`, and footprint-mode `vdoc`, or set `KCR_EMBEDDED_MODELS_ONLY=1` to enforce embedded-only resolution across Python `KiCadFabView`, `fab`, and board-mode `vdoc` as well.

Legacy `.wrl`-only models without a `.step`/`.stp` sibling are not converted to STEP and fall back to body or pad outlines. Use `kcr pcb embed-models` to embed external STEP models into a `.kicad_pcb` or `.kicad_mod` in KiCad 10.0.8 native format for cross-machine portability — see [Embedding 3D STEP Models](pcb.md#embedding-3d-step-models).

---

## Pure-Rust vs. Pure-Python Scope

Python (`kicad-monkey` / `kcr`) and Rust (`kicad-monkey-*` / `k3`) are completely independent implementations (pure Python and pure Rust, with no FFI bridge):

- **CLI parity (`kcr` vs. `k3`)**: Ten performance-critical workflows (`bom`, `design`, `fab`/`gerbz`/`ipc2581`, `jlc`, `pcb-layer-step`, `pcb-svg`, `pnp`, `toon`, `vdoc`/`virtual-doc`, `version`) ship in both `kcr` and `k3`; formatted `.xlsx` workbooks and desktop/library utilities remain Python-only. See the canonical [Native Rust CLI (`k3`) Parity Guide](cli/k3.md) for the complete command-by-command matrix and flag differences.
- **Virtual-layer parity (`KiCadFabView` vs. `kicad-monkey-fab`)**: Pure-Rust `kicad-monkey-fab` omits Geometer STEP HLR outlines and uses streamlined cutout/pin-1/pad-label styling compared to Python `KiCadFabView`. See the [Python vs. Native Rust (`kicad-monkey-fab`) Parity Matrix](virtual_layers.md#python-vs-native-rust-kicad-monkey-fab-parity) and [Fabrication & Virtual Layers in Rust](rust/fab.md).
- **Public Rust workspace**: The public `wavenumber-eng/kicad_monkey` repository builds the six pure-Rust library/codegen crates with zero external native sidecars; prebuilt `k3` binaries (`kicad-cruncher-cli`) are packaged separately.

---

## Local Desktop IPC (`kcr daemon` / `kcr plugin`)

Local IPC desktop workflows (`kcr daemon` / `kcr plugin` / `kcr kicad`) are experimental workstation helpers. Every headless manufacturing, SVG, Toon, design-review, and `vdoc` workflow runs cross-platform with zero KiCad installation required.
