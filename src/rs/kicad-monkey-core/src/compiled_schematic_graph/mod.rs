//! Native deterministic identity and semantic validation for compiled graphs.

mod identity;
mod producer;
mod validation;

pub use identity::{
    CompiledGraphIdentityAllocator, CompiledGraphIdentityError, IdentityMapping,
    compiled_schematic_graph_design_scope,
};
pub use producer::build_compiled_schematic_graph;
pub(crate) use producer::{build_graph_from_compiled, empty_graph, graph_from_compiled};
pub use validation::validate_compiled_schematic_graph;
