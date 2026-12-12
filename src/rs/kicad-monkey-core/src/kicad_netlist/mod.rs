//! Resolved native KiCad netlist model and bounded version-E writer.

mod build;
mod compiled_components;
mod emit;
mod glob;
mod json;
mod merge;
mod resource;
mod types;
mod variables;

pub(crate) use build::build_complete_components;
pub(crate) use build::build_kicad_netlist_from_nets;
pub(crate) use build::materialize_variant_components;
pub use emit::emit_kicad_netlist;
pub use json::{KiCadNetlistJsonMetadata, build_kicad_netlist_json};

/// Build the native KiCad netlist, compiling the schematic design first.
pub fn build_kicad_netlist(
    index: &crate::SchematicBundleIndex,
    project: Option<crate::ProjectView<'_>>,
) -> Result<KiCadNetlist, crate::SourceBundleError> {
    let scalar = crate::build_schematic_scalar_design_nets(index, 1)?;
    build_kicad_netlist_from_nets(index, project, scalar.nets)
}

pub use types::{
    KiCadDesignSheet, KiCadLibPart, KiCadLibPartPin, KiCadNet, KiCadNetClass, KiCadNetlist,
    KiCadNetlistComponent, KiCadNetlistComponentUnit, KiCadNetlistEndpoint,
    KiCadNetlistGraphicalIds, KiCadNetlistTerminal,
};
