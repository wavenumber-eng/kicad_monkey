use crate::{
    SchematicDriverPriority, SchematicGraphicalIds, SchematicPoint, SchematicWireDriverKind,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDesignNetMember {
    pub occurrence_index: usize,
    pub subgraph_index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDesignNetTerminal {
    pub occurrence_index: usize,
    pub symbol_index: usize,
    pub designator: String,
    pub pin: String,
    pub pin_name: String,
    pub pin_type: String,
    pub sheet_path: String,
    pub source_pin_id: String,
    pub svg_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDesignNetEndpoint {
    pub endpoint_id: String,
    pub role: String,
    pub element_id: String,
    pub object_id: String,
    pub name: String,
    pub source_sheet: String,
    pub connection_point: Option<SchematicPoint>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDesignNet {
    pub name: String,
    pub code: u64,
    pub driver_priority: SchematicDriverPriority,
    pub driver_kind: Option<SchematicWireDriverKind>,
    pub auto_named: bool,
    pub members: Vec<SchematicDesignNetMember>,
    pub terminals: Vec<SchematicDesignNetTerminal>,
    pub graphical: SchematicGraphicalIds,
    pub endpoints: Vec<SchematicDesignNetEndpoint>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicHierarchyNetBinding {
    pub parent_occurrence_index: usize,
    pub child_occurrence_index: usize,
    pub sheet_pin_name: String,
    pub sheet_pin_uuid: String,
    pub hierarchical_label_uuid: Option<String>,
    pub parent_subgraph_index: Option<usize>,
    pub child_subgraph_index: Option<usize>,
}

impl SchematicHierarchyNetBinding {
    pub fn is_resolved(&self) -> bool {
        self.parent_subgraph_index.is_some() && self.child_subgraph_index.is_some()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicScalarDesignNetlist {
    pub nets: Vec<SchematicDesignNet>,
    pub hierarchy_bindings: Vec<SchematicHierarchyNetBinding>,
}
