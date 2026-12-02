use super::{carrier_form_spans, direct_scalars, source_error};
use crate::KiCadColor;
use crate::sexpr_projection::FormSpan;
use crate::source_bundle::SourceBundleError;

/// One KiCad v11 (`20260512`) schematic root-sheet `(net_chain ...)` declaration.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicNetChain {
    pub name: String,
    pub from: Option<(String, String)>,
    pub to: Option<(String, String)>,
    pub net_class: Option<String>,
    pub color: Option<KiCadColor>,
    pub nets: Vec<String>,
}

pub(crate) fn parse_net_chains(
    source: &str,
    source_path: &str,
    spans: &[FormSpan],
) -> Result<Vec<SchematicNetChain>, SourceBundleError> {
    let mut chains = Vec::new();
    for span in spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("net_chain"))
    {
        chains.push(parse_one_net_chain(source, span, source_path)?);
    }
    Ok(chains)
}

fn parse_one_net_chain(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<SchematicNetChain, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| source_error(source_path, error.to_string()))?;
    let selected = carrier_form_spans(
        text,
        &["net_chain", "from", "to", "net_class", "color", "nets"],
        source_path,
    )?;
    let root = selected
        .iter()
        .find(|item| item.depth == 0 && item.head.as_deref() == Some("net_chain"))
        .ok_or_else(|| source_error(source_path, "schematic net_chain root is missing"))?;
    let name = direct_scalars(text, root, 1, source_path)?
        .into_iter()
        .next()
        .unwrap_or_default();
    let mut chain = SchematicNetChain {
        name,
        from: None,
        to: None,
        net_class: None,
        color: None,
        nets: Vec::new(),
    };
    for child in selected.iter().filter(|item| item.depth == 1) {
        match child.head.as_deref() {
            Some("from") => chain.from = parse_endpoint(text, child, source_path)?,
            Some("to") => chain.to = parse_endpoint(text, child, source_path)?,
            Some("net_class") => {
                chain.net_class = direct_scalars(text, child, 1, source_path)?
                    .into_iter()
                    .next();
            }
            Some("color") => chain.color = parse_color(text, child, source_path)?,
            Some("nets") => {
                chain.nets = direct_scalars(text, child, usize::MAX, source_path)?;
            }
            _ => {}
        }
    }
    Ok(chain)
}

fn parse_endpoint(
    text: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<Option<(String, String)>, SourceBundleError> {
    let values = direct_scalars(text, span, 2, source_path)?;
    match values.as_slice() {
        [refdes, pin] => Ok(Some((refdes.clone(), pin.clone()))),
        _ => Ok(None),
    }
}

fn parse_color(
    text: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<Option<KiCadColor>, SourceBundleError> {
    let values = direct_scalars(text, span, 4, source_path)?;
    let [r, g, b, a] = values.as_slice() else {
        return Ok(None);
    };
    let (Ok(red), Ok(green), Ok(blue), Ok(alpha)) = (
        r.parse::<i64>(),
        g.parse::<i64>(),
        b.parse::<i64>(),
        a.parse::<f64>(),
    ) else {
        return Ok(None);
    };
    Ok(Some(KiCadColor {
        red,
        green,
        blue,
        alpha,
    }))
}
