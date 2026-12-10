# KiCadPcb & Board Model

`KiCadPcb` parses modern **KiCad 7–11** `.kicad_pcb` S-expression files into typed Python objects with lossless round-trip serialization. Older KiCad 5 and KiCad 6 board formats are not supported.

```python
from kicad_monkey import KiCadPcb

pcb = KiCadPcb.from_file("board.kicad_pcb")
print(f"{len(pcb.footprints)} footprints, {len(pcb.segments)} tracks, {len(pcb.vias)} vias")

for fp in pcb.footprints:
    ref = fp.get_property("Reference")
    print(ref, fp.library_link, fp.layer, (fp.at_x, fp.at_y, fp.at_angle))

# Lossless round-trip
pcb.save("board_out.kicad_pcb")
```

## Footprint placement

A placed board footprint exposes a typed `FootprintTransform` through `fp.transform`.
For the legacy `(at X Y A)` format it supplies the same position and angle with
unit scale. For the KiCad 11 `(transform (translate X Y) (rotate A) (scale SX SY))`
format it reads all five values and writes the native form back. KiCad introduced
the transform in board file version `20260616`.

```python
from dataclasses import replace
from kicad_monkey import FootprintTransform, KiCadPcb

pcb = KiCadPcb.from_file("board.kicad_pcb")
fp = pcb.footprints[0]
pose: FootprintTransform = fp.transform
board_x, board_y = pose.map_point(1.0, -2.0)
if fp.has_native_transform:
    fp.transform = replace(pose, x_mm=pose.x_mm + 1.0)
```

`map_point` scales along the footprint axes, rotates in KiCad's convention, then
applies translation. `map_vector` omits translation. Both use millimetres with
positive Y down and rotation in degrees. Board side still comes from the footprint
layer. KiCad stores the children of a back-side footprint already mirrored.

`at_x`, `at_y`, and `at_angle` remain readable and writable for either format.
Use those attributes to edit a legacy position while keeping the legacy encoding.
Assigning `fp.transform` selects the native form. If you want to add native transforms
to an older board, migrate it in KiCad 11 first so the header and
child coordinate conventions are consistent.

Both Python (`KiCadPcb`, `pcb_to_ir`, `KiCadFabView`, `vdoc`) and Rust (`PcbView`,
`board_plot_document`, `kicad-monkey-fab`, `k3`) handle scaled footprints — including
non-uniform `(scale SX SY)` circle/arc ellipse tessellation, pad scale conjugation,
oval/round drill scaling, text size/thickness scaling, and footprint-owned `vdoc`
baking. 3D STEP models stay unscaled, matching KiCad 11 C++. Stroke line endings
(`start_shape` / `end_shape` — `none`, `arrow`, `arrow_open`, `circle`, `square`)
and footprint Bezier curves (`fp_curve`) are also parsed, preserved on save, and
drawn across Plotter IR and `FabView`.

## KiCad 11 Geometric Constraints & Board Additions

KiCad 11 (`20260624`) board and footprint `(constraint ...)` blocks are parsed into typed `Constraint` and `ConstraintMember` objects in Python (`pcb.constraints`, `fp.constraints`, `KiCadPcbProjection.constraints()`, and standalone `KiCadFootprint.constraints`) and `PcbConstraint` / `PcbConstraintMember` / `PcbFootprintConstraint` in Rust (`PcbView::constraints`, `PcbView::footprint_constraints`, `FootprintView::constraints`):

```python
from kicad_monkey import KiCadPcb

pcb = KiCadPcb.from_file("board.kicad_pcb")
for c in pcb.constraints:
    print(c.constraint_type, c.value, c.driving, [(m.item_uuid, m.anchor, m.index) for m in c.members])
```

Board and footprint models also read and preserve KiCad 11 ellipses and elliptical arcs (`gr_ellipse`, `gr_ellipse_arc`, `fp_ellipse`, `fp_ellipse_arc`), procedural extruded 3D bodies (`(model (type extruded) ...)`), multi-footprint `(kicad_footprint_lib ...)` libraries, non-component pads, linked zones, live `stackup_table` / `drill_chart` / `drill_map` / `drill_symbol_profile` records, `net_chains`, footprint `height`, and `(custom_property ...)` pairs.

## Key Capabilities

- **Full Board AST**: footprints, pads (all shapes including `roundrect`, `chamfered_rect`, `trapezoid`, `custom`), tracks, track arcs, vias (including blind/buried/microvia spans and tenting), copper zones & filled polygons, graphics, text/textboxes, dimensions, groups, generated items (e.g., tuning patterns), embedded 3D STEP/WRL files, and stackup tables.
- **Canonical Modern Output**: reads both legacy KiCad 7 `(id <bare-uuid>)` and modern KiCad 8–11 `(uuid "...")` identifiers on `(group ...)` and `(generated ...)` objects, and always writes the canonical modern KiCad 8+ form (`(uuid "...")` first, quoted `(members "..." ...)`). See [Canonical Modern Output on Write](known_limitations.md#canonical-modern-output-on-write).
- **Layer Flash Policy**: `PcbLayerFlashResolver.from_board(pcb)` resolves connected-only vs all-copper pad/via flashing identically to KiCad.
- **Analytic Fabrication**: `pcb.fab()` creates a shared `KiCadFabView` for Gerber, NC Drill, IPC-2581B, SVG, Micro-STEP, and all 17 virtual fab layers.
- **Virtual Documentation Baking**: `pcb.bake_virtual_layers(...)` writes grouped native graphics onto KiCad `User.*` layers.

## Embedding 3D STEP Models

All headless 3D-aware commands (`kcr toon`, `kcr pcb-svg`, `kcr fab`, `kcr vdoc`, and Python `KiCadFabView`) prefer embedded `kicad-embed://...` STEP/STP models first and automatically fall back to external STEP/STP files resolved from KiCad's `kicad_common.json` path variables (`${KICAD*_3DMODEL_DIR}`, user path variables), process environment variables, `${KIPRJMOD}`, and `.wrl` → `.step`/`.stp` siblings. Pass `--embedded-only` (or set `KCR_EMBEDDED_MODELS_ONLY=1`) whenever you want strict machine-independent CI rendering that ignores external library paths.

| Consumer | `kicad-embed://` STEP/STP | External `.step`/`.stp` (via KiCad Prefs / Env / `.wrl` Sibling) | Fallback When Missing |
| --- | --- | --- | --- |
| **`kcr toon`** (Python & Rust `k3` shaded illustrations) | Preferred | Resolved automatically (disable with `--embedded-only`) | No 3D body illustration |
| **Python `KiCadFabView`** (`ASSEMBLY_OUTLINES_*`) | Preferred (footprint then board `embedded_files`) | Resolved automatically via `KiCadModelResolver` | Single-pad shape / pad bounds (`pad_envelope` for designators) |
| **`kcr pcb-svg`** wireframe HLR (`ASSEMBLY_HLR_*`, Python & Rust `k3`) | Preferred | Resolved automatically (disable with `--embedded-only`) | Pad bounds / `pad_envelope` |
| **Rust `kicad-monkey-fab`** (`ASSEMBLY_OUTLINES_*`) | Not projected | Not projected | `F.Fab`/`B.Fab` or pad bounds |

To make a board or footprint library 100% self-contained across machines, embed its resolved STEP models natively using `kcr pcb embed-models` (KiCad 10.0.8 zstd level 15 + MMH3-128 checksum format, deduplicated by content hash at board scope).

### Auditing, Inspecting Preferences & Embedding With `kcr`

```sh
# 1. Inspect resolved KiCad 3D model path variables from kicad_common.json & environment
kcr kicad prefs

# 2. Audit embedded vs external STEP/STP references and missing models
#    Use --require-embedded to fail CI if any model is not yet kicad-embed://
kcr health project.kicad_pro --require-embedded --fail-on-issues

# 3. Preview and embed external STEP models into a .kicad_pcb (or .kicad_mod)
kcr pcb embed-models board.kicad_pcb --dry-run
kcr pcb embed-models board.kicad_pcb --apply --backup

#    Optionally filter by designator or mirror into matching project-local .pretty footprints
kcr pcb embed-models board.kicad_pcb --apply --refs U1 U2 --update-project-library

#    Upgrade legacy SHA-256 / footprint-scope payloads to deduplicated board-scope MMH3-128
kcr pcb embed-models board.kicad_pcb --re-embed --prune-unused

# 4. Extract project-local .pretty/.kicad_sym libraries AND embed board STEP models in one step
kcr project-lib project.kicad_pro --relink-sources --embed-board-models

# 5. Non-destructive project dissection bundle (does not modify source .kicad_pcb)
kcr megamaid project.kicad_pro -o output/megamaid
```

### Reading & Embedding Programmatically (Python API)

`EmbeddedFile.from_kicad_bytes(...)` packs raw STEP bytes into KiCad 10.0.8's native zstd (level 15) + base64 + 32-hex MMH3-128 checksum format (while `EmbeddedFile.from_bytes(...)` writes SHA-256 checksums), and `decode_embedded_file(...)` / `embedded_file_decoder(pcb)` verify and decode both formats transparently. Both `footprint.embedded_files` (checked first) and `pcb.embedded_files` (board-level fallback, ideal when sharing one STEP model across repeated footprints) are supported. For resolving `${KICAD*_3DMODEL_DIR}` variables or finding `.step`/`.stp` siblings for `.wrl` paths programmatically, use `KiCadModelResolver` from `kicad_monkey`.

```python
from pathlib import Path
from kicad_monkey import KiCadPcb, decode_embedded_file
from kicad_monkey.kicad_model import EmbeddedFile, Model

pcb = KiCadPcb.from_file("board.kicad_pcb")
step_path = Path("models/QFP64.step")
embedded = EmbeddedFile.from_kicad_bytes(step_path.name, "model", step_path.read_bytes())

# Attach once at board level (deduplicating by name) and point footprint(s) to it
if not any(ef.name == embedded.name for ef in pcb.embedded_files):
    pcb.embedded_files.append(embedded)
fp = pcb.footprints[0]
fp.models = [Model(path=f"kicad-embed://{embedded.name}")]
pcb.save("board_embedded.kicad_pcb")

# Later: verify checksum and decode any embedded payload
raw_step = decode_embedded_file(embedded)
assert raw_step == step_path.read_bytes()
```
