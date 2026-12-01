use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetlistTerminal {
    pub designator: String,
    pub pin: String,
    pub pin_name: String,
    pub pin_type: String,
    pub sheet_path: String,
    pub source_pin_id: String,
    pub svg_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetlistEndpoint {
    pub endpoint_id: String,
    pub role: String,
    pub element_id: String,
    pub object_id: String,
    pub name: String,
    pub source_sheet: String,
    pub connection_point: Option<(i64, i64)>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct KiCadNetlistGraphicalIds {
    pub wires: Vec<String>,
    pub junctions: Vec<String>,
    pub labels: Vec<String>,
    pub power_ports: Vec<String>,
    pub ports: Vec<String>,
    pub sheet_entries: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNet {
    pub name: String,
    pub code: u64,
    pub terminals: Vec<KiCadNetlistTerminal>,
    pub driver_priority: i8,
    pub driver_kind: String,
    pub auto_named: bool,
    pub net_class: String,
    pub aliases: Vec<String>,
    pub graphical: KiCadNetlistGraphicalIds,
    pub endpoints: Vec<KiCadNetlistEndpoint>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetlistComponentUnit {
    pub name: String,
    pub pins: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetlistComponent {
    pub reference: String,
    pub value: String,
    pub footprint: String,
    pub datasheet: String,
    pub description: String,
    pub fields: BTreeMap<String, String>,
    pub libsource_lib: String,
    pub libsource_part: String,
    pub libsource_description: String,
    pub sheet_path_names: String,
    pub sheet_path_uuids: String,
    pub instance_uuids: Vec<String>,
    pub properties: BTreeMap<String, String>,
    pub units: Vec<KiCadNetlistComponentUnit>,
    pub in_bom: bool,
    pub on_board: bool,
    pub dnp: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadLibPartPin {
    pub number: String,
    pub name: String,
    pub pin_type: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadLibPart {
    pub lib: String,
    pub part: String,
    pub description: String,
    pub docs: String,
    pub footprints_filter: Vec<String>,
    pub fields: BTreeMap<String, String>,
    pub pins: Vec<KiCadLibPartPin>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadDesignSheet {
    pub number: usize,
    pub name: String,
    pub tstamps: String,
    pub title: String,
    pub company: String,
    pub revision: String,
    pub date: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetClass {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct KiCadNetlist {
    pub nets: Vec<KiCadNet>,
    pub components: Vec<KiCadNetlistComponent>,
    pub libparts: Vec<KiCadLibPart>,
    pub libraries: Vec<String>,
    pub net_classes: Vec<KiCadNetClass>,
    pub sheets: Vec<KiCadDesignSheet>,
}
