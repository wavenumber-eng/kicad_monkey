//! KiCad v11 (`20260629`, KiCad `#2282`) pin-to-pad map types, parsers, and resolver.
//!
//! Mirrors KiCad's:
//! - `eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp`
//!   (`parseAssociatedFootprints`, `parsePinMaps`, `parsePinMapOverride`)
//! - `eeschema/sch_pin.cpp` (`SCH_PIN::GetEffectivePadNumber`)

use crate::SchematicLibrarySymbol;
use crate::sexpr::{Lexer, TokenKind, decode_quoted_with_limit};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::source_bundle::{SourceBundleError, SourceBundleErrorKind};
use std::collections::BTreeSet;

/// One `(footprint "<lib_id>" [(map "<name>")])` entry inside `(associated_footprints ...)`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssociatedFootprint {
    pub footprint_lib_id: String,
    #[serde(default)]
    pub map_name: String,
}

/// One `(entry "<pin>" "<pad>")` or `(edit "<pin>" "<pad>")` pair.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinMapEntry {
    pub pin_number: String,
    pub pad_number: String,
}

/// One `(pin_map "<name>" (entry "<pin>" "<pad>") ...)` table inside `(pin_maps ...)`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinMap {
    pub name: String,
    #[serde(default)]
    pub entries: Vec<PinMapEntry>,
}

impl PinMap {
    /// Look up the mapped pad string for `pin_number`, if present.
    #[must_use]
    pub fn pad_for_pin(&self, pin_number: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.pin_number == pin_number)
            .map(|entry| entry.pad_number.as_str())
    }
}

/// Resolution mode for `(pin_map_override (mode ...))`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinMapOverrideMode {
    #[default]
    LibraryDefault,
    NamedMap,
    Identity,
    Delegate,
}

/// Placed symbol or variant `(pin_map_override (mode ...) [(map "<name>")] [(edit "<pin>" "<pad>") ...])`.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinMapOverride {
    #[serde(default)]
    pub mode: PinMapOverrideMode,
    #[serde(default)]
    pub map_name: String,
    #[serde(default)]
    pub edits: Vec<PinMapEntry>,
}

fn parse_error(path: &str, message: impl Into<String>) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, Some(path), message.into())
}

fn direct_scalars(
    source: &str,
    span: &FormSpan,
    max_items: usize,
    path: &str,
) -> Result<Vec<String>, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| parse_error(path, error.to_string()))?;
    let mut lexer = Lexer::new(text);
    let mut depth = 0usize;
    let mut seen_head = false;
    let mut out = Vec::new();
    while let Some(token) = lexer
        .next()
        .transpose()
        .map_err(|error| parse_error(path, error.to_string()))?
    {
        match token.kind {
            TokenKind::Left => depth += 1,
            TokenKind::Right => depth = depth.saturating_sub(1),
            TokenKind::Atom | TokenKind::QuotedString if depth == 1 => {
                if !seen_head {
                    seen_head = true;
                    continue;
                }
                if out.len() >= max_items {
                    break;
                }
                let val = if token.kind == TokenKind::QuotedString {
                    decode_quoted_with_limit(token.lexeme, usize::MAX)
                        .ok_or_else(|| parse_error(path, "invalid quoted string"))?
                } else {
                    token.lexeme.to_owned()
                };
                out.push(val);
            }
            _ => {}
        }
    }
    Ok(out)
}

fn scan_heads(
    source: &str,
    heads: &[&str],
    max_depth: usize,
    path: &str,
) -> Result<Vec<FormSpan>, SourceBundleError> {
    scan_form_spans(
        source,
        &Selector {
            heads: Some(
                heads
                    .iter()
                    .copied()
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>(),
            ),
            min_depth: Some(0),
            max_depth: Some(max_depth),
            ..Selector::default()
        },
    )
    .map_err(|error| parse_error(path, error.to_string()))
}

/// Parse `(associated_footprints (footprint "<lib_id>" [(map "<name>")]) ...)`.
pub fn parse_associated_footprints(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<Vec<AssociatedFootprint>, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| parse_error(path, error.to_string()))?;
    let spans = scan_heads(
        text,
        &["associated_footprints", "footprint", "map"],
        2,
        path,
    )?;
    let mut out = Vec::new();
    for fp_span in spans
        .iter()
        .filter(|s| s.depth == 1 && s.head.as_deref() == Some("footprint"))
    {
        let footprint_lib_id = direct_scalars(text, fp_span, 1, path)?
            .into_iter()
            .next()
            .unwrap_or_default();
        let map_name = spans
            .iter()
            .find(|s| {
                s.depth == 2
                    && s.head.as_deref() == Some("map")
                    && s.range.start >= fp_span.range.start
                    && s.range.end <= fp_span.range.end
            })
            .map(|m| direct_scalars(text, m, 1, path))
            .transpose()?
            .and_then(|v| v.into_iter().next())
            .unwrap_or_default();
        out.push(AssociatedFootprint {
            footprint_lib_id,
            map_name,
        });
    }
    Ok(out)
}

/// Parse `(pin_maps (pin_map "<name>" (entry "<pin>" "<pad>") ...) ...)`.
pub fn parse_pin_maps(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<Vec<PinMap>, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| parse_error(path, error.to_string()))?;
    let spans = scan_heads(text, &["pin_maps", "pin_map", "entry"], 2, path)?;
    let mut out = Vec::new();
    for map_span in spans
        .iter()
        .filter(|s| s.depth == 1 && s.head.as_deref() == Some("pin_map"))
    {
        let name = direct_scalars(text, map_span, 1, path)?
            .into_iter()
            .next()
            .unwrap_or_default();
        let mut entries = Vec::new();
        for entry_span in spans.iter().filter(|s| {
            s.depth == 2
                && s.head.as_deref() == Some("entry")
                && s.range.start >= map_span.range.start
                && s.range.end <= map_span.range.end
        }) {
            let vals = direct_scalars(text, entry_span, 2, path)?;
            if vals.len() >= 2 {
                entries.push(PinMapEntry {
                    pin_number: vals[0].clone(),
                    pad_number: vals[1].clone(),
                });
            }
        }
        out.push(PinMap { name, entries });
    }
    Ok(out)
}

/// Parse `(pin_map_override (mode ...) [(map "<name>")] [(edit "<pin>" "<pad>") ...])`.
pub fn parse_pin_map_override(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<PinMapOverride, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| parse_error(path, error.to_string()))?;
    let spans = scan_heads(text, &["pin_map_override", "mode", "map", "edit"], 1, path)?;
    let mut out = PinMapOverride::default();
    for child in spans.iter().filter(|s| s.depth == 1) {
        match child.head.as_deref() {
            Some("mode") => {
                if let Some(tok) = direct_scalars(text, child, 1, path)?.into_iter().next() {
                    out.mode = match tok.as_str() {
                        "library_default" => PinMapOverrideMode::LibraryDefault,
                        "named_map" => PinMapOverrideMode::NamedMap,
                        "identity" => PinMapOverrideMode::Identity,
                        "delegate" => PinMapOverrideMode::Delegate,
                        other => {
                            return Err(parse_error(
                                path,
                                format!("unknown pin_map_override mode {other:?}"),
                            ));
                        }
                    };
                }
            }
            Some("map") => {
                if let Some(tok) = direct_scalars(text, child, 1, path)?.into_iter().next() {
                    out.map_name = tok;
                }
            }
            Some("edit") => {
                let vals = direct_scalars(text, child, 2, path)?;
                if vals.len() >= 2 {
                    out.edits.push(PinMapEntry {
                        pin_number: vals[0].clone(),
                        pad_number: vals[1].clone(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Resolve effective physical pad string matching KiCad `SCH_PIN::GetEffectivePadNumber`.
#[must_use]
pub fn resolve_effective_pad_number<'a>(
    pin_number: &str,
    lib_symbol: Option<&'a SchematicLibrarySymbol>,
    footprint_lib_id: &str,
    symbol_override: Option<&PinMapOverride>,
    variant_override: Option<&PinMapOverride>,
    parent_lookup: impl Fn(&str) -> Option<&'a SchematicLibrarySymbol>,
) -> String {
    let ovr = variant_override.or(symbol_override);
    let mode = ovr.map_or(PinMapOverrideMode::LibraryDefault, |o| o.mode);
    if mode == PinMapOverrideMode::Identity {
        return pin_number.to_owned();
    }

    let (assocs, maps) = effective_lib_pin_maps(lib_symbol, &parent_lookup);
    let mut active_map: Option<&PinMap> = None;

    if mode == PinMapOverrideMode::NamedMap
        && let Some(o) = ovr
        && !o.map_name.is_empty()
    {
        active_map = maps.iter().find(|m| m.name == o.map_name);
    }

    if active_map.is_none()
        && !footprint_lib_id.is_empty()
        && let Some(assoc) = assocs
            .iter()
            .find(|a| a.footprint_lib_id == footprint_lib_id && !a.map_name.is_empty())
    {
        active_map = maps.iter().find(|m| m.name == assoc.map_name);
    }

    if let Some(o) = ovr
        && let Some(edit) = o.edits.iter().find(|e| e.pin_number == pin_number)
    {
        return edit.pad_number.clone();
    }

    if let Some(map) = active_map
        && let Some(pad) = map.pad_for_pin(pin_number)
    {
        return pad.to_owned();
    }

    pin_number.to_owned()
}

fn effective_lib_pin_maps<'a>(
    lib_symbol: Option<&'a SchematicLibrarySymbol>,
    parent_lookup: &impl Fn(&str) -> Option<&'a SchematicLibrarySymbol>,
) -> (&'a [AssociatedFootprint], &'a [PinMap]) {
    let Some(mut cur) = lib_symbol else {
        return (&[], &[]);
    };
    let mut assocs: &'a [AssociatedFootprint] = &cur.associated_footprints;
    let mut maps: &'a [PinMap] = &cur.pin_maps;
    let mut steps = 0usize;
    while (assocs.is_empty() || maps.is_empty()) && steps < 16 {
        let Some(parent_name) = cur.extends.as_deref() else {
            break;
        };
        let Some(parent) = parent_lookup(parent_name) else {
            break;
        };
        if assocs.is_empty() {
            assocs = &parent.associated_footprints;
        }
        if maps.is_empty() {
            maps = &parent.pin_maps;
        }
        cur = parent;
        steps += 1;
    }
    (assocs, maps)
}
