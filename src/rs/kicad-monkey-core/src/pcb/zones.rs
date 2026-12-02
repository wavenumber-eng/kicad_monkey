//! Source-backed PCB zone records.
//!
//! KiCad stores both authored outlines and cached filled polygons in a zone.
//! This module exposes those facts without running a polygon kernel or
//! constructing the generic compatibility tree.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbZoneKeepout {
    /// Effective source settings; declaration flags distinguish omitted defaults.
    pub tracks: String,
    pub vias: String,
    pub pads: String,
    pub copperpour: String,
    pub footprints: String,
    pub has_tracks: bool,
    pub has_vias: bool,
    pub has_pads: bool,
    pub has_copperpour: bool,
    pub has_footprints: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PcbZonePlacementSource {
    SheetName,
    ComponentClass,
    Group,
}

impl PcbZonePlacementSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SheetName => "sheetname",
            Self::ComponentClass => "component_class",
            Self::Group => "group",
        }
    }
}

/// KiCad v11 (20261018) linked placement rule-area settings: `(link "<uuid>" ...)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbZonePlacementLink {
    pub uuid: String,
    pub placement: Option<bool>,
    pub routing: Option<bool>,
    pub connected_routing: Option<bool>,
    pub other_items: Option<bool>,
    pub group_items: Option<bool>,
    pub locked_items: Option<bool>,
    pub anchor: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbZonePlacement {
    pub enabled: bool,
    /// True only when `(enabled yes|no)` was authored. An absent declaration
    /// must not be interpreted as an explicitly disabled placement rule.
    pub has_enabled: bool,
    pub source_type: PcbZonePlacementSource,
    pub source: String,
    pub link: Option<PcbZonePlacementLink>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbZoneLayerProperty {
    pub layer: String,
    pub hatch_offset: PcbPoint,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbZonePolygon {
    /// The outline's vertices: each `xy` element, and an `arc` element's
    /// start, mid and end points (a chord path through the arc).
    pub points: Vec<PcbPoint>,
    /// The authored elements in order, arcs as stored.
    pub polygon_points: Vec<PcbPolygonPoint>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbZoneFilledPolygon {
    pub layer: String,
    pub island: bool,
    pub points: Vec<PcbPoint>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbZone {
    pub net: PcbNetRef,
    /// Exact optional `(net_name ...)` source value, before board-net resolution.
    pub net_name: Option<String>,
    pub has_explicit_net_name: bool,
    pub layers: Vec<String>,
    pub layers_plural: bool,
    pub locked: bool,
    pub uuid: Option<String>,
    pub name: Option<String>,
    pub hatch_style: String,
    pub hatch_pitch: f64,
    pub priority: i64,
    pub connect_pads_mode: Option<String>,
    pub connect_pads_clearance: f64,
    pub min_thickness: f64,
    pub filled_areas_thickness: bool,
    pub fill_enabled: bool,
    pub fill_mode: Option<String>,
    pub hatch_thickness: Option<f64>,
    pub hatch_gap: Option<f64>,
    pub hatch_orientation: Option<f64>,
    /// KiCad's hatch-fill refinements, as stored (`hatch_smoothing_level`,
    /// `hatch_smoothing_value`, `hatch_border_algorithm`,
    /// `hatch_min_hole_area`); absent when the file omits them.
    pub hatch_smoothing_level: Option<i64>,
    pub hatch_smoothing_value: Option<f64>,
    pub hatch_border_algorithm: Option<String>,
    pub hatch_min_hole_area: Option<f64>,
    pub thermal_gap: f64,
    pub thermal_bridge_width: f64,
    pub island_removal_mode: Option<i64>,
    pub island_area_min: Option<f64>,
    /// Explicit fill children whose semantics are not represented by the
    /// promoted typed fields. Consumers that rewrite zones must reject or
    /// deliberately map these tokens rather than assuming a solid fill.
    pub unmodeled_fill_settings: Vec<String>,
    pub keepout: Option<PcbZoneKeepout>,
    pub placement: Option<PcbZonePlacement>,
    pub layer_properties: Vec<PcbZoneLayerProperty>,
    pub polygons: Vec<PcbZonePolygon>,
    pub filled_polygons: Vec<PcbZoneFilledPolygon>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

/// One zone or rule area owned by an embedded board footprint. Its outline
/// is in board coordinates, as KiCad stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbFootprintZone {
    pub footprint_index: usize,
    pub zone: PcbZone,
}

struct ZoneCollections {
    layer_properties: Vec<PcbZoneLayerProperty>,
    polygons: Vec<PcbZonePolygon>,
    filled_polygons: Vec<PcbZoneFilledPolygon>,
}

#[allow(
    clippy::too_many_lines,
    reason = "PCB zone decoder validates outline, fill, keepout, and hatch fields in one bounded pass"
)]
pub(super) fn zone_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbZone, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let plural_layer_values = child(&children, "layers")
        .map(|item| bounded_scalar_values(source, item, limits.max_layers))
        .transpose()?;
    let layers_plural = plural_layer_values
        .as_ref()
        .is_some_and(|values| !values.is_empty());
    let layers = if let Some(values) = plural_layer_values.filter(|values| !values.is_empty()) {
        values.iter().map(token_string).collect()
    } else if let Some(layer) = optional_child_string(source, &children, "layer")? {
        vec![layer]
    } else {
        Vec::new()
    };

    let net_name_span = child(&children, "net_name");
    let net_name = net_name_span
        .map(|item| first_string(source, item))
        .transpose()?
        .flatten()
        .or_else(|| net_name_span.map(|_| String::new()));
    let mut net = child_net_ref_or_zero(source, &children)?;
    if let Some(explicit_name) = &net_name {
        net.name = Some(explicit_name.clone());
    }

    let hatch = child(&children, "hatch");
    let hatch_values = hatch
        .map(|item| bounded_scalar_values(source, item, 2))
        .transpose()?
        .unwrap_or_default();
    let mut connect_pads_mode = None;
    let mut connect_pads_clearance = 0.5;
    for declaration in children
        .iter()
        .filter(|field| field.head.as_deref() == Some("connect_pads"))
    {
        for value in bounded_scalar_values(source, declaration, limits.max_object_children)? {
            if value.kind != TokenKind::Atom
                || !matches!(value.lexeme, "yes" | "no" | "thru_hole_only")
            {
                return Err(source_error(
                    "Expected known connect_pads mode atom",
                    declaration.start,
                ));
            }
            connect_pads_mode = Some(value.lexeme.to_owned());
        }
        for field in direct_children(source, declaration, limits.max_object_children, limits)? {
            let values = bounded_scalar_values(source, &field, limits.max_object_children)?;
            let head = Lexer::new(field.text(source)?).nth(1).transpose()?;
            if field.head.as_deref() != Some("clearance")
                || !head.is_some_and(|token| token.kind == TokenKind::Atom)
                || !direct_children(source, &field, limits.max_object_children, limits)?.is_empty()
            {
                return Err(source_error(
                    "Expected connect_pads clearance child",
                    field.start,
                ));
            }
            let [value] = values.as_slice() else {
                return Err(source_error(
                    "Expected one connect_pads clearance number",
                    field.start,
                ));
            };
            if !matches!(value.kind, TokenKind::Integer | TokenKind::Float) {
                return Err(source_error(
                    "Expected connect_pads clearance number",
                    field.start,
                ));
            }
            connect_pads_clearance = required_f64(
                Some(value),
                "Expected finite connect_pads clearance",
                &field,
            )?;
        }
    }
    let fill = child(&children, "fill");
    let fill_enabled = fill
        .map(|item| bounded_scalar_values(source, item, 1))
        .transpose()?
        .and_then(|values| values.first().map(token_string))
        .is_some_and(|value| value == "yes");
    let fill_children = fill
        .map(|item| direct_children(source, item, limits.max_object_children, limits))
        .transpose()?
        .unwrap_or_default();
    let unmodeled_fill_settings = unmodeled_fill_settings(source, &fill_children)?;

    let collections = zone_collections(source, &children, limits)?;

    Ok(PcbZone {
        net,
        net_name,
        has_explicit_net_name: net_name_span.is_some(),
        layers,
        layers_plural,
        locked: child_bool(source, &children, "locked")?,
        uuid: optional_uuid(source, &children)?,
        name: optional_child_string(source, &children, "name")?.filter(|name| !name.is_empty()),
        hatch_style: hatch_values
            .first()
            .map(token_string)
            .unwrap_or_else(|| "edge".to_owned()),
        hatch_pitch: optional_f64(hatch_values.get(1), hatch.unwrap_or(span))?.unwrap_or(0.5),
        priority: optional_child_i64(source, &children, "priority")?.unwrap_or(0),
        connect_pads_mode,
        connect_pads_clearance,
        min_thickness: optional_child_f64(source, &children, "min_thickness")?.unwrap_or(0.25),
        filled_areas_thickness: optional_child_string(source, &children, "filled_areas_thickness")?
            .is_some_and(|value| value == "yes"),
        fill_enabled,
        fill_mode: optional_child_string(source, &fill_children, "mode")?,
        hatch_thickness: optional_child_f64(source, &fill_children, "hatch_thickness")?,
        hatch_gap: optional_child_f64(source, &fill_children, "hatch_gap")?,
        hatch_orientation: optional_child_f64(source, &fill_children, "hatch_orientation")?,
        hatch_smoothing_level: optional_child_i64(source, &fill_children, "hatch_smoothing_level")?,
        hatch_smoothing_value: optional_child_f64(source, &fill_children, "hatch_smoothing_value")?,
        hatch_border_algorithm: optional_child_string(
            source,
            &fill_children,
            "hatch_border_algorithm",
        )?,
        hatch_min_hole_area: optional_child_f64(source, &fill_children, "hatch_min_hole_area")?,
        thermal_gap: optional_child_f64(source, &fill_children, "thermal_gap")?.unwrap_or(0.5),
        thermal_bridge_width: optional_child_f64(source, &fill_children, "thermal_bridge_width")?
            .unwrap_or(0.5),
        island_removal_mode: optional_child_i64(source, &fill_children, "island_removal_mode")?,
        island_area_min: optional_child_f64(source, &fill_children, "island_area_min")?,
        unmodeled_fill_settings,
        keepout: keepout_from_children(source, &children, limits)?,
        placement: placement_from_children(source, &children, limits)?,
        layer_properties: collections.layer_properties,
        polygons: collections.polygons,
        filled_polygons: collections.filled_polygons,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn unmodeled_fill_settings(source: &str, children: &[FormSpan]) -> Result<Vec<String>, Error> {
    let mut result = Vec::new();
    for child in children {
        let Some(head) = child.head.as_deref() else {
            continue;
        };
        match head {
            "thermal_gap"
            | "thermal_bridge_width"
            | "island_removal_mode"
            | "island_area_min"
            | "hatch_thickness"
            | "hatch_gap"
            | "hatch_orientation"
            | "hatch_smoothing_level"
            | "hatch_smoothing_value"
            | "hatch_border_algorithm"
            | "hatch_min_hole_area" => {}
            "mode" => {
                // KiCad writes `hatch` (or nothing, polygons) and still reads
                // the deprecated `segment` as polygons.
                let mode = first_string(source, child)?.unwrap_or_default();
                if !matches!(mode.as_str(), "polygon" | "hatch" | "segment") {
                    result.push(format!("mode={mode}"));
                }
            }
            _ => result.push(head.to_owned()),
        }
    }
    Ok(result)
}

fn zone_collections(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<ZoneCollections, Error> {
    let mut result = ZoneCollections {
        layer_properties: Vec::new(),
        polygons: Vec::new(),
        filled_polygons: Vec::new(),
    };
    let mut point_count = 0usize;
    for item in children {
        match item.head.as_deref() {
            Some("property") => {
                if let Some(property) = layer_property_from_span(source, item, limits)? {
                    bounded_push(
                        &mut result.layer_properties,
                        property,
                        limits.max_zone_layer_properties,
                    )?;
                }
            }
            Some("polygon") => {
                ensure_polygon_capacity(&result, limits)?;
                let (points, polygon_points) =
                    polygon_points(source, item, limits, &mut point_count)?;
                result.polygons.push(PcbZonePolygon {
                    points,
                    polygon_points,
                    source_range: item.range.clone(),
                });
            }
            Some("filled_polygon") => {
                ensure_polygon_capacity(&result, limits)?;
                let item_children =
                    direct_children(source, item, limits.max_object_children, limits)?;
                result.filled_polygons.push(PcbZoneFilledPolygon {
                    layer: optional_child_string(source, &item_children, "layer")?
                        .unwrap_or_default(),
                    island: filled_island(source, &item_children, limits)?,
                    points: polygon_points_from_children(
                        source,
                        &item_children,
                        limits,
                        &mut point_count,
                    )?
                    .0,
                    source_range: item.range.clone(),
                });
            }
            _ => {}
        }
    }
    Ok(result)
}

fn ensure_polygon_capacity(result: &ZoneCollections, limits: PcbLimits) -> Result<(), Error> {
    if result
        .polygons
        .len()
        .saturating_add(result.filled_polygons.len())
        >= limits.max_zone_polygons
    {
        Err(Error::at(
            ErrorPhase::Tree,
            ErrorKind::ResourceLimit,
            "PCB zone polygons exceed max_zone_polygons",
            Position::START,
        ))
    } else {
        Ok(())
    }
}

fn filled_island(source: &str, children: &[FormSpan], limits: PcbLimits) -> Result<bool, Error> {
    let rows = children
        .iter()
        .filter(|row| row.head.as_deref() == Some("island"))
        .collect::<Vec<_>>();
    let Some(row) = rows.first() else {
        return Ok(false);
    };
    if rows.len() != 1
        || !direct_children(source, row, limits.max_object_children, limits)?.is_empty()
    {
        return Err(source_error(
            "Repeated or nested island forms are unqualified",
            row.start,
        ));
    }
    let head = Lexer::new(row.text(source)?).nth(1).transpose()?;
    if !head.is_some_and(|token| token.kind == TokenKind::Atom) {
        return Err(source_error("Expected island atom", row.start));
    }
    match bounded_scalar_values(source, row, limits.max_object_children)?.as_slice() {
        [] => Ok(true),
        [value] if value.kind == TokenKind::Atom => match value.lexeme {
            "yes" | "true" => Ok(true),
            "no" | "false" => Ok(false),
            _ => Err(source_error(
                "Expected island yes/no/true/false atom",
                row.start,
            )),
        },
        _ => Err(source_error(
            "Expected one island boolean atom or bare form",
            row.start,
        )),
    }
}

fn keepout_from_children(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<Option<PcbZoneKeepout>, Error> {
    let declarations = children
        .iter()
        .filter(|field| field.head.as_deref() == Some("keepout"))
        .collect::<Vec<_>>();
    if declarations.is_empty() {
        return Ok(None);
    }
    let mut result = PcbZoneKeepout {
        tracks: "not_allowed".into(),
        vias: "not_allowed".into(),
        pads: "allowed".into(),
        copperpour: "not_allowed".into(),
        footprints: "allowed".into(),
        has_tracks: false,
        has_vias: false,
        has_pads: false,
        has_copperpour: false,
        has_footprints: false,
    };
    // Pinned parseZONE updates every restriction in authored order and resets
    // the two newer omitted defaults at each keepout stanza.
    for declaration in declarations {
        if !scalar_values(source, declaration)?.is_empty() {
            return Err(source_error(
                "Expected keepout restriction child",
                declaration.start,
            ));
        }
        result.pads = "allowed".into();
        result.footprints = "allowed".into();
        result.has_pads = false;
        result.has_footprints = false;
        for field in direct_children(source, declaration, limits.max_object_children, limits)? {
            let atoms = bounded_scalar_values(source, &field, limits.max_object_children)?;
            let head = Lexer::new(field.text(source)?).nth(1).transpose()?;
            if !head.is_some_and(|token| token.kind == TokenKind::Atom)
                || !direct_children(source, &field, limits.max_object_children, limits)?.is_empty()
            {
                return Err(source_error(
                    "Expected keepout restriction atom",
                    field.start,
                ));
            }
            let [value] = atoms.as_slice() else {
                return Err(source_error(
                    "Expected one keepout allowed/not_allowed atom",
                    field.start,
                ));
            };
            if value.kind != TokenKind::Atom || !matches!(value.lexeme, "allowed" | "not_allowed") {
                return Err(source_error(
                    "Expected keepout allowed/not_allowed atom",
                    field.start,
                ));
            }
            let (target, present) = match field.head.as_deref() {
                Some("tracks") => (&mut result.tracks, &mut result.has_tracks),
                Some("vias") => (&mut result.vias, &mut result.has_vias),
                Some("pads") => (&mut result.pads, &mut result.has_pads),
                Some("copperpour") => (&mut result.copperpour, &mut result.has_copperpour),
                Some("footprints") => (&mut result.footprints, &mut result.has_footprints),
                _ => return Err(source_error("Unknown keepout restriction", field.start)),
            };
            *target = value.lexeme.to_owned();
            *present = true;
        }
    }
    Ok(Some(result))
}

fn placement_from_children(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<Option<PcbZonePlacement>, Error> {
    let mut placements = children
        .iter()
        .filter(|field| field.head.as_deref() == Some("placement"));
    let Some(placement) = placements.next() else {
        return Ok(None);
    };
    if placements.next().is_some() {
        return Err(source_error(
            "Repeated placement stanzas require ordered interpretation",
            placement.start,
        ));
    }
    if !scalar_values(source, placement)?.is_empty() {
        return Err(source_error("Expected placement child", placement.start));
    }
    let values = direct_children(source, placement, limits.max_object_children, limits)?;
    let mut source_type = PcbZonePlacementSource::SheetName;
    let mut source_value = String::new();
    let mut has_enabled = false;
    let mut enabled_value = false;
    let mut link: Option<PcbZonePlacementLink> = None;
    for field in values {
        if field.head.as_deref() == Some("link") {
            link = Some(placement_link_from_span(source, &field, limits)?);
            continue;
        }
        let atoms = bounded_scalar_values(source, &field, limits.max_object_children)?;
        let head = Lexer::new(field.text(source)?).nth(1).transpose()?;
        if !head.is_some_and(|token| token.kind == TokenKind::Atom)
            || !direct_children(source, &field, limits.max_object_children, limits)?.is_empty()
        {
            return Err(source_error("Expected placement scalar child", field.start));
        }
        let [value] = atoms.as_slice() else {
            return Err(source_error("Expected one placement value", field.start));
        };
        match field.head.as_deref() {
            Some("enabled") => {
                if value.kind != TokenKind::Atom {
                    return Err(source_error("Expected enabled yes/no atom", field.start));
                }
                enabled_value = match value.lexeme {
                    "yes" => true,
                    "no" => false,
                    _ => return Err(source_error("Expected enabled yes/no atom", field.start)),
                };
                has_enabled = true;
            }
            Some("sheetname" | "component_class" | "group") => {
                if !matches!(value.kind, TokenKind::QuotedString | TokenKind::Atom) {
                    return Err(source_error(
                        "Expected placement selector string",
                        field.start,
                    ));
                }
                source_type = match field.head.as_deref() {
                    Some("sheetname") => PcbZonePlacementSource::SheetName,
                    Some("component_class") => PcbZonePlacementSource::ComponentClass,
                    _ => PcbZonePlacementSource::Group,
                };
                source_value = token_string(value);
            }
            _ => return Err(source_error("Unknown placement child", field.start)),
        }
    }
    Ok(Some(PcbZonePlacement {
        enabled: enabled_value,
        has_enabled,
        source_type,
        source: source_value,
        link,
    }))
}

fn placement_link_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbZonePlacementLink, Error> {
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let uuid = required_string(header.first(), "Expected placement link UUID", span)?;
    let mut link = PcbZonePlacementLink {
        uuid,
        placement: None,
        routing: None,
        connected_routing: None,
        other_items: None,
        group_items: None,
        locked_items: None,
        anchor: None,
    };
    for child in direct_children(source, span, limits.max_object_children, limits)? {
        let Some(head) = child.head.as_deref() else {
            continue;
        };
        match head {
            "placement" => link.placement = Some(parse_yes_no_atom(source, &child)?),
            "routing" => link.routing = Some(parse_yes_no_atom(source, &child)?),
            "connected_routing" => {
                link.connected_routing = Some(parse_yes_no_atom(source, &child)?);
            }
            "other_items" => link.other_items = Some(parse_yes_no_atom(source, &child)?),
            "group_items" => link.group_items = Some(parse_yes_no_atom(source, &child)?),
            "locked_items" => link.locked_items = Some(parse_yes_no_atom(source, &child)?),
            "anchor" => link.anchor = first_string(source, &child)?,
            _ => {}
        }
    }
    Ok(link)
}

fn parse_yes_no_atom(source: &str, child: &FormSpan) -> Result<bool, Error> {
    match first_string(source, child)?.as_deref() {
        Some("yes") => Ok(true),
        Some("no") => Ok(false),
        _ => Err(source_error(
            "Expected yes/no atom in placement link",
            child.start,
        )),
    }
}

fn layer_property_from_span(
    source: &str,
    property: &FormSpan,
    limits: PcbLimits,
) -> Result<Option<PcbZoneLayerProperty>, Error> {
    let children = direct_children(source, property, limits.max_object_children, limits)?;
    let Some(hatch) = child(&children, "hatch_position") else {
        return Ok(None);
    };
    let hatch_children = direct_children(source, hatch, limits.max_object_children, limits)?;
    let Some(xy) = child(&hatch_children, "xy") else {
        return Ok(None);
    };
    let values = bounded_scalar_values(source, xy, 2)?;
    if values.len() < 2 {
        return Ok(None);
    }
    Ok(Some(PcbZoneLayerProperty {
        layer: optional_child_string(source, &children, "layer")?.unwrap_or_default(),
        hatch_offset: PcbPoint {
            x: required_f64(values.first(), "Expected zone hatch x", xy)?,
            y: required_f64(values.get(1), "Expected zone hatch y", xy)?,
        },
        source_range: property.range.clone(),
    }))
}

fn polygon_points(
    source: &str,
    polygon: &FormSpan,
    limits: PcbLimits,
    total: &mut usize,
) -> Result<(Vec<PcbPoint>, Vec<PcbPolygonPoint>), Error> {
    let children = direct_children(source, polygon, limits.max_object_children, limits)?;
    polygon_points_from_children(source, &children, limits, total)
}

/// A contour's vertices (an arc as its start, mid and end) and its authored
/// elements, arcs as stored.
fn polygon_points_from_children(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
    total: &mut usize,
) -> Result<(Vec<PcbPoint>, Vec<PcbPolygonPoint>), Error> {
    let Some(points) = child(children, "pts") else {
        return Ok((Vec::new(), Vec::new()));
    };
    let remaining = limits.max_zone_points.saturating_sub(*total);
    let point_spans = direct_children(source, points, remaining, limits).map_err(|error| {
        if error.kind == ErrorKind::ResourceLimit {
            Error::at(
                ErrorPhase::Tree,
                ErrorKind::ResourceLimit,
                "PCB zone points exceed max_zone_points",
                error.position.unwrap_or(Position::START),
            )
        } else {
            error
        }
    })?;
    let mut decoded = Vec::with_capacity(point_spans.len());
    let mut elements = Vec::with_capacity(point_spans.len());
    for point in point_spans {
        match point.head.as_deref() {
            Some("xy") => {
                let values = bounded_scalar_values(source, &point, 2)?;
                let xy = PcbPoint {
                    x: required_f64(values.first(), "Expected zone point x", &point)?,
                    y: required_f64(values.get(1), "Expected zone point y", &point)?,
                };
                decoded.push(xy);
                elements.push(PcbPolygonPoint::Xy(xy));
            }
            Some("arc") => {
                let fields = direct_children(source, &point, limits.max_object_children, limits)?;
                let start = required_point(source, &fields, "start", &point)?;
                let mid = required_point(source, &fields, "mid", &point)?;
                let end = required_point(source, &fields, "end", &point)?;
                decoded.extend([start, mid, end]);
                elements.push(PcbPolygonPoint::Arc { start, mid, end });
            }
            _ => {
                return Err(source_error(
                    "Expected zone polygon xy or arc element",
                    point.start,
                ));
            }
        }
    }
    *total += decoded.len();
    if *total > limits.max_zone_points {
        return Err(Error::at(
            ErrorPhase::Tree,
            ErrorKind::ResourceLimit,
            "PCB zone points exceed max_zone_points",
            points.start,
        ));
    }
    Ok((decoded, elements))
}
