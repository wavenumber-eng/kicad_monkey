/** Generated from KiCad Monkey TypeSpec JSON Schema. Do not edit. */

/**
 * Selection of the drawing-sheet byte sidecar supplied out of band.
 */
export type SchematicWorksheetMode = "default" | "provided";
/**
 * Finite nonnegative project text-offset ratio used by schematic plotting.
 */
export type SchematicTextOffsetRatio = number;
/**
 * Effective schematic plot width after KiCad's minimum-pen clamp.
 */
export type SchematicDefaultLineWidthNm = number;

/**
 * Schematic plot operation. Source bytes are out of band.
 */
export interface SchematicPlotRequestA0 {
  type: "kicad_monkey.schematic_plot.request";
  version: "a0";
  source_path?: string;
  document_id?: string;
  sheet_index: number;
  sheet_count: number;
  sheet_path: string;
  sheet_name: string;
  worksheet_mode: SchematicWorksheetMode;
  text_variables?: SchematicTextVariable[];
  text_offset_ratio: SchematicTextOffsetRatio;
  default_line_width_nm: SchematicDefaultLineWidthNm;
}
/**
 * One exact-case project text variable supplied by the caller.
 */
export interface SchematicTextVariable {
  name: string;
  value: string;
}
