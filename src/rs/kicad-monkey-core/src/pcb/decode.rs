use super::*;

pub(super) fn layer_from_span(source: &str, span: &FormSpan) -> Result<PcbLayer, Error> {
    let values = scalar_values(source, span)?;
    let ordinal = span
        .head
        .as_deref()
        .ok_or_else(|| source_error("Expected layer ordinal", span.start))?
        .parse()
        .map_err(|_| source_error("Expected layer ordinal", span.start))?;
    Ok(PcbLayer {
        ordinal,
        name: required_string(values.first(), "Expected layer name", span)?,
        kind: required_string(values.get(1), "Expected layer kind", span)?,
        user_name: values.get(2).map(token_string),
        source_range: span.range.clone(),
    })
}

pub(super) fn net_from_span(source: &str, span: &FormSpan) -> Result<PcbNet, Error> {
    let values = scalar_values(source, span)?;
    Ok(PcbNet {
        code: required_i64(values.first(), "Expected net code", span)?,
        name: required_string(values.get(1), "Expected net name", span)?,
        source_range: span.range.clone(),
    })
}

pub(super) fn property_from_span(source: &str, span: &FormSpan) -> Result<PcbProperty, Error> {
    property_from_span_bounded(source, span, usize::MAX)
}

fn property_from_span_bounded(
    source: &str,
    span: &FormSpan,
    maximum: usize,
) -> Result<PcbProperty, Error> {
    let values = bounded_scalar_values(source, span, maximum)?;
    let name = required_string(values.first(), "Expected property name", span)?;
    let token = values
        .get(1)
        .ok_or_else(|| source_error("Expected property value", span.end))?;
    Ok(PcbProperty {
        name,
        value: token_string(token),
        source_range: span.range.clone(),
        value_range: (span.range.start + token.position.offset)
            ..(span.range.start + token.position.offset + token.lexeme.len()),
    })
}

pub(super) fn footprint_from_span(
    source: &str,
    indexed: &IndexedFootprint,
    limits: PcbLimits,
) -> Result<PcbFootprint, Error> {
    let header = bounded_scalar_values(source, &indexed.span, limits.max_footprint_header_scalars)?;
    let library_link = required_string(
        header.first(),
        "Expected footprint library link",
        &indexed.span,
    )?;
    let children = direct_children(source, &indexed.span, limits.max_footprint_children, limits)?;
    let locked = has_flag(&header, "locked")
        || bounded_child_bool(
            source,
            &children,
            "locked",
            limits.max_footprint_header_scalars,
        )?;
    let embedded_fonts = bounded_child_bool(
        source,
        &children,
        "embedded_fonts",
        limits.max_footprint_header_scalars,
    )?;
    let duplicate_pad_numbers_are_jumpers = child(&children, "duplicate_pad_numbers_are_jumpers")
        .map(|_| {
            bounded_child_bool(
                source,
                &children,
                "duplicate_pad_numbers_are_jumpers",
                limits.max_footprint_header_scalars,
            )
        })
        .transpose()?;
    let mut result = empty_footprint(
        indexed,
        library_link,
        locked,
        embedded_fonts,
        duplicate_pad_numbers_are_jumpers,
    );
    for child in &children {
        if apply_footprint_property(source, child, limits, &mut result)? {
            continue;
        }
        if apply_footprint_placement(source, child, limits, &mut result)? {
            continue;
        }
        if apply_footprint_metadata(source, child, limits, &mut result)? {
            continue;
        }
        apply_footprint_fabrication(source, child, &mut result)?;
    }
    Ok(result)
}

fn empty_footprint(
    indexed: &IndexedFootprint,
    library_link: String,
    locked: bool,
    embedded_fonts: bool,
    duplicate_pad_numbers_are_jumpers: Option<bool>,
) -> PcbFootprint {
    PcbFootprint {
        library_link,
        reference: None,
        value: None,
        layer: None,
        at_x: None,
        at_y: None,
        angle: None,
        scale_x: None,
        scale_y: None,
        locked,
        placement_path: None,
        placement_sheet_name: None,
        placement_sheet_file: None,
        uuid: None,
        description: String::new(),
        tags: String::new(),
        height: None,
        attributes: Vec::new(),
        component_classes: Vec::new(),
        private_layers: Vec::new(),
        net_tie_pad_groups: Vec::new(),
        embedded_fonts,
        duplicate_pad_numbers_are_jumpers,
        jumper_pad_groups: Vec::new(),
        solder_mask_margin: None,
        solder_paste_margin: None,
        solder_paste_margin_ratio: None,
        clearance: None,
        zone_connect: None,
        thermal_width: None,
        thermal_gap: None,
        property_count: indexed.property_count,
        graphic_count: indexed.graphic_count,
        text_count: indexed.text_count,
        text_box_count: indexed.text_box_count,
        pad_count: indexed.pad_count,
        model_count: indexed.model_count,
        embedded_file_count: indexed.embedded_file_count,
        custom_properties: BTreeMap::new(),
        source_range: indexed.span.range.clone(),
    }
}

fn apply_footprint_property(
    source: &str,
    child: &FormSpan,
    limits: PcbLimits,
    result: &mut PcbFootprint,
) -> Result<bool, Error> {
    if child.head.as_deref() != Some("property") {
        return Ok(false);
    }
    let property = property_from_span_bounded(source, child, limits.max_footprint_header_scalars)?;
    if property.name == "Reference" && result.reference.is_none() {
        result.reference = Some(property.value);
    } else if property.name == "Value" && result.value.is_none() {
        result.value = Some(property.value);
    }
    Ok(true)
}

fn apply_footprint_placement(
    source: &str,
    child: &FormSpan,
    limits: PcbLimits,
    result: &mut PcbFootprint,
) -> Result<bool, Error> {
    match child.head.as_deref() {
        Some("layer") => result.layer = first_string(source, child)?,
        Some("at") => {
            let values = bounded_scalar_values(source, child, limits.max_footprint_header_scalars)?;
            result.at_x = optional_f64(values.first(), child)?;
            result.at_y = optional_f64(values.get(1), child)?;
            result.angle = optional_f64(values.get(2), child)?;
        }
        Some("transform") => {
            let (tx, ty, rot, sx, sy) = parse_footprint_transform_form(source, child, limits)?;
            result.at_x = Some(tx);
            result.at_y = Some(ty);
            result.angle = Some(rot);
            result.scale_x = Some(sx);
            result.scale_y = Some(sy);
        }
        Some("path") => result.placement_path = first_string(source, child)?,
        Some("sheetname") => result.placement_sheet_name = first_string(source, child)?,
        Some("sheetfile") => result.placement_sheet_file = first_string(source, child)?,
        Some("uuid" | "tstamp") if result.uuid.is_none() => {
            result.uuid = first_string(source, child)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) fn parse_footprint_transform_form(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<(f64, f64, f64, f64, f64), Error> {
    let parts = direct_children(source, span, limits.max_footprint_header_scalars, limits)?;
    let mut tx = 0.0;
    let mut ty = 0.0;
    let mut rot = 0.0;
    let mut sx = 1.0;
    let mut sy = 1.0;
    for part in &parts {
        let values = bounded_scalar_values(source, part, limits.max_footprint_header_scalars)?;
        match part.head.as_deref() {
            Some("translate") => {
                tx = optional_f64(values.first(), part)?.unwrap_or(0.0);
                ty = optional_f64(values.get(1), part)?.unwrap_or(0.0);
            }
            Some("rotate") => {
                rot = optional_f64(values.first(), part)?.unwrap_or(0.0);
            }
            Some("scale") => {
                let raw_x = optional_f64(values.first(), part)?.unwrap_or(1.0);
                let raw_y = optional_f64(values.get(1), part)?.unwrap_or(raw_x);
                sx = if raw_x.is_finite() && raw_x > 0.0 {
                    raw_x
                } else {
                    1.0
                };
                sy = if raw_y.is_finite() && raw_y > 0.0 {
                    raw_y
                } else {
                    1.0
                };
            }
            _ => {}
        }
    }
    Ok((tx, ty, rot, sx, sy))
}

fn apply_footprint_metadata(
    source: &str,
    child: &FormSpan,
    limits: PcbLimits,
    result: &mut PcbFootprint,
) -> Result<bool, Error> {
    match child.head.as_deref() {
        Some("descr") => result.description = first_string(source, child)?.unwrap_or_default(),
        Some("tags") => result.tags = first_string(source, child)?.unwrap_or_default(),
        Some("height") => result.height = first_f64(source, child)?,
        Some("custom_property") => {
            let values = first_two_scalar_values(source, child)?;
            if values.len() >= 2 {
                result
                    .custom_properties
                    .insert(token_string(&values[0]), token_string(&values[1]));
            }
        }
        Some("attr") => {
            // Flags accumulate across declarations. Charge the existing bound
            // before growing the complete acquired attribute list.
            let remaining = limits
                .max_footprint_attributes
                .saturating_sub(result.attributes.len());
            let values = bounded_scalar_values(source, child, remaining)?;
            result.attributes.extend(values.iter().map(token_string));
        }
        Some("component_classes") => {
            result.component_classes =
                direct_children(source, child, limits.max_footprint_attributes, limits)?
                    .into_iter()
                    .filter(|span| span.head.as_deref() == Some("class"))
                    .map(|span| {
                        Ok(PcbComponentClassRef {
                            name: first_string(source, &span)?.unwrap_or_default(),
                            source_range: span.range,
                        })
                    })
                    .collect::<Result<Vec<_>, Error>>()?;
        }
        Some("private_layers") => {
            result.private_layers =
                bounded_scalar_values(source, child, limits.max_footprint_attributes)?
                    .iter()
                    .map(token_string)
                    .collect();
        }
        Some("net_tie_pad_groups") => {
            result.net_tie_pad_groups =
                bounded_scalar_values(source, child, limits.max_footprint_attributes)?
                    .iter()
                    .filter_map(|token| {
                        let raw = token_string(token);
                        let pad_names = raw
                            .split(',')
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                            .collect::<Vec<_>>();
                        (!pad_names.is_empty()).then(|| PcbPadNameGroup {
                            pad_names,
                            raw_token: Some(token.lexeme.to_owned()),
                            source_range: (child.range.start + token.position.offset)
                                ..(child.range.start + token.position.offset + token.lexeme.len()),
                        })
                    })
                    .collect();
        }
        Some("jumper_pad_groups") => {
            let spans = direct_children(source, child, limits.max_footprint_attributes, limits)?;
            let mut groups = Vec::with_capacity(spans.len());
            for span in spans {
                let mut pad_names = span.head.clone().into_iter().collect::<Vec<_>>();
                let values = bounded_scalar_values(source, &span, limits.max_footprint_attributes)?;
                pad_names.extend(values.iter().map(token_string));
                if !pad_names.is_empty() {
                    groups.push(PcbPadNameGroup {
                        pad_names,
                        raw_token: None,
                        source_range: span.range,
                    });
                }
            }
            result.jumper_pad_groups = groups;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn apply_footprint_fabrication(
    source: &str,
    child: &FormSpan,
    result: &mut PcbFootprint,
) -> Result<(), Error> {
    match child.head.as_deref() {
        Some("solder_mask_margin") => result.solder_mask_margin = first_f64(source, child)?,
        Some("solder_paste_margin") => result.solder_paste_margin = first_f64(source, child)?,
        Some("solder_paste_margin_ratio") => {
            result.solder_paste_margin_ratio = first_f64(source, child)?;
        }
        Some("clearance") => result.clearance = first_f64(source, child)?,
        Some("zone_connect") => result.zone_connect = first_i64(source, child)?,
        Some("thermal_width") => result.thermal_width = first_f64(source, child)?,
        Some("thermal_gap") => result.thermal_gap = first_f64(source, child)?,
        _ => {}
    }
    Ok(())
}

pub(crate) fn is_extruded_model_span(
    source: &str,
    span: &FormSpan,
    _limits: PcbLimits,
) -> Result<bool, Error> {
    let text = span.text(source)?;
    let mut lexer = crate::sexpr::Lexer::new(text);
    // Skip opening '(' and 'model' head.
    let _ = lexer.next().transpose()?;
    let _ = lexer.next().transpose()?;
    let mut depth: usize = 1;
    let mut at_list_head = false;
    let mut expect_type_value = false;
    for tok in lexer {
        let tok = tok?;
        match tok.kind {
            crate::sexpr::TokenKind::Left => {
                depth += 1;
                at_list_head = true;
                expect_type_value = false;
            }
            crate::sexpr::TokenKind::Right => {
                depth = depth.saturating_sub(1);
                at_list_head = false;
                expect_type_value = false;
                if depth == 0 {
                    break;
                }
            }
            crate::sexpr::TokenKind::QuotedString
            | crate::sexpr::TokenKind::Atom
            | crate::sexpr::TokenKind::Integer
            | crate::sexpr::TokenKind::Float => {
                if depth == 1 {
                    // Direct header scalar (e.g. external model path) -> not extruded.
                    return Ok(false);
                }
                if depth == 2 {
                    let val = if tok.kind == crate::sexpr::TokenKind::QuotedString {
                        crate::sexpr::decode_quoted(tok.lexeme)
                    } else {
                        tok.lexeme.to_owned()
                    };
                    if at_list_head {
                        at_list_head = false;
                        expect_type_value = val == "type";
                    } else if expect_type_value {
                        if val == "extruded" {
                            return Ok(true);
                        }
                        expect_type_value = false;
                    }
                } else {
                    at_list_head = false;
                }
            }
        }
    }
    Ok(false)
}

pub(super) fn extruded_model_from_span(
    source: &str,
    indexed: &IndexedNestedForm,
    limits: PcbLimits,
) -> Result<PcbExtrudedModel, Error> {
    let header = bounded_scalar_values(source, &indexed.span, limits.max_model_children)?;
    let children = direct_children(source, &indexed.span, limits.max_model_children, limits)?;
    let hidden = parse_model_hidden(source, &header, &children, &indexed.span)?;
    let layer = match child(&children, "layer").and_then(|c| first_string(source, c).ok().flatten())
    {
        None => PcbExtrudedLayer::Auto,
        Some(ref s) if s == "auto" => PcbExtrudedLayer::Auto,
        Some(ref s) if s == "pad_bbox" => PcbExtrudedLayer::PadBbox,
        Some(name) => PcbExtrudedLayer::Named(name),
    };
    let color = parse_extruded_color(source, &children, limits)?;
    Ok(PcbExtrudedModel {
        owner: PcbFootprintMemberOwner::EmbeddedFootprint {
            footprint_index: indexed.parent_index,
        },
        footprint_index: indexed.parent_index,
        uuid: child(&children, "uuid")
            .map(|c| first_string(source, c))
            .transpose()?
            .flatten(),
        hidden,
        overall_height_mm: optional_child_f64(source, &children, "overall_height")?,
        body_pcb_gap_mm: optional_child_f64(source, &children, "body_pcb_gap")?,
        layer,
        material: child(&children, "material")
            .map(|c| first_string(source, c))
            .transpose()?
            .flatten(),
        color,
        offset: nested_xyz(source, &children, "offset", [0.0; 3], limits)?,
        scale: nested_xyz(source, &children, "scale", [1.0, 1.0, 1.0], limits)?,
        rotate: nested_xyz(source, &children, "rotate", [0.0; 3], limits)?,
        source_range: indexed.span.range.clone(),
    })
}

fn parse_model_hidden(
    source: &str,
    header: &[Token<'_>],
    children: &[FormSpan],
    span: &FormSpan,
) -> Result<Option<bool>, Error> {
    let bare_hide = has_flag(header.get(1..).unwrap_or_default(), "hide")
        || (header.first().is_some_and(|t| t.lexeme == "hide")
            && children.iter().any(|c| c.head.as_deref() == Some("type")));
    let hide_rows: Vec<_> = children
        .iter()
        .filter(|field| field.head.as_deref() == Some("hide"))
        .collect();
    if hide_rows.len() > 1 || (bare_hide && !hide_rows.is_empty()) {
        return Err(source_error(
            "Ambiguous duplicate model hide declarations",
            span.start,
        ));
    }
    if let Some(row) = hide_rows.first() {
        Ok(Some(match first_string(source, row)?.as_deref() {
            None | Some("yes") => true,
            Some("no") => false,
            _ => return Err(source_error("Expected yes/no for model hide", row.start)),
        }))
    } else {
        Ok(bare_hide.then_some(true))
    }
}

fn parse_extruded_color(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<Option<[f64; 4]>, Error> {
    let Some(color_span) = child(children, "color") else {
        return Ok(None);
    };
    let vals = bounded_scalar_values(source, color_span, limits.max_model_children)?;
    if vals.len() == 1 && token_string(&vals[0]) == "unspecified" {
        return Ok(None);
    }
    if vals.len() >= 4 {
        let parse_c = |t: &Token<'_>| {
            t.lexeme
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| source_error("Expected finite color component", t.position))
        };
        return Ok(Some([
            parse_c(&vals[0])?,
            parse_c(&vals[1])?,
            parse_c(&vals[2])?,
            parse_c(&vals[3])?,
        ]));
    }
    Ok(None)
}

pub(super) fn model_from_span(
    source: &str,
    indexed: &IndexedNestedForm,
    limits: PcbLimits,
) -> Result<PcbModelReference, Error> {
    let header = bounded_scalar_values(source, &indexed.span, limits.max_model_children)?;
    let children = direct_children(source, &indexed.span, limits.max_model_children, limits)?;
    let hidden = parse_model_hidden(source, &header, &children, &indexed.span)?;
    if child(&children, "at").is_some() && child(&children, "offset").is_some() {
        return Err(source_error(
            "Mixed legacy and modern model offset declarations",
            indexed.span.start,
        ));
    }
    let offset = if child(&children, "at").is_some() {
        // KiCad parse3DModel: pre-v5 `at` is inches; modern `offset` is mm.
        nested_xyz(source, &children, "at", [0.0; 3], limits)?.map(|value| value * 25.4)
    } else {
        nested_xyz(source, &children, "offset", [0.0; 3], limits)?
    };
    Ok(PcbModelReference {
        owner: PcbFootprintMemberOwner::EmbeddedFootprint {
            footprint_index: indexed.parent_index,
        },
        footprint_index: indexed.parent_index,
        path: required_string(header.first(), "Expected model path", &indexed.span)?,
        offset,
        scale: nested_xyz(source, &children, "scale", [1.0, 1.0, 1.0], limits)?,
        rotate: nested_xyz(source, &children, "rotate", [0.0, 0.0, 0.0], limits)?,
        hidden,
        opacity: optional_child_f64(source, &children, "opacity")?,
        source_range: indexed.span.range.clone(),
    })
}

pub(super) fn net_resolver_from_spans(
    source: &str,
    spans: &[FormSpan],
) -> Result<NetResolver, Error> {
    let mut resolver = NetResolver::default();
    let mut ordinal_order = Vec::with_capacity(spans.len());
    for span in spans {
        let net = net_from_span(source, span)?;
        if !resolver.name_by_ordinal.contains_key(&net.code) {
            ordinal_order.push(net.code);
        }
        resolver.name_by_ordinal.insert(net.code, net.name);
    }
    // Match Python's NetTable snapshot: finalize ordinal ownership first,
    // then derive the reverse map in first-seen ordinal order. This prevents
    // an overwritten duplicate ordinal from retaining its stale old name.
    for ordinal in ordinal_order {
        let name = &resolver.name_by_ordinal[&ordinal];
        if !name.is_empty() {
            resolver.ordinal_by_name.insert(name.clone(), ordinal);
        }
    }
    Ok(resolver)
}

pub(super) fn segment_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbSegment, Error> {
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let start = required_xy(source, &children, "start", span)?;
    let end = required_xy(source, &children, "end", span)?;
    Ok(PcbSegment {
        start_x: start.0,
        start_y: start.1,
        end_x: end.0,
        end_y: end.1,
        width: optional_child_f64(source, &children, "width")?,
        layer: optional_child_string(source, &children, "layer")?,
        layers: child(&children, "layers")
            .map(|_| child_strings(source, &children, "layers", limits.max_object_children))
            .transpose()?,
        solder_mask_margin: optional_child_f64(source, &children, "solder_mask_margin")?,
        locked: routing_locked(source, span, &header, &children, limits)?,
        net: child_net_ref_or_zero(source, &children)?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "PCB graphic decoder handles every KiCad gr_*/fp_* graphic form in one dispatch"
)]
pub(super) fn graphic_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbGraphic, Error> {
    let kind = span
        .head
        .as_deref()
        .and_then(graphic_kind)
        .ok_or_else(|| source_error("Expected board graphic form", span.start))?;
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let polygon_points = child(&children, "pts")
        .map(|points| polygon_points_from_span(source, points, limits))
        .transpose()?
        .unwrap_or_default();
    let points = polygon_points
        .iter()
        .filter_map(|point| match point {
            PcbPolygonPoint::Xy(point) => Some(*point),
            PcbPolygonPoint::Arc { .. } => None,
        })
        .collect();
    // KiCad applies width/stroke declarations in authored order to one stroke
    // object. Each block updates only fields it explicitly contains.
    let mut stroke_width = None;
    let mut stroke_kind = None;
    for declaration in &children {
        match declaration.head.as_deref() {
            Some("width") => {
                stroke_width = Some(required_f64(
                    first_scalar_value(source, declaration)?.as_ref(),
                    "Expected legacy graphic width value",
                    declaration,
                )?);
            }
            Some("stroke") => {
                let fields = direct_children(
                    source,
                    declaration,
                    16.min(limits.max_object_children),
                    limits,
                )?;
                let width = optional_child_f64(source, &fields, "width")?;
                if child(&fields, "width").is_some() && width.is_none() {
                    return Err(source_error(
                        "Expected graphic stroke width value",
                        declaration.start,
                    ));
                }
                if width.is_some() {
                    stroke_width = width;
                }
                if let Some(kind) = optional_child_string(source, &fields, "type")? {
                    stroke_kind = Some(kind);
                }
            }
            _ => {}
        }
    }
    let fill = optional_child_string(source, &children, "fill")?;
    if child(&children, "fill").is_some() && fill.is_none() {
        return Err(source_error(
            "Present graphic fill requires a supported scalar token; refusing omitted-fill inference",
            span.start,
        ));
    }
    let border = if has_flag(&header, "border") {
        Some(true)
    } else if let Some(field) = child(&children, "border") {
        Some(first_string(source, field)?.is_none_or(|value| value == "yes"))
    } else {
        None
    };
    let mut extra_declarations = Vec::new();
    for declaration in &children {
        match declaration.head.as_deref() {
            Some(name @ ("effects" | "render_cache" | "hide" | "text"))
                if !matches!(kind, PcbGraphicKind::Text | PcbGraphicKind::TextBox) =>
            {
                extra_declarations.push(name.to_owned());
            }
            Some("effects") => {
                for token in bounded_scalar_values(source, declaration, limits.max_object_children)?
                    .iter()
                    .map(|token| (token.kind, token_string(token)))
                {
                    let (kind, token) = token;
                    if kind != TokenKind::Atom || token != "hide" {
                        extra_declarations.push(format!("effects.{token}"));
                    }
                }
                for field in
                    direct_children(source, declaration, limits.max_object_children, limits)?
                {
                    match field.head.as_deref() {
                        Some("font") => {
                            for token in
                                bounded_scalar_values(source, &field, limits.max_object_children)?
                                    .iter()
                                    .map(|token| (token.kind, token_string(token)))
                            {
                                let (kind, token) = token;
                                if kind != TokenKind::Atom
                                    || !matches!(token.as_str(), "bold" | "italic")
                                {
                                    extra_declarations.push(format!("effects.font.{token}"));
                                }
                            }
                            for font_field in
                                direct_children(source, &field, limits.max_object_children, limits)?
                            {
                                if let Some(name) = font_field.head.as_deref().filter(|name| {
                                    !matches!(
                                        *name,
                                        "face"
                                            | "size"
                                            | "line_spacing"
                                            | "thickness"
                                            | "bold"
                                            | "italic"
                                    )
                                }) {
                                    extra_declarations.push(format!("effects.font.{name}"));
                                }
                            }
                        }
                        Some("justify") => {
                            for token in
                                bounded_scalar_values(source, &field, limits.max_object_children)?
                                    .iter()
                                    .map(|token| (token.kind, token_string(token)))
                            {
                                let (kind, token) = token;
                                if kind != TokenKind::Atom
                                    || !matches!(
                                        token.as_str(),
                                        "left" | "right" | "top" | "bottom" | "mirror"
                                    )
                                {
                                    extra_declarations.push(format!("effects.justify.{token}"));
                                }
                            }
                            for token in
                                direct_children(source, &field, limits.max_object_children, limits)?
                            {
                                if let Some(name) = token.head.as_deref().filter(|name| {
                                    !matches!(*name, "left" | "right" | "top" | "bottom" | "mirror")
                                }) {
                                    extra_declarations.push(format!("effects.justify.{name}"));
                                }
                            }
                        }
                        Some("hide") => {}
                        Some(name) => extra_declarations.push(format!("effects.{name}")),
                        None => {}
                    }
                }
            }
            Some(
                "start" | "mid" | "end" | "center" | "pts" | "width" | "fill" | "layer" | "layers"
                | "uuid" | "tstamp" | "locked" | "net" | "at" | "border" | "text" | "radius"
                | "major_radius" | "minor_radius" | "rotation_angle" | "start_angle" | "end_angle"
                | "solder_mask_margin" | "render_cache" | "hide" | "start_shape" | "end_shape"
                | "custom_property",
            ) => {}
            Some("stroke") => {
                for field in
                    direct_children(source, declaration, limits.max_object_children, limits)?
                {
                    if let Some(name) = field
                        .head
                        .as_deref()
                        .filter(|name| !matches!(*name, "width" | "type"))
                    {
                        extra_declarations.push(format!("stroke.{name}"));
                    }
                }
            }
            Some(name) => extra_declarations.push(name.to_owned()),
            None => {}
        }
    }
    let start_shape = child(&children, "start_shape")
        .and_then(|s| source.get(s.range.clone()))
        .and_then(|slice| crate::sexpr::parse(slice).ok())
        .and_then(|form| crate::line_ending::parse_line_ending_sexp(&form));
    let end_shape = child(&children, "end_shape")
        .and_then(|s| source.get(s.range.clone()))
        .and_then(|slice| crate::sexpr::parse(slice).ok())
        .and_then(|form| crate::line_ending::parse_line_ending_sexp(&form));
    Ok(PcbGraphic {
        kind,
        text: match kind {
            PcbGraphicKind::Text => Some(board_text_value(&header, span)?),
            PcbGraphicKind::TextBox => header.first().map(token_string),
            _ => None,
        },
        at: optional_child_point(source, &children, "at")?,
        start: optional_child_point(source, &children, "start")?,
        mid: optional_child_point(source, &children, "mid")?,
        end: optional_child_point(source, &children, "end")?,
        center: optional_child_point(source, &children, "center")?,
        points,
        polygon_points,
        layer: optional_child_string(source, &children, "layer")?,
        layers: child(&children, "layers")
            .map(|_| child_strings(source, &children, "layers", limits.max_object_children))
            .transpose()?,
        net: child(&children, "net")
            .map(|_| bounded_child_net_ref(source, &children, limits.max_object_children))
            .transpose()?,
        radius: optional_child_f64(source, &children, "radius")?,
        major_radius: optional_child_f64(source, &children, "major_radius")?,
        minor_radius: optional_child_f64(source, &children, "minor_radius")?,
        rotation_angle: optional_child_f64(source, &children, "rotation_angle")?,
        start_angle: optional_child_f64(source, &children, "start_angle")?,
        end_angle: optional_child_f64(source, &children, "end_angle")?,
        solder_mask_margin: optional_child_f64(source, &children, "solder_mask_margin")?,
        stroke_width,
        stroke_kind,
        start_shape,
        end_shape,
        extra_declarations,
        fill,
        border,
        locked: if kind == PcbGraphicKind::TextBox {
            has_flag(&header, "locked") || child_bool(source, &children, "locked")?
        } else {
            graphic_locked(source, span, &header, &children, limits)?
        },
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

pub(super) fn board_text_value(header: &[Token<'_>], span: &FormSpan) -> Result<String, Error> {
    let leading_locked = header
        .first()
        .is_some_and(|token| token.kind == TokenKind::Atom && token.lexeme == "locked");
    required_string(
        header.get(usize::from(leading_locked)),
        "Expected board text",
        span,
    )
}

pub(super) fn graphic_locked(
    source: &str,
    span: &FormSpan,
    header: &[Token<'_>],
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<bool, Error> {
    let mut locked = false;
    for (index, token) in header.iter().enumerate() {
        if token.kind == TokenKind::Atom && token.lexeme == "locked" {
            let offset = span.range.start + token.position.offset;
            if index != 0
                || children
                    .first()
                    .is_some_and(|first| offset >= first.range.start)
            {
                return Err(source_error(
                    "Graphic bare locked token must precede its geometry",
                    span.start,
                ));
            }
            locked = true;
        }
    }
    // A child declaration updates the same source shape in authored order.
    // Validate every row, even when an earlier bare flag has already set true.
    for field in children
        .iter()
        .filter(|field| field.head.as_deref() == Some("locked"))
    {
        let values = bounded_scalar_values(source, field, limits.max_object_children)?;
        if !direct_children(source, field, limits.max_object_children, limits)?.is_empty() {
            return Err(source_error(
                "Graphic locked requires one boolean token or an empty form",
                field.start,
            ));
        }
        locked = match values.as_slice() {
            [] if span.head.as_deref() == Some("gr_text") => {
                return Err(source_error(
                    "Graphic text locked requires one boolean token",
                    field.start,
                ));
            }
            [] => true,
            [token] if token.kind == TokenKind::Atom => match token.lexeme {
                "yes" | "true" => true,
                "no" | "false" => false,
                _ => {
                    return Err(source_error(
                        "Graphic locked requires yes/no/true/false",
                        field.start,
                    ));
                }
            },
            _ => {
                return Err(source_error(
                    "Graphic locked requires one boolean token or an empty form",
                    field.start,
                ));
            }
        };
    }
    Ok(locked)
}

fn routing_locked(
    source: &str,
    span: &FormSpan,
    header: &[Token<'_>],
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<bool, Error> {
    // parsePCB_TRACK/parseARC accept a legacy bare flag at any loop position,
    // then require the next token to open a declaration.
    ordered_locked(source, span, header, children, limits, LockOwner::Routing)
}

/// A via's lock, read as KiCad 10.0.8's parsePCB_VIA reads it
/// (pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp:7549-7559 and
/// 7707-7709): a legacy bare `locked` sets it, and `(locked)`, `(locked yes)`
/// or `(locked no)` set it in source order, as for a track. After a bare flag
/// KiCad reads either a declaration or a bare via token (`blind`, `buried`,
/// `micro`, or `locked` again).
pub(super) fn via_locked(
    source: &str,
    span: &FormSpan,
    header: &[Token<'_>],
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<bool, Error> {
    ordered_locked(source, span, header, children, limits, LockOwner::Via)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum LockOwner {
    Routing,
    Via,
}

impl LockOwner {
    const fn bare_flag_error(self) -> &'static str {
        match self {
            Self::Routing => "Routing bare locked must precede a declaration",
            Self::Via => "Via bare locked must precede a declaration or a via type",
        }
    }

    const fn form_error(self) -> &'static str {
        match self {
            Self::Routing => "Routing locked requires an empty form or one boolean token",
            Self::Via => "Via locked requires an empty form or one boolean token",
        }
    }

    const fn token_error(self) -> &'static str {
        match self {
            Self::Routing => "Routing locked requires yes/no/true/false",
            Self::Via => "Via locked requires yes/no/true/false",
        }
    }
}

// Child bools update the bare flag's value in authored order; validate all
// rows before reducing it.
fn ordered_locked(
    source: &str,
    span: &FormSpan,
    header: &[Token<'_>],
    children: &[FormSpan],
    limits: PcbLimits,
    owner: LockOwner,
) -> Result<bool, Error> {
    let mut updates = Vec::new();
    for token in header {
        if token.kind != TokenKind::Atom || token.lexeme != "locked" {
            continue;
        }
        let offset = span.range.start + token.position.offset;
        let next_child = children.iter().find(|child| child.range.start > offset);
        let next_scalar = header
            .iter()
            .find(|candidate| span.range.start + candidate.position.offset > offset);
        let scalar_first = next_scalar.is_some_and(|scalar| {
            next_child
                .is_none_or(|child| span.range.start + scalar.position.offset < child.range.start)
        });
        let follows = if scalar_first {
            owner == LockOwner::Via
                && next_scalar.is_some_and(|scalar| {
                    scalar.kind == TokenKind::Atom
                        && matches!(scalar.lexeme, "blind" | "buried" | "micro" | "locked")
                })
        } else {
            next_child.is_some()
        };
        if !follows {
            return Err(source_error(owner.bare_flag_error(), span.start));
        }
        updates.push((offset, true));
    }
    for field in children
        .iter()
        .filter(|field| field.head.as_deref() == Some("locked"))
    {
        let values = bounded_scalar_values(source, field, limits.max_object_children)?;
        if !direct_children(source, field, limits.max_object_children, limits)?.is_empty() {
            return Err(source_error(owner.form_error(), field.start));
        }
        let value = match values.as_slice() {
            [] => true,
            [token] if token.kind == TokenKind::Atom => match token.lexeme {
                "yes" | "true" => true,
                "no" | "false" => false,
                _ => return Err(source_error(owner.token_error(), field.start)),
            },
            _ => return Err(source_error(owner.form_error(), field.start)),
        };
        updates.push((field.range.start, value));
    }
    updates.sort_by_key(|update| update.0);
    Ok(updates.last().is_some_and(|update| update.1))
}

pub(super) fn routing_arc_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbRoutingArc, Error> {
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    Ok(PcbRoutingArc {
        start: required_point(source, &children, "start", span)?,
        mid: required_point(source, &children, "mid", span)?,
        end: required_point(source, &children, "end", span)?,
        width: optional_child_f64(source, &children, "width")?,
        layer: optional_child_string(source, &children, "layer")?,
        layers: child(&children, "layers")
            .map(|_| child_strings(source, &children, "layers", limits.max_object_children))
            .transpose()?,
        solder_mask_margin: optional_child_f64(source, &children, "solder_mask_margin")?,
        locked: routing_locked(source, span, &header, &children, limits)?,
        net: child_net_ref_or_zero(source, &children)?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

pub(super) fn dimension_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbDimension, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let mut points = Vec::new();
    for span in children
        .iter()
        .filter(|span| span.head.as_deref() == Some("pts"))
    {
        points = dimension_points_from_span(source, span, limits)?;
    }
    let format = dimension_format(source, &children, limits)?;
    let style = dimension_style(source, &children, limits)?;
    let text = child(&children, "gr_text")
        .map(|text| dimension_text_from_span(source, text, limits))
        .transpose()?;
    Ok(PcbDimension {
        kind: optional_child_string(source, &children, "type")?
            .unwrap_or_else(|| "aligned".to_owned()),
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "Cmts.User".to_owned()),
        points,
        height: optional_child_f64(source, &children, "height")?.unwrap_or(0.0),
        leader_length: optional_child_f64(source, &children, "leader_length")?,
        orientation: dimension_orientation(source, &children, limits)?,
        format,
        style,
        text,
        locked: dimension_bool(source, &children, "locked", false)?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn dimension_orientation(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<Option<i64>, Error> {
    let mut result = None;
    for span in children
        .iter()
        .filter(|span| span.head.as_deref() == Some("orientation"))
    {
        let values = scalar_values(source, span)?;
        if values.len() != 1
            || values[0].kind != TokenKind::Integer
            || !direct_children(source, span, limits.max_object_children, limits)?.is_empty()
        {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "dimension orientation requires one unquoted integer",
            ));
        }
        result = Some(required_i64(
            values.first(),
            "Expected integer dimension orientation",
            span,
        )?);
    }
    Ok(result)
}

fn dimension_points_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<Vec<PcbPoint>, Error> {
    let mut result = Vec::new();
    for point in direct_children(source, span, limits.max_graphic_points, limits)? {
        if point.head.as_deref() != Some("xy") {
            return Err(source_error(
                "Expected dimension witness point row",
                point.end,
            ));
        }
        let values = scalar_values(source, &point)?;
        if values.len() != 2
            || values
                .iter()
                .any(|value| !matches!(value.kind, TokenKind::Integer | TokenKind::Float))
            || !direct_children(source, &point, limits.max_object_children, limits)?.is_empty()
        {
            return Err(source_error(
                "Expected two finite unquoted dimension coordinates",
                point.end,
            ));
        }
        result.push(PcbPoint {
            x: required_f64(values.first(), "Expected point x", &point)?,
            y: required_f64(values.get(1), "Expected point y", &point)?,
        });
    }
    if result.len() != 2 {
        return Err(source_error(
            "Expected two dimension witness points",
            span.end,
        ));
    }
    Ok(result)
}

fn dimension_format(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<PcbDimensionFormat, Error> {
    let Some(format) = child(children, "format") else {
        return Ok(PcbDimensionFormat::default());
    };
    let fields = direct_children(source, format, limits.max_object_children, limits)?;
    let flags = scalar_values(source, format)?;
    Ok(PcbDimensionFormat {
        prefix: optional_child_string(source, &fields, "prefix")?.unwrap_or_default(),
        suffix: optional_child_string(source, &fields, "suffix")?.unwrap_or_default(),
        units: optional_child_i64(source, &fields, "units")?.unwrap_or(2),
        units_format: optional_child_i64(source, &fields, "units_format")?.unwrap_or(1),
        precision: optional_child_i64(source, &fields, "precision")?.unwrap_or(4),
        override_value: dimension_override_value(source, children, limits)?,
        suppress_zeroes: dimension_flag(source, &flags, &fields, "suppress_zeroes")?,
    })
}

fn dimension_override_value(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<Option<String>, Error> {
    let mut value = None;
    for format in children
        .iter()
        .filter(|span| span.head.as_deref() == Some("format"))
    {
        let fields = direct_children(source, format, limits.max_object_children, limits)?;
        for declaration in fields
            .iter()
            .filter(|span| span.head.as_deref() == Some("override_value"))
        {
            let values = scalar_values(source, declaration)?;
            if values.len() != 1
                || !direct_children(source, declaration, limits.max_object_children, limits)?
                    .is_empty()
            {
                return Err(source_error(
                    "dimension override_value requires one scalar",
                    declaration.end,
                ));
            }
            value = Some(token_string(&values[0]));
        }
    }
    Ok(value)
}

fn dimension_style(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<PcbDimensionStyle, Error> {
    let Some(style) = child(children, "style") else {
        return Ok(PcbDimensionStyle::default());
    };
    let fields = direct_children(source, style, limits.max_object_children, limits)?;
    let flags = scalar_values(source, style)?;
    Ok(PcbDimensionStyle {
        thickness: optional_child_f64(source, &fields, "thickness")?.unwrap_or(0.2),
        arrow_length: optional_child_f64(source, &fields, "arrow_length")?.unwrap_or(1.27),
        text_position_mode: optional_child_i64(source, &fields, "text_position_mode")?.unwrap_or(0),
        arrow_direction: optional_child_string(source, &fields, "arrow_direction")?
            .unwrap_or_else(|| "outward".to_owned()),
        extension_height: optional_child_f64(source, &fields, "extension_height")?
            .unwrap_or(0.58642),
        extension_offset: optional_child_f64(source, &fields, "extension_offset")?.unwrap_or(0.0),
        keep_text_aligned: dimension_flag(source, &flags, &fields, "keep_text_aligned")?,
        text_frame: optional_child_i64(source, &fields, "text_frame")?,
    })
}

fn dimension_text_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbGraphic, Error> {
    let header = scalar_values(source, span)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let at = child(&children, "at")
        .map(|at| {
            let values = scalar_values(source, at)?;
            Ok(PcbPoint {
                x: optional_f64(values.first(), at)?.unwrap_or(0.0),
                y: optional_f64(values.get(1), at)?.unwrap_or(0.0),
            })
        })
        .transpose()?
        .unwrap_or(PcbPoint { x: 0.0, y: 0.0 });
    Ok(PcbGraphic {
        kind: PcbGraphicKind::Text,
        text: Some(required_string(
            header.first(),
            "Expected dimension text",
            span,
        )?),
        at: Some(at),
        start: None,
        mid: None,
        end: None,
        center: None,
        points: Vec::new(),
        polygon_points: Vec::new(),
        layer: Some(
            optional_child_string(source, &children, "layer")?
                .unwrap_or_else(|| "F.SilkS".to_owned()),
        ),
        layers: None,
        net: None,
        radius: None,
        major_radius: None,
        minor_radius: None,
        rotation_angle: None,
        start_angle: None,
        end_angle: None,
        solder_mask_margin: None,
        stroke_width: None,
        stroke_kind: None,
        start_shape: None,
        end_shape: None,
        extra_declarations: Vec::new(),
        fill: None,
        border: None,
        locked: has_flag(&header, "locked") || child_bool(source, &children, "locked")?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

/// A dimension format or style flag. KiCad 8 writes it as a bare token, which
/// KiCad 10.0.8 reads as true; KiCad 10 writes `(head yes)`. Both go through
/// `parseMaybeAbsentBool( true )` (pcbnew/pcb_io/kicad_sexpr/
/// pcb_io_kicad_sexpr_parser.cpp:4843-4844 for `suppress_zeroes`, :4918-4919
/// for `keep_text_aligned`; the helper at :265-290).
fn dimension_flag(
    source: &str,
    flags: &[Token<'_>],
    children: &[FormSpan],
    head: &str,
) -> Result<bool, Error> {
    if has_flag(flags, head) {
        return Ok(true);
    }
    dimension_bool(source, children, head, false)
}

fn dimension_bool(
    source: &str,
    children: &[FormSpan],
    head: &str,
    default: bool,
) -> Result<bool, Error> {
    let Some(span) = child(children, head) else {
        return Ok(default);
    };
    let values = scalar_values(source, span)?;
    Ok(values.first().is_none_or(|value| {
        matches!(
            token_string(value).to_ascii_lowercase().as_str(),
            "yes" | "true" | "1"
        )
    }))
}

pub(super) fn group_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbGroup, Error> {
    let header = scalar_values(source, span)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    Ok(PcbGroup {
        name: required_string(header.first(), "Expected group name", span)?,
        uuid: optional_uuid_or_id(source, &children)?,
        locked: has_flag(&header, "locked") || child_bool(source, &children, "locked")?,
        members: child_strings(source, &children, "members", limits.max_members)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

pub(super) fn generated_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbGeneratedItem, Error> {
    let header = scalar_values(source, span)?;
    let children = direct_children(source, span, limits.max_generated_children, limits)?;
    let known = [
        "uuid",
        "id",
        "type",
        "name",
        "layer",
        "locked",
        "members",
        "custom_property",
    ];
    let property_heads = children
        .iter()
        .filter_map(|child| child.head.as_ref())
        .filter(|head| !known.contains(&head.as_str()))
        .cloned()
        .collect();
    Ok(PcbGeneratedItem {
        kind: optional_child_string(source, &children, "type")?,
        name: optional_child_string(source, &children, "name")?,
        layer: optional_child_string(source, &children, "layer")?,
        uuid: optional_uuid_or_id(source, &children)?,
        locked: has_flag(&header, "locked") || child_bool(source, &children, "locked")?,
        members: child_strings(source, &children, "members", limits.max_members)?,
        property_heads,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

pub(super) fn embedded_file_from_span(
    source: &str,
    indexed: &IndexedEmbeddedFile,
    _limits: PcbLimits,
) -> Result<PcbEmbeddedFile, Error> {
    metadata_from_span(source, &indexed.span, indexed.owner)
}
