use std::error::Error;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicBusExpansionErrorKind {
    ResourceLimit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicBusExpansionError {
    pub kind: SchematicBusExpansionErrorKind,
    pub message: String,
}

impl fmt::Display for SchematicBusExpansionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for SchematicBusExpansionError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicBusPattern {
    pub prefix: String,
    pub members: Vec<String>,
}

/// Normalize the escaped slash form used by KiCad net names for matching.
pub fn canonical_bus_member_name(text: &str) -> String {
    text.replace("{slash}", "/")
}
