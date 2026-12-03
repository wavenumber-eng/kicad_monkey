/* Generated from Cruncher TypeSpec. Do not edit. */

export interface PcbSvgConfig {
  schema: "kicad_cruncher.pcb_svg.config.a0";
  global: PcbSvgConfigGlobal;
  assembly?: PcbSvgConfigAssembly;
  dnp?: PcbSvgConfigDnp;
  diodes?: PcbSvgConfigDiodes;
  pin1?: PcbSvgConfigPin1;
  components?: PcbSvgConfigComponents;
  layer_outputs: PcbSvgConfigLayerOutputs;
  views: PcbSvgConfigViewsItem[];
  [k: string]: unknown;
}
export interface PcbSvgConfigGlobal {
  pcbdoc?: string | null;
  canvas?: PcbSvgConfigGlobalCanvas;
  include_metadata?: boolean;
  show_empty_layers?: boolean;
  clip_to_outline?: boolean;
  clip_holes_from_copper?: boolean;
  mirror_bottom_view?: boolean;
  svg_scale?: number;
  svg_size_unit?: string;
  clean_output?: boolean;
  styles?: StyleTable;
  [k: string]: unknown;
}
/**
 * The one canvas of every view and layer output of a board: bounds "board_outline" fits the Edge.Cuts outline at the global board_outline.line_width_mm, drawn or not (all geometry when the board has no outline); "all_geometry" fits all source geometry. Either grows by margin_mm. Toon keeps its own side frame.
 */
export interface PcbSvgConfigGlobalCanvas {
  bounds?: "board_outline" | "all_geometry";
  margin_mm?: number;
  [k: string]: unknown;
}
export interface StyleTable {
  illustration?: StyleTableIllustration;
  board_substrate?: StyleTableBoardSubstrate;
  soldermask_film?: StyleTableSoldermaskFilm;
  board_outline?: StyleTableBoardOutline;
  board_cutouts?: StyleTableBoardCutouts;
  drills?: HoleStyle;
  slots?: HoleStyle;
  pin1_marker?: StyleTablePin1Marker;
  assembly_designators?: StyleTableAssemblyDesignators;
  assembly_hlr?: StyleTableAssemblyHlr;
  silkscreen_component_graphics?: StyleTableSilkscreen;
  silkscreen_designators?: StyleTableSilkscreen;
  silkscreen_board_graphics?: StyleTableSilkscreen;
  [k: string]: unknown;
}
export interface StyleTableIllustration {
  enabled?: boolean;
  opacity?: number;
  outline_width_mm?: number;
  detail_width_mm?: number;
  /**
   * Geometer C0 curve output mode: "lines" (chained polylines), "arcs" (polylines + circular arcs, default), or "curves" (polylines + circular arcs + cubic Beziers).
   */
  line_mode?: "lines" | "arcs" | "curves";
  /**
   * Maximum vertex deviation in millimeters when fitting circular arcs or cubic Beziers in Geometer C0 curve output (0.000001 to 1.0, default 0.005).
   */
  arc_tolerance_mm?: number;
  [k: string]: unknown;
}
export interface StyleTableBoardSubstrate {
  enabled?: boolean;
  color?: string;
  opacity?: number;
  [k: string]: unknown;
}
export interface StyleTableSoldermaskFilm {
  enabled?: boolean;
  /**
   * The film colour, or "auto": the board's saved solder-mask colour for the view's side.
   */
  color?: string;
  opacity?: number;
  [k: string]: unknown;
}
export interface StyleTableBoardOutline {
  enabled?: boolean;
  color?: string;
  line_width_mm?: number;
  max_arc_segment_mm?: number;
  max_curve_segment_mm?: number;
  max_circle_segment_mm?: number;
  min_arc_segments?: number;
  min_curve_segments?: number;
  min_circle_segments?: number;
  max_arc_segments?: number;
  max_curve_segments?: number;
  max_circle_segments?: number;
  [k: string]: unknown;
}
export interface StyleTableBoardCutouts {
  enabled?: boolean;
  color?: string;
  hatch?: boolean;
  hatch_spacing_mm?: number;
  hatch_angle_deg?: number;
  hatch_line_width_mm?: number;
  hatch_color?: string;
  hatch_opacity?: number;
  outline_style?: "solid" | "dashed";
  outline_dash_mm?: number;
  outline_width_mm?: number;
  outline_opacity?: number;
  [k: string]: unknown;
}
export interface HoleStyle {
  enabled?: boolean;
  plated_color?: string;
  non_plated_color?: string;
  outline?: boolean;
  outline_width_mm?: number;
  respect_tenting?: boolean;
  opacity?: number;
  [k: string]: unknown;
}
export interface StyleTablePin1Marker {
  enabled?: boolean;
  color?: string;
  dot_diameter_mm?: number;
  pad_diameter_ratio?: number;
  min_dot_diameter_mm?: number;
  max_dot_diameter_mm?: number;
  [k: string]: unknown;
}
export interface StyleTableAssemblyDesignators {
  color?: string;
  opacity?: number;
  stroke_color?: string;
  stroke_width_mm?: number;
  stroke_width_pct?: number;
  enabled?: boolean;
  font_family?: string;
  font_weight?: string | number;
  /**
   * The share of the part's label area the designator may fill, clamped to 0.05..1 (a value outside warns), as Altium Cruncher.
   */
  box_fill_ratio?: number;
  max_font_size_mm?: number;
  selector_overrides?: StyleTableAssemblyDesignatorsSelectorOverrides;
  [k: string]: unknown;
}
export interface StyleTableAssemblyDesignatorsSelectorOverrides {
  [k: string]: unknown;
}
export interface StyleTableAssemblyHlr {
  enabled?: boolean;
  color?: string;
  line_width_mm?: number;
  opacity?: number;
  /**
   * Geometer C0 curve output mode: "lines" (chained polylines), "arcs" (polylines + circular arcs, default), or "curves" (polylines + circular arcs + cubic Beziers).
   */
  line_mode?: "lines" | "arcs" | "curves";
  /**
   * Maximum vertex deviation in millimeters when fitting circular arcs or cubic Beziers in Geometer C0 curve output (0.000001 to 1.0, default 0.005).
   */
  arc_tolerance_mm?: number;
  [k: string]: unknown;
}
export interface StyleTableSilkscreen {
  enabled?: boolean;
  /**
   * The silkscreen colour, or "contrast": black on a white mask, else near-white, against the view's resolved film colour.
   */
  color?: string;
  [k: string]: unknown;
}
export interface PcbSvgConfigAssembly {
  /**
   * The projection of standalone ASSEMBLY_HLR_TOP/BOTTOM and ASSEMBLY_DESIGNATORS_* layer outputs only, for a component that sets none; configured views use their assembly_hlr_mode.
   */
  default_projection?: "detail" | "outline" | "bounding_box" | "model_bounds" | "pad_bounds" | "pad_shape" | "none";
  dnp_projection?: "detail" | "outline" | "bounding_box" | "model_bounds" | "pad_bounds" | "pad_shape" | "none";
  designator_color?: string;
  dnp_designator_color?: string;
  [k: string]: unknown;
}
export interface PcbSvgConfigDnp {
  color?: string;
  hatch?: boolean;
  hatch_spacing_mm?: number;
  hatch_angle_deg?: number;
  hatch_line_width_mm?: number;
  [k: string]: unknown;
}
export interface PcbSvgConfigDiodes {
  enabled?: boolean;
  line_art?: boolean;
  marker_color?: string;
  numeric_cathode_pad?: string;
  cathode_pad_names?: string[];
  designator_prefixes?: string[];
  parameter_terms?: string[];
  [k: string]: unknown;
}
export interface PcbSvgConfigPin1 {
  exclude_designators?: string | string[];
  exclude_designator_prefixes?: string[];
  exclude_single_pin?: boolean;
  [k: string]: unknown;
}
/**
 * Per-component overrides. A key that is a designator on the board is an exact, case-sensitive key for that part. Any other key is a selector, matched case-insensitively, as in assembly_designators.selector_overrides: a prefix (a key ending in *, or one of letters only, as "TP" or "TP*") or a range <P><n>-<P2><m> (P any run of non-digits, P2 empty or P, either order, as "U5-U15" or "U$1-U$9"); a key that is neither matches nothing. Every matching entry applies field by field, selector keys in file order with a later key over an earlier one, then the exact key; style mappings merge key by key. A newly written config holds the generated entries of kcr's assembly part rules.
 */
export interface PcbSvgConfigComponents {
  [k: string]: unknown;
}
export interface PcbSvgConfigLayerOutputs {
  enabled?: boolean;
  layers?: "auto" | string[];
  include_special_layers?: (
    | "BOARD_SUBSTRATE"
    | "BOARD_OUTLINE"
    | "BOARD_CUTOUTS"
    | "DRILLS"
    | "SLOTS"
    | "SOLDERMASK_FILM_TOP"
    | "SOLDERMASK_FILM_BOTTOM"
    | "ILLUSTRATION_TOP"
    | "ILLUSTRATION_BOTTOM"
    | "ASSEMBLY_HLR_TOP"
    | "ASSEMBLY_HLR_BOTTOM"
    | "ASSEMBLY_DESIGNATORS_TOP"
    | "ASSEMBLY_DESIGNATORS_BOTTOM"
    | "PIN1_TOP"
    | "PIN1_BOTTOM"
    | "ASSEMBLY_HLR_TOP_OUTLINE"
    | "ASSEMBLY_HLR_BOTTOM_OUTLINE"
    | "ASSEMBLY_HLR_TOP_DETAIL"
    | "ASSEMBLY_HLR_BOTTOM_DETAIL"
    | "ASSEMBLY_BOUNDS_TOP_MODEL"
    | "ASSEMBLY_BOUNDS_BOTTOM_MODEL"
    | "ASSEMBLY_BOUNDS_TOP_PADS"
    | "ASSEMBLY_BOUNDS_BOTTOM_PADS"
  )[];
  /**
   * Include raw Edge.Cuts geometry as context in each non-Edge.Cuts physical layer output.
   */
  add_edge_cuts_to_physical_layers?: boolean;
  /**
   * Include computed round drill overlays as context in each non-Edge.Cuts physical layer output.
   */
  add_drills_to_physical_layers?: boolean;
  /**
   * Include computed slot overlays as context in each non-Edge.Cuts physical layer output.
   */
  add_slots_to_physical_layers?: boolean;
  /**
   * Write standalone __virtual__ layer SVG files selected by include_special_layers and synthetic layer tokens.
   */
  write_virtual_layers?: boolean;
  output_dir?: string;
  [k: string]: unknown;
}
export interface PcbSvgConfigViewsItem {
  name: string;
  enabled?: boolean;
  group_id?: string;
  output_svg?: string;
  layers: string[];
  mirror?: boolean;
  /**
   * How the view's ASSEMBLY_HLR_* layers draw a component that sets no projection, "detail" when unset; its designators fit the same geometry.
   */
  assembly_hlr_mode?: "outline" | "detail" | "bounding_box" | "model_bounds" | "pad_bounds" | "pad_shape" | "none";
  styles?: StyleTable;
  pin1?: Pin1;
  description?: string;
  [k: string]: unknown;
}
export interface Pin1 {
  exclude_designators?: string | string[];
  exclude_designator_prefixes?: string[];
  exclude_single_pin?: boolean;
  [k: string]: unknown;
}
