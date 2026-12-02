//! Exact authored variant clauses; no effective assembly or document policy here.

use crate::sexpr::{Lexer, TokenKind, decode_quoted};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::{SourceBundleError, SourceBundleErrorKind};
use std::ops::Range;

/// One declared field override. Even equal, absent-value and blank values retain presence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantField {
    pub name: String,
    pub value: String,
    pub value_declared: bool,
    pub source_range: Range<usize>,
}

/// Literal optional flag slots; schematic `in_bom` is normalized only in selected context.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KiCadVariantFlags {
    pub dnp: Option<bool>,
    pub exclude_from_sim: Option<bool>,
    pub in_bom: Option<bool>,
    pub on_board: Option<bool>,
    pub in_pos_files: Option<bool>,
    pub exclude_from_bom: Option<bool>,
    pub exclude_from_pos_files: Option<bool>,
}

/// Authored clause evidence, retaining unsupported semantic tokens for scoped qualification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadAuthoredVariant {
    pub name: String,
    pub flags: KiCadVariantFlags,
    pub fields: Vec<KiCadVariantField>,
    pub symbol_override: Option<String>,
    pub pin_map_override: Option<crate::pin_maps::PinMapOverride>,
    pub unsupported_tokens: Vec<String>,
    pub source_range: Range<usize>,
}

/// One exact schematic symbol/sheet instance, including project and parent path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantInstance {
    pub project: String,
    pub path: String,
    pub page: Option<String>,
    pub variants: Vec<KiCadAuthoredVariant>,
    pub source_range: Range<usize>,
}

pub(crate) fn error(path: &str, message: impl Into<String>) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, Some(path), message)
}

pub(crate) fn children(
    source: &str,
    parent: Option<&FormSpan>,
    path: &str,
) -> Result<Vec<FormSpan>, SourceBundleError> {
    let (text, offset) = parent.map_or(Ok((source, 0)), |span| {
        span.text(source)
            .map(|text| (text, span.range.start))
            .map_err(|fault| error(path, fault.to_string()))
    })?;
    let mut spans = scan_form_spans(
        text,
        &Selector {
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
    .map_err(|fault| error(path, fault.to_string()))?;
    for span in &mut spans {
        span.range.start += offset;
        span.range.end += offset;
    }
    Ok(spans)
}

pub(crate) fn scalars(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<Vec<String>, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|fault| error(path, fault.to_string()))?;
    let mut depth = 0usize;
    let mut head_seen = false;
    let mut output = Vec::new();
    let mut retained = 0usize;
    for token in Lexer::new(text) {
        let token = token.map_err(|fault| error(path, fault.to_string()))?;
        match token.kind {
            TokenKind::Left => depth += 1,
            TokenKind::Right => depth = depth.saturating_sub(1),
            _ if depth == 1 && !head_seen => head_seen = true,
            _ if depth == 1 => {
                let value = if token.kind == TokenKind::QuotedString {
                    decode_quoted(token.lexeme)
                } else {
                    token.lexeme.to_owned()
                };
                retained = retained
                    .checked_add(value.len())
                    .ok_or_else(|| error(path, "variant scalar bytes exceed their limit"))?;
                output.push(value);
            }
            _ => {}
        }
    }
    Ok(output)
}

pub(crate) fn child_value(
    source: &str,
    forms: &[FormSpan],
    name: &str,
    path: &str,
) -> Result<Option<String>, SourceBundleError> {
    forms
        .iter()
        .rev()
        .find(|span| span.head.as_deref() == Some(name))
        .map(|span| {
            let values = scalars(source, span, path)?;
            match values.as_slice() {
                [value] => Ok(value.clone()),
                _ => Err(error(
                    path,
                    format!("variant {name} requires exactly one scalar"),
                )),
            }
        })
        .transpose()
}

pub(crate) fn parse_variant(
    source: &str,
    span: &FormSpan,
    path: &str,
    pcb: bool,
) -> Result<KiCadAuthoredVariant, SourceBundleError> {
    let forms = children(source, Some(span), path)?;
    let mut variant = KiCadAuthoredVariant {
        name: child_value(source, &forms, "name", path)?.unwrap_or_default(),
        flags: KiCadVariantFlags::default(),
        fields: Vec::new(),
        symbol_override: None,
        pin_map_override: None,
        unsupported_tokens: Vec::new(),
        source_range: span.range.clone(),
    };
    for form in &forms {
        let head = form.head.as_deref().unwrap_or("");
        if head == "name" {
            continue;
        }
        if head == "field" {
            parse_variant_field_into(source, form, path, &mut variant)?;
            continue;
        }
        if !pcb && head == "symbol_override" {
            variant.symbol_override = scalars(source, form, path)?.into_iter().next();
            continue;
        }
        if !pcb && head == "pin_map_override" {
            variant.pin_map_override =
                Some(crate::pin_maps::parse_pin_map_override(source, form, path)?);
            continue;
        }
        let slot = match (pcb, head) {
            (_, "dnp") => Some(&mut variant.flags.dnp),
            (false, "exclude_from_sim") => Some(&mut variant.flags.exclude_from_sim),
            (false, "in_bom") => Some(&mut variant.flags.in_bom),
            (false, "on_board") => Some(&mut variant.flags.on_board),
            (false, "in_pos_files") => Some(&mut variant.flags.in_pos_files),
            (true, "exclude_from_bom") => Some(&mut variant.flags.exclude_from_bom),
            (true, "exclude_from_pos_files") => Some(&mut variant.flags.exclude_from_pos_files),
            _ => None,
        };
        if let Some(slot) = slot {
            let values = scalars(source, form, path)?;
            *slot = Some(match values.as_slice() {
                [] if pcb => true,
                [value] if value == "yes" => true,
                [value] if value == "no" => false,
                _ => {
                    return Err(error(
                        path,
                        format!(
                            "variant {head} requires yes/no{}",
                            if pcb { " or an empty true form" } else { "" }
                        ),
                    ));
                }
            });
        } else {
            variant.unsupported_tokens.push(head.to_owned());
        }
    }
    Ok(variant)
}

fn parse_variant_field_into(
    source: &str,
    form: &FormSpan,
    path: &str,
    variant: &mut KiCadAuthoredVariant,
) -> Result<(), SourceBundleError> {
    let values = children(source, Some(form), path)?;
    let name = child_value(source, &values, "name", path)?.unwrap_or_default();
    let value = child_value(source, &values, "value", path)?;
    if !name.is_empty() {
        variant.fields.push(KiCadVariantField {
            name,
            value_declared: value.is_some(),
            value: value.unwrap_or_default(),
            source_range: form.range.clone(),
        });
    }
    for field in &values {
        if !matches!(field.head.as_deref(), Some("name" | "value")) {
            variant
                .unsupported_tokens
                .push(format!("field.{}", field.head.as_deref().unwrap_or("")));
        }
    }
    Ok(())
}

pub(crate) fn instances(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<Vec<KiCadVariantInstance>, SourceBundleError> {
    let mut output = Vec::new();
    for project in children(source, Some(span), path)? {
        if project.head.as_deref() != Some("project") {
            return Err(error(path, "instance requires a project clause"));
        }
        let name = scalars(source, &project, path)?
            .first()
            .cloned()
            .unwrap_or_default();
        for instance in children(source, Some(&project), path)? {
            if instance.head.as_deref() != Some("path") {
                return Err(error(path, "project instance requires a path clause"));
            }
            let forms = children(source, Some(&instance), path)?;
            let mut variants = Vec::new();
            for variant in forms
                .iter()
                .filter(|form| form.head.as_deref() == Some("variant"))
            {
                variants.push(parse_variant(source, variant, path, false)?);
            }
            output.push(KiCadVariantInstance {
                project: name.clone(),
                path: scalars(source, &instance, path)?
                    .first()
                    .cloned()
                    .unwrap_or_default(),
                page: child_value(source, &forms, "page", path)?,
                variants,
                source_range: instance.range,
            });
        }
    }
    Ok(output)
}
