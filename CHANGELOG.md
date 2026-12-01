# Changelog

## Unreleased

- **Schematic-only design JSON (`include_pcb=False`)** (ported from `wavenumber-eng/kicad_monkey#32` by `@krishna-swaroop`):
  `KiCadDesign.to_json(..., include_pcb=False)`, `to_json_text()`, and `save_json()` omit board-backed sections such as `pnp` without materializing a lazily attached `.kicad_pcb`. Default `include_pcb=True` preserves full-design JSON output.

## 2026.11.30

- **Analytic `KiCadFabView` (`kicad_monkey.fab`) & Pure-Rust `kicad-monkey-fab`**:
  - Unified whole-nanometre (`+Y` up) board view shared across Gerber X2/X1,
    decimal metric Excellon NC Drill (`G85` routed slots & blind/buried/microvia
    spans), IPC-2581 Rev B, PCB SVG, Pick-and-Place CSV, BOM CSV, and
    pure-Python/pure-Rust AP242/AP214 Micro-STEP.
  - All 17 virtual fab layers (`CUTOUTS`, `PIN1_*`, `DIODES_*`, `CAPACITORS_*`,
    `INDUCTORS_*`, `RESISTORS_*`, `ASSEMBLY_OUTLINES_*`,
    `ASSEMBLY_DESIGNATORS_*`, `PAD_LABELS_*`) with oblique Pin 1 / designator
    orientation, autodetect heuristics, KiCad Stroke / Hershey text, and DNP
    crossout.
  - Collision-guarded `vdoc` baking for boards (`bake_virtual_layers_to_pcb`,
    with `fab`, `fab_outlines`, and `user_only` presets) and standalone
    footprints / `.pretty` libraries (`bake_virtual_layers_to_footprint`,
    `BakeFootprintVirtualLayersOptions`).
- **External 3D STEP Resolution & KiCad 10.0.8 Native Embedding**:
  - `KiCadModelResolver` resolves embedded `kicad-embed://` payloads first and
    falls back to external `.step`/`.stp` paths (plus `.wrl` → `.step`/`.stp`
    siblings) via installed KiCad `kicad_common.json` path variables, env vars,
    and project-relative directories.
  - `EmbeddedFile.from_kicad_bytes(...)` writes KiCad 10.0.8 native zstd level
    15 + 32-hex MMH3-128 checksum payloads; `EmbeddedFileDecoder` /
    `embedded_file_decoder(board)` cache verified decodes across both MMH3-128
    and SHA-256 formats.
- **Lossless S-Expression Round-Trip & Documentation Cleanup**:
  - Preserves KiCad 7–10 formatting, comments, and unknown tokens across edits.
  - Shared documentation-layer cleanup engine safely strips legacy Fab/User
    graphics and hides Reference/Value fields while protecting courtyards,
    copper, pads, silkscreen, mask, paste, and 3D models.
- **PCB SVG bounds take what is drawn** (plan kcr-toon-svg, step 15):
  `compute_pcb_svg_bounding_box` and `compute_footprint_svg_bounding_box_on_layers`
  bound an arc by its true extent, its ends and every axis crossing its sweep
  passes, where they took only its start, mid and end points. Lines, arcs,
  circles, rectangles, polygons, curves, tracks, text-box and table borders
  and stroke-font property text grow by half the width they are plotted with,
  and a footprint rectangle turns all four corners. A zone counts by the fills
  it draws, never its outline; an unfilled zone adds nothing. This is the rule
  of KiCad Monkey Rust's SVG bounds (`kicad-monkey-svg/src/direct.rs`,
  `add_operation_bounds`). The board SVG's viewBox (`render_pcb_ir_to_svg`)
  follows: on the KiCad corpus all 8 boards change. An axis grows by at most
  a stroke width; boards whose zone outlines ran past the board shrink by up
  to 23.6 mm (`charge_indicator_C` from 127.200 x 228.500 to 103.577 x
  219.617 mm), and a board's outline corner arc is no longer cut off.
- **Netlist: off-board symbols' pins leave the nets** (appz#802): the
  `KiCadNetlist` from Python `KiCadDesign.to_netlist()` and Rust
  `build_kicad_netlist` lists no pin of an `(on_board no)` symbol, which its
  component list already omitted. kicad-cli 10.0.8 does the same. The pins
  stay in the connection graph, so they still join wires and name nets (for
  example `Net-(U50-VREF)` keeps its name with U50 as its only node). A net
  with no other pin is no longer listed. The S-expression netlist is
  unchanged. On the corpus, `speedy_module_tester_A` and `4ch_backplane_A`
  lose 18 and 30 such pins and their nets now match kicad-cli.
- **Netlist: pins on off-board sheets leave the nets too** (plan kcr-toon-svg):
  the same `KiCadNetlist` lists no pin of a symbol under an `(on_board no)`
  sheet, at any depth, as kicad-cli 10.0.8 does
  (`SCH_SHEET_PATH::GetExcludedFromBoard` in `makeListOfNets`). They still join
  and name nets, and a net with no other pin is not listed. The components keep
  `on_board` false and `exclude_from_board` in memory. The S-expression netlist
  already omitted them and their nodes; it no longer writes an empty net for a
  net that had only such pins. The corpus case `synthetic-netlist-hierarchy`
  loses its 2 such terminals and still matches kicad-cli.
- **Compiled schematic graph: pins that share a number keep their own UUIDs**
  (plan kcr-toon-svg): each library pin takes its own saved
  `(pin "N" (uuid ..))` entry, in saved order per number over every unit of
  the body style, as KiCad 10.0.8's `SCH_SYMBOL::updatePins` assigns them
  (`sch_symbol.cpp:1201-1286`). Every pin of a number got the last saved UUID,
  so two such pins on two nets were one terminal and the Python and Rust graphs
  stopped with "one semantic terminal source resolves to multiple local nets".
  Two megamaid projects stopped this way: FPCbreakout2 (U3's paired pins 3-14,
  U1's five pins numbered "") and anac_2040 (A1's two pins 1, on `+1V1` and
  unconnected). Both now build, with each pin on the net kicad-cli lists it
  on. Each such pin is its own terminal and links to its own drawn pin; the
  Python and Rust page plots name its pin group by the same UUID. The netlist
  is unchanged. In the corpus, jumperless_v5r7 SW3 and upstream_qa `jumpers`
  TB1 gain a terminal per extra pin, and vme-wren's multi-unit BAR66 and J13
  pins take their own unit's UUID. Pins with no saved UUID to tell them apart
  still share a terminal; on two nets it keeps the first net, and Rust reports
  a `pin_identity_repeated` warning. The graph no longer stops there.

- **Embedded files: the MMH3 check hashes the payload once** (plan
  kcr-toon-svg): Python `decode_embedded_file` and Rust
  `PcbView::decode_embedded_file` hash a payload's whole 16-byte blocks once,
  and finish KiCad 10.0.8's legacy tail only when the current tail does not
  match. Both variants were hashed in full, so every check ran twice. Python's
  block loop is also about a third faster. Accepted checksums are unchanged.
- **Python `EmbeddedFileDecoder` and `embedded_file_decoder(board)`**: one
  decode and check per distinct embedded file (name, data presence, checksum
  and encoded data), kept for as long as the decoder or board lives. Every
  copy of a model gets the same bytes object. The same data under another
  checksum is still checked on its own. `decode_embedded_file` is unchanged.
- **`KiCadPcb.source_sha256`**: the SHA-256 of the bytes `KiCadPcb(path)` and
  `KiCadPcb.from_file` read, from the same single read. It is None for a board
  that was not read from a file, and edits do not change it. The parsed text is
  unchanged (UTF-8, newlines translated as `read_text` does).
- **Python `pcb_to_ir(..., layer_flash_resolver=)`**: an optional
  `PcbLayerFlashResolver` the caller built for a board it does not change, so
  several operations share one. `kicad_pcb_bounds.compute_pcb_svg_bounding_box`
  takes the same keyword. Without it each call builds its own, as before.
- **Python board plotting is faster on large boards, output unchanged** (plan
  kcr-toon-svg): `PcbLayerFlashResolver` finds a via's or pad's connected
  copper through a bounding-box index per net and layer instead of testing the
  whole net (the Speedy module tester made 18.9 million box tests).
  `pcb_to_ir` and `footprint_to_record` check a footprint's text source order
  once rather than once per property, and read its primary fields once.
- **Python S-expression parsing is about four times faster, output unchanged**
  (plan kcr-toon-svg): `parse_sexp` builds the list tree straight from one
  regex match stream and makes no tokens; an opening paren and the atom that
  heads its list are one match. When `KicadSexprParser` has to decide (any
  lex or tree error, or a `teardrops` form its KiCad 10 dialect reads
  differently, as in RoyalBlue54L-Feather), the input goes through it as
  before, so trees and errors are the same. `lex_sexp` uses the same pattern,
  and `SexpToken` is a slotted frozen dataclass that the lexer fills without
  `object.__setattr__`; its fields, properties, equality and hashing are
  unchanged. Best of three, back to back: FRDM-IMX93 (36 MB)
  `KiCadPcb.from_file` 8.4 to 2.6 s (`parse_sexp` 7.4 to 1.6 s, `lex_sexp`
  6.7 to 3.6 s), the Speedy module tester board 3.7 to 1.4 s and its
  schematic hierarchy 1.5 to 0.65 s. Old and new give the same tokens, trees,
  spans, formatting and errors for all 1,814 KiCad text files in the corpus
  plus FRDM-IMX93, and for 4,892 edge and mutated inputs.

## 2026.11.24

- Correct source drill-outline placement and slot orientation for rotated footprints
  and offset drills in Python SVG documentation views.

- **Breaking (contracts):** the native transport contract is removed: the
  `native-transport-a0` TypeSpec, its ten `Native*` JSON Schemas (handshake
  a0/a1/a2, design-facts request/result a0/a1, SVG render request/result,
  error) and their Rust, Python and TypeScript projections, with the
  `decode_native_*` and `validate_native_*` functions. `kicad-monkey-svg`
  loses `render_svg(&NativeSvgRenderRequestA0)`, the hidden
  `render_native_svg_a0_compat`, the old JSON renderer behind them and
  `SvgMetrics::result_bytes`; the typed `render_*_svg` entry points remain.
- **Board plotter: rotated knockout text box** (PCB A0 report): a knockout
  text's box is KiCad 10.0.8's `buildBoundingHull`, the glyphs turned upright
  about the text position, their box grown by the margin in the text's frame
  and its corners turned back (`pcb_text.cpp:602-627`, `669-678`), in KiCad's
  integer `RotatePoint` (`trigo.cpp:229-278`); it was the board-axis box of
  the turned glyphs. The margin follows KiCad's integer rounding
  (`gr_text.h:95-98`, `gr_text.cpp:73-96`, `eda_text.cpp:424-442`), now also
  for footprint text. Board, dimension and footprint text in Rust; board and
  footprint text in Python. 0-degree boxes are unchanged. fum's 45-degree "+5v" matches kicad-cli
  10.0.8's F.SilkS Gerber within 0.02 um. `recover_board_text_knockout_cache`
  recognizes the turned box.
- **PCB writer: board dimensions** (PCB A0 track-kicad): new
  `AuthoredPcb::dimensions` writes board `(dimension ...)` forms of every kind
  KiCad 10 saves (aligned, orthogonal, leader, center, radial), field for
  field in KiCad 10.0.8's order (`pcb_io_kicad_sexpr.cpp:886-998`); the
  dimension's `gr_text` carries the dimension's lock, layer and UUID, as KiCad
  writes it (`:2265-2329`). New `AuthoredDimension`, `AuthoredDimensionKind`,
  `AuthoredDimensionFormat`, `AuthoredDimensionStyle`, `AuthoredDimensionText`
  and their code enums. Read and then authored, the EEZ boards' 51, fum's 6 and
  the seven `pcb_foundation` dimension cases re-save in kicad-cli 10.0.8 as
  their sources do.
- **PCB writer: model visibility, embedded names and repeated UUIDs** (PCB A0
  track-kicad): `AuthoredModel` gains `hidden` and `opacity`, written
  `(hide yes)` and `(opacity 0.3000)` in KiCad 10.0.8's order
  (`pcb_io_kicad_sexpr.cpp:1517-1540`). A `kicad-embed://` model path resolves
  to an embedded file of that name whatever its type, as KiCad looks it up
  (`filename_resolver.cpp:271-299`, `embedded_files.cpp:572-579`); KiCad itself
  saves a board's model copy typed `other`. A KiCad UUID repeated in a document
  is written as given and reported as a `uuid_repeated` warning by the new
  `canonical_text_with_warnings` (`PcbAuthoredText`, `PcbAuthoringWarning`),
  as KiCad loads and saves repeats (`pcb_io_kicad_sexpr_parser.cpp:8822-8842`);
  it no longer refuses the document. A group whose UUID repeats, or that names
  a repeated UUID, is written as given too and reported as a
  `group_membership_ambiguous` warning (new
  `PcbAuthoringWarningCode::GroupMembershipAmbiguous`): KiCad binds groups and
  members through a cache that keeps the last item per UUID
  (`pcb_io_kicad_sexpr_parser.cpp:1548-1565`, `1629-1646`, `board.cpp:2050`),
  so the source is already ambiguous; one such group no longer fails the board.
- **PCB and footprint writers: embedded files load in KiCad 10.0.8**: payloads
  are compressed as KiCad does, one-shot `ZSTD_compress` at level 15 with the
  content size in the frame (`embedded_files.cpp:274-278`); the stream frames
  had none, which KiCad refuses (`:327-336`), and with two or more files in a
  block the whole board failed to load ("Unknown token 'name'", `:440-448`).
  The checksum is the MMH3 KiCad 10.0.8 computes (`:355-366`), which master
  accepts as its V1 hash (`:378-395`). Boards and `.kicad_mod` footprints share
  the encoder. pcbe exports of fum and EDA-04903 now load, export STEP and SVG
  in kicad-cli 10.0.8, and re-save with the same payload bytes; every payload
  read from a KiCad source is written byte for byte as KiCad wrote it.
- **PCB reader: KiCad 8 dimension flags**: a bare `keep_text_aligned` in a
  dimension's `style` and a bare `suppress_zeroes` in its `format` read as
  true, as KiCad 10.0.8 reads them (`pcb_io_kicad_sexpr_parser.cpp:4918-4919`,
  `4843-4844`); they read as false. Python's `DimensionStyle` and
  `DimensionFormat` read them the same way.
- **PCB reader: via lock**: `PcbVia::locked` reads the legacy bare flag and
  `(locked yes|no)` in source order, as `parsePCB_VIA` does
  (`pcb_io_kicad_sexpr_parser.cpp:7549-7559`, `7707-7709`); Python's `Via`
  reads and writes `locked` the same way.
- **Synthetic cases in one shape** (ADR-002 amendment, 2026-11-18): every
  synthetic case is a whole KiCad project at `tests/cases/<topic>/<case>/`
  (`input/`, checked-in kicad-cli `reference_output/`, ignored `output/`,
  `case_metadata.json` with every file's SHA-256 and the kicad-cli version),
  found through `WN_KICAD_SYNTHETICS`, which defaults to that in-repo folder.
  New resolvers `kicad_monkey.testing.synthetics` and
  `kicad_monkey_core::testing::synthetics` (`synthetic_cases_root`,
  `synthetic_case(topic, case)`), and
  `scripts/capture_synthetic_references.py`, which makes a case's kicad-cli
  references on a scratch copy and records the hashes. The bus-alias cases
  are `bus_alias/project_hierarchy` and `bus_alias/cycle`, with shell boards
  and their kicadxml netlists recaptured with kicad-cli 10.0.8; the Toon
  cases are `toon/projection` and `toon/reverse_led`, with blank projects
  and schematics; the Cruncher's `hlr_test` and `cutout_test` are
  `assembly/hlr` and `board_outline/cutouts`, and its `tests/corpus` folder
  is gone.
- **Schematic pin text sits where KiCad 10.0.8 plots it** (plot-10.0.8):
  pin numbers, and pin names drawn beside the pin, are
  `KiROUND(24 * text_offset_ratio)` mils further from the pin, 4 mil at the
  default ratio and 7 mil at 0.3 (KiCad 9773c27e0f, issue 24796,
  `sch_pin.cpp:910-914`), in Rust and Python. Rust now lays a placed pin's
  text out on the page from the placed pin's direction, as `PlotPinTexts`
  does; it had laid it out in library coordinates and rotated it, so pin
  text of rotated and mirrored symbols sat on the wrong side of the pin, at
  -90, 180 or 270 degrees. Library-symbol plots are unchanged.
- **The root page names its sheet** (plot-10.0.8): `${SHEETNAME}` on the
  root page is the root sheet's name (was empty): the project's top-level
  sheet entry for the root schematic, the project name for a project
  without top-level sheets, or `Root` (KiCad 10.0.8
  `project_file.cpp:692-755`, `eeschema_helpers.cpp:140-196`). The plotters
  take it from the caller's sheet name on every page; new
  `ProjectView::root_sheet_name` and `KiCadProject.root_sheet_name` hold
  the rule, and `SchematicBundleIndex::root_sheet_name` and
  `KiCadDesign.root_sheet_name` supply it to root pages.
- **One KiCad 10.0.8 oracle build** (ADR-002 and ADR-007 amendments,
  2026-11-18): `tools/kicad-cli/MANIFEST.toml` lists only
  `kicad-cli-10.0.8-recorder-7b8f21f121b4`, KiCad 10.0.8 with the recorder
  patches; the three 10.99 builds are retired. Its recorder writes
  `<prefix>.<output-file-name>.json` for every plot. The stored recorder
  dumps were regenerated with it under those names. L3_017 reads board
  bounding boxes with stock KiCad 10's Python, and
  `scripts/restore_kicad_cli_cache.py` exits 2 when no manifest build is in
  R2.
- **Title-block version text is KiCad 10.0.8's**: Rust and Python schematic
  plots fill `${KICAD_VERSION}` with `KiCad E.D.A. 10.0.8`, as stock kicad-cli
  10.0.8 prints it (was the retired `10.0.0-912-gf11d3da677-dirty` build's
  text). The recorder drift test still renders the recorder build's own text
  from the manifest's `recorder_kicad_version_text`.
- **Recorder loader reads the proxy format**: `load_recorder_dict` and
  `load_recorder_file` take `source_kind`, default `"PCB"` for 1 nm plots
  and `"SCH"` otherwise (was always `"SCH"`); nested polygon sets,
  `line_chain` arcs, ThickArc `shape` points and link boxes are scaled to
  nm; `format`, `output_file` and `plotter_config` are kept in `extras`; a
  StartPlot that has a page name keeps it. New
  `kicad_recorder_loader.RECORDER_STATE_KINDS`, `RECORDER_METADATA_KINDS`
  and `RECORDER_NON_DRAWING_KINDS`; recorder drift, op equivalence and IR
  coverage leave the metadata kinds out of their geometry counts.

- **The shared text realizer takes a true em** (KiCad SCH import round 1):
  `TextContourRequest` and `TextLayoutRequest` (re-exported from
  `cad_text_realization`) take `em_x` and `em_y` in place of `size_x` and
  `size_y`, and `TextLayoutRequest` takes the `alignment_height` its vertical
  alignment measures by (KiCad's text size). KiCad's TrueType convention, em
  = 1.4 x size, is the new `KICAD_OUTLINE_EM_PER_SIZE`; the plotter and the
  block layout apply it, and `cad_text_realization::OUTLINE_SIZE_COMPENSATION`
  is gone. Plotted output is unchanged.
- **Knockout margin clamps the pen** (PCB round 19): a knockout text's
  margin is pcbnew's `GetKnockoutTextMargin` over the plotted pen: half the
  pen clamped to a quarter of the smaller text size, or a ninth of the
  height, whichever is larger (the board plotter's knockout caches and the
  writer's knockout cache recovery). A 0.8 mm text with a 0.3 mm pen has a
  0.1 mm margin (was 0.15; speedy_processing_module "DONE").
- **NPTH pad copper follows pcbnew** (PCB round 19): new
  `PcbPad::npth_hole_covers_copper()`. The board plotter and the import facts
  (`BoardPadFlashFact::suppressed_npth_flash`) draw no copper for an NPTH pad
  its hole covers: a circle on a round hole at least as wide or an oval on an
  oblong hole at least as large on both axes, centred on the hole
  (`PAD::FlashLayer`), or a circle or oval exactly the hole's size (the
  Gerber plot's NPTH skip). Before, only circles on a hole at
  least as wide were suppressed (CANBOB J2/J3 oval NPTH pads drew copper).
- **Via and pad flashing follows pcbnew's item connectivity** (PCB round 19):
  a via or plated pad with unused layers removed flashes every layer spanned
  by an item of its net that it connects to (`IsConnectedOnLayer`): a via its
  drill's layers, a plated pad every copper layer, a track or other pad its
  own layer. Items connect when they overlap on a copper layer both are on,
  each drawn full where it always flashes and as its hole where it flashes
  conditionally; items that only touch do not connect (pcbnew's strict
  collision). Two same-net vias whose kept outer lands overlap now flash each
  other's inner layers, as kicad-cli plots them (speedy_processing_module,
  EDA-04903); before, each layer was tested on its own with the holes only.
- **Hatch zone fills read and written as pcbnew does** (PCB round 19): the
  zone reader accepts `(mode hatch)` (pcbnew's token; `hatched` was expected)
  and the deprecated `segment`, and reads the hatch refinements into
  `PcbZone.hatch_smoothing_level`, `hatch_smoothing_value`,
  `hatch_border_algorithm` and `hatch_min_hole_area` (absent when the file
  omits them). The writer emits `(mode hatch)` right after `yes`, then the
  thermal and island settings, then the hatch pattern with
  `AuthoredZoneHatchedFill.smoothing_level`/`smoothing_value` (written only
  when the level is positive), `border` (new `AuthoredZoneHatchBorder`:
  `hatch_thickness`, `min_thickness`) and `min_hole_area`;
  `AuthoredZoneHatchedFill::new(thickness, gap, orientation)` fills pcbnew's
  defaults. Breaking for struct literals: add the four `PcbZone` fields and
  the four `AuthoredZoneHatchedFill` fields (or use `new`).
- **Text engine moves to `cad/text_realization`** (Appz-owned, CAD-neutral;
  crate name `cad-text-realization` unchanged). Breaking: its shaping/outline
  contract is now its own `cad_text_realization::contract` (re-exported at its
  root): `ShapingInput`, `ShapedGlyph`, `OutlineCommand` and parts, `FiniteFloat`,
  `SafeInteger` (was `JavaScriptSafeInteger` here), `StableTextId`,
  `validate_shaping_input` (was `kicad_monkey_contracts::validate_shaping_input_contract`).
  `generated::shaping_record` / `outline_vector` keep only the record types and
  refer to those. Stroke text is named for the font resource:
  `StrokeTextRequest`/`Point`/`Polyline`/`Output`/`Error`/`ErrorKind`,
  `realize_stroke_text_a0`/`_plot_a0`/`_multiline_a0`, `wrap_stroke_text_box`,
  `stroke_text_alignment_width_mm` (were `Newstroke*`/`realize_newstroke_*`);
  the outline profile constants drop `KICAD_` (`OUTLINE_FACE_SCALER`, ...).
  `kicad_monkey_core` no longer re-exports the stroke-text API (`newstroke`
  module) or those constants; use `cad_text_realization`. JSON records and
  outputs are unchanged.

- **Footprint zones and rule areas** (PCB regions): `PcbView::footprint_zones()`
  reads each footprint-owned `(zone ...)` as `PcbFootprintZone { footprint_index,
  zone }` (outline in board coordinates, as KiCad stores it), selected by the new
  `PcbFamily::FootprintZones` and counted in `PcbCounts.footprint_zones`;
  `FootprintView::zones()` reads a library footprint's. The writer's
  `AuthoredFootprint.rule_areas` (in the footprint frame, written in board
  coordinates for a board occurrence) and `AuthoredFootprint.component_classes`
  (`(component_classes (class ...))`) are new; `AuthoredFootprint::new` fills both
  empty.
- **Rust PCB reader owns pcbnew's load defaults** (#711):
  `PcbView::effective_setup()` (the authored setup, or `PcbSetup::kicad_default()`
  for a board with no `(setup)`: vias tented both sides), `effective_layers()`
  (the declared layers, or pcbnew's default board layers when there is no
  `(layers)`), and `PcbGraphic::effective_stroke_width_for_layer()` (an unfilled
  shape stored with a width that is not positive draws at 0.1 mm; a filled one
  draws no outline). Each was read from kicad-cli 10.0.5 `pcb upgrade` output.
- **Zone outlines keep arc elements** (#711): `PcbZonePolygon.polygon_points`
  holds the authored elements, arcs as stored; `points` lists the XY vertices
  with each arc's start, mid and end. Arc elements no longer fail the zone
  reader. Breaking for struct literals: add `polygon_points`.
- **Rust PCB authoring writes KiCad 10 barcodes**: `AuthoredPcb.barcodes` and
  `AuthoredFootprint.barcodes` (`AuthoredBarcode`, `AuthoredBarcodeKind`,
  `AuthoredBarcodeEccLevel`) are written as `(barcode ...)` forms the board
  reader's `barcodes()` decodes. Empty text, a non-positive size or caption
  height, negative margins and an error-correction level on a linear or Data
  Matrix barcode are rejected. Breaking for struct literals: add
  `barcodes: Vec::new()`. The footprint reader still exposes no barcodes.
- **Rust PCB authoring writes footprint pad groups** (#715):
  `AuthoredFootprint.net_tie_pad_groups`, `duplicate_pad_numbers_are_jumpers`
  and `jumper_pad_groups` are written as KiCad's `net_tie_pad_groups`,
  `duplicate_pad_numbers_are_jumpers` and `jumper_pad_groups`, the forms the
  reader decodes. A group that would not read back (no pad, an empty pad
  number, or a net-tie number with a comma or outer whitespace) is rejected.
  Breaking for struct literals: add `net_tie_pad_groups: Vec::new()`,
  `duplicate_pad_numbers_are_jumpers: false` and `jumper_pad_groups: Vec::new()`.
- Reconcile native SVG qualification with the retained primary-font-color
  fixtures, including the unshadowed-color remap control and its frozen SVG.

- Preserve NPTH slot drill metadata in the native plotter, matching round
  NPTH holes and allowing valid slot-bearing boards through contract validation.

- Expose `pcb_setup_policy` for authored via covering, plugging, filling and
  capping setup facts, preserving absence and explicit false for Python consumers.

- Keep Python Cruncher commands on Python Monkey implementations on every
  platform, independently of the standalone Rust CLI and old native-selector flags.
- Report the final published PCB SVG directory after successful generation.

- **Rust PCB authoring writes stackup sublayers** (Appz #571):
  `AuthoredStackupLayer.sublayers` holds a dielectric's further
  `AuthoredStackupSubLayer` parameter groups (thickness, lock, material,
  epsilon_r, loss_tangent, color), written as `addsublayer`. Breaking for
  struct literals: add `sublayers: Vec::new()`.
- **Breaking: the ignored schematic, shared and text Limits types are
  removed** (#612), with every parameter and field that carried them:
  - schematic: `SchematicBundleLimits`, `SchematicPlotLimits`,
    `SchematicDocumentLimits`, `SchematicEmbeddedLimits`,
    `SchematicPlotContractLimits`, `KiCadDesignJsonLimits`,
    `SchematicBusExpansionLimits`, `SchematicBusConnectivityLimits`,
    `SchematicOccurrenceConnectivityLimits`, `SchematicLocalNetLimits`,
    `SchematicDesignNetLimits`, `CompiledSchematicGraphLimits`,
    `KiCadNetlistLimits`, `KiCadSchematicCompilationLimits`, `SymbolPlotLimits`
    and `SymbolLibraryLimits`;
  - shared: `sexpr::Limits`, `ProjectionLimits`, `WorksheetLimits`,
    `SourceBundleLimits`, `ProjectLimits` and Rust `EmbeddedDecodeLimits`;
  - text: `PlotterTextCacheLimits`, `TextRenderCacheLimits`,
    `TextBlockLayoutLimits`, `TextLinebreakLimits`, and in
    `cad-text-realization` `FontContainerLimits`, `FontOutlineLimits`,
    `NewstrokeLimits`, `OpenTypeLimits`, `TextBezierLimits`,
    `TextContourLimits`, `TextShapingLimits` and `TextTopologyLimits`;
  - SVG and plot documents: `SvgRenderLimits`, `SvgContextLimits` and
    `PlotDocumentProjectionLimits`.

  Calls drop the argument, for example `SchematicBundleIndex::build(&bundle)`,
  `KiCadSchematicCompilation::build(bundle)`, `SourceBundle::from_manifest(
  manifest, buffers)`, `ProjectDocument::from_reader(reader)`,
  `render_schematic_svg(&document, viewport, &context)` and
  `emit_kicad_netlist(&netlist, source_path, date, tool)`.
  `parse_with_limits`, `scan_form_spans_with_limits` and
  `build_kicad_design_json_with_limits` are gone; use `parse`,
  `scan_form_spans` and `build_kicad_design_json`.
  `FontOutlineFace::extract_glyph_with_limit` is folded into `extract_glyph`.
  `PlotterTextCacheResources` now carries `max_error` (default
  `PLOTTER_TEXT_MAX_ERROR`, 2.0) instead of `limits`. The schematic definition
  cache packet is version 2, so older packets miss and rebuild.
  The board and footprint types (`PcbLimits`, `FootprintLimits`,
  `FootprintPlotLimits`, `BoardPlotLimits`, `BoardBoundsLimits`) and the board
  and footprint request contracts are unchanged; they already default to no
  limit.
- **Breaking (Python):** `EmbeddedDecodeLimits` is removed, with the `limits`
  keyword of `decode_embedded_file`, `EmbeddedFile.from_bytes` and
  `EmbeddedFile.from_worksheet`. The ignored `limits` keyword of
  `native_render_svg`, `native_design_facts` and `native_design_facts_a1` is
  removed.
- Schematic loading, compilation and page plotting no longer stop on input
  KiCad itself loads. A missing or unreadable sheet file gives an empty page,
  as in KiCad; a sheet that repeats an ancestor is left out, as in KiCad; an
  object that cannot be drawn is left out and the rest of the page is drawn.
  Each case is reported as a `KiCadDiagnostic` (severity, code, source object)
  beside the Plotter IR, never inside it: `SchematicBundleIndex::diagnostics`,
  `KiCadSchematicCompilation::diagnostics` and
  `KiCadCompiledPagePlot::diagnostics` in Rust;
  `KiCadDesign.schematic_diagnostics`, `KiCadDesign.netlist_diagnostics` and
  the `diagnostics` list argument of `to_schematic_instance_ir` and
  `schematic_to_ir` in Python. The strict document functions still return the
  first error.
- A design whose connectivity does not compile still compiles: its pages,
  hierarchy and components remain, nets are left out, and a
  `connectivity_not_compiled` error is reported on the compilation (Rust) and
  in `KiCadDesign.netlist_diagnostics` (Python). Pins of one symbol that share
  a number and reach one contact with differing no-connect evidence keep the
  first pin's evidence, reported as a `pin_contact_evidence_differs` warning.
- KiCad text markup trees (`cad_text_realization::TextMarkupNode`) drop
  iteratively, so a line of a million nested `~{` groups parses and drops
  without recursion. **Breaking (Rust, doc-hidden):** `parse_text_markup`
  drops its ignored `max_nodes` argument, and `newstroke_alignment_width_mm`
  its ignored `max_text_bytes` and `max_markup_nodes` arguments; the stacked
  pin expansion drops its ignored count and byte arguments.
- When a design whose connectivity does not compile cannot rebuild its pages,
  hierarchy and components without nets either, that second error is a
  second `connectivity_not_compiled` row instead of being discarded.
- A sheet cycle reached from two entry points no longer repeats pages in
  Rust (#612). The recursive sheet is removed from its file once, as KiCad
  removes it from the file's shared screen, so later uses of the file skip it:
  a root holding A and B, where A uses B and B uses A, gives R, R/A, R/A/B and
  R/B, as KiCad and the Python lane do, with one `sheet_recursion` row.
- Bus aliases that refer to each other no longer stop connectivity (#612).
  An alias met again inside its own expansion is one scalar bus member, the
  nets compile, and each bus that chose the name reports a `bus_alias_cycle`
  warning on its label. `expand_schematic_bus_label` (Rust) and
  `expand_bus_label` (Python) return the repeat as a member instead of failing;
  Python's `expand_bus_label` takes an optional `repeated_aliases` list.
  **Breaking (Rust):** `SchematicBusExpansionErrorKind::AliasCycle` is removed,
  and `SchematicBusSubgraph` gains `repeated_aliases`. The
  `tests/cases/bus_alias_cycle` fixture carries KiCad 10.0.5's netlist.
- Schematic loading, compilation and page plotting, the shared S-expression
  parser and form projections, worksheets, source bundles, project files,
  embedded files, text layout and shaping, SVG rendering, plot-document
  projection, symbol plotting and symbol libraries have no resource ceilings,
  as KiCad has none. Alias and hierarchy cycle detection still terminate what
  used to need a cap. `max_error` and the other tolerances still apply, and
  kicad_cruncher reads sources and font faces whole.
- S-expression nesting has no depth ceiling: the tree parser keeps an explicit
  stack, `Sexp` trees drop iteratively, and both form projections (in memory
  and streaming) accept deep nesting. Tests parse and drop a million-level
  tree, and a schematic with a 200,000-level unknown form draws in both lanes.
- Project JSON keeps one stack-safety bound, `PROJECT_MAX_JSON_DEPTH` (512),
  because serde_json builds, clones, serializes and drops `Value` recursively.
  A project past it is unreadable, and the schematic still loads.
- **Breaking (contracts):** the schematic plot, symbol plot, symbol library read
  and edit, S-expression scan and build, native design-facts and native SVG
  requests carry no `max_*` ceiling fields, and the `NativeDesignFactsLimits`
  and `NativeSvgRenderLimits` models are removed. The contracts are strict, so a
  request that still sends one is refused. `Selector.max_depth` stays; it is a
  selection depth. The native host reads every source slot whole; its own
  request transport bounds (the 1 MiB request and its JSON node and depth
  preflight) stay, in Rust and in the Python request encoder. The board and
  footprint request contracts are unchanged.
- An unreadable project file no longer stops loading: the source bundle
  keeps it, and the schematic index reports one `project_unreadable` row
  naming the file and loads with default project settings, as KiCad does.
- Drawing-sheet text variables resolve at most 6 nested times in both lanes,
  KiCad's default `m_ResolveTextRecursionDepth`; it was 10.
- Python reads a schematic file only when it opens with `(kicad_sch`, as
  KiCad does; any other sheet file is an empty page with an error. A
  schematic image Python cannot decode is left out with an `object_not_drawn`
  error, as the Rust plotter does, instead of a zero-size image.
- Follow KiCad's loader: repeated UUIDs in one file are made unique by
  incrementing them; pin UUIDs before file version 20210126 are ignored; a
  pin number of `~` is an empty number; pre-7.0 arcs stored as
  `(radius (at) (length) (angles))` are drawn as KiCad draws them; a library
  symbol with no units draws only its visible fields.
- Multi-unit components follow KiCad's netlist: units with differing cached
  library symbols and repeated units compile, reported as info; single-unit
  symbols that share a reference stay separate components.
- Both SVG renderers draw no stroke for a pen width of 0, as KiCad's SVG
  plotter does. The Plotter IR already carried the width KiCad's plotter is
  called with (0 for a negative source width, the resolved default for 0).
- Add `KiCadPagePlotOptions::dnp_presentation`. The default, `Drawn`, plots
  unfitted symbols dimmed with KiCad's red cross, as before. `Omitted` plots
  them as fitted, for a viewer that presents fitting itself for each variant;
  component facts keep their DNP state and sheet symbols keep their own DNP
  drawing.
- Add `KiCadPagePlotOptions::color_overrides`: source-colour overrides, as
  `schematic_svg_role_color_overrides` builds them from theme role colours,
  applied to every operation colour of the plotted page (stroke, fill and
  text; whitespace removed, ASCII upper case). A `#RRGGBB` or `#RRGGBBAA`
  replacement is written as upper-case `#RRGGBBAA` (`#RRGGBB` is opaque).
  Records, geometry and source bindings are unchanged. The default, empty,
  keeps KiCad's default theme.
- Add `KiCadPagePlotOptions::font_face`: a face that replaces the face of
  every plotted Text operation, as a theme's default font restyles the Python
  Plotter IR. Placement is unchanged; `None` keeps each text's own face.
- Add a typed KiCad symbol-library writer (`symbol_authoring`):
  `AuthoredSymbolLibrary::canonical_text` / `write_into` write KiCad 10.0's
  `.kicad_sym` format (version 20251024) with its token order, number spelling
  and file layout. Integer-nanometre coordinates in the file's +Y-up frame;
  the whole library is validated before anything is written. Items keep their
  given order; derived symbols and embedded files are not written. Checked
  against KiCad's own save of a fixture covering every item kind.
- Add `prettify_kicad_source`, KiCad's `KICAD_FORMAT::Prettify` layout as a
  streaming pass; every installed official KiCad 10 symbol library keeps its
  exact bytes (line endings aside). Add `escape_lib_item_name` and
  `unescape_lib_item_name` for KiCad's stored library item names.
- Move the Newstroke text-box word wrap into `cad-text-realization` as public
  `wrap_newstroke_text_box`, shared by PCB and schematic text boxes (KiCad wraps
  both through `FONT::LinebreakText`). The PCB plotter calls the same code.

## 2026.10.6

- Add opt-in `KiCadProject.exact_source_text_variables()` for immutable exact
  string pairs from the acquired project snapshot. Preserve empty values, case
  and whitespace; reject malformed names, values and containers without changing
  existing coercive readers or discovering files.
- Accumulate repeated footprint `attr` declarations in owning Python/native
  readers, preserving token order, multiplicity and single-stanza acquisition.
  Charge the native aggregate to its existing attribute limit; no new strict
  token grammar or constructor-default change.
- Add a separate bounded PCB multiline Newstroke operation with pinned integer
  baseline placement, four-column tab stops and cumulative resource limits.
  Preserve the existing single-line operation; expose unknown nested text
  effects through existing Source option facts before canonical admission.
- Expose portable integer-IU dimension measurement and actual nested text;
  clamp effective orthogonal orientation consistently in measurement/plotting
  while preserving raw source. Center/leader marks have no measurement.
- Add bounded Source zone and board-text fragment emitters with explicit actual
  catalogues. Recover pre-knockout glyph/counter caches only after exact current
  margin, unique background and exact forward region proof; no regeneration.
  Keep native glyph outer/hole grouping and accept permutations of complete
  regions only, preserving exact coordinates, ordered holes and multiplicity.
- Retain optional zone connection modes and explicit false island values through
  owning strict ordered Source acquisition, leaving constructor defaults intact.


- Expose acquired board-graphic ordering through an immutable Source membership
  operation, without reconstructing order in downstream adapters.
- Preserve absent versus explicit empty pad pin-function/type strings through
  the existing optional fields and Source serialization.

- Expose richer graphic declaration presence without downstream syntax reads;
  validate routing locks in authored order and emit valid locked segments even
  when no UUID is authored. Existing default writer output stays unchanged.
- Expose actual PCB arc-owner state through the additive EDA_SHAPE operation:
  normalized endpoints, cached/returned midpoint, integer drawing radius and
  effective angles. The SHAPE_ARC seven-fact operation remains unchanged.
- Preserve Source placement enablement presence and exact ordered selectors;
  reject malformed enabled declarations. Parsed keepout pads/footprints use
  KiCad's allowed defaults without changing constructed-record defaults.

- Read board-text values after a valid leading legacy `locked` token, keeping
  quoted `"locked"` literal. Both public native text readers and Python enforce
  ordered, required child lock booleans without changing shape-lock defaults.
- Expose authored `grid_origin_mm` presence in Python. Python/native grid
  readers validate every coordinate declaration and retain the last value,
  matching KiCad setup source order while preserving authored zero and raw rows.
- Expose effective PCB arc geometry through the source-owned integer rounding,
  center snapping and angle rules. Undefined centers, nonfinite input and
  overflowing orientation arithmetic refuse explicitly.
- Expose built-in stroke-font classification using KiCad's exact empty-name or
  untranslated `KiCad Font` prefix rule, preserving named faces unchanged.
- Preserve explicit zero and finite floating-point precision for authored
  stackup dielectric constants and loss tangents through source writeback.
- Read graphic locks in authored order, including the legacy bare `locked`
  token. Reject malformed boolean values and arity before canonical admission;
  original source records and unrelated boolean readers remain unchanged.
- Extend source-owned effective footprint field readers and board/standalone
  plotters to mandatory exact `Description`. Preserve missing versus empty,
  original declarations and version-owned scalar-only `ki_description` history.
- Expose authored setup tenting presence through existing optional front/back
  records, preserving absent, explicit no/yes and legacy bare side flags.
  Existing effective setup defaults remain unchanged.
- Expose exact original property-role reading for downstream consumers without
  parsing source syntax or guessing legacy aliases. Lowercase/spaced names stay
  custom; library `(descr)` metadata remains separate.

## 2026.10.5

- Preserve full finite f64 source render-cache contour coordinates through Python
  source emission and readback. Ordinary grid coordinates retain their existing
  formatting; actual Cruncher source identity and SVG consumption are checked.
- Add public Python source embedded-file decoding matching native byte ceilings,
  complete zstd streams and source SHA-256/MMH3 checksums, including legacy
  checksum tails. Absent and explicitly empty payloads remain distinct; actual
  Cruncher STEP retrieval uses this reader and validates cached declarations.
- Add `EmbeddedFile.from_bytes` for bounded KiCad zstd/base64 source encoding
  with the SHA-256 of actual file bytes. Worksheet packing delegates to the same
  constructor; an empty file remains a valid encoded frame.
- Add the existing authored occurrence's `canonical_text` fragment operation.
  It preserves actual root pose and cache anchors through the existing writer
  and validators; board membership, net and resource closure remain caller-owned.
- Add corresponding source-owned effective Reference/Value readers in Python
  and Rust. Exact KiCad names and source order distinguish legacy whole-field
  replacement from property updates, retaining raw declarations and caches.
- Share effective values and drawing owners with board/standalone plotters and
  glyph variable requests. Explicit recovery reports bounded drawing capability
  failures while retaining scalar facts, other fields and pads; malformed or
  stale source remains an error. Includes actual Cruncher SVG consumer controls.
- Add corresponding explicit host model-resolution contexts and bounded resolvers
  in Python and Rust. Snapshot variables/search roots once, do not follow
  recursive directory symlinks, diagnose ambiguous or exhausted search, and
  keep resolved absolute paths outside outcomes. Installed-KiCad discovery stays
  in the existing Python host; native context consumers do not discover it.

- Resolve exact whole-field legacy footprint `%R`/`%V` consistently in Python
  plot operations/cache requests and native board/standalone plot operations.
  Native authored board and occurrence-fragment cache validation uses the same
  source resolver and requires the actual current footprint field value.
  Preserve authored source and raw cache facts; unknown/compound percent forms
  remain unchanged. Includes native cache and actual Cruncher SVG checks.
- Preserve malformed optional footprint cache source facts during native plot
  acquisition and Python cache requests. Recover supported owners without
  generating replacement glyphs for a malformed-present cache; resource limits
  and unrelated source failures remain errors.

## 2026.10.4

- Preserve valid footprint text/property owners when optional render caches are
  malformed. Python exposes the cache error separately from absence; native
  owners expose a fallible source-cache read. Both retain source knockout flags,
  with focused counterpart controls. Canonical import recovery remains downstream.

- Expose Python model visibility/opacity and legacy inch offsets with the same
  typed native semantics. Preserve absent versus explicitly empty embedded
  data declarations through Python read/write; both language surfaces have
  focused controls.

- Align Python footprint source acquisition with the native typed reader:
  sparse modern padstack resolution, authored graphic options, and ordered
  polygon-point facts. Expose unsupported curve families rather than silently
  dropping them during downstream canonical mapping. Add focused checks on
  both language surfaces; generated output remains downstream-owned.

## 2026.9.26

- Move development source into the consolidated application repository while
  retaining independent public Python and native packages.

- Apply resolved KiCad solder-mask margins in direct Rust board and footprint
  SVG rendering for circular, oval, rectangular, and rounded-rectangular pad
  flashes when a mask-only view is selected. Board, footprint, pad, and
  negative pullback inheritance are covered through the Cruncher consumer;
  nominal copper geometry remains unchanged.

## 2026.9.7

- Coordinate the toolchain dependency release; no KiCad parser, model,
  rendering, or native transport behavior changes.

## 2026.9.2

- Repair reopened issue #78 by serializing direct Rust footprint, symbol,
  board, and schematic SVG dimensional tokens in browser-safe millimetres while
  preserving exact nanometre API metadata and frozen native a0 bytes. Fit now
  retains geometry around uncached text using bounded estimates that honor
  non-square font dimensions and report their heuristic status. Standalone
  Rust footprint/symbol projection now also carries authored text mirroring into
  the existing Plotter-IR field. Pinned Chromium plus a WebKit advisory smoke
  cover MIMX, all four families, and actual
  Cruncher PCB and schematic artifacts; a pinned-Git external consumer proves
  the transport-free public path and context overrides.

## 2026.9.1

- Add direct typed Rust SVG projection and rendering for footprints, symbols,
  boards, and concrete schematic-page occurrences without JSON, WASM, Python,
  or a native sidecar between Plotter-IR and SVG. All four families consume one
  bounded validated context for layer selection, color/style overrides,
  visibility, identities, and explicit or fitted viewports. Existing native
  SVG requests retain exact compatibility across all 29 successful frozen
  vectors. Synthetic operation and hierarchy cases, the governed Yoshi board,
  exact resource boundaries, Cruncher cross-package consumption, an exact
  pinned-Git consumer, and independent review cover the new public surface.

## 2026.8.31

- Accelerate the native Rust S-expression lexer with byte-oriented scanning
  while preserving Unicode-scalar positions, borrowed lexemes, diagnostics,
  limits, and the public parser API. Sparse projection now borrows unquoted
  heads, represents paths through the active frame stack, and materializes
  owned public heads and paths only for selected forms. Shared Python/Rust
  span vectors, exact resource-boundary cases, real WASM execution, corpus
  roundtrips, and Cruncher Speedy artifact/SVG parity protect consumers. On
  the recorded same-host final evidence, lexer throughput improved 2.30x,
  sparse in-memory allocation calls fell 99.96%, streaming allocation calls
  fell 81.22%, and the native Speedy median improved 1.51x from the clean
  baseline. These measurements are decision evidence, not portable SLOs.

## 2026.8.30

- Read KiCad 10 schematic bus aliases from `.kicad_pro`, normalize names and
  members using KiCad's whitespace rules, and apply them design-wide in both
  Python and Rust. Project aliases override same-name legacy `.kicad_sch`
  declarations while unrelated legacy aliases remain available. Netlist JSON,
  version-E netlists, compiled graphs, Design JSON, and direct compiler calls
  now share the same effective alias context. A KiCad CLI-reviewed authored
  hierarchy fixture covers real buses, entries, member labels, and sheet pins.

- Preserve KiCad via unused-layer policy in both Python and Rust, and apply
  the same `FlashLayer` semantics at the board Plotter-IR boundary for PTH pads
  and vias. Copper aperture operations now carry resolved flashed layers while
  drill operations retain the authored physical span; a via with every land
  removed therefore has a valid drill-only operation sequence. PCB SVG and
  Cruncher layer filtering consume the resolved aperture set without
  re-expanding it as a span. Resolution uses geometric copper contact and
  KiCad's footprint/conditional-pad exclusions; pads retain their exact
  authored copper membership (including the `F&B.Cu` alias) rather than being
  treated as via spans. Zone filling and all-layer bounds consume the same
  aperture-versus-hole distinction. Conditional connectivity tests the
  physical hole so a removed annulus cannot justify itself; pad drill offsets
  move copper rather than the physical hole, and PTH pad drills retain their
  through-board scope in SVG, bounds, and Cruncher STEP output.

## 2026.8.22

- Publish the Python package and date-versioned Rust workspace together after
  the native Windows x64 application and release-candidate gates reached their
  accepted state.

- Move all package-owned Rust workspace crates from provisional `0.1.0`
  numbering to the same `YYYY.M.D` calendar-version format used by
  the Python distribution, beginning with `2026.8.21`. Release
  signoff enforces that the Rust workspace version remains a valid release
  date; downstream Cargo consumers pin its exact Git commit until Cargo
  publication and tagging policy are separately accepted.

- Add the source-bound Speedy design-review performance harness and retain the
  validated schematic definition for same-pass hierarchy discovery, avoiding
  an immediate `definition()` reparse. The promoted Rust Cruncher
  path now reuses bounded Monkey board facts and exact source carriers while
  preserving the public parser, projection, and resource-limit contracts
  consumed by Cruncher.

- Close the nine remaining implementation-complete native schematic compiler
  registry surfaces:
  native compiled-graph identity, validation, and production; strict source
  bundles and hierarchy; project-controlled subpart settings; and owned
  schematic, worksheet, and project readers/writers. Rack now directly owns
  their native mutation/resource suites as well as the four-project Python
  differential. S-expression performance and typed footprint read/write stay
  review-ready pending their separately documented evidence and hardening.

- Add the accepted Windows x64 native release exit: frozen native/CLI
  contracts, a content-addressed reviewed-corpus prerequisite with inherited
  oracle evidence, hash-bound candidate distributions, a fail-not-skip Rack
  owner, and CI/release publication of the tested Windows Monkey and Cruncher
  artifacts. Linux and macOS retain their Python provider path. The final
  promoted-tree candidate passed L3_027 1/1 in 67.38 seconds (68.38 seconds
  with Rack); the complete build plus gate took 192.6 seconds wall clock.
  The refreshed aggregate Rack report passed 7/7 subtests and 43/43 tests,
  including L99 23/23, and three independent final reviews approved closure.

- Refresh the unchanged-limit Rust hygiene debt inventory from 29 to 131 exact
  findings after the reviewed native Plotter-IR and application work, with
  future increases still rejected.

- Add the accepted P6_040 native-backed Cruncher CLI compatibility gate.
  It preserves the installed Python entry points and primary design aliases
  while requiring their selected Windows PCB physical-base, compiled-graph,
  and version-E netlist providers to remain native and fail closed. This is
  not a separately compiled Rust Cruncher executable; the accepted P6_050
  release exit retains that Python-facade boundary.

## 2026.8.18

- Open native Cruncher delivery governance, explicitly
  separating the closed Plotter-IR boundary from native SVG, platform
  packaging, no-fallback design facts, full public CLI compatibility, and the
  final hard-switchover exit gate. This is a plan, not a native CLI release.

- Add the accepted native operation transport foundation: strict
  generated request/result envelopes, bounded `kicad-monkey-native`
  design-facts execution, current-state Python staging, and a platform-tagged
  Windows Monkey wheel with an installed-process test. Native SVG and the
  no-fallback Cruncher switch remain later slices.

- Add the accepted P6_010 `plotter-base-a0` native SVG operation over the
  30 frozen Plotter-IR vectors: 29 deterministic hashed SVG results plus one
  governed rejection for a legacy negative-width carrier that cannot form
  valid SVG geometry. Explicit viewports and independent resource ceilings
  are required. P6_010 itself left existing Python SVG and Cruncher providers
  unchanged; the separately reviewed P6_020 provider follows below.

- Add the accepted P6_020 Windows Cruncher PCB physical provider. It uses
  the packaged native base-SVG operation without legacy retry, restores the
  existing layer/drill/enrichment topology, bounds retained native roots, and
  publishes PCB SVG and design-review trees transactionally. PCB parsing,
  Plotter-IR production, theming, virtual/HLR geometry, schematic rendering,
  and non-Windows providers remain Python-owned.

- Add the accepted P6_030 Windows native design-facts provider. A new
  source-bound A1 operation supplies the compiled schematic graph and
  deterministic version-E netlist without Python fallback, while Design JSON,
  netlist JSON, SVG presentation, and orchestration remain Python-owned.

- Complete and freeze the bounded native Plotter-IR producers with a
  mandatory Windows Rack gate over exact cross-producer vectors, resource and
  semantic suites, exact selected `KM_CORPUS` producers plus broad corpus
  S-expression acceptance, live KiCad 10.0.5 PCB/schematic acceptance, native
  cache parity, Cargo quality, and real WASM checks.

- Complete bounded native schematic Plotter-IR with hierarchical sheet boxes,
  typed sheet-pin ownership and decorations, visible fields, DNP rendering,
  strict generated contracts, and hermetic Python-oracle evidence.

- Add bounded placed schematic symbols, typed pin ownership blocks,
  occurrence-aware visible fields, DNP rendering, transforms, and overlap
  overplots with strict generated contracts and hermetic Python-oracle
  evidence.

- Add bounded native schematic graphics, rule areas, PNG/JPEG/BMP images, and
  tables with strict generated contracts and hermetic Python-oracle evidence.

- Add bounded native schematic labels and decorations, netclass flags, text,
  and text boxes with explicit drawing settings, deterministic caller-supplied
  font metrics, strict generated contracts, and hermetic Python-oracle evidence.

- Add the bounded native schematic Plotter-IR foundation for page metadata,
  default or caller-supplied worksheets, wires, buses, bus entries, junctions,
  and no-connects, with a distinct strict generated contract and hermetic
  Python-oracle evidence.

- Add bounded PCB-embedded footprint Plotter-IR after zones, preserving
  footprint-local child ordering and ownership metadata, balanced pad/drill
  blocks, local render-cache coordinates, strict generated contracts, and
  native/host/Python-oracle resource evidence.

- Replace the removed shared `WN_TEST_CORPUS` directory convention with the
  bot-compatible `KM_CORPUS` ZIP carrier, safe cached extraction, Rack-visible
  `KM_CORPUS_ROOT`, and an independent `KICAD_CLI_CACHE_ROOT` for oracle tools.

- Add bounded native board-dimension Plotter-IR for aligned, orthogonal,
  radial, leader, and center carriers, including Python-compatible formatting,
  Newstroke markup, faced text/cache projection, strict generated contracts,
  and native, host-WASM, and shared-oracle evidence.

- Add native library-symbol body text and pin number/name Plotter-IR emission
  with Python-compatible styling and placement, exact-case project variables,
  inherited pin settings, bounded text resources, strict cache-free contracts,
  and shared native/host/WASM parity evidence.

- Complete native standalone-footprint property, text, and text-box Plotter-IR
  emission with dedicated source-backed ownership types, canonical ordering,
  local property variables, bounded text wrapping, strict semantic validation,
  and shared Python/Rust/WASM parity vectors.

- Connect the accepted native hinted text-cache engine to board text,
  text-box, and table carriers through a deterministic bounded font/shaping
  sidecar, with authenticated font identities, outline-font wrapping,
  geometry-correct carrier mapping, bounded native output, and generated-cache
  provenance across the shared contract projection.

- Record the native Rust Plotter-IR exit audit and explicit parity-ledger gaps for
  plotter text integration, standalone footprint and library-symbol text,
  board dimensions and embedded footprints, and schematic Plotter-IR.

- Extend the native Rust board Plotter-IR producer with bounded table grids,
  borders, layer-aware faced cell text, local table variables, generated
  cross-language contracts, and Python-oracle parity evidence.

## 2026.8.17

- Build one immutable board-net snapshot and one project netclass lookup per
  complete PCB Plotter-IR conversion, eliminating repeated whole-table scans
  while preserving exact record and pad metadata.
- Add the public <code>NetTable</code> snapshot for caller-owned bulk net
  resolution without hiding stale caches on mutable board models.
- Preserve the direct legacy path for one-off board net resolution so isolated
  lookups do not pay the snapshot construction and freezing cost.

## 2026.8.16

- Speed up S-expression lexing and ordinary tree construction while preserving
  frozen ``SexpToken`` constructor compatibility, lexed ``separator`` whitespace
  for token-level spacing round-trip, and CR-only whole-line ``#`` comment
  skipping.
- Match KiCad's insertion ordering for non-primary multi-unit component
  timestamps.
- Refresh compiled-graph corpus counts for the power-port drawing links restored
  in 2026.8.10.1.

## 2026.8.11.1

- Add an import-specific footprint cleanup pipeline that removes Fab/User
  content without regenerating STEP projections or convex-hull geometry.
- Canonicalize one actual embedded STEP payload per footprint, including STEP
  content mislabeled as SLDPRT, and drop genuine unsupported model formats
  with a warning instead of relabeling them.

## 2026.8.11

- Add a public, dependency-light normalizer for unsafe direct footprint pad
  sizes that matches KiCad's 0.001 mm compatibility repair while preserving
  valid nested custom-pad primitive sizes.
- Retire the application-specific `PartKiCadConverter` surface from
  the parser package after downstream consumer migration.
- Expand declared and CI-tested Python support through Python 3.14.

## 2026.8.10.1

- Link visible KiCad power-symbol groups to their compiled `power_port`
  terminals so schematic viewers can activate the connected local net by
  clicking the symbol body.

## 2026.8.10

- Add an occurrence-scoped compiled-graph view to enriched schematic SVG
  metadata, with deterministic forward/reverse drawing indexes and exact
  final-SVG selector validation.
- Suppress drawing links for pins that render no geometry or text, and give
  overplot pin wrappers distinct ids while preserving primary source ids and
  semantic graph identities.

## 2026.8.9

- Extend the bundled CC0 KiCad Newstroke table through U+2BFF, adding Greek,
  mathematical, arrow, and technical-symbol coverage without changing the
  original ASCII glyph strings.
- Add a deterministic KiCad Stroke webfont package with Light, Regular, Bold,
  and italic faces in TTF, OTF, WOFF, and WOFF2 formats, plus CSS, a blue
  phosphor engineering demo, provenance metadata, and package synchronization
  checks.
- Embed a deterministic, occurrence-scoped, variant-neutral compiled schematic
  graph in `KiCadDesign.to_json()`, including reusable definitions, realized
  hierarchy, component and terminal occurrences, local nets, scalar hierarchy
  bindings, and scoped drawing links.
- Render KiCad schematic directive markers, rule areas, and DNP hierarchical
  sheets through Plotter IR with source identity and KiCad-compatible styling.
- Fold DNP, BOM, board, and simulation policy through the complete sheet
  occurrence path while preserving the unfiltered topology in the compiled
  graph.
- Match KiCad CLI root-sheet metadata and multi-unit `tstamps` ordering for the
  affected netlist oracle cases.

## 2026.8.1

- Fix zone fill emission: unfilled copper zones now emit a bare `(fill ...)`
  element instead of `(fill no ...)`. KiCad's parser accepts only a bare `yes`
  token inside `fill`, so boards written with the old form failed to load in
  KiCad ("Failed to load board"). Parsing is unchanged; legacy files carrying
  `(fill no ...)` are repaired on re-emit.

## 2026.7.28

- Harden project-local library extraction so project scans ignore KiCad
  `.history`, autosave, and backup folders instead of extracting stale
  schematic or board data.
- Traverse the active schematic hierarchy from the project root sheet and use
  the project-stem board for project-local extraction and asset inventory.
- Add deterministic symbol and footprint output-member maps for downstream
  tools that relink source schematics and PCB footprints to generated local
  libraries, including duplicate footprint-name cases.
- Update the configured dev-std release audit floor to `2026.7.18`.

## 2026.7.17

- Improve large-board PCB parser and projection performance with pure-Python
  S-expression regex-tokenizer changes, projection source-span line-column
  indexing, direct child-span caching, and PCB net lookup reuse.
- Preserve parser, projection, source metadata, and KiCad v10 name-only net
  reference behavior while adding focused L0 and corpus coverage for the
  optimized paths.
- Record public/synthetic benchmark evidence and keep public PRs #18 and #19
  as research inputs only; implementation is independently rewritten.
- Document when to use full model APIs, `KiCadPcbProjection`, targeted readers,
  and render APIs; clarify that PCB render `layers=` filters output after full
  IR construction, with a dedicated project workflow guide.

## 2026.7.16

- Add the `kicad.plotter_ir.a0` JSON Schema and canonical HTML reference for
  the KiCad Plotter IR used by SVG rendering and downstream scene conversion.
- Preserve schematic text hyperlinks through IR `context.hyperlink.href` while
  keeping SVG rendering independent of hyperlink metadata.
- Make KiCad preference setup source-driven from the supplied preference
  directory, including color themes and app-specific JSON files, with neutral
  setup defaults.
- Optimize design JSON component `classification.pin_count` generation with a
  one-pass terminal index while preserving the existing JSON contract.
- Align release signoff with the configured dev-std audit scopes.
- Add durable ADR and requirements closeout artifacts for the public issue work
  and remove transient plan/research notes from tracked release content.

## 2026.6.25

- Add a new-project assembly surface to `KiCadProject`: start a writable blank
  project with `KiCadProject.create(name, directory)`, attach pieces through the
  object model with `add_schematic`, `set_worksheet`, `add_pcb`,
  `add_symbol_library` / `add_footprint_library` / `ensure_library_tables`, and
  write the whole folder with `write_project`.
- Add ADR-008 and update the design docs to make constructor compatibility and
  the `from_*` / `new` / `create` naming split explicit.
- Add `EmbeddedFile.from_worksheet` and `KiCadSchematic.embed_worksheet` for
  packing `.wks` drawing sheets (zstd + SHA-256) as KiCad embedded files.
- Build `KiCadPcb.new()`'s default board entirely through the object model:
  the standard layer set is composed from `Layer` objects and the default
  `setup` block from an s-expression builder, replacing the hard-coded template.
- Model the schematic `(embedded_files)` block so embedded worksheets, fonts,
  and models survive a parse/serialize round-trip (previously dropped on emit).
- Add `KICAD_PAGE_SIZES`, `KICAD_PAGE_DIMENSIONS_MM`, and `kicad_page_size_label`
  as the single source of truth for standard schematic page sizes.

## 2026.6.19

- Fix `KiCadPcb.get_bounds()` for split PCB graphical shapes by adding
  KiCad-style source-geometry bounds for lines, rectangles, circles, arcs,
  polygons, and Bezier curves.
- Add analytic and KiCad-backed oracle tests for graphical PCB bounds,
  including package-local corpus coverage for the 4-channel backplane fixture.
- Add a patched `kicad-cli pcb export bbox` oracle path, manifest wiring, and
  R2-backed restore tooling for the bbox-capable KiCad CLI bundle.
- Keep PCB SVG output canonical through the plotter IR renderer and remove the
  old direct `KiCadPcb.to_svg_elements()` surface.

## 2026.6.18

- Add a generic targeted KiCad object reader for extracting typed schematic,
  symbol, board, footprint, model, and embedded-file objects without first
  materializing a full file model.
- Promote symbol and footprint text extractors onto the targeted reader API
  while preserving object-level return types for local library generation.
- Add reusable parameter alias normalization for canonical MPN, manufacturer,
  value, and description fields in library extraction metadata.
- Fix hidden graphical symbol text serialization so generated symbol libraries
  validate with current `kicad-cli`.
- Extend real-world corpus coverage for library extraction, schematic
  hierarchy, board review, and SVG/IR promotion gates.

## 2026.6.15

- Add KiCad project library extraction primitives for metadata-preserving
  project-local libraries and cleaned library-ingestion bundles.
- Add project asset and 3D model scanning helpers used by higher-level
  `kicad-cruncher` health diagnostics.
- Optimize extraction paths for large KiCad projects by scanning narrow
  S-expression blocks before constructing full model objects.
- Keep KiCad CLI validation helpers available for generated symbol and
  footprint libraries.

## 2026.6.13

- Fix KiCad netlist parity for hierarchical designs with sheet-level board
  exclusion: off-board child sheet contents are omitted while parent-side sheet
  pin nets remain connected.
- Align KiCad S-expression netlist component metadata with `kicad-cli`,
  including shown field text, blank `~` normalization, `libsource`,
  `sheetpath`, `tstamps`, property rows, and multi-unit `units` blocks.
- Improve multi-unit symbol handling with KiCad-like duplicate reference
  suppression, instance timestamp ordering, unit names, common pins, stacked pin
  expansion, and unit pin ordering.
- Add the sanitized `4-ch-backplane` real-world fixture to the packed corpus as
  an active netlist, schematic SVG/IR, and PCB SVG/IR regression case for the
  hierarchy/design-block issue that exposed the old parser drift.
- Refresh strict KiCad CLI oracle coverage for netlist projects and document the
  remaining expected metadata-only xfails separately from structural netlist
  parity.

## 2026.6.10

- Fix pin-name markup rendering in symbol SVG output: `~{...}` overbar,
  `_{...}` subscript, and `^{...}` superscript are now parsed and rendered
  instead of being drawn literally (GitHub issue #1). Markup works for both
  the KiCad stroke font and TTF-faced pin fonts, with bar position, glyph
  scaling, and baseline offsets matching `kicad-cli sym export svg`.
- Align the default symbol SVG theme with KiCad CLI output (body fill,
  outline stroke widths, pin-number color). Custom theme overrides remain
  available and unchanged.
- Add stroke-font markup unit coverage, TTF-face overbar regression cases,
  and strict element-level symbol SVG parity tests against the KiCad CLI
  reference output.
- Pin the staged KiCad CLI oracle builds in `tools/kicad-cli/MANIFEST.toml`
  so test references resolve deterministically instead of by file mtime.
- Refresh the redistributable test corpus archive: add overbar markup
  fixtures (stroke and TTF variants), exclude regenerable runtime products
  (`output/`, `_stage/`, `.kicad_prl`) from packaging and hygiene checks,
  and remove editor/backup debris.

## 2026.6.3

- Publish the 2026-06-03 public package build for downstream KiCad SVG and
  design-review consumers.
- Carry forward the 2026.6.2 enriched PCB/SVG metadata and schematic instance
  API surface as the current audited `kicad-monkey` release.

## 2026.6.2

- Harden PCB SVG rendering against KiCad CLI oracle output, including custom
  pads, NPTH mask apertures, filled polygons, track arcs, stroke widths,
  render-cache fill rules, dimensions, and review-layer naming.
- Add strict PCB SVG structural-oracle tests and promote additional synthetic
  and real-world SVG parity cases.
- Add PCB SVG render profiles and enriched PCB SVG metadata for components,
  pads, vias, tracks, zones, drills, stackup, project variables, and net
  linkage.
- Add enriched schematic SVG metadata with design JSON, view-local net indexes,
  and SVG-to-net linkage for schematic review workflows.
- Normalize design and schematic hierarchy contract revisions to `a0`.
- Add the public schematic hierarchy instance API for enumerating repeated
  sheet instances, parent/child navigation, source-file usage lookup, and
  per-instance schematic IR rendering.
- Add `uv.lock` for reproducible uv-based development and CI workflows.
- Refresh README developer examples for loading designs, extracting netlists,
  rendering SVG, and mutating KiCad model objects.

## 2026.5.31

- First public release of `kicad-monkey`.
- Establish the `2026.5.31` date-versioned package baseline.
- Include the public parser/model/rendering API surface, release signoff gates,
  and redistributable KiCad corpus archive needed for initial `kicad-cruncher`
  integration work.
