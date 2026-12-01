/** Generated from KiCad Monkey TypeSpec JSON Schema. Do not edit. */

/**
 * Library-symbol plot operation. Source bytes are out of band.
 */
export interface SymbolPlotRequestA0 {
  type: "kicad_monkey.symbol_plot.request";
  version: "a0";
  symbol_name: string;
  unit?: number;
  style: number;
  source_path?: string;
  document_id?: string;
  /**
   * Exact-case project variables used only by library-symbol body text.
   */
  text_variables?: SymbolTextVariable[];
}
/**
 * One exact-case project-sidecar variable for library-symbol body text.
 */
export interface SymbolTextVariable {
  name: string;
  value: string;
}
