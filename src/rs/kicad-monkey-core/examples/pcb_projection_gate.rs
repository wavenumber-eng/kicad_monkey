//! Native JSON summary used by Rack to compare the Rust PCB view to Python.

use kicad_monkey_core::{
    Error, PcbCounts, PcbDocument, PcbFamily, PcbGraphicKind, PcbHoleOwner, PcbLimits,
    PcbProfileOwner, PcbSelection, PcbVia, PcbView,
};
use serde_json::{Value, json};
use std::env;
use std::fs::File;
use std::process::ExitCode;

fn summarize(path: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let document = PcbDocument::from_reader(File::open(path)?, PcbLimits::default())?;
    let mut round_trip = Vec::new();
    document.write_to(&mut round_trip)?;
    if round_trip != document.source().as_bytes() {
        return Err("owned PCB write changed unedited source".into());
    }
    let source = document.source();
    let view = document.view()?;
    force_decode(&view)?;
    verify_selective_equivalence(&document, &view)?;
    let mut summary = json!({
        "path": path,
        "source_bytes": source.len(),
        "counts": count_summary(view.counts()),
    });
    let object = summary.as_object_mut().expect("summary is an object");
    object.extend(
        native_summary(&view)?
            .as_object()
            .expect("native summary")
            .clone(),
    );
    object.extend(
        extended_summary(&view)?
            .as_object()
            .expect("extended summary")
            .clone(),
    );
    object.extend(
        zone_summary(&view)?
            .as_object()
            .expect("zone summary")
            .clone(),
    );
    object.extend(
        physical_summary(&view)?
            .as_object()
            .expect("physical summary")
            .clone(),
    );
    Ok(summary)
}

fn verify_selective_equivalence(
    document: &PcbDocument,
    full: &PcbView<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let pads = document.view_selected(PcbSelection::only(PcbFamily::Pads))?;
    require_same("pads", pads.pads(), full.pads())?;
    require_hidden_dependency("pad nets", pads.nets().next())?;
    require_hidden_dependency("pad footprints", pads.footprints().next())?;

    let footprint_properties =
        document.view_selected(PcbSelection::only(PcbFamily::FootprintProperties))?;
    require_same(
        "footprint properties",
        footprint_properties.footprint_properties(),
        full.footprint_properties(),
    )?;
    require_hidden_dependency(
        "property footprints",
        footprint_properties.footprints().next(),
    )?;

    let footprint_graphics =
        document.view_selected(PcbSelection::only(PcbFamily::FootprintGraphics))?;
    require_same(
        "footprint graphics",
        footprint_graphics.footprint_graphics(),
        full.footprint_graphics(),
    )?;
    require_hidden_dependency("graphic footprints", footprint_graphics.footprints().next())?;

    let zones = document.view_selected(PcbSelection::only(PcbFamily::Zones))?;
    require_same("zones", zones.zones(), full.zones())?;
    require_hidden_dependency("zone nets", zones.nets().next())?;

    let holes = document.view_selected(PcbSelection::only(PcbFamily::Holes))?;
    require_same("holes", holes.holes(), full.holes())?;
    require_hidden_dependency("hole pads", holes.pads().next())?;
    require_hidden_dependency("hole vias", holes.vias().next())?;

    let profile = document.view_selected(PcbSelection::only(PcbFamily::Profile))?;
    require_same(
        "profile primitives",
        profile.profile_primitives(),
        full.profile_primitives(),
    )?;
    require_hidden_dependency("profile graphics", profile.graphics().next())?;
    require_hidden_dependency("profile footprints", profile.footprints().next())?;

    let transforms = document.view_selected(PcbSelection::only(PcbFamily::FootprintTransforms))?;
    require_same(
        "footprint transforms",
        transforms.footprint_transforms(),
        full.footprint_transforms(),
    )?;
    require_hidden_dependency("transform footprints", transforms.footprints().next())?;
    Ok(())
}

fn require_same<T: PartialEq>(
    label: &str,
    mut selected: impl Iterator<Item = Result<T, Error>>,
    mut full: impl Iterator<Item = Result<T, Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut index = 0usize;
    loop {
        match (selected.next(), full.next()) {
            (Some(selected), Some(full)) => {
                if selected? != full? {
                    return Err(std::io::Error::other(format!(
                        "selective {label} diverged from full view at item {index}"
                    ))
                    .into());
                }
                index += 1;
            }
            (None, None) => return Ok(()),
            _ => {
                return Err(std::io::Error::other(format!(
                    "selective {label} diverged from full view at item {index}"
                ))
                .into());
            }
        }
    }
}

fn require_hidden_dependency<T>(
    label: &str,
    item: Option<Result<T, Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    if item.is_some() {
        return Err(std::io::Error::other(format!(
            "selective view exposed internal {label} dependency"
        ))
        .into());
    }
    Ok(())
}

fn force_decode(view: &PcbView<'_>) -> Result<(), kicad_monkey_core::Error> {
    view.layers().collect::<Result<Vec<_>, _>>()?;
    view.nets().collect::<Result<Vec<_>, _>>()?;
    view.properties().collect::<Result<Vec<_>, _>>()?;
    view.footprints().collect::<Result<Vec<_>, _>>()?;
    view.footprint_properties().collect::<Result<Vec<_>, _>>()?;
    view.footprint_graphics().collect::<Result<Vec<_>, _>>()?;
    view.footprint_texts().collect::<Result<Vec<_>, _>>()?;
    view.footprint_text_boxes().collect::<Result<Vec<_>, _>>()?;
    view.pads().collect::<Result<Vec<_>, _>>()?;
    view.models().collect::<Result<Vec<_>, _>>()?;
    view.segments().collect::<Result<Vec<_>, _>>()?;
    view.vias().collect::<Result<Vec<_>, _>>()?;
    view.graphics().collect::<Result<Vec<_>, _>>()?;
    view.arcs().collect::<Result<Vec<_>, _>>()?;
    view.dimensions().collect::<Result<Vec<_>, _>>()?;
    view.groups().collect::<Result<Vec<_>, _>>()?;
    view.generated_items().collect::<Result<Vec<_>, _>>()?;
    view.embedded_files().collect::<Result<Vec<_>, _>>()?;
    view.variants().collect::<Result<Vec<_>, _>>()?;
    view.images().collect::<Result<Vec<_>, _>>()?;
    view.barcodes().collect::<Result<Vec<_>, _>>()?;
    view.tables().collect::<Result<Vec<_>, _>>()?;
    view.table_cells().collect::<Result<Vec<_>, _>>()?;
    view.paper()?;
    view.title_block()?;
    Ok(())
}

fn physical_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    let transforms = view.footprint_transforms().collect::<Result<Vec<_>, _>>()?;
    let holes = view.holes().collect::<Result<Vec<_>, _>>()?;
    let profile = view.profile_primitives().collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "physical_metrics": {
            "footprint_transforms": transforms.len(),
            "holes": holes.len(),
            "pad_holes": holes.iter().filter(|hole| hole.owner == PcbHoleOwner::Pad).count(),
            "via_holes": holes.iter().filter(|hole| hole.owner == PcbHoleOwner::Via).count(),
            "profile_primitives": profile.len(),
            "board_profile": profile.iter()
                .filter(|primitive| primitive.owner == PcbProfileOwner::Board).count(),
            "footprint_profile": profile.iter()
                .filter(|primitive| matches!(primitive.owner, PcbProfileOwner::Footprint { .. }))
                .count(),
        },
        "first_footprint_transform": transforms.first().map(|transform| json!({
            "footprint_index": transform.footprint_index,
            "x": transform.x, "y": transform.y, "angle": transform.angle,
            "layer": transform.layer, "locked": transform.locked,
            "path": transform.path, "sheet_name": transform.sheet_name,
            "sheet_file": transform.sheet_file, "uuid": transform.uuid,
        })),
        "first_hole": holes.first().map(|hole| json!({
            "owner": hole.owner.as_str(), "owner_index": hole.owner_index,
            "footprint_index": hole.footprint_index,
            "center": [hole.center.x, hole.center.y],
            "offset": [hole.offset.x, hole.offset.y],
            "shape": hole.shape.as_str(), "width": hole.width, "height": hole.height,
            "angle": hole.angle, "plated": hole.plated, "layers": hole.layers,
            "uuid": hole.uuid,
        })),
    }))
}

fn native_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    let graphics = view.graphics().collect::<Result<Vec<_>, _>>()?;
    let footprint = view.footprints().next().transpose()?;
    let footprint_property = view.footprint_properties().next().transpose()?;
    let footprint_graphic = view.footprint_graphics().next().transpose()?;
    let model = view.models().next().transpose()?;
    let segment = view.segments().next().transpose()?;
    let vias = view.vias().collect::<Result<Vec<_>, _>>()?;
    let via = vias.first();
    let arc = view.arcs().next().transpose()?;
    let dimension = view.dimensions().next().transpose()?;
    let group = view.groups().next().transpose()?;
    let generated = view.generated_items().next().transpose()?;
    let embedded_file = view.embedded_files().next().transpose()?;
    Ok(json!({
        "first_footprint": footprint.map(|item| json!({
            "library_link": item.library_link, "reference": item.reference,
            "value": item.value, "layer": item.layer,
            "description": item.description, "tags": item.tags,
            "attributes": item.attributes, "locked": item.locked,
            "embedded_fonts": item.embedded_fonts,
            "duplicate_pad_numbers_are_jumpers": item.duplicate_pad_numbers_are_jumpers,
            "solder_mask_margin": item.solder_mask_margin,
            "solder_paste_margin": item.solder_paste_margin,
            "solder_paste_margin_ratio": item.solder_paste_margin_ratio,
            "clearance": item.clearance, "zone_connect": item.zone_connect,
            "property_count": item.property_count, "graphic_count": item.graphic_count,
            "text_count": item.text_count, "text_box_count": item.text_box_count,
        })),
        "first_footprint_property": footprint_property.map(|item| json!({
            "footprint_index": item.footprint_index,
            "name": item.name, "value": item.value,
            "at_x": item.at.x, "at_y": item.at.y, "angle": item.angle,
            "layer": item.layer, "hidden": item.hidden, "unlocked": item.unlocked,
            "graphical": item.graphical, "uuid": item.uuid,
        })),
        "first_footprint_graphic": footprint_graphic.map(|item| json!({
            "footprint_index": item.footprint_index,
            "kind": graphic_kind_name(item.graphic.kind),
            "layer": item.graphic.layer,
            "stroke_width": item.graphic.stroke_width,
            "stroke_kind": item.graphic.stroke_kind,
            "fill": item.graphic.fill,
            "point_count": item.graphic.points.len(),
            "uuid": item.graphic.uuid,
        })),
        "first_footprint_text": footprint_text_summary(view)?,
        "first_footprint_text_box": footprint_text_box_summary(view)?,
        "first_pad": first_pad_summary(view)?,
        "first_custom_pad": first_custom_pad_summary(view)?,
        "first_model": model.map(|item| json!({
            "path": item.path, "offset": item.offset, "scale": item.scale, "rotate": item.rotate,
        })),
        "first_segment": segment.map(|item| json!({
            "start_x": item.start_x, "end_x": item.end_x,
            "net": {"ordinal": item.net.ordinal, "name": item.net.name},
        })),
        "first_via": first_via_summary(via),
        "via_unused_layer_policies": via_unused_layer_policy_summary(&vias),
        "first_graphic": graphics.first().map(|item| json!({
            "kind": graphic_kind_name(item.kind), "text": item.text, "layer": item.layer,
        })),
        "first_arc": arc.map(|item| json!({
            "start_x": item.start.x, "mid_x": item.mid.x, "end_x": item.end.x,
            "net": {"ordinal": item.net.ordinal, "name": item.net.name},
        })),
        "first_dimension": dimension.map(|item| json!({
            "kind": item.kind, "layer": item.layer,
            "point_count": item.points.len(), "uuid": item.uuid,
        })),
        "first_group": group.map(|item| json!({
            "name": item.name, "uuid": item.uuid, "member_count": item.members.len(),
        })),
        "first_generated": generated.map(|item| json!({
            "kind": item.kind, "name": item.name, "uuid": item.uuid,
            "member_count": item.members.len(),
        })),
        "first_embedded_file": embedded_file.map(|item| json!({
            "name": item.name, "file_type": item.file_type, "checksum": item.checksum,
            "encoded_data_bytes": item.encoded_data_bytes,
        })),
    }))
}

fn first_via_summary(via: Option<&PcbVia>) -> Option<Value> {
    via.map(|item| {
        json!({
            "at_x": item.at_x, "at_y": item.at_y,
            "size": item.size, "drill": item.drill, "layers": item.layers,
            "free": item.free, "via_type": item.via_type, "uuid": item.uuid,
            "tenting": front_back_optional_bool_summary(item.tenting.as_ref()),
            "covering": front_back_optional_bool_summary(item.covering.as_ref()),
            "plugging": front_back_optional_bool_summary(item.plugging.as_ref()),
            "capping": item.capping, "filling": item.filling,
            "remove_unused_layers": item.remove_unused_layers,
            "keep_end_layers": item.keep_end_layers,
            "start_end_only": item.start_end_only,
            "net": {"ordinal": item.net.ordinal, "name": item.net.name},
            "backdrill": drill_properties_summary(item.backdrill.as_ref()),
            "tertiary_drill": drill_properties_summary(item.tertiary_drill.as_ref()),
            "front_post_machining": post_machining_summary(item.front_post_machining.as_ref()),
            "back_post_machining": post_machining_summary(item.back_post_machining.as_ref()),
            "zone_layer_connections": zone_layer_connections_summary(
                item.zone_layer_connections.as_ref()
            ),
        })
    })
}

fn via_unused_layer_policy_summary(vias: &[PcbVia]) -> Vec<Value> {
    vias.iter()
        .filter(|item| {
            item.remove_unused_layers.is_some()
                || item.keep_end_layers.is_some()
                || item.start_end_only.is_some()
        })
        .map(|item| {
            json!({
                "uuid": item.uuid,
                "remove_unused_layers": item.remove_unused_layers,
                "keep_end_layers": item.keep_end_layers,
                "start_end_only": item.start_end_only,
            })
        })
        .collect()
}

fn first_pad_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    Ok(view.pads().next().transpose()?.map_or(Value::Null, |item| {
        json!({
            "number": item.number, "kind": item.kind, "shape": item.shape,
            "at_x": item.at_x, "at_y": item.at_y, "size_x": item.size_x,
            "size_y": item.size_y, "layers": item.layers,
            "net": {"ordinal": item.net.ordinal, "name": item.net.name},
            "pin_function": item.pin_function, "pin_type": item.pin_type,
            "die_length": item.die_length,
            "rect_delta": [item.rect_delta_x, item.rect_delta_y],
            "roundrect_rratio": item.roundrect_rratio,
            "chamfer_ratio": item.chamfer_ratio, "chamfer_corners": item.chamfer_corners,
            "solder_mask_margin": item.solder_mask_margin,
            "solder_paste_margin": item.solder_paste_margin,
            "solder_paste_margin_ratio": item.solder_paste_margin_ratio,
            "clearance": item.clearance,
            "thermal_bridge_width": item.thermal_bridge_width,
            "thermal_bridge_angle": item.thermal_bridge_angle,
            "thermal_gap": item.thermal_gap, "zone_connect": item.zone_connect,
            "remove_unused_layers": item.remove_unused_layers,
            "keep_end_layers": item.keep_end_layers,
            "teardrops": teardrop_summary(item.teardrops.as_ref()),
            "backdrill": drill_properties_summary(item.backdrill.as_ref()),
            "tertiary_drill": drill_properties_summary(item.tertiary_drill.as_ref()),
            "front_post_machining": post_machining_summary(item.front_post_machining.as_ref()),
            "back_post_machining": post_machining_summary(item.back_post_machining.as_ref()),
            "zone_layer_connections": zone_layer_connections_summary(
                item.zone_layer_connections.as_ref()
            ),
        })
    }))
}

fn drill_properties_summary(value: Option<&kicad_monkey_core::PcbDrillProperties>) -> Value {
    value.map_or(Value::Null, |value| {
        json!({
            "size": value.size,
            "layers": [value.layers.start, value.layers.end],
        })
    })
}

fn front_back_optional_bool_summary(
    value: Option<&kicad_monkey_core::PcbFrontBackOptionalBool>,
) -> Value {
    value.map_or(Value::Null, |value| {
        json!({
            "front": value.front, "back": value.back,
        })
    })
}

fn post_machining_summary(value: Option<&kicad_monkey_core::PcbPostMachiningProperties>) -> Value {
    value.map_or(Value::Null, |value| {
        json!({
            "mode": value.mode, "size": value.size,
            "depth": value.depth, "angle": value.angle,
        })
    })
}

fn zone_layer_connections_summary(
    value: Option<&kicad_monkey_core::PcbZoneLayerConnections>,
) -> Value {
    value.map_or(Value::Null, |value| json!(value.forced_layers))
}

fn teardrop_summary(value: Option<&kicad_monkey_core::PcbTeardropParameters>) -> Value {
    value.map_or(Value::Null, |value| {
        json!({
            "best_length_ratio": value.best_length_ratio,
            "max_length": value.max_length,
            "best_width_ratio": value.best_width_ratio,
            "max_width": value.max_width,
            "curved_edges": value.curved_edges,
            "filter_ratio": value.filter_ratio,
            "enabled": value.enabled,
            "allow_two_segments": value.allow_two_segments,
            "prefer_zone_connections": value.prefer_zone_connections,
        })
    })
}

fn first_custom_pad_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    for pad in view.pads() {
        let pad = pad?;
        if pad.shape != "custom" {
            continue;
        }
        return Ok(json!({
            "number": pad.number,
            "options": pad.custom_options.map(|options| json!({
                "clearance": options.clearance, "anchor": options.anchor,
            })),
            "primitives": pad.custom_primitives.into_iter().map(|primitive| json!({
                "kind": primitive.kind,
                "points": primitive.points.into_iter()
                    .map(|point| [point.x, point.y]).collect::<Vec<_>>(),
                "width": primitive.width, "fill": primitive.fill,
            })).collect::<Vec<_>>(),
        }));
    }
    Ok(Value::Null)
}

fn footprint_text_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    Ok(view
        .footprint_texts()
        .next()
        .transpose()?
        .map_or(Value::Null, |item| {
            json!({
                "footprint_index": item.footprint_index,
                "kind": item.kind, "text": item.text,
                "at": [item.at.x, item.at.y, item.angle],
                "layer": item.layer, "knockout": item.knockout,
                "hidden": item.hidden, "uuid": item.uuid,
                "font_face": item.effects.font.face,
                "font_size": [item.effects.font.size_x, item.effects.font.size_y],
                "font_thickness": item.effects.font.thickness,
                "font_bold": item.effects.font.bold, "font_italic": item.effects.font.italic,
                "line_spacing": item.effects.font.line_spacing,
                "justify": item.effects.justify, "href": item.effects.href,
                "has_render_cache": item.render_cache_range.is_some(),
            })
        }))
}

fn footprint_text_box_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    Ok(view
        .footprint_text_boxes()
        .next()
        .transpose()?
        .map_or(Value::Null, |item| {
            json!({
                "footprint_index": item.footprint_index, "text": item.text,
                "start": [item.start.x, item.start.y], "end": [item.end.x, item.end.y],
                "margins": item.margins, "angle": item.angle,
                "polygon_points": item.polygon_points.iter()
                    .map(|point| [point.x, point.y]).collect::<Vec<_>>(),
                "layer": item.layer, "locked": item.locked,
                "font_size": item.effects.as_ref()
                    .map(|effects| [effects.font.size_x, effects.font.size_y]),
                "stroke_width": item.stroke_width, "stroke_kind": item.stroke_kind,
                "border": item.border, "knockout": item.knockout, "uuid": item.uuid,
                "has_render_cache": item.render_cache_range.is_some(),
            })
        }))
}

fn extended_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    let metadata = view.metadata()?;
    let setup = view.setup()?;
    let variant = view.variants().next().transpose()?;
    let image = view.images().next().transpose()?;
    let barcode = view.barcodes().next().transpose()?;
    let table = view.tables().next().transpose()?;
    let table_cell = view.table_cells().next().transpose()?;
    Ok(json!({
        "metadata": {
            "version": metadata.version,
            "generator": metadata.generator,
            "generator_version": metadata.generator_version,
            "paper": metadata.paper,
            "thickness": metadata.thickness,
            "legacy_teardrops": metadata.legacy_teardrops,
            "embedded_fonts": metadata.embedded_fonts,
            "pad_to_mask_clearance": metadata.pad_to_mask_clearance,
            "pad_to_paste_clearance": metadata.pad_to_paste_clearance,
            "pad_to_paste_clearance_ratio": metadata.pad_to_paste_clearance_ratio,
        },
        "document_metadata": document_metadata_summary(view)?,
        "setup": setup.map(|item| json!({
            "aux_axis_origin": [item.aux_axis_origin.x, item.aux_axis_origin.y],
            "stackup": item.stackup.map(|stackup| json!({
                "layer_count": stackup.layers.len(),
                "copper_finish": stackup.copper_finish,
                "dielectric_constraints": stackup.dielectric_constraints,
                "edge_connector": stackup.edge_connector,
                "edge_plating": stackup.edge_plating,
                "first_layer": stackup.layers.first().map(|layer| json!({
                    "name": layer.name, "type_name": layer.type_name,
                    "thickness": layer.thickness,
                    "thickness_locked": layer.thickness_locked,
                    "material": layer.material, "epsilon_r": layer.epsilon_r,
                    "loss_tangent": layer.loss_tangent, "color": layer.color,
                })),
            })),
        })),
        "first_variant": variant.map(|item| json!({
            "name": item.name,
            "description": item.description,
        })),
        "first_image": image.map(|item| json!({
            "at_x": item.at.x,
            "at_y": item.at.y,
            "scale": item.scale,
            "layer": item.layer,
            "locked": item.locked,
            "encoded_data_bytes": item.encoded_data_bytes,
            "uuid": item.uuid,
        })),
        "first_barcode": barcode.map(|item| json!({
            "at_x": item.at.x,
            "at_y": item.at.y,
            "angle": item.angle,
            "layer": item.layer,
            "width": item.width,
            "height": item.height,
            "text": item.text,
            "text_height": item.text_height,
            "kind": item.kind,
            "ecc_level": item.ecc_level,
            "locked": item.locked,
            "show_text": item.show_text,
            "knockout": item.knockout,
            "margin_x": item.margins.x,
            "margin_y": item.margins.y,
            "uuid": item.uuid,
        })),
        "first_table": table.map(|item| json!({
            "column_count": item.column_count,
            "layer": item.layer,
            "border_external": item.border_external,
            "border_header": item.border_header,
            "separator_rows": item.separator_rows,
            "separator_columns": item.separator_columns,
            "column_widths": item.column_widths,
            "row_heights": item.row_heights,
            "cell_count": item.cell_count,
            "uuid": item.uuid,
        })),
        "first_table_cell": table_cell.map(|item| json!({
            "table_index": item.table_index,
            "text": item.text,
            "start_x": item.start.x,
            "start_y": item.start.y,
            "end_x": item.end.x,
            "end_y": item.end.y,
            "margins": item.margins,
            "column_span": item.column_span,
            "row_span": item.row_span,
            "angle": item.angle,
            "layer": item.layer,
            "locked": item.locked,
            "uuid": item.uuid,
        })),
    }))
}

fn document_metadata_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    let paper = view.paper()?;
    let title_block = view.title_block()?;
    Ok(json!({
        "paper": {
            "size": paper.size,
            "width": paper.width,
            "height": paper.height,
            "portrait": paper.portrait,
        },
        "title_block": title_block.map(|item| json!({
            "title": item.title,
            "date": item.date,
            "revision": item.revision,
            "company": item.company,
            "comments": item.comments,
        })),
    }))
}

fn zone_summary(view: &PcbView<'_>) -> Result<Value, kicad_monkey_core::Error> {
    let zones = view.zones().collect::<Result<Vec<_>, _>>()?;
    let authored_polygons = zones.iter().map(|zone| zone.polygons.len()).sum::<usize>();
    let filled_polygons = zones
        .iter()
        .map(|zone| zone.filled_polygons.len())
        .sum::<usize>();
    let authored_points = zones
        .iter()
        .flat_map(|zone| &zone.polygons)
        .map(|polygon| polygon.points.len())
        .sum::<usize>();
    let filled_points = zones
        .iter()
        .flat_map(|zone| &zone.filled_polygons)
        .map(|polygon| polygon.points.len())
        .sum::<usize>();
    Ok(json!({
        "zone_metrics": {
            "authored_polygons": authored_polygons,
            "filled_polygons": filled_polygons,
            "authored_points": authored_points,
            "filled_points": filled_points,
            "keepouts": zones.iter().filter(|zone| zone.keepout.is_some()).count(),
            "placements": zones.iter().filter(|zone| zone.placement.is_some()).count(),
            "layer_properties": zones.iter().map(|zone| zone.layer_properties.len()).sum::<usize>(),
        },
        "first_zone": zones.first().map(|zone| json!({
            "net": {"ordinal": zone.net.ordinal, "name": zone.net.name},
            "has_explicit_net_name": zone.has_explicit_net_name,
            "layers": zone.layers,
            "layers_plural": zone.layers_plural,
            "locked": zone.locked,
            "uuid": zone.uuid,
            "name": zone.name,
            "hatch_style": zone.hatch_style,
            "hatch_pitch": zone.hatch_pitch,
            "priority": zone.priority,
            "connect_pads_clearance": zone.connect_pads_clearance,
            "min_thickness": zone.min_thickness,
            "filled_areas_thickness": zone.filled_areas_thickness,
            "fill_enabled": zone.fill_enabled,
            "thermal_gap": zone.thermal_gap,
            "thermal_bridge_width": zone.thermal_bridge_width,
            "island_removal_mode": zone.island_removal_mode,
            "island_area_min": zone.island_area_min,
            "keepout": zone.keepout.as_ref().map(|keepout| json!({
                "tracks": keepout.tracks, "vias": keepout.vias, "pads": keepout.pads,
                "copperpour": keepout.copperpour, "footprints": keepout.footprints,
            })),
            "placement": zone.placement.as_ref().map(|placement| json!({
                "enabled": placement.enabled,
                "source_type": placement.source_type.as_str(),
                "source": placement.source,
            })),
            "first_layer_property": zone.layer_properties.first().map(|property| json!({
                "layer": property.layer,
                "hatch_offset": [property.hatch_offset.x, property.hatch_offset.y],
            })),
            "first_authored_points": zone.polygons.first().map(|polygon| polygon.points
                .iter().map(|point| [point.x, point.y]).collect::<Vec<_>>()),
            "first_filled": zone.filled_polygons.first().map(|polygon| json!({
                "layer": polygon.layer,
                "island": polygon.island,
                "points": polygon.points.iter().map(|point| [point.x, point.y]).collect::<Vec<_>>(),
            })),
        })),
    }))
}

fn count_summary(counts: PcbCounts) -> Value {
    json!({
        "layers": counts.layers,
        "nets": counts.nets,
        "properties": counts.properties,
        "variants": counts.variants,
        "footprints": counts.footprints,
        "footprint_properties": counts.footprint_properties,
        "pads": counts.pads,
        "models": counts.models,
        "footprint_graphics": counts.footprint_graphics,
        "footprint_texts": counts.footprint_texts,
        "footprint_text_boxes": counts.footprint_text_boxes,
        "segments": counts.segments,
        "vias": counts.vias,
        "zones": counts.zones,
        "gr_texts": counts.gr_texts,
        "gr_lines": counts.gr_lines,
        "gr_rects": counts.gr_rects,
        "gr_arcs": counts.gr_arcs,
        "gr_circles": counts.gr_circles,
        "gr_polys": counts.gr_polys,
        "gr_curves": counts.gr_curves,
        "gr_text_boxes": counts.gr_text_boxes,
        "images": counts.images,
        "barcodes": counts.barcodes,
        "tables": counts.tables,
        "table_cells": counts.table_cells,
        "arcs": counts.arcs,
        "dimensions": counts.dimensions,
        "groups": counts.groups,
        "generated_items": counts.generated_items,
        "embedded_files": counts.embedded_files,
    })
}

fn graphic_kind_name(kind: PcbGraphicKind) -> &'static str {
    match kind {
        PcbGraphicKind::Text => "gr_text",
        PcbGraphicKind::Line => "gr_line",
        PcbGraphicKind::Rect => "gr_rect",
        PcbGraphicKind::Arc => "gr_arc",
        PcbGraphicKind::Circle => "gr_circle",
        PcbGraphicKind::Ellipse => "gr_ellipse",
        PcbGraphicKind::EllipseArc => "gr_ellipse_arc",
        PcbGraphicKind::Poly => "gr_poly",
        PcbGraphicKind::Curve => "gr_curve",
        PcbGraphicKind::TextBox => "gr_text_box",
    }
}

fn main() -> ExitCode {
    let paths: Vec<_> = env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: pcb_projection_gate <board.kicad_pcb> [...]");
        return ExitCode::FAILURE;
    }
    let summaries = paths
        .iter()
        .map(|path| summarize(path))
        .collect::<Result<Vec<_>, _>>();
    match summaries {
        Ok(values) => match serde_json::to_string(&values) {
            Ok(output) => {
                println!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("failed to serialize summaries: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("PCB projection failed: {error}");
            ExitCode::FAILURE
        }
    }
}
