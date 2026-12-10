use super::*;

pub(super) fn rule_area(value: &AuthoredRuleArea, ctx: EmitContext<'_>) -> Sexp {
    let mut children = vec![atom("zone")];
    if !ctx.is_v10() {
        children.push(form("net", [integer(0)]));
        children.push(form("net_name", [quoted("")]));
    }
    children.push(form("uuid", [quoted(&value.uuid)]));
    if value.layers.len() == 1 {
        children.push(form("layer", [quoted(&value.layers[0])]));
    } else {
        children.push(form(
            "layers",
            value.layers.iter().map(|layer| quoted(layer)),
        ));
    }
    if value.locked {
        children.push(form("locked", [yes_no(true)]));
    }
    if let Some(name) = &value.name {
        children.push(form("name", [quoted(name)]));
    }
    children.push(form(
        "hatch",
        [atom(value.hatch.as_str()), float(value.hatch_pitch_mm)],
    ));
    children.push(form(
        "keepout",
        [
            ("tracks", value.keepout.tracks),
            ("vias", value.keepout.vias),
            ("pads", value.keepout.pads),
            ("copperpour", value.keepout.copperpour),
            ("footprints", value.keepout.footprints),
        ]
        .map(|(name, setting)| form(name, [atom(setting.as_str())])),
    ));
    if let Some(placement) = &value.placement {
        let (kind, name) = placement.source.source_pair();
        let mut placement_children = vec![
            form("enabled", [yes_no(placement.enabled)]),
            form(kind, [quoted(name)]),
        ];
        if let Some(link) = &placement.link {
            placement_children.push(v11::placement_link(link));
        }
        children.push(form("placement", placement_children));
    }
    children.extend(value.outlines.iter().map(zone_polygon));
    v11::append_custom_properties(&value.custom_properties, &mut children);
    Sexp::List(children)
}
