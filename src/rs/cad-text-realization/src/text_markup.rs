//! Parser for KiCad's `^{}`, `_{}`, and `~{}` text markup.
//!
//! Semantics match the accepted Python reference `kicad_text._parse_markup`,
//! which mirrors KiCad's markup grammar for outline text: a marker character
//! immediately followed by `{` opens a styled group, `}` closes the innermost
//! open group, a `}` outside any group is literal text, a marker without a
//! following `{` is literal text, and an unterminated group extends to the end
//! of the input.

use std::{fmt, ops::Range};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextMarkupErrorKind {
    ResourceLimit,
    InvalidInput,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextMarkupError {
    pub kind: TextMarkupErrorKind,
    pub path: &'static str,
    pub message: &'static str,
}

impl fmt::Display for TextMarkupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for TextMarkupError {}

/// One KiCad markup group style marker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextMarkupMarker {
    /// `_{...}` renders children at the subscript size and offset.
    Subscript,
    /// `^{...}` renders children at the superscript size and offset.
    Superscript,
    /// `~{...}` renders children normally and then draws an overbar.
    Overbar,
}

/// One parsed markup node holding byte spans into the source line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TextMarkupNode {
    /// Literal text between markup groups.
    Text(Range<usize>),
    /// One marker group and its ordered children.
    Group {
        marker: TextMarkupMarker,
        children: Vec<TextMarkupNode>,
    },
}

/// Drop a nested group with an explicit stack, so marker-heavy input as deep
/// as its source line drops without recursion.
impl Drop for TextMarkupNode {
    fn drop(&mut self) {
        let Self::Group { children, .. } = self else {
            return;
        };
        if children.iter().all(|child| matches!(child, Self::Text(_))) {
            return;
        }
        let mut pending = std::mem::take(children);
        while let Some(mut node) = pending.pop() {
            if let Self::Group { children, .. } = &mut node {
                pending.append(children);
            }
        }
    }
}

/// Parse one line of KiCad markup into a node tree.
///
/// The parser keeps an explicit stack of open groups, and the tree drops
/// iteratively, so marker-heavy input of any depth uses no unbounded call
/// stack. Every retained text or group node is counted in `node_budget`; the
/// shared count lets one multiline block report its total. No node ceiling
/// applies, as KiCad has none.
#[doc(hidden)]
pub fn parse_text_markup(
    text: &str,
    node_budget: &mut usize,
) -> Result<Vec<TextMarkupNode>, TextMarkupError> {
    let bytes = text.as_bytes();
    // Each stack entry is one charged open group: its marker plus the sibling
    // list that was active before the group opened.
    let mut stack: Vec<(TextMarkupMarker, Vec<TextMarkupNode>)> = Vec::new();
    let mut current: Vec<TextMarkupNode> = Vec::new();
    let mut text_start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'}' && !stack.is_empty() {
            flush_text(&mut current, text_start..index, node_budget)?;
            let (marker, parent) = stack.pop().expect("stack emptiness was checked");
            let children = std::mem::replace(&mut current, parent);
            current.push(TextMarkupNode::Group { marker, children });
            index += 1;
            text_start = index;
            continue;
        }
        if let Some(marker) = marker_for(byte)
            && bytes.get(index + 1) == Some(&b'{')
        {
            flush_text(&mut current, text_start..index, node_budget)?;
            charge_node(node_budget)?;
            stack.push((marker, std::mem::take(&mut current)));
            index += 2;
            text_start = index;
            continue;
        }
        index += 1;
    }
    flush_text(&mut current, text_start..bytes.len(), node_budget)?;
    // Unterminated groups keep their children through the end of the input.
    while let Some((marker, parent)) = stack.pop() {
        let children = std::mem::replace(&mut current, parent);
        current.push(TextMarkupNode::Group { marker, children });
    }
    Ok(current)
}

fn marker_for(byte: u8) -> Option<TextMarkupMarker> {
    match byte {
        b'_' => Some(TextMarkupMarker::Subscript),
        b'^' => Some(TextMarkupMarker::Superscript),
        b'~' => Some(TextMarkupMarker::Overbar),
        _ => None,
    }
}

fn flush_text(
    nodes: &mut Vec<TextMarkupNode>,
    span: Range<usize>,
    node_budget: &mut usize,
) -> Result<(), TextMarkupError> {
    if span.is_empty() {
        return Ok(());
    }
    charge_node(node_budget)?;
    nodes.push(TextMarkupNode::Text(span));
    Ok(())
}

fn charge_node(node_budget: &mut usize) -> Result<(), TextMarkupError> {
    *node_budget = node_budget.saturating_add(1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Vec<TextMarkupNode>, TextMarkupError> {
        let mut budget = 0usize;
        parse_text_markup(text, &mut budget)
    }

    fn text(range: Range<usize>) -> TextMarkupNode {
        TextMarkupNode::Text(range)
    }

    fn group(marker: TextMarkupMarker, children: Vec<TextMarkupNode>) -> TextMarkupNode {
        TextMarkupNode::Group { marker, children }
    }

    #[test]
    fn plain_text_is_one_node() {
        assert_eq!(parse("VOUT").unwrap(), vec![text(0..4)]);
        assert_eq!(parse("").unwrap(), Vec::new());
    }

    #[test]
    fn markers_split_text_into_styled_groups() {
        assert_eq!(
            parse("V_{IN}2").unwrap(),
            vec![
                text(0..1),
                group(TextMarkupMarker::Subscript, vec![text(3..5)]),
                text(6..7),
            ],
        );
        assert_eq!(
            parse("X^{2}").unwrap(),
            vec![
                text(0..1),
                group(TextMarkupMarker::Superscript, vec![text(3..4)]),
            ],
        );
        assert_eq!(
            parse("~{RST}").unwrap(),
            vec![group(TextMarkupMarker::Overbar, vec![text(2..5)])],
        );
    }

    #[test]
    fn groups_nest_and_close_innermost_first() {
        assert_eq!(
            parse("~{A_{B}C}").unwrap(),
            vec![group(
                TextMarkupMarker::Overbar,
                vec![
                    text(2..3),
                    group(TextMarkupMarker::Subscript, vec![text(5..6)]),
                    text(7..8),
                ],
            )],
        );
    }

    #[test]
    fn literal_markers_and_braces_stay_text() {
        // A marker without `{` and a `}` outside any group are literal.
        assert_eq!(parse("a_b^c~d}e").unwrap(), vec![text(0..9)]);
        assert_eq!(parse("a{b}c").unwrap(), vec![text(0..5)]);
    }

    #[test]
    fn unterminated_group_extends_to_end_of_input() {
        assert_eq!(
            parse("A_{BC").unwrap(),
            vec![
                text(0..1),
                group(TextMarkupMarker::Subscript, vec![text(3..5)]),
            ],
        );
        assert_eq!(
            parse("~{A_{B").unwrap(),
            vec![group(
                TextMarkupMarker::Overbar,
                vec![
                    text(2..3),
                    group(TextMarkupMarker::Subscript, vec![text(5..6)]),
                ],
            )],
        );
    }

    #[test]
    fn empty_group_holds_no_children() {
        assert_eq!(
            parse("~{}").unwrap(),
            vec![group(TextMarkupMarker::Overbar, Vec::new())],
        );
    }

    /// A million nested groups parse, count and drop without recursion.
    #[test]
    fn deep_nesting_parses_and_drops_without_recursion() {
        let depth = 1_000_000;
        let source = "~{".repeat(depth) + "x";
        let mut nodes = 0usize;
        let parsed = parse_text_markup(&source, &mut nodes).unwrap();
        assert_eq!(nodes, depth + 1);
        let mut level = &parsed;
        for _ in 0..depth {
            let [TextMarkupNode::Group { children, .. }] = level.as_slice() else {
                panic!("one group per level");
            };
            level = children;
        }
        assert_eq!(level.as_slice(), [text(2 * depth..2 * depth + 1)]);
        drop(parsed);
    }

    #[test]
    fn multibyte_text_keeps_valid_byte_spans() {
        let source = "µ_{Ω}";
        let parsed = parse(source).unwrap();
        assert_eq!(
            parsed,
            vec![
                text(0..2),
                group(TextMarkupMarker::Subscript, vec![text(4..6)]),
            ],
        );
        assert_eq!(&source[0..2], "µ");
        assert_eq!(&source[4..6], "Ω");
    }
}
