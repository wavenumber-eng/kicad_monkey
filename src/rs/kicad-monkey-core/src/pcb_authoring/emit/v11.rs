//! KiCad 11 (`20261031`) S-expression emitters for transforms, ellipses,
//! line endings, extruded 3D bodies, constraints, custom properties,
//! linked placement rule areas, and net chains.

use super::*;
use crate::line_ending::LineEnding;
use std::collections::BTreeMap;

pub(super) fn append_v11_occurrence(value: &AuthoredFootprintOccurrence, children: &mut Vec<Sexp>) {
    if value.locked {
        children.push(form("locked", [atom("yes")]));
    }
    children.push(form("layer", [quoted(&value.layer)]));
    children.push(form("uuid", [quoted(&value.uuid)]));
    let [sx, sy] = value.scale.unwrap_or([1.0, 1.0]);
    children.push(form(
        "transform",
        [
            point_form("translate", value.at),
            form("rotate", [float(value.angle_degrees)]),
            form("scale", [float(sx), float(sy)]),
        ],
    ));
    for (name, text) in [
        ("path", &value.placement_path),
        ("sheetname", &value.placement_sheet_name),
        ("sheetfile", &value.placement_sheet_file),
    ] {
        if let Some(text) = text {
            children.push(form(name, [quoted(text)]));
        }
    }
}

pub(super) fn append_line_endings(value: &AuthoredGraphic, children: &mut Vec<Sexp>) {
    if let Some(start) = &value.start_ending
        && let Some(sexp) = line_ending_form("start_shape", start)
    {
        children.push(sexp);
    }
    if let Some(end) = &value.end_ending
        && let Some(sexp) = line_ending_form("end_shape", end)
    {
        children.push(sexp);
    }
}

fn line_ending_form(head: &str, value: &LineEnding) -> Option<Sexp> {
    if !value.is_active() {
        return None;
    }
    let mut children = vec![atom(head), atom(value.style.as_token())];
    if let Some(length) = value.length_mm
        && length > 0.0
    {
        children.push(form("length", [float(length)]));
    }
    if let Some(width) = value.width_mm
        && width > 0.0
    {
        children.push(form("width", [float(width)]));
    }
    if let Some(stroke_width) = value.stroke_width_mm
        && stroke_width > 0.0
    {
        let kind = value.stroke_kind.as_deref().unwrap_or("solid");
        children.push(form(
            "stroke",
            [
                form("width", [float(stroke_width)]),
                form("type", [atom(kind)]),
            ],
        ));
    }
    Some(Sexp::List(children))
}

pub(super) fn ellipse_geometry(
    center: AuthoredPoint,
    major_radius_mm: f64,
    minor_radius_mm: f64,
    rotation_angle_degrees: f64,
) -> (&'static str, Vec<Sexp>) {
    (
        "ellipse",
        vec![
            point_form("center", center),
            form("major_radius", [float(major_radius_mm)]),
            form("minor_radius", [float(minor_radius_mm)]),
            form("rotation_angle", [float(rotation_angle_degrees)]),
        ],
    )
}

pub(super) fn ellipse_arc_geometry(
    center: AuthoredPoint,
    major_radius_mm: f64,
    minor_radius_mm: f64,
    rotation_angle_degrees: f64,
    start_angle_degrees: f64,
    end_angle_degrees: f64,
) -> (&'static str, Vec<Sexp>) {
    (
        "ellipse_arc",
        vec![
            point_form("center", center),
            form("major_radius", [float(major_radius_mm)]),
            form("minor_radius", [float(minor_radius_mm)]),
            form("rotation_angle", [float(rotation_angle_degrees)]),
            form("start_angle", [float(start_angle_degrees)]),
            form("end_angle", [float(end_angle_degrees)]),
        ],
    )
}

pub(super) fn extruded_model(value: &AuthoredExtrudedModel) -> Sexp {
    let layer_sexp = match &value.layer {
        AuthoredExtrudedLayer::Auto => form("layer", [atom("auto")]),
        AuthoredExtrudedLayer::PadBbox => form("layer", [atom("pad_bbox")]),
        AuthoredExtrudedLayer::Named(name) => form("layer", [quoted(name)]),
    };
    let color_sexp = match value.color {
        Some([r, g, b, a]) => form("color", [float(r), float(g), float(b), float(a)]),
        None => form("color", [atom("unspecified")]),
    };
    Sexp::List(vec![
        atom("model"),
        form("type", [atom("extruded")]),
        form("uuid", [quoted(&value.uuid)]),
        form("hide", [yes_no(value.hidden)]),
        form("overall_height", [float(value.overall_height_mm)]),
        form("body_pcb_gap", [float(value.body_pcb_gap_mm)]),
        layer_sexp,
        form("material", [atom(value.material.source_token())]),
        color_sexp,
        xyz_parent("offset", value.offset_mm),
        xyz_parent("scale", value.scale),
        xyz_parent("rotate", value.rotate_degrees),
    ])
}

pub(super) fn append_custom_properties(
    properties: &BTreeMap<String, String>,
    children: &mut Vec<Sexp>,
) {
    for (key, value) in properties {
        children.push(form("custom_property", [quoted(key), quoted(value)]));
    }
}

pub(super) fn constraint(value: &AuthoredConstraint) -> Sexp {
    let mut children = vec![
        atom("constraint"),
        form("type", [atom(value.kind.source_token())]),
        form("uuid", [quoted(&value.uuid)]),
        form("members", value.members.iter().map(constraint_member)),
    ];
    if let Some(number) = value.value {
        children.push(form("value", [float(number)]));
    }
    if !value.driving {
        children.push(form("driving", [yes_no(false)]));
    }
    append_custom_properties(&value.custom_properties, &mut children);
    Sexp::List(children)
}

fn constraint_member(member: &AuthoredConstraintMember) -> Sexp {
    match member.anchor {
        AuthoredConstraintAnchor::Vertex(index) => form(
            "member",
            [
                quoted(&member.item_uuid),
                atom(member.anchor.source_token()),
                integer(index),
            ],
        ),
        anchor => form(
            "member",
            [quoted(&member.item_uuid), atom(anchor.source_token())],
        ),
    }
}

pub(super) fn placement_link(value: &AuthoredPlacementLink) -> Sexp {
    let mut children = vec![
        atom("link"),
        quoted(&value.uuid),
        form("placement", [yes_no(value.placement)]),
        form("routing", [yes_no(value.routing)]),
        form("connected_routing", [yes_no(value.connected_routing)]),
        form("other_items", [yes_no(value.other_items)]),
        form("group_items", [yes_no(value.group_items)]),
        form("locked_items", [yes_no(value.locked_items)]),
    ];
    if let Some(anchor) = &value.anchor {
        children.push(form("anchor", [quoted(anchor)]));
    }
    Sexp::List(children)
}

pub(super) fn net_chains(chains: &[AuthoredNetChain]) -> Sexp {
    form("net_chains", chains.iter().map(net_chain))
}

fn net_chain(value: &AuthoredNetChain) -> Sexp {
    let mut children = vec![
        atom("net_chain"),
        form("name", [quoted(&value.name)]),
        form(
            "members",
            value.members.iter().map(|net| form("net", [quoted(net)])),
        ),
    ];
    for pad_uuid in &value.terminal_pads {
        children.push(form("terminal_pad", [quoted(pad_uuid)]));
    }
    Sexp::List(children)
}
