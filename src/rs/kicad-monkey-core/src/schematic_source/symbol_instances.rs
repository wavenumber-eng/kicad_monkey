use super::{carrier_form_spans, child_scalar, direct_scalars, source_error};
use crate::sexpr_projection::FormSpan;
use crate::source_bundle::SourceBundleError;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicSymbolInstance {
    #[serde(with = "project_string")]
    pub project: Arc<str>,
    pub path: String,
    pub reference: String,
    pub unit: i64,
    pub variants: Vec<SchematicSymbolInstanceVariant>,
    #[serde(skip)]
    variant_by_name: HashMap<String, usize>,
}

impl SchematicSymbolInstance {
    pub(crate) fn rebuild_variant_index(&mut self) {
        self.variant_by_name.clear();
        for (index, variant) in self.variants.iter().enumerate() {
            self.variant_by_name
                .entry(variant.name.clone())
                .or_insert(index);
        }
    }
    pub fn variant(&self, name: &str) -> Option<&SchematicSymbolInstanceVariant> {
        self.variant_by_name
            .get(name)
            .map(|index| &self.variants[*index])
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicSymbolInstanceVariant {
    pub name: String,
    pub dnp: Option<bool>,
    pub exclude_from_sim: Option<bool>,
    pub in_bom: Option<bool>,
    pub on_board: Option<bool>,
    pub in_pos_files: Option<bool>,
    pub fields: Vec<SchematicSymbolVariantField>,
    #[serde(default)]
    pub symbol_override: Option<String>,
    #[serde(default)]
    pub pin_map_override: Option<crate::pin_maps::PinMapOverride>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicSymbolVariantField {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicLegacySymbolInstance {
    pub path: String,
    pub reference: String,
    pub unit: i64,
    pub value: String,
    pub footprint: String,
}

mod project_string {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::sync::Arc;
    pub(super) fn serialize<S: Serializer>(
        value: &Arc<str>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(value)
    }
    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<str>, D::Error> {
        String::deserialize(deserializer).map(Arc::from)
    }
}

pub(crate) fn parse_symbol_instances(
    source: &str,
    instance_span: Option<&FormSpan>,
    source_path: &str,
) -> Result<Vec<SchematicSymbolInstance>, SourceBundleError> {
    let Some(instance_span) = instance_span else {
        return Ok(Vec::new());
    };
    let text = span_text(source, instance_span, source_path)?;
    let spans = carrier_form_spans(text, &["instances", "project", "path"], source_path)?;
    let mut project = None;
    let mut instances = Vec::new();
    for span in &spans {
        match (span.depth, span.head.as_deref()) {
            (1, Some("project")) => {
                project = Some((
                    Arc::<str>::from(
                        direct_scalars(text, span, 1, source_path)?
                            .into_iter()
                            .next()
                            .unwrap_or_default(),
                    ),
                    span.range.clone(),
                ));
            }
            (2, Some("path")) => {
                let (owner, owner_range) = project.as_ref().ok_or_else(|| {
                    source_error(source_path, "symbol instance path has no owning project")
                })?;
                if span.range.start <= owner_range.start || span.range.end > owner_range.end {
                    return Err(source_error(
                        source_path,
                        "symbol instance path is outside its owning project",
                    ));
                }
                instances.push(parse_modern_path(text, span, owner, source_path)?);
            }
            _ => {}
        }
    }
    Ok(instances)
}

pub(crate) fn parse_legacy_symbol_instances(
    source: &str,
    source_path: &str,
    spans: &[FormSpan],
) -> Result<Vec<SchematicLegacySymbolInstance>, SourceBundleError> {
    let Some(container) = spans
        .iter()
        .find(|span| span.depth == 1 && span.head.as_deref() == Some("symbol_instances"))
    else {
        return Ok(Vec::new());
    };
    let text = span_text(source, container, source_path)?;
    let nested = carrier_form_spans(text, &["symbol_instances", "path"], source_path)?;
    let mut instances = Vec::new();
    for span in nested
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("path"))
    {
        instances.push(parse_legacy_path(text, span, source_path)?);
    }
    Ok(instances)
}

fn parse_modern_path(
    source: &str,
    span: &FormSpan,
    project: &Arc<str>,
    source_path: &str,
) -> Result<SchematicSymbolInstance, SourceBundleError> {
    let text = span_text(source, span, source_path)?;
    let spans = carrier_form_spans(text, &["path", "reference", "unit", "variant"], source_path)?;
    let root = root(&spans, source_path, "symbol instance path")?;
    let path = direct_scalars(text, root, 1, source_path)?
        .into_iter()
        .next()
        .unwrap_or_default();
    let mut variants = Vec::new();
    for variant in spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("variant"))
    {
        variants.push(parse_variant(text, variant, source_path)?);
    }
    let mut variant_by_name = HashMap::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
        variant_by_name.entry(variant.name.clone()).or_insert(index);
    }
    Ok(SchematicSymbolInstance {
        project: Arc::clone(project),
        path,
        reference: child_scalar(text, &spans, "reference", source_path)?.unwrap_or_default(),
        unit: child_integer(text, &spans, "unit", source_path)?,
        variants,
        variant_by_name,
    })
}

fn parse_variant(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<SchematicSymbolInstanceVariant, SourceBundleError> {
    let text = span_text(source, span, source_path)?;
    let spans = carrier_form_spans(
        text,
        &[
            "variant",
            "name",
            "dnp",
            "exclude_from_sim",
            "in_bom",
            "on_board",
            "in_pos_files",
            "field",
            "value",
            "symbol_override",
            "pin_map_override",
        ],
        source_path,
    )?;
    let mut fields = Vec::new();
    for field in spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("field"))
    {
        fields.push(parse_variant_field(text, field, source_path)?);
    }
    let symbol_override = child_scalar(text, &spans, "symbol_override", source_path)?;
    let pin_map_override = spans
        .iter()
        .find(|span| span.depth == 1 && span.head.as_deref() == Some("pin_map_override"))
        .map(|span| crate::pin_maps::parse_pin_map_override(text, span, source_path))
        .transpose()?;
    Ok(SchematicSymbolInstanceVariant {
        name: child_scalar(text, &spans, "name", source_path)?.unwrap_or_default(),
        dnp: optional_boolean(text, &spans, "dnp", source_path)?,
        exclude_from_sim: optional_boolean(text, &spans, "exclude_from_sim", source_path)?,
        in_bom: optional_boolean(text, &spans, "in_bom", source_path)?,
        on_board: optional_boolean(text, &spans, "on_board", source_path)?,
        in_pos_files: optional_boolean(text, &spans, "in_pos_files", source_path)?,
        fields,
        symbol_override,
        pin_map_override,
    })
}

fn parse_variant_field(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<SchematicSymbolVariantField, SourceBundleError> {
    let text = span_text(source, span, source_path)?;
    let spans = carrier_form_spans(text, &["field", "name", "value"], source_path)?;
    Ok(SchematicSymbolVariantField {
        name: child_scalar(text, &spans, "name", source_path)?.unwrap_or_default(),
        value: child_scalar(text, &spans, "value", source_path)?.unwrap_or_default(),
    })
}

fn parse_legacy_path(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<SchematicLegacySymbolInstance, SourceBundleError> {
    let text = span_text(source, span, source_path)?;
    let spans = carrier_form_spans(
        text,
        &["path", "reference", "unit", "value", "footprint"],
        source_path,
    )?;
    let root = root(&spans, source_path, "legacy symbol instance path")?;
    Ok(SchematicLegacySymbolInstance {
        path: direct_scalars(text, root, 1, source_path)?
            .into_iter()
            .next()
            .unwrap_or_default(),
        reference: child_scalar(text, &spans, "reference", source_path)?.unwrap_or_default(),
        unit: child_integer(text, &spans, "unit", source_path)?,
        value: child_scalar(text, &spans, "value", source_path)?.unwrap_or_default(),
        footprint: child_scalar(text, &spans, "footprint", source_path)?.unwrap_or_default(),
    })
}

fn child_integer(
    source: &str,
    spans: &[FormSpan],
    head: &str,
    source_path: &str,
) -> Result<i64, SourceBundleError> {
    child_scalar(source, spans, head, source_path)?.map_or(Ok(1), |value| {
        value
            .parse::<i64>()
            .map_err(|_| source_error(source_path, format!("invalid {head} integer")))
    })
}

fn optional_boolean(
    source: &str,
    spans: &[FormSpan],
    head: &str,
    source_path: &str,
) -> Result<Option<bool>, SourceBundleError> {
    let Some(span) = spans
        .iter()
        .find(|span| span.depth == 1 && span.head.as_deref() == Some(head))
    else {
        return Ok(None);
    };
    Ok(direct_scalars(source, span, 1, source_path)?
        .first()
        .map(|value| value == "yes"))
}

fn root<'a>(
    spans: &'a [FormSpan],
    source_path: &str,
    label: &str,
) -> Result<&'a FormSpan, SourceBundleError> {
    spans
        .iter()
        .find(|span| span.depth == 0)
        .ok_or_else(|| source_error(source_path, format!("{label} root is missing")))
}

fn span_text<'a>(
    source: &'a str,
    span: &FormSpan,
    source_path: &str,
) -> Result<&'a str, SourceBundleError> {
    span.text(source)
        .map_err(|error| source_error(source_path, error.to_string()))
}
