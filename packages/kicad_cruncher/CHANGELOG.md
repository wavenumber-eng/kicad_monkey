# Changelog

## Unreleased

## 2026.11.30

- **Analytic Fabrication (`kcr fab`) & Virtual Documentation Baking (`kcr vdoc`)**:
  - Added `kcr fab` (aliases `gerbz`, `ipc2581`) backed by `KiCadFabView` /
    Rust `kicad-monkey-fab` with `fab.jsonc`, Gerber X2/X1, Excellon NC Drill,
    IPC-2581 Rev B, Pick-and-Place, BOM, pure Micro-STEP, all 17 virtual fab
    layers, and clean stale-Gerber pruning on re-run.
  - Added `kcr vdoc` (alias `virtual-doc`) with `fab` (default `F.Fab`/`B.Fab`),
    `fab-outlines`, and `user-only` presets, shared safe documentation-layer
    cleanup (`--clean`, `--clean-only`, `--clear-only`), direct `.pretty` /
    `.kicad_mod` footprint-library baking, and `--fab-only` / `--outlines-only`
    mode across both Python `kcr` and Rust `k3`.
  - Pure Micro-STEP `kcr pcb-layer-step` with zero Geometer/OpenCASCADE
    dependency; removed stale no-op `kcr schematic` stub.
- **External 3D STEP Resolution, `kcr kicad prefs` & `kcr pcb embed-models` (closes #90)**:
  - `kcr toon`, `kcr pcb-svg`, `kcr fab`, and `kcr vdoc` (Python `kcr` and Rust
    `k3`) resolve embedded `kicad-embed://` STEP models first and fall back to
    external STEP/STP libraries (and `.wrl` → `.step`/`.stp` siblings) via
    KiCad `kicad_common.json` preferences and environment variables; pass
    `--embedded-only` or set `KCR_EMBEDDED_MODELS_ONLY=1` for strict portable
    CI runs.
  - Added `kcr kicad prefs` to inspect resolved KiCad path variables and 3D
    model search paths.
  - Added `kcr pcb embed-models` to natively embed resolved STEP models in
    KiCad 10.0.8 format (zstd level 15 + MMH3-128) at deduplicated board scope
    (`.kicad_pcb`) or footprint scope (`.kicad_mod`), with `--dry-run`,
    `--apply`, `--refs`, `--update-project-library`, `--re-embed`,
    `--prune-unused`, `--backup`, `-o`, `--json`, and KiCad `.lck` lock-file
    protection.
  - Added `kcr health --require-embedded` and
    `kcr project-lib --embed-board-models`.
- **Native Rust `k3` CLI & Fast Iteration Profile**:
  - Unified standalone Rust binary usage as `k3` (`k3 fab`, `k3 vdoc`,
    `k3 pcb-svg`, `k3 toon`, `k3 design`, `k3 bom`, `k3 pnp`, `k3 jlc`,
    `k3 pcb-layer-step`, `k3 version`) with `[profile.iteration]` fast developer
    builds and `--build-info` release-profile provenance.
- **Toon is a built-in pcb-svg config** (plan kcr-toon-svg, Python and Rust):
  - `kcr toon` renders its preset through the pcb-svg pipeline, and pcb-svg draws
    `ILLUSTRATION_TOP/BOTTOM`, `BOARD_SUBSTRATE` and `SOLDERMASK_FILM_TOP/BOTTOM` in any
    view and as virtual layer outputs, with that view's styles. Python used to leave
    these layers out and Rust refused the view.
  - `soldermask_film.color: "auto"` and silkscreen `"contrast"` work in every view.
  - Toon options, manifest and timings are unchanged. Native Toon no longer rejects
    mixed copper or silkscreen settings.
  - The preset sets `clip_to_outline` and `clip_holes_from_copper` to `false`, as Toon
    drew before.
  - Python pcb-svg draws a view's layers in the order listed, each layer's items in
    KiCad's plot order, as Rust does; it used to sort every listed layer's items
    together. The default views look the same.
  - Holes come only from `DRILLS` and `SLOTS`, which leave tented vias out, so a
    Toon view no longer shows a tented via's hole faintly under the mask film.
- **Model clipping uses two board masks per view, as in Altium Cruncher:**
  - The board and its complement are built once from the outline, cutouts and open
    bores. A part that crosses the board surface draws its clipped model on the
    board and its whole model where the board is open.
  - Per-copy clip paths and the `toon-ink-N` paths are gone, and so are seams along
    board edges. Clipping at edges, cutouts and bores is otherwise unchanged.
  - Assembly labels now fit the area enclosed by each model's outline lines.
  - FRDM-IMX93 as KiCad, warm Toon: Python 15 s (48.3 s at the plan's baseline;
    about 6 s of the gain is KiCad Monkey's faster parser), Rust 5.0 s (24.5 s);
    Altium Cruncher 26.4 s in the same run. Cold: Python 28 s, Rust 15 s, Altium
    Cruncher 36 s. On the Speedy module tester, warm Toon takes 12 s in Python and
    3.2 s in Rust.
- **Python pcb-svg's fixed-mode assembly layers keep their mode** (plan
  kcr-toon-svg, step 16; owner, 2026-11-25): `ASSEMBLY_HLR_*_OUTLINE`,
  `ASSEMBLY_HLR_*_DETAIL` and `ASSEMBLY_BOUNDS_*` draw their own mode for every
  part, as Rust does; a `components.<ref>.projection` override used to replace
  it. Plain `ASSEMBLY_HLR_*` and views still take the override.
- **Python pcb-svg applies `global.canvas`** (plan kcr-toon-svg, step 16):
  every view and layer output shares one canvas, the board outline as
  `BOARD_OUTLINE` draws it (its true extent grown by half
  `board_outline.line_width_mm`), or everything drawn with
  `bounds: "all_geometry"`, plus `margin_mm` (1 mm) on each side, as Rust and
  Altium Cruncher. Python drew on KiCad Monkey's all-layer bounds with no
  margin. A board with no outline takes all geometry. The default views on
  taillight_C go from 105.530 x 28.168 mm to 107.104 x 30.040, and on
  charge_indicator_C from 103.577 x 219.617 to 102.078 x 221.467, as Rust.
- **Fixed: repeated ids in Toon and multi-layer pcb-svg views** (plan
  kcr-toon-svg, step 16): a footprint drawn on two of a view's layers, or
  through its holes, repeated its group's ids. A later layer's ids now take
  its name as a prefix, references included, so every id in a view is unique
  (taillight_C's Toon top had 37 repeats, a pcb-svg view of five taillight
  layers 168). Single-layer outputs keep their ids.
- **Rust Toon's board frame takes the outline's real stroke** (plan
  kcr-toon-svg, step 16): Edge.Cuts was measured with a fixed 0.12 mm stroke,
  not each item's own width. Frames match Python's to under 1e-6 mm:
  taillight_C goes from 107.124 x 30.060 mm to 107.029 x 29.965, and
  charge_indicator_C from 102.098 x 221.487 to 102.228 x 221.617.
  `--footprint` frames are unchanged.
- **Rust pcb-svg uses one canvas per board** (plan kcr-toon-svg, step 16):
  the canvas comes from `global.canvas` and the global
  `board_outline.line_width_mm`. A view's own outline style no longer changes
  it, and a view that hides the outline is still framed by it, as Python.
  `bounds: "all_geometry"`, or a board with no outline, fits all geometry
  without style overrides. Default canvases are unchanged.
- **Rust's standalone assembly layer outputs follow
  `assembly.default_projection`** (plan kcr-toon-svg, step 16):
  `ASSEMBLY_HLR_TOP`/`ASSEMBLY_HLR_BOTTOM` and `ASSEMBLY_DESIGNATORS_*` drew
  with `"detail"`; they now take the default projection (pad boxes and pad
  labels by default), and `components.<ref>.projection` still wins, as Python.
  Configured views are unchanged.
- **Rust pcb-svg pad boxes count every land on the side** (plan
  kcr-toon-svg, step 16): an assembly HLR pad box (`pad_bounds`, and the
  fallback where a model gives no drawing) takes every pad land on the side's
  outer copper, non-plated holes and `F&B.Cu` lands included, as acr and
  Python. A connector with non-plated pegs gets a larger box: taillight_C J1
  goes from 12.151 x 3.175 mm to 13.0 x 6.8375. Designator labels are
  unchanged.
- **Fixed: Python pcb-svg pad boxes on turned footprints** (plan
  kcr-toon-svg, step 16): the `pad_bounds` boxes of the assembly HLR and
  `ASSEMBLY_BOUNDS_*_PADS` turned each pad twice, by its saved angle and again
  by the footprint's, though KiCad saves a pad's orientation as absolute. They
  now come from the placed pad shapes, as Rust: on taillight_C the LEDs D1-D5
  go from 6.04 x 13.1 mm to 5.9 x 14.64. A box takes every pad land on the
  footprint's side, non-plated holes included, as Altium Cruncher's pad box
  does, so taillight_C's J1 is 13.0 x 6.8375 mm with its four pegs (Rust,
  which leaves non-plated holes out, draws 12.151 x 3.175). The hole boxes of
  the model-less fallback turn their holes once too.
- **Python Toon's view box starts at 0 0** (plan kcr-toon-svg, step 16): the
  frame's corner is the SVG origin, as in Altium Cruncher and Rust, instead of
  the board's offset on the shared canvas (for example `-1 -1`). Only model
  art past the frame reaches below 0. The pictures are unchanged.
- **Fixed: Python Toon's frame cut off a board's rounded corner** (plan
  kcr-toon-svg, step 15): the frame came from KiCad Monkey's PCB bounds, which
  took an arc's start, mid and end points and ignored strokes, and measured
  copper zones by their outlines. On charge_indicator_C the bottom view lost
  about 4 mm of the outline's 22.5 mm corner arc (97.909 x 217.298 mm, now
  102.228 x 221.617), and the top view was 104.750 x 229.050 mm from zone
  outlines past the board. Frames now take the arc's true extent and stroke
  and the drawn zone fills, as Rust. Python pcb-svg's canvas, the all-layer
  bounds, changes the same way.
- **Fixed: `kcr design` copper graphics take the review's copper colour**
  (appz#787): board graphics and net-tie footprint polygons on a copper layer
  were drawn in the render's base colour, black in the command's cached path
  and grey (#B8B8B8) in a direct `to_svg`. Every copper item that is not a
  track, zone, pad or hole now takes the trace and zone colour and draws with
  zones, in both paths; copper text, black before, turns grey too. On the
  KiCad corpus: 21 board polygons on F.Cu of 1ch_backplane_A and of
  speedy_processing_module_C, 12 net ties on fum_A, and copper text on four
  boards (11 texts on speedy_processing_module_C, 1 or 2 on the others).
- **Fixed: a board outline drawn inside a footprint** (Python pcb-svg and Toon):
  footprint Edge.Cuts shapes now join the board's outline and cutouts, turned and
  placed into board coordinates, as KiCad and Rust pcb-svg take them. On a board
  whose whole outline is footprint Edge.Cuts (the Speedy processing module), Python
  drew no `BOARD_OUTLINE` or `BOARD_CUTOUTS`; Toon's board masks already used them.
- **Rust pcb-svg writes physical layers faster, output unchanged:** each layer's
  SVG ids are namespaced in one pass instead of one string edit per id. On
  FRDM-IMX93, 10 copper layers take 4.9 s instead of 27 s.
- **One assembly-designator path for toon and pcb-svg** (Python and Rust):
  - Labels are fitted inside the part's outline on both of its axes, so a 45°
    part gets a 45° label. pcb-svg's 0°/90° box rule and its
    `rotation_aspect_threshold` and `rotation_direction` keys are removed; a
    config that still sets them loads with a warning.
  - A part with no model, or whose model gives no drawing, is labelled on its
    real pad shapes on its side, wrapped in one outline, so a round test point
    keeps a round label area. A model with no drawing warns, and a drawing with
    no outline lines leaves its label out with a warning.
  - A label takes the projection its view's HLR uses for the part: its
    `components.<ref>.projection`, else the view's `assembly_hlr_mode`, as
    Altium Cruncher. The default assembly views draw `outline` HLR, so their
    labels now fit each model's illustration outline instead of the pads;
    Geometer draws it even though the view has no illustration layer (cached
    and shared with Toon), so a cold run takes longer. A `projection:
    "pad_bounds"` override keeps a part on its pads.
  - Toon labels take every `assembly_designators` key and `selector_overrides`,
    as pcb-svg's do; they used to take only the paint keys from components.
  - pcb-svg labels carry `data-geometry-source` instead of `data-bounds-kind`
    and `data-projection`, and are written readable for a mirrored view instead
    of being turned back by the mirror pass.
  - Python pcb-svg draws `ASSEMBLY_HLR_*` and `ASSEMBLY_BOUNDS_*` at their place
    in the view's layer list, as labels and every other layer, instead of over
    the whole view. The default views list them last but one and look the same.
  - The 0.35 mm minimum label size and `min_font_size_mm` are removed, as in
    Altium Cruncher: every label that fits is drawn.
- **Rust pcb-svg layer names:** `Margin` and `Rescue` render as physical layers,
  and an unknown layer name warns and is skipped. Rust used to read any name
  without a dot as a virtual layer and stopped the view and the layer outputs.
- **Rust pcb-svg on a board whose outline does not close:** `BOARD_OUTLINE` draws
  the source Edge.Cuts, as Toon did, instead of nothing.
- **Rust pcb-svg leaves out its clip definitions** when `clip_to_outline` and
  `clip_holes_from_copper` are both `false`, as in the Toon preset.
- **Fixed (Rust): a zone filled on a silkscreen layer takes the silkscreen
  style**, as Python does. In pcb-svg silkscreen layer outputs these fills change
  from #888888 to #000000.
- **Rust Toon:**
  - `--footprint` labels only the selected footprint; it used to label every
    footprint on the side.
  - The SVG root carries `data-toon-schema`, `data-review-side` and
    `data-source`, as Python's does.
  - The `pcb_svg::preview` API and the `render_toon_preview` example are removed.

- **Toon draws each model once per rotation and side** (plan kcr-toon-svg,
  Python and Rust): a model, its pose, the footprint rotation and the side name
  one drawing, which goes once into the view's `<defs>`; every copy places it
  with `<use>` and a translation, as Altium Cruncher does. Toon SVGs shrink by
  a quarter to a half (Speedy module tester, Python: top view 49.9 MB to
  26.8 MB, bottom 19.3 MB to 13.9 MB). The
  light on rotated parts now stays fixed to the board, as in Altium Cruncher,
  so turned parts shade differently than before. Clipping at board edges,
  cutouts and openings is unchanged. On the Speedy board, warm Toon takes
  25 s instead of 70 s in Python and 17 s instead of 40 s in Rust.
- **pcb-svg `--workers N`** (Python and Rust): 1–64, default 4. Model HLR
  projections run on a pool of Geometer workers; each assembly layer's misses
  are submitted together instead of one at a time. Python pcb-svg now uses
  Geometer's IPC client, as Rust does, instead of its command line, and the
  two languages share each other's cached projections. Views are unchanged.
  On the Speedy board a cold Python run takes 24 s instead of 57 s.
- **Cache**: Toon illustration keys now include the footprint rotation, so the
  first Toon run after upgrading recomputes the illustrations of rotated
  parts. The retired `geometer-hlr-cli` product is removed from `.kcr/cache`
  after the next run that stores entries.
- **Python Toon and pcb-svg do less repeated work, output unchanged** (plan
  kcr-toon-svg): Toon fits assembly labels only for a view that draws them,
  builds the board's plot, bounds and visibility domain once per command
  instead of once per view, and takes its frame from the cached bounds; pcb-svg
  computes the board bounds once instead of per overlay. On the Speedy board
  these, with KiCad Monkey's faster board plotting, took warm Toon from 70 s to
  39 s and warm pcb-svg from 30 s to 11 s.

- **One project-local cache for Toon and pcb-svg**: Python and Rust keep
  Geometer results in `.kcr/cache` in the project folder (the `.kicad_pro`'s
  folder, else the board's), laid out as `<product>/<product version>/<key>.json`,
  instead of separate user-cache folders
  (`%LOCALAPPDATA%/kicad-cruncher/toon-models-b0` and `toon-models-python-b0`).
  Keys are the SHA-256 of canonical inputs, including the Geometer release, ABI
  and engine binaries, so Python and Rust Toon reuse each other's entries
  (`geometer-illustration`). pcb-svg's HLR projections now persist between runs
  (`geometer-hlr`, shared by both languages), so a second run projects nothing. pcb-svg gains `--cache-dir` and
  `--no-cache` as Toon has. A bad entry warns, is deleted and is computed
  again; a run that stored entries removes stale product versions. Runs print
  `Cache: N reused, M stored (<dir>)`. Existing user-cache folders are no longer
  read and may be deleted.

- **`kcr design` writes the bundle when a net pin has no source pin**
  (appz#802): Python design review no longer stops with "Provider net
  membership lacks exact pin source associations". Each such pin is left out
  of its net, logged as a warning that names the net, pin, sheet and source,
  and recorded as a `terminals` issue in the design JSON. The two corpus
  projects that hit it, `speedy_module_tester_A` and `4ch_backplane_A`, had
  pins of off-board test points and mounting holes in their nets. KiCad Monkey
  now leaves those out, so they review with no warnings.
- **`kcr design` never refuses a netlist the drawing contradicts** (plan
  kcr-toon-svg): the last four design review refusals become warnings. A pin
  listed on two nets keeps the first, and its drawn pins on the other nets are
  left unbound. A wire group whose pins are on different nets is left
  unresolved, and so is the side of a sheet pin whose net came only through the
  hierarchy when the sheet pin joins two nets. A symbol that maps to two
  components keeps the first. A drawn pin that is in no net, or keeps another
  net than its wire group, is left unbound. Each is logged and recorded as an
  issue in the design JSON, naming the sheet, the designators or pins and the
  nets, and the bundle is written. On the KiCad corpus and a megamaid sample
  (349 schematics that load), only files with duplicate designators warn:
  unannotated `D?`/`R?` symbols and a repeated unit, where kicad-cli's own
  netlist also puts one pin on two nets, and a reused sheet with the same
  designators in both instances.
- **`kcr design` on off-board sheets**: pins of symbols on an `(on_board no)`
  sheet are no longer net nodes (see KiCad Monkey). Their drawn pins stay
  unbound, and the sheet's wires still take the net through the sheet pin.

- **Toon and pcb-svg print progress**: both commands, in Python and Rust,
  print Altium Cruncher-style lines at the default info level. They show the
  board being loaded, each view, a side's unique STEP models and each one as it
  finishes, components at the first and every 25th, and each SVG written.
  `--verbose` adds per-phase timings and `--quiet` silences progress. Python
  Toon printed nothing until done. The Rust CLI gains the Python CLI's root
  `--quiet`, `--verbose` and `--log-level` options, which also govern its
  summary lines.

- **Toon and pcb-svg decode each embedded model once per run** (plan
  kcr-toon-svg): Python Toon decoded and checked the board's model payload
  for every footprint on each side, 1,068 decodes on the Speedy module tester
  (534 model copies of 57 payloads). Python Toon and pcb-svg now share KiCad
  Monkey's per-board decoder, so each distinct payload is decoded and checked
  once for both sides, every variant and both commands. Rust decodes each
  distinct payload once (it decoded each footprint's copy), and Rust Toon reads
  a board's models once for both sides and every variant. A copy under another
  checksum is still checked on its own. SVGs are unchanged. On the Speedy
  board, Python makes 50 decodes per run, and warm Toon goes from 147 s to 76 s
  and pcb-svg from 62 s to 50 s. Rust decoding was already about 0.3 s per side.
- **No board serialization to name the board**: Python Toon, pcb-svg and
  `kcr design`'s PCB review name the board by the SHA-256 of the bytes read,
  as Altium Cruncher does. Each serialization cost about 3 s on the Speedy
  board, and Toon serialized once per side. A one-footprint Toon render keeps
  the current-state identity. SVGs are unchanged.

## 2026.11.24

- **A board with nothing to plot is reviewed, not refused**: the Rust
  Cruncher's design review writes its empty copper SVGs (it stopped with "PCB
  plot document has no bounded geometry"), and both languages warn "board has
  no outline on Edge.Cuts and nothing to plot".

- Add per-instance Toon assembly label opacity, fill and stroke colors, plus
  stroke widths as a percentage of fitted font size with scoped inheritance.

- Toon supports per-component illustration opacity and model-aware assembly label
  transmission. Preserve source fill for native arcs, correct rotated slot/offset
  placement, and exclude synthetic drill marks from physical Python silkscreen.

- Preserve original fill/stroke channels and widths when recoloring Python
  Toon solder-mask openings, avoiding an unintended 0.5 mm expansion per edge.

- Fit Python Toon presentation to physical board artwork and visible model
  overhangs, excluding unused documentation layers from the final frame.

- Complete native Toon physical visibility for overhangs, cutouts, straddle and
  through-board parts, using actual Geometer B0 clipping and accepted visible
  bounds. Respect both-end effective hole closure and capsule slots.
- Add matching Python Toon with shared configuration, assembly, variants,
  workers/cache and transactional output; Python stays independent of Rust.
- Honor Toon per-view mirroring, naming, output paths and disabled controls;
  protect source/config/cache inputs from output replacement.

- Migrate Python and standalone Rust design review to governed Design B0,
  retaining KiCad facts in a distinct source sidecar and original SVG geometry.
  Drawing companions provide actual IR2D scenes, graphical bindings, final-SVG
  correspondence and explicit coverage issues. Python stays independent of Rust.
- Keep `viz sch` on its existing Design B0/design-engine pipeline; shared native
  importer accessors preserve its scene and text-binding outputs.

- Keep Python Cruncher commands on Python Monkey implementations on every
  platform, independently of the standalone Rust CLI and old native-selector flags.
- Report the final published PCB SVG directory after successful generation.
- Apply JSON-configured view mirroring to complete PCB SVG views while keeping
  generated assembly labels readable; honor explicit per-view overrides.

## 2026.9.26

- Move development source into the consolidated application repository while
  retaining independent public Python and native packages.

- Add the public pure-Rust `toon` command for transactional top/bottom KiCad
  board illustrations. The command composes copper, closed board substrate,
  holes/cutouts, resolved solder-mask film, silkscreen, and embedded STEP model
  projections through the exact Geometer 2026.9.19 process contract.
- Ship the qualified Geometer executable, build attestation, and licenses in
  the Windows x64 native archive. Hash-pinned Linux x64, Linux ARM64, and macOS
  ARM64 runtimes exercise the same process and Toon composition in CI.
- Publish the A0 Toon manifest contract with portable source identity, per-SVG
  size/SHA-256/model/warning records, and exact Geometer provenance.
- Match the current Altium Cruncher Toon presentation contract: substrate,
  copper, film, silk, cutouts, drills, slots, outline, then illustration;
  expose drills and slots as tenting-aware gray virtual layers while retaining
  physical substrate bores; use the white-mask/black-silk palette; and request
  0.025 mm HLR outlines with 0.01375 mm detail lines.
- Sort independently illustrated STEP models by their transformed Z bounds,
  matching Altium Cruncher's top/bottom painter order so elevated shields and
  covers obscure lower components while retaining visibility through openings.
- Deduplicate identical model illustration work within a Toon job, persist only
  validated successful Geometer geometry under version/settings-bound keys,
  and expose `--cache-dir`/`--no-cache`. Fully warm jobs skip Geometer startup.
- Add bounded deterministic `--workers` scheduling (default 4) for unique model
  cache misses and `--timings` A0 JSON profiles with phase, worker, cache,
  request, warning, output-size, and digest measurements.
- Add `toon --footprint REF` for a tightly fitted transparent SVG containing one
  placed footprint's copper, silkscreen, drills/slots, and embedded models, with
  its board side inferred and neighboring board geometry excluded.
- Add Altium-compatible named Toon themes plus editable `toon.config` JSON/JSONC
  loading, automatic project-adjacent preset creation, and `--write-config`.
  Explicit CLI colors override authored config. Substrate, copper, mask, silk,
  cutout, drill/slot, board-outline, illustration opacity, and HLR lineweights
  are connected to native SVG composition; manifest/timing artifacts bind the
  resolved config by SHA-256. Top and bottom view styles resolve independently,
  and each view's layer list controls native painter order and omissions.
- Add PCB-Autodoc-compatible assembly-designator fitting over projected model
  outlines or model-free electrical-pad envelopes, bottom-view mirror
  compensation, component-level `show_designator: false`, and configurable
  typography/stroke controls.
- Add KiCad `--variant`/`--all-variants` population output, DNP model/label
  suppression, portable per-variant directories, `--doc`/`--pcbdoc`, and exact
  variant provenance in Toon manifests and timing profiles. Model geometry and
  persistent cache entries are reused across variant renders.

## 2026.9.7

- Require `kicad-monkey>=2026.9.7` and update the controlled assembly
  projection dependency to `wn-geometer==2026.9.7`.
- Keep KiCad Cruncher command, artifact, and rendering behavior unchanged.

## 2026.9.2

- Require `kicad-monkey>=2026.9.2` and consume its browser-safe direct Rust SVG
  serialization in native schematic and PCB design-review output. Production
  browser coverage now exercises the actual Cruncher composition paths with
  typed warnings and exact viewport metadata, while preserving context-driven
  color and style overrides.

## 2026.9.1

- Require `kicad-monkey>=2026.9.1` and verify Cruncher can consume Monkey's
  direct typed Rust SVG renderers for footprints, symbols, boards, and
  schematic pages with one validated context. The public dependency remains a
  normal package requirement with no embedded workspace path; the standalone
  Rust CLI continues to build from the coordinated Monkey workspace revision.

## 2026.8.31

- Require `kicad-monkey>=2026.8.31`, ensuring installed Cruncher workflows use
  the accepted byte-oriented Rust lexer and allocation-light sparse projection
  implementation. The native Speedy design-review median improves from 7.618
  seconds at the clean baseline to 5.028 seconds while retaining semantic
  parity for all 35 report artifacts and 29 SVGs.

## 2026.8.30

- Consume Monkey's KiCad 10 project-level bus aliases in the Python and native
  Rust design-review paths. Published netlist JSON, version-E netlists,
  compiled graphs, and Design JSON now agree for hierarchical alias-member
  nets, with a same-change production Rust CLI workflow test.

- Honor Monkey's resolved PTH pad/via copper-flash layers in native PCB review
  SVG filtering and per-layer STEP geometry. Authored drill spans remain
  physical, so removed internal annuli no longer reappear as copper while
  drill overlays and cuts remain present. PTH and NPTH pad drills remain
  through-board even when their authored copper membership omits an internal
  layer, and pad drill offsets move the copper land rather than the hole.

## 2026.8.22

- Raise the public dependency floor to `kicad-monkey>=2026.8.22` and update
  the controlled projection dependency to `wn-geometer==2026.8.21`, allowing
  Cruncher to coexist with the current Altium toolchain in one environment.
- Keep the PyPI and `uv tool` entry points on the existing cross-platform
  Python CLI. Windows x64 uses Monkey's bundled helper for the established
  native provider paths; the standalone Rust CLI remains a companion archive.

- Reduce the pure-Rust Speedy design-review median from 28.0167 seconds to
  6.0271 seconds on the matched three-round Windows x64 release comparison,
  versus 60.5809 seconds for the retained Python oracle. The accepted result
  is a 10.0514x speedup with contracted structured-artifact and 29-SVG parity,
  unchanged reviewed source bytes, unchanged resource ceilings, and
  transactional publication preserved.

- Promote the complete design-review vertical slice as pure-Rust Windows x64
  `kicad-cruncher` and `kcr` executables. The release gate now installs both
  names into an isolated prefix, rejects workspace-path leakage, runs a copied
  public design with Python removed from the runtime environment, and attaches
  the exact hash-bound archive to the Cruncher GitHub release. The Python wheel
  remains the full cross-platform command distribution.

## 2026.8.18

- Add an accepted native-backed CLI compatibility contract for the installed
  `kicad-cruncher`, `kcr`, and module entry points and the primary design
  aliases. Strict manifest paths, exact output channels and exit statuses,
  wheel-owned native provenance, and transactional failure behavior are now
  part of the Windows release gate.

- Add an accepted Windows no-fallback native PCB physical-base SVG provider
  with preserved Cruncher enrichment, drill ordering, cache ceilings, and
  transactional command publication. Non-Windows and higher-level
  composition remain on their explicit Python path.

- Add an accepted Windows native design-facts provider for the compiled
  schematic graph and version-E netlist. Native failures preserve the prior
  transactional design-review tree and never retry the Python graph or
  version-E writer; Design JSON and netlist JSON remain Python-owned.

## 2026.8.11.1

- Route Altium footprint conversion through import-specific cleanup so
  intentional Fab/User removal does not invoke STEP projection or the
  pad/silkscreen convex-hull fallback.
- Consume the Monkey single-STEP normalization policy for imported embedded
  models.

## 2026.8.11

- Add typed, model-free Altium symbol and footprint conversion requests and
  results with exact native-key selection and structured stage diagnostics.
- Stage outputs on the destination filesystem, apply mandatory footprint pad
  normalization, validate with KiCad CLI, and publish atomically without
  damaging an existing destination on failure.
- Validate the universal pure-Python wheel and full suite on Python 3.14 under
  Windows and Linux CI.

## 2026.8.10

- Write the exact compiled schematic graph from Design JSON as a standalone
  design-review artifact and validate every schematic SVG against its owning
  graph page.
- Add occurrence/link inventory to the design-review manifest, agent-facing
  graph navigation guidance, and nested Megamaid graph discovery.

## 2026.8.9

- Move active `kicad-cruncher` development into the `kicad_monkey` monorepo
  while preserving the independent PyPI distribution and CLI commands.
- Update the controlled `kicad-monkey` dependency floor to
  `kicad-monkey>=2026.8.9`, consuming the released compiled-schematic-graph,
  Plotter IR, and inherited sheet-policy baseline.

## 2026.7.31.1

- Fix `project-lib --relink-sources --repair-cache-links` so embedded
  schematic cache `Footprint` defaults match the generated project-local symbol
  libraries, eliminating KiCad `lib_symbol_mismatch` warnings caused by the
  localization step.
- Add cache-body validation to `source_relink.json` and make apply mode block
  on unresolved cache-link, cache-unit, or cache-body issues.
- Add a `--validate-kicad-cli` apply-mode ERC hygiene gate that records
  before/after KiCad schematic ERC JSON, requires zero post-relink
  library-hygiene findings, and verifies ordinary ERC counts are unchanged.
- Harden the ERC hygiene gate so failed `kicad-cli` runs cannot pass by parsing
  stale JSON from a previous run.

## 2026.7.31

- Fix `project-lib --relink-sources --repair-cache-links` for placed schematic
  symbols whose `lib_id` is not directly mapped but whose `lib_name` matches a
  generated local embedded-cache member.
- Add regression coverage for member-only cache aliases so project-local relink
  output does not leave mixed external symbol links behind.

## 2026.7.30

- Update the controlled `kicad-monkey` dependency floor to
  `kicad-monkey>=2026.7.28` for project-local scan hardening and deterministic
  relink maps.
- Add explicit `project-lib` source relink dry-run/apply reporting for local
  symbol and footprint library migration.
- Harden `project-lib --relink-sources` so placed schematic symbols, embedded
  schematic cache symbols, direct cache unit names, footprint properties, PCB
  footprint links, and project library tables stay consistent with KiCad's
  loader invariants.
- Add `--repair-cache-links` for guarded placed `lib_name` cache repairs, with
  apply mode blocking instead of partially writing when unresolved cache-link
  or cache-unit issues remain.
- Preserve schematic and PCB source newline style during relink apply and
  reject `--relink-sources --no-update-library-tables` so generated local
  nicknames are registered before source files point at them.

## 2026.7.17

- Update the controlled `kicad-monkey` dependency floor to
  `kicad-monkey>=2026.7.17`, consuming the public KiCad Monkey parser and
  rendering performance improvements.
- Cache design-review PCB SVG render state within one command invocation so
  `design`, `design-review`, and `dr` avoid rebuilding the board IR for every
  copper layer while preserving enriched SVG output, viewBox framing, and
  drill/slot counts.
- Add direct-vs-cached PCB review SVG parity coverage, including a multi-layer
  public corpus fixture, and keep large-board timing evidence in the profiling
  helper and durable research notes.
- Record the deferred `KiCadDesign.to_json()` materialization cost as upstream
  `kicad-monkey` follow-up work and file the public tracking issue.
- Keep dev-std audit in L99 release signoff so governance checks are
  release-blocking.

## 2026.7.16

- Update the controlled `kicad-monkey` dependency floor to
  `kicad-monkey>=2026.7.16` while keeping `wn-geometer==2026.6.10`.
- Migrate the public command manifest to the `wn_dev_std.command_manifest.a0`
  governance contract and wire `docs.cli`, `docs.plans`, `docs.requirements`,
  and `docs.release` into release signoff.
- Add durable release-governance and requirement records for CLI
  documentation, PyPI release signoff, publish authorization, deferred
  daemon/plugin validation, future footprint HLR daemon work, schematic cleanup,
  PCB SVG selector follow-up, and library extraction hardening.
- Delete closed active plan files from the release artifact path after moving
  durable obligations into requirements, design docs, release governance, and
  validation records.

## 2026.6.25

- Update the controlled `kicad-monkey` dependency to `2026.6.25` for the
  object-model new-project assembly API (`KiCadProject.create`,
  `KICAD_PAGE_SIZES`, `kicad_page_size_label`).
- Add the `project` command with a `create` subcommand that scaffolds a KiCad
  project from flags, a JSONC `--config`, or an interactive `--tui` form, with
  all KiCad construction owned by `kicad-monkey` and the cruncher only gathering
  input.
- Fix `health` double-counting genuinely-missing 3D models: the same missing
  model file is now reported once per distinct file with every reference site
  listed under it, so registering the `project-lib` generated `local-library`
  no longer inflates `missing_or_unresolved_model`.
- Keep `wn-geometer==2026.6.10`.

## 2026.6.19

- Update the controlled `kicad-monkey` dependency to `2026.6.19` for the PCB
  graphical bounds fix, KiCad bbox oracle coverage, and canonical IR-backed
  PCB SVG wrapper behavior.
- Keep `kicad-cruncher` PCB SVG canvas bounds on the `kicad-monkey`
  `compute_pcb_svg_bounding_box()` path and avoid the removed direct PCB SVG
  renderer surface.
- Keep `wn-geometer==2026.6.10`.

## 2026.6.18

- Update the controlled `kicad-monkey` dependency to `2026.6.18` for targeted
  KiCad object extraction, cleaned library metadata normalization, and current
  symbol-library validation behavior.
- Promote the project-local library, cleaned library extraction, project
  health, and Megamaid workflows through the public CLI release gates.
- Add documented `library_extraction.json` contract coverage for raw and
  canonical parameter maps.
- Improve Megamaid and PCB SVG status logging for long-running project
  dissection and rendering workflows.

## 2026.6.15

- Update the controlled `kicad-monkey` dependency to `2026.6.15` for KiCad
  library extraction and project asset scanning helpers.
- Add `project-lib` for metadata-preserving project-local library extraction.
- Add `lib-extract`/`library-extract` aliases for cleaned library-ingestion
  bundles while keeping `megamaid` as the compatibility command name.
- Add `health` for non-destructive project asset and 3D model
  diagnostics, with interactive and `--fail-on-issues` modes.
- Improve health README output with issue-kind counts and representative
  examples.
- Keep `wn-geometer==2026.6.10`.

## 2026.6.13

- Update the controlled `kicad-monkey` dependency to `2026.6.13` so
  `design`/`design-review` use KiCad-parity hierarchical netlist generation.
- Add the sanitized 4-channel backplane fixture to the regular public workflow
  corpus for design JSON, schematic SVG, and PCB SVG coverage.
- Refresh copied-corpus design JSON count assertions where KiCad-parity
  component materialization now omits duplicate/non-materialized rows.
- Keep `wn-geometer==2026.6.10`.

## 2026.6.11

- Move all generated command configs to documented JSONC emitted from
  structured payload/comment metadata.
- Add per-field generated comments and explicit enum option comments for
  BOM/PnP/JLC, `pcb-svg`, `pcb clean`, and `pcb-layer-step` configs.
- Remove legacy config fallback behavior and old schema aliases. BOM/PnP/JLC
  now require `kicad_cruncher.bom.config.v1`, and `pcb-layer-step` now uses
  `pcb-layer-step.jsonc` with the v2 schema.
- Move fixture STEP color/body policy under `features.*`, using
  `step_body_name`, per-feature `thickness_bias_mm`, and
  `features.component_pads.highlight_rules`.
- Add scoped drill modes for selected component pads, other component pads,
  free pads, and vias.
- Keep controlled dependency pins at `kicad-monkey==2026.6.10` and
  `wn-geometer==2026.6.10`.

## 2026.6.10

- Update the controlled dependencies to `kicad-monkey==2026.6.10` and
  `wn-geometer==2026.6.10`, including the OCCT V8-backed projection stack.
- Rename PCB SVG assembly projection output from `simple` to `outline` and use
  Geometer's mesh-shadow outline algorithm by default for assembly silhouettes.
- Generate `ASSEMBLY_HLR_TOP_OUTLINE` and `ASSEMBLY_HLR_BOTTOM_OUTLINE`
  virtual layer tokens while accepting legacy `*_SIMPLE` tokens and `simple`
  projection values as aliases.
- Keep `detail`, `bounding_box`, `model_bounds`, and `pad_bounds` projection
  behavior unchanged.

## 2026.6.7

- Add the public `kicad` workstation helper command for KiCad install
  discovery, running-process inspection, launch, stop, and preference path
  reporting.
- Add the short `kcr` console alias for the existing `kicad-cruncher` entry
  point.
- Add `kicad launch --new` so automation can start the KiCad project manager
  without reloading the previous project.
- Gate destructive process termination behind `kicad stop --all`; no-argument
  `kicad stop` remains a dry-run process report.
- Adopt accepted design-doc status markers and update CI/release workflows to
  current checkout/setup-uv action versions.

## 2026.6.6

- Add the first public KiCad IPC plugin and daemon framework, including plugin
  install/status/uninstall commands, daemon state discovery, loopback host
  policy, and a browser tool-center shell.
- Route PCB clean through the daemon/plugin path and add KiCad IPC mutation
  request/apply coverage for documentation-layer cleanup under KiCad undo.
- Move KiCad plugin ownership out of appz into `kicad-cruncher`; appz now keeps
  only a workspace setup wrapper.
- Codify plugin metadata namespace policy and installer diagnostics for KiCad
  IPC API and Python interpreter setup.

## 2026.6.4

- Add initial public BOM, PnP, and JLC manufacturing output support with shared
  JSONC config, field alias coalescing, variant-aware DNP handling, grouped
  BOM review outputs, and JLC BOM/CPL XLSX generation.
- Add `pcb-layer-step` fixture-alignment STEP output for KiCad PCB layers,
  including configurable copper bodies, board outline/cutout bodies, drill
  overlays, fused copper review output, and pad/via trace clipping.
- Keep `pcb-svg` as a preview feature while continuing real-board coverage for
  configured views, assembly overlays, virtual layers, and designator rendering.
- Release `kicad-cruncher` version `2026.6.4` against
  `kicad-monkey==2026.6.3` and `wn-geometer==2026.6.4`.

## 2026.6.3

- Release `kicad-cruncher` against `kicad-monkey==2026.6.3`.
- Add `pcb-svg` preview outputs for A0 PCB layer/view SVG generation, including
  pin-1 markers, assembly HLR/bounds overlays, assembly designators, muted
  assembly copper colors, and smoother configurable derived board-outline arc
  sampling.
- Mark `pcb-svg` as a preview feature: SVG structure, virtual-layer metadata,
  and `pcb.svg.config` controls may change in future releases based on real
  board testing.

## 2026.5.31

- Initial public repository setup for `kicad-cruncher`.
- Add the `design` command for generating KiCad-native design JSON through the
  public `kicad-monkey` API.
- Add the `pcb-svg` command for A0 PCB SVG layer outputs and configured design
  views, including `wn-geometer` assembly HLR overlays.
- Add release-facing `pcb-svg` controls for pin-1 selector exclusions, relative
  pin-1 marker sizing, aspect-preserving assembly designator virtual layers,
  aspect-threshold designator rotation with configurable direction and selector
  overrides, pad-bounds default assembly views, muted assembly copper colors,
  smoother configurable derived board-outline arc sampling, and 75% default
  HLR/bounds overlay opacity.
- Add public CI, release, Rack, documentation, and source-hygiene signoff gates.
