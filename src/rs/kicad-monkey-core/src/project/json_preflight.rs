use super::{PROJECT_MAX_JSON_DEPTH, ProjectError, limit_error};

/// Container nesting and value count of one JSON text.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct JsonShape {
    pub(crate) depth: usize,
    pub(crate) nodes: usize,
}

/// Measure a JSON text without allocating the generic DOM.
///
/// Containers, scalar values and non-key strings each count as a node. Serde
/// remains the authoritative parser; malformed input is measured
/// conservatively and left for Serde's structured syntax error.
pub(crate) fn json_shape(source: &str) -> JsonShape {
    let bytes = source.as_bytes();
    let mut shape = JsonShape::default();
    let mut depth = 0_usize;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'{' | b'[' => {
                shape.nodes += 1;
                depth += 1;
                shape.depth = shape.depth.max(depth);
                index += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            b'"' => {
                index += 1;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' => index += 2,
                        b'"' => {
                            index += 1;
                            break;
                        }
                        _ => index += 1,
                    }
                }
                let mut lookahead = index;
                while lookahead < bytes.len() && bytes[lookahead].is_ascii_whitespace() {
                    lookahead += 1;
                }
                if bytes.get(lookahead) != Some(&b':') {
                    shape.nodes += 1;
                }
            }
            b'-' | b'0'..=b'9' => {
                shape.nodes += 1;
                index += 1;
                while index < bytes.len() && !json_scalar_delimiter(bytes[index]) {
                    index += 1;
                }
            }
            b't' | b'f' | b'n' => {
                shape.nodes += 1;
                index += 1;
                while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                    index += 1;
                }
            }
            _ => index += 1,
        }
    }
    shape
}

/// Refuse project JSON nested deeper than `PROJECT_MAX_JSON_DEPTH`.
///
/// serde_json builds, clones, serializes and drops `Value` recursively, so
/// deeper input could overflow the stack. This is the only bound on a
/// project file, and the schematic still loads without the project.
pub(crate) fn preflight_json_structure(source: &str) -> Result<(), ProjectError> {
    if json_shape(source).depth > PROJECT_MAX_JSON_DEPTH {
        return Err(limit_error(
            "project JSON nesting exceeds the stack-safety bound",
        ));
    }
    Ok(())
}

const fn json_scalar_delimiter(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b',' | b']' | b'}')
}
