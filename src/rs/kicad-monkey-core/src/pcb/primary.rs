//! Source-owned effective primary fields; original authored iterators stay raw.
//! The ordered reducer returns existing records, never a domain/wire carrier.

use super::*;
use crate::sexpr::ErrorKind;

mod batch;
pub use batch::{PcbFootprintPrimaryBatch, PcbFootprintPrimaryFieldResults};

const PRIMARY: [&str; 3] = ["Reference", "Value", "Description"];

struct Event {
    span: FormSpan,
    legacy: bool,
    scalar_alias: bool,
    row: PcbFootprintProperty,
}

/// Exact source standard role; legacy ki_description is scalar-only before 20230620.
pub fn footprint_primary_property_name(
    name: &str,
    file_version: i64,
) -> Result<Option<&'static str>, Error> {
    if let Some(&name) = PRIMARY.iter().find(|&&candidate| candidate == name) {
        return Ok(Some(name));
    }
    if name == "ki_description" {
        if file_version <= 0 {
            return Err(capability(
                "legacy description classification needs source version context",
            ));
        }
        if file_version < 20230620 {
            return Ok(Some("Description"));
        }
    }
    Ok(None)
}

pub(crate) fn standalone_primary_property_name(
    source: &str,
    root: &FormSpan,
    name: &str,
    limits: PcbLimits,
) -> Result<Option<&'static str>, Error> {
    let fields = direct_children(source, root, limits.max_footprint_children, limits)?;
    footprint_primary_property_name(
        name,
        optional_child_i64(source, &fields, "version")?.unwrap_or(0),
    )
}

impl PcbView<'_> {
    pub fn effective_footprint_primary_values(
        &self,
        footprint_index: usize,
    ) -> Result<BTreeMap<String, String>, Error> {
        Ok(events(self, footprint_index)?
            .into_iter()
            .map(|event| (event.row.name, event.row.value))
            .collect())
    }

    pub fn effective_footprint_primary_fields(
        &self,
        footprint_index: usize,
    ) -> Result<Vec<PcbFootprintProperty>, Error> {
        let mut rows = Vec::new();
        for name in PRIMARY {
            if let Some(row) = self.effective_footprint_primary_field(footprint_index, name)? {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    pub fn effective_footprint_primary_field(
        &self,
        footprint_index: usize,
        name: &str,
    ) -> Result<Option<PcbFootprintProperty>, Error> {
        if !PRIMARY.contains(&name) {
            return Err(capability(
                "primary selector must be Reference, Value, or Description",
            ));
        }
        if !self.selection.contains(PcbFamily::Footprints) {
            return Err(capability(
                "effective primary reading requires footprint source family",
            ));
        }
        let indexed = self
            .footprints
            .get(footprint_index)
            .ok_or_else(|| capability("primary footprint index is absent"))?;
        let footprint = footprint_from_span(self.source, indexed, self.limits)?;
        let version = self.metadata()?.version;
        reduce(
            self.source,
            events(self, footprint_index)?,
            &footprint,
            Some(version),
            name,
            self.limits,
        )
    }
}

fn events(view: &PcbView<'_>, index: usize) -> Result<Vec<Event>, Error> {
    let (properties, texts) = event_indices(view, index)?;
    events_from_indexed(
        view.source,
        properties,
        texts,
        view.metadata()?.version,
        view.limits,
    )
}

fn event_indices<'view>(
    view: &'view PcbView<'_>,
    index: usize,
) -> Result<(&'view [IndexedNestedForm], &'view [IndexedNestedForm]), Error> {
    if !view.selection.contains(PcbFamily::Footprints) {
        return Err(capability(
            "effective primary reading requires footprint source family",
        ));
    }
    if view.footprints.get(index).is_none() {
        return Err(capability("primary footprint index is absent"));
    }
    if !view.selection.contains(PcbFamily::FootprintProperties)
        || !view.selection.contains(PcbFamily::FootprintTexts)
    {
        return Err(capability(
            "effective primary reading requires property and text source families",
        ));
    }
    let start = view
        .footprint_properties
        .partition_point(|row| row.parent_index < index);
    let end = view
        .footprint_properties
        .partition_point(|row| row.parent_index <= index);
    let properties = &view.footprint_properties[start..end];
    let start = view
        .footprint_texts
        .partition_point(|row| row.parent_index < index);
    let end = view
        .footprint_texts
        .partition_point(|row| row.parent_index <= index);
    Ok((properties, &view.footprint_texts[start..end]))
}

fn events_from_indexed(
    source: &str,
    properties: &[IndexedNestedForm],
    texts: &[IndexedNestedForm],
    version: i64,
    limits: PcbLimits,
) -> Result<Vec<Event>, Error> {
    let mut events = Vec::new();
    for indexed in properties {
        let mut row = footprints::footprint_property_from_span(source, indexed, limits)?;
        if let Some(name) = footprint_primary_property_name(&row.name, version)? {
            let scalar_alias = row.name == "ki_description";
            if scalar_alias
                && (!direct_children(source, &indexed.span, limits.max_object_children, limits)?
                    .is_empty()
                    || bounded_scalar_values(source, &indexed.span, limits.max_object_children)?
                        .len()
                        != 2)
            {
                return Err(source_error(
                    "legacy ki_description accepts only its scalar value",
                    indexed.span.start,
                ));
            }
            row.name = name.into();
            validate_primary_leaves(source, &indexed.span, limits)?;
            events.push(Event {
                span: indexed.span.clone(),
                legacy: false,
                scalar_alias,
                row,
            });
        }
    }
    for indexed in texts {
        let row = footprints::footprint_text_from_span(source, indexed, limits)?;
        let name = match row.kind.as_str() {
            "reference" => "Reference",
            "value" => "Value",
            _ => continue,
        };
        validate_primary_leaves(source, &indexed.span, limits)?;
        let fields = direct_children(source, &indexed.span, limits.max_object_children, limits)?;
        events.push(Event {
            span: indexed.span.clone(),
            legacy: true,
            scalar_alias: false,
            row: PcbFootprintProperty {
                footprint_index: row.footprint_index,
                name: name.into(),
                value: row.text,
                at: row.at,
                angle: row.angle,
                layer: row.layer,
                knockout: row.knockout,
                hidden: row.hidden,
                unlocked: row.unlocked,
                graphical: child(&fields, "at").is_some() && child(&fields, "layer").is_some(),
                effects: row.effects,
                render_cache_range: row.render_cache_range,
                uuid: row.uuid,
                custom_properties: row.custom_properties,
                source_range: row.source_range,
            },
        });
    }
    events.sort_by_key(|event| event.span.range.start);
    Ok(events)
}

pub(crate) fn standalone_primary_fields(
    source: &str,
    root: &FormSpan,
    properties: &[FormSpan],
    texts: &[FormSpan],
    limits: PcbLimits,
    name: &str,
) -> Result<Option<PcbFootprintProperty>, Error> {
    if !PRIMARY.contains(&name) {
        return Err(capability(
            "primary selector must be Reference, Value, or Description",
        ));
    }
    let (events, footprint, version) = standalone_inputs(source, root, properties, texts, limits)?;
    reduce(source, events, &footprint, version, name, limits)
}

pub(crate) fn standalone_primary_values(
    source: &str,
    root: &FormSpan,
    properties: &[FormSpan],
    texts: &[FormSpan],
    limits: PcbLimits,
) -> Result<BTreeMap<String, String>, Error> {
    let (events, _, _) = standalone_inputs(source, root, properties, texts, limits)?;
    Ok(events
        .into_iter()
        .map(|event| (event.row.name, event.row.value))
        .collect())
}

fn standalone_inputs(
    source: &str,
    root: &FormSpan,
    properties: &[FormSpan],
    texts: &[FormSpan],
    limits: PcbLimits,
) -> Result<(Vec<Event>, PcbFootprint, Option<i64>), Error> {
    let indexed = |spans: &[FormSpan]| {
        spans
            .iter()
            .cloned()
            .map(|span| IndexedNestedForm {
                parent_index: 0,
                span,
            })
            .collect::<Vec<_>>()
    };
    let fields = direct_children(source, root, limits.max_footprint_children, limits)?;
    let version = optional_child_i64(source, &fields, "version")?.or(Some(0));
    let events = events_from_indexed(
        source,
        &indexed(properties),
        &indexed(texts),
        version.unwrap_or(0),
        limits,
    )?;
    let footprint = standalone_footprint_from_span(
        source,
        root,
        limits,
        StandaloneFootprintCounts {
            properties: properties.len(),
            texts: texts.len(),
            graphics: 0,
            text_boxes: 0,
            pads: 0,
            models: 0,
            embedded_files: 0,
        },
    )?;
    Ok((events, footprint, version))
}

#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "primary footprint property reducer reconciles legacy fp_text and modern property events"
)]
fn reduce(
    source: &str,
    events: Vec<Event>,
    footprint: &PcbFootprint,
    version: Option<i64>,
    name: &str,
    limits: PcbLimits,
) -> Result<Option<PcbFootprintProperty>, Error> {
    let mut state: Option<PcbFootprintProperty> = None;
    for event in events.into_iter().filter(|event| event.row.name == name) {
        let incoming = event.row;
        if event.scalar_alias {
            if state
                .as_ref()
                .is_some_and(|row| row.render_cache_range.is_some())
            {
                return Err(capability(
                    "inherited primary source cache has no qualified original input proof",
                ));
            }
            let mut row = state.take().unwrap_or_else(|| incoming.clone());
            row.name = incoming.name;
            row.value = incoming.value;
            row.source_range = incoming.source_range;
            state = Some(row);
            continue;
        }
        let fields = direct_children(source, &event.span, limits.max_object_children, limits)?;
        let header = bounded_scalar_values(source, &event.span, limits.max_object_children)?;
        unique_attributes(
            &fields,
            header.get(2..).unwrap_or_default(),
            &[
                "at",
                "layer",
                "hide",
                "unlocked",
                "effects",
                "render_cache",
                "uuid",
            ],
        )?;
        for flag in header.get(2..).unwrap_or_default() {
            if !matches!(token_string(flag).as_str(), "hide" | "unlocked") {
                return Err(capability("unqualified primary field attribute"));
            }
        }
        let prior = if event.legacy { None } else { state.take() };
        let mut row = prior.clone().unwrap_or_else(|| incoming.clone());
        row.name.clone_from(&incoming.name);
        row.value.clone_from(&incoming.value);
        let at = child(&fields, "at");
        let layer = child(&fields, "layer");
        let has_layout = at.is_some() && layer.is_some();
        if prior.as_ref().is_some_and(|old| old.graphical) && !has_layout {
            if at.is_none()
                && (footprint.angle.unwrap_or(0.) != 0.
                    || footprint.at_x.unwrap_or(0.) != 0.
                    || footprint.at_y.unwrap_or(0.) != 0.
                    || !footprint.is_unit_scale())
            {
                return Err(capability(
                    "primary partial placement requires qualified source frame replay",
                ));
            }
        } else if prior.is_none() && !has_layout {
            row.graphical = false;
        }
        if let Some(at) = at {
            row.at = incoming.at;
            row.angle =
                footprints::footprint_text_position(source, std::slice::from_ref(at), limits)?.0[2];
        } else {
            row.angle = 0.;
        }
        if layer.is_some() {
            row.layer.clone_from(&incoming.layer);
            row.knockout |= incoming.knockout;
        }
        row.graphical |= has_layout;
        row.unlocked = false;
        if !event.legacy {
            if version.is_none() && row.graphical {
                return Err(capability(
                    "primary property visibility needs source version context",
                ));
            }
            row.hidden = version.is_some_and(|version| version < 20230620);
        }
        if has_flag(&header, "hide") {
            row.hidden = true;
        }
        if has_flag(&header, "unlocked") {
            row.unlocked = true;
        }
        let mut saw_effects = false;
        for field in &fields {
            match field.head.as_deref() {
                Some("hide") => row.hidden = boolean(source, field, limits)?,
                Some("unlocked") => row.unlocked = boolean(source, field, limits)?,
                Some("at") => {
                    if footprints::footprint_text_position(
                        source,
                        std::slice::from_ref(field),
                        limits,
                    )?
                    .1
                    {
                        row.unlocked = true;
                    }
                }
                Some("effects") => {
                    if saw_effects {
                        return Err(capability(
                            "duplicate primary effects blocks are not qualified",
                        ));
                    }
                    saw_effects = true;
                    apply_effects(source, field, &incoming, &mut row, limits)?;
                }
                Some("layer" | "uuid" | "tstamp" | "render_cache") => {}
                _ => return Err(capability("unqualified primary field attribute")),
            }
        }
        if prior
            .as_ref()
            .is_some_and(|old| old.render_cache_range.is_some())
            && incoming.render_cache_range.is_none()
        {
            return Err(capability(
                "inherited primary source cache has no qualified original input proof",
            ));
        }
        row.render_cache_range = incoming.render_cache_range;
        if incoming.uuid.is_some() {
            row.uuid = incoming.uuid;
        }
        row.source_range = incoming.source_range;
        row.effects.hidden = row.hidden;
        state = Some(row);
    }
    Ok(state)
}

fn boolean(source: &str, span: &FormSpan, limits: PcbLimits) -> Result<bool, Error> {
    let values = bounded_scalar_values(source, span, limits.max_object_children)?;
    let strict = span.head.as_deref() == Some("unlocked");
    if values.len() > 1
        || values
            .first()
            .is_some_and(|token| token.kind != TokenKind::Atom)
    {
        return Err(source_error(
            "primary boolean requires yes or no",
            span.start,
        ));
    }
    match values.first().map(token_string).as_deref() {
        None if !strict => Ok(true),
        Some("yes") => Ok(true),
        Some("no") => Ok(false),
        Some("true") if !strict => Ok(true),
        Some("false") if !strict => Ok(false),
        _ => Err(source_error(
            "primary boolean requires yes or no",
            span.start,
        )),
    }
}

fn validate_primary_leaves(source: &str, span: &FormSpan, limits: PcbLimits) -> Result<(), Error> {
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    if has_flag(header.get(2..).unwrap_or_default(), "unlocked") {
        return Err(source_error(
            "primary unlocked requires yes or no",
            span.start,
        ));
    }
    let mut pending = direct_children(source, span, limits.max_object_children, limits)?;
    while let Some(leaf) = pending.pop() {
        match leaf.head.as_deref() {
            Some("effects" | "font") => {
                if leaf.head.as_deref() == Some("font") {
                    let header =
                        bounded_scalar_values(source, &leaf, limits.max_text_font_children)?;
                    if header.iter().any(|token| token_string(token) == "color") {
                        return Err(source_error(
                            "primary font color requires four numeric components",
                            leaf.start,
                        ));
                    }
                }
                pending.extend(direct_children(
                    source,
                    &leaf,
                    limits.max_object_children,
                    limits,
                )?);
            }
            Some("hide" | "unlocked" | "bold" | "italic") => {
                boolean(source, &leaf, limits)?;
            }
            Some("at") => {
                footprints::footprint_text_position(source, std::slice::from_ref(&leaf), limits)?;
            }
            Some("layer") => {
                let values = bounded_scalar_values(source, &leaf, limits.max_object_children)?;
                if !direct_children(source, &leaf, limits.max_object_children, limits)?.is_empty()
                    || values.is_empty()
                    || values.len() > 2
                    || values.get(1).is_some_and(|token| {
                        token.kind != TokenKind::Atom || token.lexeme != "knockout"
                    })
                {
                    return Err(source_error(
                        "primary layer has an invalid trailing token",
                        leaf.start,
                    ));
                }
            }
            Some("color") => validate_primary_color(source, &leaf, limits)?,
            Some("size" | "thickness" | "line_spacing") => {
                let values = bounded_scalar_values(source, &leaf, limits.max_object_children)?;
                let count = match leaf.head.as_deref() {
                    Some("size") => 2,
                    _ => 1,
                };
                if values.len() != count {
                    return Err(source_error(
                        "primary numeric leaf has invalid arity",
                        leaf.start,
                    ));
                }
                for index in 0..count {
                    required_f64(
                        values.get(index),
                        "Expected finite primary numeric leaf",
                        &leaf,
                    )?;
                }
            }
            _ => {} // Optional cache parsing retains its independently fallible source facts.
        }
    }
    Ok(())
}

// Legacy Monkey text metadata/Plotter-IR accepts RGBA even though KiCad's PCB
// parseEDA_TEXT grammar does not. Keep this read compatibility bounded and do
// not normalize the retained Source color into a rendering color here.
fn validate_primary_color(source: &str, leaf: &FormSpan, limits: PcbLimits) -> Result<(), Error> {
    let values = bounded_scalar_values(source, leaf, limits.max_text_font_children)?;
    if values.len() != 4
        || !direct_children(source, leaf, limits.max_text_font_children, limits)?.is_empty()
    {
        return Err(source_error(
            "primary font color requires four numeric components",
            leaf.start,
        ));
    }
    for value in &values[..3] {
        required_i64(Some(value), "Expected integer primary color channel", leaf)?;
    }
    required_f64(values.get(3), "Expected finite primary color alpha", leaf)?;
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "text effects application preserves every authored font, justify, and hide attribute"
)]
fn apply_effects(
    source: &str,
    effects: &FormSpan,
    incoming: &PcbFootprintProperty,
    state: &mut PcbFootprintProperty,
    limits: PcbLimits,
) -> Result<(), Error> {
    state.effects.justify.clear();
    let header = bounded_scalar_values(source, effects, limits.max_text_effect_children)?;
    if has_flag(&header, "hide") {
        state.hidden = true;
    }
    let fields = direct_children(source, effects, limits.max_text_effect_children, limits)?;
    unique_attributes(&fields, &header, &["font", "justify", "hide"])?;
    let mut size = false;
    let mut saw_font = false;
    for field in &fields {
        match field.head.as_deref() {
            Some("font") => {
                if saw_font {
                    return Err(capability(
                        "duplicate primary font blocks are not qualified",
                    ));
                }
                saw_font = true;
                let header = bounded_scalar_values(source, field, limits.max_text_font_children)?;
                if has_flag(&header, "bold") {
                    state.effects.font.bold = true;
                }
                if has_flag(&header, "italic") {
                    state.effects.font.italic = true;
                }
                let font_fields =
                    direct_children(source, field, limits.max_text_font_children, limits)?;
                unique_attributes(
                    &font_fields,
                    &header,
                    &[
                        "face",
                        "size",
                        "thickness",
                        "line_spacing",
                        "color",
                        "bold",
                        "italic",
                    ],
                )?;
                let mut seen = std::collections::HashSet::new();
                for leaf in &font_fields {
                    if !seen.insert(leaf.head.as_deref()) {
                        return Err(capability(
                            "duplicate primary font leaves are not qualified",
                        ));
                    }
                    match leaf.head.as_deref() {
                        Some("face") => state
                            .effects
                            .font
                            .face
                            .clone_from(&incoming.effects.font.face),
                        Some("size") => {
                            state.effects.font.size_x = incoming.effects.font.size_x;
                            state.effects.font.size_y = incoming.effects.font.size_y;
                            size = true;
                        }
                        Some("thickness") => {
                            state.effects.font.thickness = incoming.effects.font.thickness
                        }
                        Some("line_spacing") => {
                            state.effects.font.line_spacing = incoming.effects.font.line_spacing
                        }
                        Some("color") => state.effects.font.color = incoming.effects.font.color,
                        Some("bold") => state.effects.font.bold = boolean(source, leaf, limits)?,
                        Some("italic") => {
                            state.effects.font.italic = boolean(source, leaf, limits)?
                        }
                        _ => return Err(capability("unqualified primary font attribute")),
                    }
                }
            }
            Some("justify") => {
                let mut horizontal = None;
                let mut vertical = None;
                let mut mirror = false;
                for token in bounded_scalar_values(source, field, limits.max_text_effect_children)?
                {
                    let value = token_string(&token);
                    match value.as_str() {
                        "left" | "right" => horizontal = Some(value),
                        "top" | "bottom" => vertical = Some(value),
                        "mirror" => mirror = true,
                        _ => return Err(capability("unqualified primary justification")),
                    }
                }
                state.effects.justify = horizontal
                    .into_iter()
                    .chain(vertical)
                    .chain(mirror.then(|| "mirror".to_owned()))
                    .collect();
            }
            Some("hide") => state.hidden = boolean(source, field, limits)?,
            _ => return Err(capability("unqualified primary effect attribute")),
        }
    }
    if !size {
        state.effects.font.size_x = 1.524;
        state.effects.font.size_y = 1.524;
    }
    state.effects.source_range = Some(effects.range.clone());
    Ok(())
}

fn capability(message: &'static str) -> Error {
    Error::build(ErrorKind::UnexpectedToken, message)
}

fn unique_attributes(
    fields: &[FormSpan],
    header: &[Token<'_>],
    names: &[&str],
) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    for name in fields.iter().filter_map(|field| field.head.as_deref()) {
        if names.contains(&name) && !seen.insert(name.to_owned()) {
            return Err(capability("duplicate primary attributes are not qualified"));
        }
    }
    for token in header {
        let name = token_string(token);
        if names.contains(&name.as_str()) && !seen.insert(name) {
            return Err(capability("duplicate primary attributes are not qualified"));
        }
    }
    Ok(())
}
