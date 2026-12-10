# Known Limitations & KiCad 11 Compatibility

`kicad-monkey` and `kicad-cruncher` are clear about what they read, write, and skip so your manufacturing packages and build checks do not fail quietly.

---

## Supported KiCad & Format Versions

`kicad-monkey`, `kicad-cruncher`, and the native Rust workspace support **KiCad 7 and newer** (KiCad 7, 8, 9, and 10, plus KiCad 11 as its format settles). Older KiCad 5 and KiCad 6 file formats (such as pre-UUID KiCad 5 pads and `(module ...)` layouts) are not supported.

We check our output against **KiCad 10.0.8** for stable formats and **KiCad 10.99.0** (`kicad-cli`) for KiCad 11 features:

| File Kind | KiCad 10.0.8 | KiCad 11 (`10.99.0`) | Notes |
| --- | --- | --- | --- |
| **`.kicad_pcb` / `.kicad_mod`** | `20260206` | `20261031` | Checked against `kicad-cli` and `gerbv` across test boards and real multi-layer layouts up to 12 layers. |
| **`.kicad_sch`** | `20260306` | `20261130` | Sheet compilation, bus/alias expansion, netlists, and Plotter IR checked against `eeschema`. |
| **`.kicad_sym`** | `20251024` | `20261130` | Symbol library parsing, inheritance (`extends`), and in-place edits that leave surrounding formatting untouched. |
| **Building New Boards & Footprints in Rust** | `20241229` & `20260206` | `20261031` | `kicad-monkey-core::pcb_authoring` (`AuthoredPcb` / `AuthoredStandaloneFootprint`) defaults to `20241229` (`KICAD_SOURCE_VERSION_2024_12_29`) and supports KiCad 10 (`20260206`, `KICAD_SOURCE_VERSION_2026_02_06`) and KiCad 11 (`20261031`, `KICAD_SOURCE_VERSION_2026_10_31`) via `with_version(...)` or setting `.version`. |

### Canonical Modern Output on Write

While the readers accept KiCad 7–11 files (including legacy KiCad 7 forms such as `(id <bare-uuid>)` identifiers and unquoted `(members ...)` tokens on `(group ...)` and `(generated ...)` blocks), **`kicad-monkey` always writes in the canonical modern KiCad 8/9/10+ format**—for example, emitting `(uuid "<uuid>")` as the first child of `(generated ...)` and quoting UUID strings inside `(members "<uuid>" ...)`. Boards saved by `kicad-monkey` or `kcr` are validated against modern KiCad (`kicad-cli 10.0+`) and are not intended to be downgraded back into KiCad 7.

---

## KiCad 11 Compatibility — Supported Features & Remaining Gaps

KiCad 11 adds new shapes, attributes, and file features beyond KiCad 10.

### Supported KiCad 11 Features (Checked Against `kicad-cli 10.99.0`)

Unless noted otherwise, every feature below works in both Python and Rust.

- **Ellipses & elliptical arcs (`20260508` / `20261130`)**: Parses, edits, authors in Rust (`pcb_authoring`), and draws `gr_ellipse`, `gr_ellipse_arc`, `fp_ellipse`, `fp_ellipse_arc`, `ellipse`, and `ellipse_arc` across boards, footprints, schematics, and symbols (including arrowheads on elliptical arcs) in Plotter IR, Gerber output, and `FabView`.
- **Extruded 3D bodies (`(model (type extruded) ...)`, `20260410` / `20260930`)**: Parses and authors in Rust (`AuthoredExtrudedModel`) extruded models with automatic footprint outline lookup (courtyard → fab → silkscreen → pad bounds), front/back mirroring, courtyard shrink, and XY/Z placement. Extruded bodies appear on `ASSEMBLY_OUTLINES_TOP` and `ASSEMBLY_OUTLINES_BOTTOM` in `FabView` right alongside STEP models.
- **Multi-footprint libraries, non-component pads, and linked zones**: Parses KiCad 11 `(kicad_footprint_lib ...)` multi-footprint files, and parses and authors in Rust `(pad ... non_component ...)` (`AuthoredPadKind::NonComponent`) and linked placement rule areas (`(zone ... (placement ... (link ...)))` via `AuthoredPlacementLink`).
- **Bold 1.6x stroke multiplier (`20260826`)**: Applies KiCad 11's 1.6x bold stroke width to KiCad stroke-font text in files dated `20260826` or newer, while keeping KiCad 7–10 text widths unchanged.
- **Reference image `rotate`, `opacity`, and PNG DPI scaling (`20260623` / `20261025`)**: Reads, keeps on edit, and draws rotated and semi-transparent schematic images in SVG. Also reads embedded PNG pixel-density (`pHYs`) headers using KiCad 11's scaling rules so non-300-DPI artwork lands at the right physical size.
- **Knocked-out PCB table cells & open filled polylines (`20260803`)**: Draws knocked-out PCB table cells and automatically closes filled schematic and symbol polylines that leave off their final closing point.
- **Escaped stacked pins & pin label display (`20260622` / `20261123`)**: Handles backslash escapes (`\[ \] \, \- \\`) and alphanumeric prefix ranges in stacked pins. Schematic and symbol SVGs draw all five KiCad 11 stacked-pin display modes (`all`, `first`, `first_and_icon`, `first_and_count`, `icon_only`) as well as `stack_icon_on_name`.
- **Pin-to-pad maps, `symbol_override`, and rule-area variants (`20260629` / `20260722` / `20261113`)**: Applies `associated_footprints`, `pin_maps`, and `pin_map_override` during netlist compilation, and supports `symbol_override` in assembly variants. Schematic `rule_area` variant overrides (`dnp`, `exclude_from_sim`, `in_bom`) are also passed down to symbols and sub-sheets inside the area.
- **Live stackup tables, drill charts, drill symbol profiles, and drill maps (`20260901` / `20261030`)**: Parses and preserves `stackup_table`, `drill_chart`, `setup.drill_symbol_profile`, and `drill_map` on edit. Board Plotter IR and SVG draw whatever saved cells are already stored in `stackup_table` and `drill_chart` (including drill-chart marker shapes), but **live drill tables are not automatically recalculated or flushed out**, and `drill_map` graphics are not drawn. Generate custom drill tables or drawings directly from `FabView` drill data.
- **Custom user properties (`custom_property`, `20260831` / `20261015` / `20261106`)**: Keeps `(custom_property "Key" "Value")` key-value pairs intact on PCB items, footprints, schematic items, pins, and symbol library items, and authors them on all PCB and footprint item types in Rust `pcb_authoring`.
- **Footprint `height`, `exclude_from_sim`, and net chains (`20260512` / `20260828` / `20261017`)**: Parses, preserves, and authors in Rust overall footprint `(height ...)`, footprint and variant `exclude_from_sim`, and `net_chain` / `net_chains` entries across schematics and boards.
- **Geometric constraints (`constraint`, `20260624`)**: Reads, preserves, and authors in Rust KiCad 11 board and footprint `(constraint ...)` records (including constraint type, member UUIDs and anchors with vertex ordinals, optional values, driving/reference flags, and custom properties) in both Python (`Constraint`, `ConstraintMember`) and Rust (`PcbConstraint`, `PcbConstraintMember`, `PcbFootprintConstraint`, `AuthoredConstraint`). Constraint solving remains in KiCad.
- **Footprint `(transform ...)` (`20260616`)**: Supports footprint translation, rotation, and scaling across PCB models, Rust `pcb_authoring`, Plotter IR, `FabView`, `k3`, and `vdoc`. Handles scaled pads, oval and round drills, text, and arrowheads, and turns non-uniformly scaled circles and arcs into ellipses. (3D STEP models stay unscaled, matching KiCad.)
- **Line endings & arrowheads (`start_shape` / `end_shape`, `20260710` / `20260818`)**: Parses, keeps on edit, authors in Rust (`pcb_authoring`), and draws line endings in Plotter IR and `FabView`. Supports all five styles (`none`, `arrow`, `arrow_open`, `circle`, `square`), automatic `5 × line_width` or custom sizing, and shortened line bodies on segments, arcs, elliptical arcs, open polylines, and Bezier curves.
- **Footprint Bezier curves (`fp_curve`)**: Supported in Python (`FpCurve`), Rust (`PcbView`), standalone and board Plotter IR, and `FabView`.

For newer KiCad 11 additions beyond the list above, compatibility falls into three tiers:

### Tier 1 — Kept Unchanged on Edit

Unrecognized blocks outside the strict checks below stay intact when you read and write a file:

- **Python**: Unrecognized S-expression blocks are stored on `_unknown_sexp` / `unknown_elements` and written back unchanged.
- **Rust targeted edits**: `sexpr::apply_patches`, `PcbDocument`, `FootprintView::set_property`, and `vdoc` edit only the exact bytes that changed, leaving unknown KiCad 11 blocks, comments, and formatting untouched. Read-only views also keep unrecognized options on graphics and zones.
- **`.kicad_pro` project files**: Unrecognized JSON keys are kept as-is when reading and writing.

### Tier 2 — Strict Parse Checks (Will Error on New KiCad 11 Tokens)

In a few places, the parsers only accept known values rather than keeping unknown ones. If a newer KiCad 11 file adds an option in one of these spots, parsing **raises an error** instead of guessing at the geometry:

- **Strict Python enums**: `StrokeType`, `PadType`, `PadShape`, and `LayerType` raise an error on unrecognized tokens. *(Note: `FillType` and `SymFillType` instead fall back to `FillType.NO` and `SymFillType.NONE`.)*
- **Strict zone sub-blocks**: `(keepout ...)`, `(placement ...)`, and `(connect_pads ...)` raise an error on unrecognized tokens (other than `link`, which is supported).
- **Rust `WorksheetView`**: Unrecognized top-level blocks inside `.kicad_wks` drawing sheets are rejected.
- **Building new boards and footprints from scratch in Rust**: `AuthoredPcb` and `AuthoredStandaloneFootprint` accept `20241229` (`KICAD_SOURCE_VERSION_2024_12_29`, default), `20260206` (`KICAD_SOURCE_VERSION_2026_02_06`, KiCad 10), and `20261031` (`KICAD_SOURCE_VERSION_2026_10_31`, KiCad 11). Unrecognized version numbers and version-gated features on older targets (such as KiCad 10 rounded rectangles or KiCad 11 non-unit footprint scales, ellipses, line endings, extruded 3D bodies, constraints, custom properties, `non_component` pads, linked placement rule areas, or `net_chains`) raise an error rather than emitting mismatched syntax.

### Tier 3 — Partial or Not Yet Supported in Models, `FabView`, or Plotter IR

These KiCad 10/11 features are only partly supported, or not yet handled everywhere:

| # | Feature | Status & Limits |
| --- | --- | --- |
| **1** | **Custom DRC rules (`.kicad_dru`) & constraint solver** | `.kicad_dru` files are not read or checked, and geometric constraints are not solved—clearance checks and constraint solving stay in KiCad (board and footprint `(constraint ...)` records are parsed and preserved as typed data). |
| **2** | **Schematic `rule_area` extra shapes & constraints** | Rectangular and polygonal `rule_area` outlines draw in Plotter IR and apply `dnp`, `exclude_from_sim`, and `in_bom` variant overrides to enclosed items; other shapes and constraint options are not supported yet. |
| **3** | **Extra items in standalone `.kicad_mod` files** | Standard `fp_line`, `fp_arc`, `fp_circle`, `fp_ellipse`, `fp_ellipse_arc`, `fp_rect`, `fp_poly`, and `fp_curve` work in both Python and Rust; newer items inside standalone footprints (such as embedded zones or tables) are not drawn in standalone footprint Plotter IR. |
| **4** | **Custom pad `gr_rect` / `gr_curve` primitives in Python** | Rust reads all custom pad shapes into `PcbPadPrimitiveGeometry`. Python `KiCadFabView` handles `gr_poly`, `gr_line`, `gr_arc`, and `gr_circle` custom pad primitives, while `gr_rect` and `gr_curve` custom pad primitives are not yet lowered in Python. |
| **5** | **Pad/via backdrill, tertiary drill, post-machining & teardrop copper in `FabView`** | Rust `PcbView` reads these fields on pads and vias, but `FabView` / `FabViewData` does not yet generate separate backdrill/tertiary drill files, post-machining passes, or teardrop copper geometry. |
| **6** | **PCB annotations, live drill tables, images & `drill_map` graphics** | `FabView` / `FabViewData` draws copper, mask, paste, silkscreen, tracks, pads, vias, zones, and text—not PCB barcodes, raster images, dimensions, tables, or `text_box` items. Board Plotter IR draws dimensions, `text_box` items, `table`, and already-saved `stackup_table` / `drill_chart` cells, but **does not flush out or recompute live drill tables** (users are encouraged to generate their own custom drill tables from `FabView` drill data instead) and skips PCB barcodes, board raster images (only schematic images are drawn), and live `drill_map` overlays (`drill_map` data is preserved on edit). |
| **7** | **Zone re-fill & curved polygon edges in `FabView`** | KiCad's cached `(filled_polygon ...)` geometry goes straight into Gerbers, IPC-2581B, SVG, and STEP—`kicad-monkey` does **not** run a copper-zone re-fill or smoothing engine. When a `gr_poly`, `fp_poly`, or `filled_polygon` contains `(arc ...)` entries inside `(pts ...)`, the parser keeps them verbatim on edit, while `FabView` currently consumes the `xy` vertices (non-polygon circles, rounded rects, capsules, and arcs still emit true arcs). |
| **8** | **Extended text `effects`, `font`, and `justify` options** | Core KiCad 7–11 text options (size, bold/italic with the KiCad 11 1.6x bold stroke multiplier, mirror, thickness, line spacing, and alignment) are supported; other newly added KiCad 11 options are not yet handled. |

---

## 3D STEP Models, Geometer HLR & WRL-Only Models

3D Toon illustrations, assembly hidden-line-removal (HLR) overlays, and whole-board 3D `step`/`glb` exports in both Python (`kcr`) and Rust (`k3`) run on **Geometer `2026.12.9`** (`C0` chained paths and circular arcs by default, configurable via `line_mode` and `arc_tolerance_mm`).

Embedded `kicad-embed://` STEP/STP models are always preferred. When a footprint points to an external STEP/STP file (or a `.wrl` file with a `.step`/`.stp` sibling), `kcr toon`, `kcr pcb-svg`, `kcr step`, `kcr glb`, `kcr fab`, `kcr vdoc`, `k3`, and `KiCadFabView` find it automatically using KiCad's `kicad_common.json` path variables, environment variables, and project-relative paths. For portable CI runs, pass `--embedded-only` to `pcb-svg`, `toon`, `step`, `glb`, or footprint-mode `vdoc`. You can also set `KCR_EMBEDDED_MODELS_ONLY=1` to restrict Python `KiCadFabView`, `fab`, and board-mode `vdoc` to embedded models too.

Legacy `.wrl`-only models without a `.step`/`.stp` sibling are not converted to STEP and fall back to extruded body, fab, or pad outlines. Use `kcr pcb embed-models` to embed external STEP models into a `.kicad_pcb` or `.kicad_mod` in KiCad's native embedded format so your project renders the same on any machine — see [Embedding 3D STEP Models](pcb.md#embedding-3d-step-models).

---

## Pure-Rust vs. Pure-Python Scope

Python (`kicad-monkey` / `kcr`) and Rust (`kicad-monkey-*` / `k3`) are completely independent implementations (pure Python and pure Rust, with no FFI bridge):

- **Shared CLI commands (`kcr` vs. `k3`)**: Twelve core commands (`bom`, `design`, `fab`/`gerbz`/`ipc2581`, `glb`, `jlc`, `pcb-layer-step`, `pcb-svg`, `pnp`, `step`, `toon`, `vdoc`/`virtual-doc`, `version`) ship in both `kcr` and `k3`; formatted `.xlsx` workbooks and desktop/library utilities remain Python-only. See the [Native Rust CLI (`k3`) Guide](cli/k3.md) for the full command comparison and flag differences.
- **Virtual layers & 3D HLR (`KiCadFabView` vs. `kicad-monkey-fab` vs. `k3`)**: The standalone `kicad-monkey-fab` Rust library crate stays pure Rust with no Geometer dependency (so it renders KiCad 11 extruded 3D bodies plus fab/courtyard outlines, with simpler cutout, pin-1, and pad-label styling than Python `KiCadFabView`). The `k3` Rust CLI wires in Geometer `2026.12.9` for full STEP 3D HLR, `C0` Toon rendering, and whole-board `step`/`glb` assemblies alongside Python `kcr`. See the [Python vs. Native Rust (`kicad-monkey-fab`) Comparison](virtual_layers.md#python-vs-native-rust-kicad-monkey-fab-parity) and [Fabrication & Virtual Layers in Rust](rust/fab.md).
- **Public Rust workspace**: The public `wavenumber-eng/kicad_monkey` repository builds the six pure-Rust library and codegen crates with no external native dependencies; prebuilt `k3` binaries (`kicad-cruncher-cli`) are packaged separately.

---

## KiCad IPC Plugin & Live Mode Limits

Every manufacturing, SVG, Toon, design-review, and file-mode `vdoc` command runs headlessly and cross-platform with no KiCad installation required.

For interactive workstation workflows inside a running KiCad 9+ editor (verified end-to-end on KiCad 10.0.8 and KiCad 11 / `10.99`), install the optional live IPC extra (`uv tool install --force "kicad-cruncher[live]"`) and run `kcr plugin install`. See the [KiCad IPC Plugin & Control Panel Guide](plugin.md).

Keep these upstream KiCad IPC and lock-file constraints in mind (in both KiCad `10.0` and current KiCad `10.99` / v11):

- **Layer display names & front/back pairs:** KiCad's IPC API exposes `GetBoardLayerName` and `SetBoardEnabledLayers`, but does not yet provide a `SetBoardLayerName` or `SetBoardLayerType` RPC (`UpdateBoardStackup` is also unimplemented). Assigning custom `User.1`–`User.9` names (`CUTOUTS`, `F.Pin1`, `F.Assembly Outlines`, `F.Assembly Designators`, …) and native `front`/`back` flip pairs therefore uses `kcr vdoc --live --reload`.
- **Footprint-owned child graphics:** Direct IPC `CreateItems` does not persist new graphic primitives inside placed footprints across commits, so footprint-owned virtual graphics also use `--live --reload`. Pure `--live` without `--reload` places board-level `Virtual_*` groups and pushes 2–3 KiCad IPC undo steps (and still writes unlocked sibling `.kicad_sch` files when `--stamp-params` is set unless `--no-sync-sch` is passed).
- **Reload saves unsaved edits and clears PCB undo history:** Running `kcr vdoc --live --reload` (or clicking **Refresh Virtual Layers** in the Control Panel) saves unsaved PCB changes, validates the board with `kicad-cli`, and reloads via `RevertDocument`, which clears KiCad's in-memory PCB undo stack. Bounded `pre-save__` and `pre-reload__` snapshots are kept under `<board_dir>/.kcr-backups/`.
- **Open schematic sheets are skipped during parameter stamping:** Any `.kicad_sch` sheet currently open in Eeschema (holding a `~<name>.kicad_sch.lck` or same-stem `.kicad_pro.lck` lock file) is skipped with a warning during `--stamp-params` to protect unsaved schematic edits. Save and close Eeschema to sync schematic symbol properties.
