//! Selected per-occurrence flags and authored evidence; literal public readers stay unchanged.

use super::*;
use crate::SchematicOccurrence;
use crate::assembly_variant_reader::{
    KiCadVariantInstance, child_value, children, instances, scalars,
};
use crate::sexpr_projection::FormSpan;

#[derive(Default)]
struct OwnerRecords {
    instances: Vec<KiCadVariantInstance>,
}

struct RuleAreaRecord {
    dnp: bool,
    exclude_from_sim: bool,
    in_bom: bool,
    on_board: bool,
    polygon: Vec<(f64, f64)>,
    instances: Vec<KiCadVariantInstance>,
}

#[derive(Default)]
struct DefinitionRecords {
    symbols: BTreeMap<String, Vec<OwnerRecords>>,
    sheets: BTreeMap<String, Vec<OwnerRecords>>,
    sheet_rects: BTreeMap<String, (f64, f64, f64, f64)>,
    lib_symbol_boxes: BTreeMap<String, (f64, f64, f64, f64)>,
    rule_areas: Vec<RuleAreaRecord>,
}

#[derive(Clone, Copy)]
struct Inherited {
    in_bom: bool,
    on_board: bool,
    dnp: bool,
    exclude_from_sim: bool,
    qualified: bool,
}
impl Default for Inherited {
    fn default() -> Self {
        Self {
            in_bom: true,
            on_board: true,
            dnp: false,
            exclude_from_sim: false,
            qualified: true,
        }
    }
}

fn parse_bool_child(
    source: &str,
    forms: &[FormSpan],
    name: &str,
    default: bool,
    path: &str,
) -> Result<bool, SourceBundleError> {
    Ok(match child_value(source, forms, name, path)?.as_deref() {
        Some("yes" | "true") => true,
        Some("no" | "false") => false,
        _ => default,
    })
}

fn parse_xy_pair(
    source: &str,
    span: &FormSpan,
    path: &str,
) -> Result<Option<(f64, f64)>, SourceBundleError> {
    let vals = scalars(source, span, path)?;
    if vals.len() < 2 {
        return Ok(None);
    }
    let (Ok(x), Ok(y)) = (vals[0].parse::<f64>(), vals[1].parse::<f64>()) else {
        return Ok(None);
    };
    Ok((x.is_finite() && y.is_finite()).then_some((x, y)))
}

fn parse_rule_area_polygon(
    source: &str,
    forms: &[FormSpan],
    path: &str,
) -> Result<Vec<(f64, f64)>, SourceBundleError> {
    for span in forms {
        match span.head.as_deref() {
            Some("polyline") => {
                for sub in children(source, Some(span), path)? {
                    if sub.head.as_deref() == Some("pts") {
                        let mut pts = Vec::new();
                        for xy in children(source, Some(&sub), path)? {
                            if xy.head.as_deref() == Some("xy")
                                && let Some(pt) = parse_xy_pair(source, &xy, path)?
                            {
                                pts.push(pt);
                            }
                        }
                        return Ok(pts);
                    }
                }
            }
            Some("rectangle") => {
                let mut start = None;
                let mut end = None;
                for sub in children(source, Some(span), path)? {
                    match sub.head.as_deref() {
                        Some("start") => start = parse_xy_pair(source, &sub, path)?,
                        Some("end") => end = parse_xy_pair(source, &sub, path)?,
                        _ => {}
                    }
                }
                if let (Some((x1, y1)), Some((x2, y2))) = (start, end) {
                    return Ok(vec![(x1, y1), (x2, y1), (x2, y2), (x1, y2)]);
                }
            }
            Some("circle") => {
                let mut center = None;
                let mut radius = None;
                for sub in children(source, Some(span), path)? {
                    match sub.head.as_deref() {
                        Some("center") => center = parse_xy_pair(source, &sub, path)?,
                        Some("radius") => {
                            if let Some(val) = scalars(source, &sub, path)?.first() {
                                radius = val.parse::<f64>().ok().map(f64::abs);
                            }
                        }
                        _ => {}
                    }
                }
                if let (Some((cx, cy)), Some(r)) = (center, radius) {
                    let pts = (0..32)
                        .map(|i| {
                            let theta = 2.0 * std::f64::consts::PI * (i as f64) / 32.0;
                            (cx + r * theta.cos(), cy + r * theta.sin())
                        })
                        .collect();
                    return Ok(pts);
                }
            }
            _ => {}
        }
    }
    Ok(Vec::new())
}

type LocalBBox = (f64, f64, f64, f64);

fn append_symbol_shape_points(
    source: &str,
    child: &FormSpan,
    path: &str,
    pts: &mut Vec<(f64, f64)>,
) -> Result<(), SourceBundleError> {
    match child.head.as_deref() {
        Some("rectangle") => {
            for sub in children(source, Some(child), path)? {
                if matches!(sub.head.as_deref(), Some("start" | "end"))
                    && let Some(pt) = parse_xy_pair(source, &sub, path)?
                {
                    pts.push(pt);
                }
            }
        }
        Some("polyline") => {
            for sub in children(source, Some(child), path)? {
                if sub.head.as_deref() == Some("pts") {
                    for xy in children(source, Some(&sub), path)? {
                        if xy.head.as_deref() == Some("xy")
                            && let Some(pt) = parse_xy_pair(source, &xy, path)?
                        {
                            pts.push(pt);
                        }
                    }
                }
            }
        }
        Some("circle") => append_circle_points(source, child, path, pts)?,
        Some("pin") => append_pin_points(source, child, path, pts)?,
        _ => {}
    }
    Ok(())
}

fn append_circle_points(
    source: &str,
    child: &FormSpan,
    path: &str,
    pts: &mut Vec<(f64, f64)>,
) -> Result<(), SourceBundleError> {
    let mut center = None;
    let mut radius = None;
    for sub in children(source, Some(child), path)? {
        match sub.head.as_deref() {
            Some("center") => center = parse_xy_pair(source, &sub, path)?,
            Some("radius") => {
                if let Some(val) = scalars(source, &sub, path)?.first() {
                    radius = val.parse::<f64>().ok().map(f64::abs);
                }
            }
            _ => {}
        }
    }
    if let (Some((cx, cy)), Some(r)) = (center, radius) {
        pts.push((cx - r, cy - r));
        pts.push((cx + r, cy + r));
    }
    Ok(())
}

fn append_pin_points(
    source: &str,
    child: &FormSpan,
    path: &str,
    pts: &mut Vec<(f64, f64)>,
) -> Result<(), SourceBundleError> {
    let mut at = None;
    let mut angle = 0.0_f64;
    let mut length = 0.0_f64;
    for sub in children(source, Some(child), path)? {
        match sub.head.as_deref() {
            Some("at") => {
                let vals = scalars(source, &sub, path)?;
                if vals.len() >= 2
                    && let (Ok(x), Ok(y)) = (vals[0].parse::<f64>(), vals[1].parse::<f64>())
                {
                    at = Some((x, y));
                    if let Some(a) = vals.get(2).and_then(|v| v.parse().ok()) {
                        angle = a;
                    }
                }
            }
            Some("length") => {
                if let Some(val) = scalars(source, &sub, path)?.first() {
                    length = val.parse::<f64>().unwrap_or(0.0);
                }
            }
            _ => {}
        }
    }
    if let Some((px, py)) = at {
        pts.push((px, py));
        let rad = angle.to_radians();
        pts.push((px + length * rad.cos(), py + length * rad.sin()));
    }
    Ok(())
}

fn collect_lib_symbol_boxes(
    source: &str,
    lib_symbols_span: &FormSpan,
    path: &str,
) -> Result<BTreeMap<String, LocalBBox>, SourceBundleError> {
    let mut boxes = BTreeMap::new();
    for sym_span in children(source, Some(lib_symbols_span), path)? {
        if sym_span.head.as_deref() != Some("symbol") {
            continue;
        }
        let Some(lib_id) = scalars(source, &sym_span, path)?.into_iter().next() else {
            continue;
        };
        let mut pts = Vec::new();
        let mut stack = vec![sym_span];
        while let Some(container) = stack.pop() {
            for child in children(source, Some(&container), path)? {
                if child.head.as_deref() == Some("symbol") {
                    stack.push(child);
                } else {
                    append_symbol_shape_points(source, &child, path, &mut pts)?;
                }
            }
        }
        if let Some(&(x0, y0)) = pts.first() {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x0, y0, x0, y0);
            for (x, y) in pts {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            boxes.insert(lib_id, (min_x, min_y, max_x, max_y));
        }
    }
    Ok(boxes)
}

fn point_on_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    let eps = 1e-6;
    let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
    if cross.abs() > eps * ((bx - ax).abs() + (by - ay).abs() + 1.0) {
        return false;
    }
    px >= ax.min(bx) - eps
        && px <= ax.max(bx) + eps
        && py >= ay.min(by) - eps
        && py <= ay.max(by) + eps
}

fn point_in_polygon(px: f64, py: f64, poly: &[(f64, f64)]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if point_on_segment(px, py, xi, yi, xj, yj) {
            return true;
        }
        if (yi > py) != (yj > py) {
            let x_int = (xj - xi) * (py - yi) / (yj - yi) + xi;
            if px <= x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn segments_intersect(
    (ax, ay): (f64, f64),
    (bx, by): (f64, f64),
    (cx, cy): (f64, f64),
    (dx, dy): (f64, f64),
) -> bool {
    let orient = |(px, py): (f64, f64), (qx, qy): (f64, f64), (rx, ry): (f64, f64)| {
        (qx - px) * (ry - py) - (qy - py) * (rx - px)
    };
    let o1 = orient((ax, ay), (bx, by), (cx, cy));
    let o2 = orient((ax, ay), (bx, by), (dx, dy));
    let o3 = orient((cx, cy), (dx, dy), (ax, ay));
    let o4 = orient((cx, cy), (dx, dy), (bx, by));
    if (o1 > 0.0) != (o2 > 0.0) && (o3 > 0.0) != (o4 > 0.0) {
        return true;
    }
    point_on_segment(cx, cy, ax, ay, bx, by)
        || point_on_segment(dx, dy, ax, ay, bx, by)
        || point_on_segment(ax, ay, cx, cy, dx, dy)
        || point_on_segment(bx, by, cx, cy, dx, dy)
}

fn poly_collides_box(
    poly: &[(f64, f64)],
    (min_x, min_y, max_x, max_y): (f64, f64, f64, f64),
) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let eps = 1e-6;
    let (mut pmin_x, mut pmin_y, mut pmax_x, mut pmax_y) =
        (poly[0].0, poly[0].1, poly[0].0, poly[0].1);
    for &(x, y) in poly {
        pmin_x = pmin_x.min(x);
        pmin_y = pmin_y.min(y);
        pmax_x = pmax_x.max(x);
        pmax_y = pmax_y.max(y);
    }
    if pmax_x < min_x - eps || pmin_x > max_x + eps || pmax_y < min_y - eps || pmin_y > max_y + eps
    {
        return false;
    }
    let corners = [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ];
    if corners
        .iter()
        .any(|&(cx, cy)| point_in_polygon(cx, cy, poly))
    {
        return true;
    }
    if poly.iter().any(|&(vx, vy)| {
        vx >= min_x - eps && vx <= max_x + eps && vy >= min_y - eps && vy <= max_y + eps
    }) {
        return true;
    }
    let box_edges = [
        (corners[0], corners[1]),
        (corners[1], corners[2]),
        (corners[2], corners[3]),
        (corners[3], corners[0]),
    ];
    for i in 0..poly.len() {
        let p1 = poly[i];
        let p2 = poly[(i + 1) % poly.len()];
        if box_edges
            .iter()
            .any(|&(q1, q2)| segments_intersect(p1, p2, q1, q2))
        {
            return true;
        }
    }
    false
}

fn placed_symbol_bbox(
    placed: &crate::SchematicPlacedSymbol,
    lib_boxes: &BTreeMap<String, (f64, f64, f64, f64)>,
) -> (f64, f64, f64, f64) {
    let at_x = placed.at.x_mm();
    let at_y = placed.at.y_mm();
    let Some(&(lx1, ly1, lx2, ly2)) = lib_boxes.get(&placed.lib_id) else {
        return (at_x, at_y, at_x, at_y);
    };
    let rad = (-placed.angle_degrees).to_radians();
    let (cos_a, sin_a) = (rad.cos(), rad.sin());
    let mirror = placed.mirror.as_deref();
    let xform = |lx: f64, ly_up: f64| -> (f64, f64) {
        let sy = -ly_up;
        let mut rx = lx * cos_a - sy * sin_a;
        let mut ry = lx * sin_a + sy * cos_a;
        match mirror {
            Some("x") => ry = -ry,
            Some("y") => rx = -rx,
            _ => {}
        }
        (at_x + rx, at_y + ry)
    };
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (at_x, at_y, at_x, at_y);
    for (lx, ly) in [(lx1, ly1), (lx2, ly1), (lx2, ly2), (lx1, ly2)] {
        let (x, y) = xform(lx, ly);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    (min_x, min_y, max_x, max_y)
}

fn resolve_rule_area_flags(
    area: &RuleAreaRecord,
    project: &str,
    occurrence: &SchematicOccurrence,
    variant_name: &str,
    selected: bool,
) -> (bool, bool, bool, bool) {
    let (mut dnp, mut exclude_from_sim, mut in_bom, on_board) =
        (area.dnp, area.exclude_from_sim, area.in_bom, area.on_board);
    if !selected || area.instances.is_empty() {
        return (dnp, exclude_from_sim, in_bom, on_board);
    }
    let matches_path = |row: &&KiCadVariantInstance| {
        [
            occurrence.occurrence_address.as_str(),
            occurrence.legacy_address.as_str(),
        ]
        .into_iter()
        .any(|p| row.path.trim_end_matches('/') == p.trim_end_matches('/'))
    };
    let chosen = area
        .instances
        .iter()
        .find(|row| matches_path(row) && row.project == project)
        .or_else(|| area.instances.iter().find(|row| matches_path(row)));
    if let Some(inst) = chosen
        && let Some(variant) = inst.variants.iter().find(|v| v.name == variant_name)
    {
        if let Some(v) = variant.flags.dnp {
            dnp = v;
        }
        if let Some(v) = variant.flags.exclude_from_sim {
            exclude_from_sim = v;
        }
        if let Some(v) = variant.flags.in_bom {
            in_bom = v;
        }
        // `on_board` is immutable on rule-area variants per KiCad v11 (20261113).
    }
    (dnp, exclude_from_sim, in_bom, on_board)
}

fn fold_rule_areas_for_box(
    areas: &[RuleAreaRecord],
    box_mm: (f64, f64, f64, f64),
    project: &str,
    occurrence: &SchematicOccurrence,
    variant_name: &str,
    selected: bool,
    flags: (bool, bool, bool, bool),
) -> (bool, bool, bool, bool) {
    let (mut dnp, mut exclude_from_sim, mut in_bom, mut on_board) = flags;
    for area in areas {
        if !poly_collides_box(&area.polygon, box_mm) {
            continue;
        }
        let (a_dnp, a_sim, a_bom, a_board) =
            resolve_rule_area_flags(area, project, occurrence, variant_name, selected);
        dnp = dnp || a_dnp;
        exclude_from_sim = exclude_from_sim || a_sim;
        in_bom = in_bom && a_bom;
        on_board = on_board && a_board;
    }
    (dnp, exclude_from_sim, in_bom, on_board)
}

fn records(source: &str, path: &str) -> Result<DefinitionRecords, SourceBundleError> {
    let mut output = DefinitionRecords::default();
    let mut lib_symbols_span = None;
    for form in children(source, None, path)? {
        match form.head.as_deref() {
            Some("lib_symbols") => {
                lib_symbols_span = Some(form);
            }
            Some("symbol") => {
                let forms = children(source, Some(&form), path)?;
                let uuid = child_value(source, &forms, "uuid", path)?.unwrap_or_default();
                let mut row = OwnerRecords::default();
                for instance in forms
                    .iter()
                    .filter(|span| span.head.as_deref() == Some("instances"))
                {
                    row.instances.extend(instances(source, instance, path)?);
                }
                output.symbols.entry(uuid).or_default().push(row);
            }
            Some("sheet") => {
                let forms = children(source, Some(&form), path)?;
                let uuid = child_value(source, &forms, "uuid", path)?.unwrap_or_default();
                let mut row = OwnerRecords::default();
                let mut at = None;
                let mut size = None;
                for sub in &forms {
                    match sub.head.as_deref() {
                        Some("instances") => {
                            row.instances.extend(instances(source, sub, path)?);
                        }
                        Some("at") => at = parse_xy_pair(source, sub, path)?,
                        Some("size") => size = parse_xy_pair(source, sub, path)?,
                        _ => {}
                    }
                }
                if let (Some((x, y)), Some((w, h))) = (at, size) {
                    output.sheet_rects.insert(
                        uuid.clone(),
                        (x.min(x + w), y.min(y + h), x.max(x + w), y.max(y + h)),
                    );
                }
                output.sheets.entry(uuid).or_default().push(row);
            }
            Some("rule_area") => {
                let forms = children(source, Some(&form), path)?;
                let dnp = parse_bool_child(source, &forms, "dnp", false, path)?;
                let exclude_from_sim =
                    parse_bool_child(source, &forms, "exclude_from_sim", false, path)?;
                let in_bom = parse_bool_child(source, &forms, "in_bom", true, path)?;
                let on_board = parse_bool_child(source, &forms, "on_board", true, path)?;
                let polygon = parse_rule_area_polygon(source, &forms, path)?;
                let mut area_instances = Vec::new();
                for inst in forms
                    .iter()
                    .filter(|span| span.head.as_deref() == Some("instances"))
                {
                    area_instances.extend(instances(source, inst, path)?);
                }
                output.rule_areas.push(RuleAreaRecord {
                    dnp,
                    exclude_from_sim,
                    in_bom,
                    on_board,
                    polygon,
                    instances: area_instances,
                });
            }
            _ => {}
        }
    }
    if !output.rule_areas.is_empty()
        && let Some(lib_span) = lib_symbols_span
    {
        output.lib_symbol_boxes = collect_lib_symbol_boxes(source, &lib_span, path)?;
    }
    Ok(output)
}

fn select_instance<'a>(
    records: Option<&'a Vec<OwnerRecords>>,
    project: &str,
    occurrence: &SchematicOccurrence,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<&'a KiCadVariantInstance>, bool) {
    let Some([owner]) = records.map(Vec::as_slice) else {
        issue(
            diagnostics,
            true,
            "variant.owner_scope_ambiguous",
            key,
            reference,
            "One exact Source UUID owner is required for variant evidence",
        );
        return (None, false);
    };
    if owner.instances.is_empty() {
        return (None, true);
    }
    let matches_path = |row: &&KiCadVariantInstance| {
        [
            occurrence.occurrence_address.as_str(),
            occurrence.legacy_address.as_str(),
        ]
        .into_iter()
        .any(|path| row.path.trim_end_matches('/') == path.trim_end_matches('/'))
    };
    let mut matches = owner
        .instances
        .iter()
        .filter(matches_path)
        .filter(|row| row.project == project)
        .collect::<Vec<_>>();
    if matches.is_empty() {
        matches = owner.instances.iter().filter(matches_path).collect();
    }
    match matches.as_slice() {
        [instance] => (Some(*instance), true),
        _ => {
            issue(
                diagnostics,
                true,
                "variant.instance_scope_unresolved",
                key,
                reference,
                "Exact occurrence path requires one current/renamed-project instance; first-instance fallback is not variant authority",
            );
            (None, false)
        }
    }
}

fn authored(
    instance: Option<&KiCadVariantInstance>,
    name: &str,
    selected: bool,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<KiCadAuthoredVariant>, bool) {
    choose(
        instance
            .into_iter()
            .flat_map(|instance| &instance.variants)
            .filter(|variant| variant.name == name)
            .cloned()
            .collect(),
        selected,
        key,
        reference,
        diagnostics,
    )
}

struct OccurrenceSymbolCtx<'a> {
    version: Option<&'a str>,
    project_name: &'a str,
    occurrence: &'a SchematicOccurrence,
    def_records: &'a DefinitionRecords,
    ancestry: Inherited,
    variant_sel: (&'a str, bool),
}

fn apply_symbol_rule_areas(
    effective: &mut crate::SchematicEffectiveSymbol,
    placed: &crate::SchematicPlacedSymbol,
    ctx: &OccurrenceSymbolCtx<'_>,
) {
    if ctx.def_records.rule_areas.is_empty() {
        return;
    }
    let sym_box = placed_symbol_bbox(placed, &ctx.def_records.lib_symbol_boxes);
    let (dnp, exclude_from_sim, in_bom, on_board) = fold_rule_areas_for_box(
        &ctx.def_records.rule_areas,
        sym_box,
        ctx.project_name,
        ctx.occurrence,
        ctx.variant_sel.0,
        ctx.variant_sel.1,
        (
            effective.dnp,
            effective.exclude_from_sim,
            effective.in_bom,
            effective.on_board,
        ),
    );
    effective.dnp = dnp;
    effective.exclude_from_sim = exclude_from_sim;
    effective.in_bom = in_bom;
    effective.on_board = on_board;
}

fn resolve_occurrence_symbol(
    mut effective: crate::SchematicEffectiveSymbol,
    placed: &crate::SchematicPlacedSymbol,
    ctx: &OccurrenceSymbolCtx<'_>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> KiCadVariantSymbol {
    let key = format!(
        "{}@{}@{}",
        ctx.occurrence.source_path, ctx.occurrence.occurrence_address, effective.uuid
    );
    let (instance, instance_ok) = select_instance(
        ctx.def_records.symbols.get(&effective.uuid),
        ctx.project_name,
        ctx.occurrence,
        &key,
        Some(&effective.reference),
        diagnostics,
    );
    let (variant, variant_ok) = authored(
        instance,
        ctx.variant_sel.0,
        ctx.variant_sel.1,
        &key,
        Some(&effective.reference),
        diagnostics,
    );
    let flags = variant.as_ref().map(|variant| &variant.flags);
    let (in_bom, version_ok) = normalized_bom(
        flags.and_then(|flags| flags.in_bom),
        ctx.version,
        &key,
        Some(&effective.reference),
        diagnostics,
    );
    effective.in_bom = ctx.ancestry.in_bom && in_bom.unwrap_or(placed.in_bom);
    effective.on_board = ctx.ancestry.on_board
        && flags
            .and_then(|flags| flags.on_board)
            .unwrap_or(placed.on_board);
    effective.dnp = ctx.ancestry.dnp || flags.and_then(|flags| flags.dnp).unwrap_or(placed.dnp);
    effective.exclude_from_sim = ctx.ancestry.exclude_from_sim
        || flags
            .and_then(|flags| flags.exclude_from_sim)
            .unwrap_or(placed.exclude_from_sim);
    apply_symbol_rule_areas(&mut effective, placed, ctx);
    effective.in_pos_files = flags
        .and_then(|flags| flags.in_pos_files)
        .unwrap_or(placed.in_pos_files);
    if let Some(variant) = &variant {
        if let Some(lib_id) = &variant.symbol_override {
            effective.lib_id = lib_id.clone();
        }
        for field in &variant.fields {
            effective
                .fields
                .insert(field.name.clone(), field.value.clone());
        }
        effective.value = effective.fields.get("Value").cloned().unwrap_or_default();
    }
    KiCadVariantSymbol {
        occurrence_index: ctx.occurrence.index,
        symbol_index: effective.symbol_index,
        source_key: key,
        effective,
        instance: instance.cloned(),
        authored: variant,
        qualified: ctx.ancestry.qualified && instance_ok && variant_ok && version_ok,
    }
}

pub(super) fn resolve(
    index: &SchematicBundleIndex,
    bundle: &SourceBundle,
    name: &str,
    selected: bool,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> Result<(Vec<KiCadVariantSymbol>, Vec<KiCadVariantSheet>), SourceBundleError> {
    let mut cache = BTreeMap::new();
    let mut inherited = BTreeMap::<usize, Inherited>::new();
    let mut symbols = Vec::new();
    let mut sheets = Vec::new();
    for occurrence in index.occurrences() {
        if !cache.contains_key(&occurrence.source_path) {
            let source = index
                .source_text(bundle, &occurrence.source_path)?
                .ok_or_else(|| {
                    reader::error(
                        &occurrence.source_path,
                        "variant definition source is missing",
                    )
                })?;
            cache.insert(
                occurrence.source_path.clone(),
                records(source, &occurrence.source_path)?,
            );
        }
        let ancestry = sheet_scope(
            index,
            occurrence,
            (name, selected),
            &cache,
            &inherited,
            &mut sheets,
            diagnostics,
        )?;
        inherited.insert(occurrence.index, ancestry);
        let definition = index.definition(&occurrence.source_path).ok_or_else(|| {
            reader::error(&occurrence.source_path, "variant definition is missing")
        })?;
        let ctx = OccurrenceSymbolCtx {
            version: definition.version.as_deref(),
            project_name: &index.project_name,
            occurrence,
            def_records: &cache[&occurrence.source_path],
            ancestry,
            variant_sel: (name, selected),
        };
        for effective in index.effective_symbols(occurrence.index, None)? {
            let placed = &definition.symbols[effective.symbol_index];
            symbols.push(resolve_occurrence_symbol(
                effective,
                placed,
                &ctx,
                diagnostics,
            ));
        }
    }
    Ok((symbols, sheets))
}

fn sheet_scope(
    index: &SchematicBundleIndex,
    occurrence: &SchematicOccurrence,
    selection: (&str, bool),
    records: &BTreeMap<String, DefinitionRecords>,
    inherited: &BTreeMap<usize, Inherited>,
    output: &mut Vec<KiCadVariantSheet>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> Result<Inherited, SourceBundleError> {
    let (name, selected) = selection;
    let (Some(parent_index), Some(sheet_index)) =
        (occurrence.parent_index, occurrence.parent_sheet_index)
    else {
        return Ok(Inherited {
            qualified: selected,
            ..Default::default()
        });
    };
    let parent = index.occurrence(parent_index).ok_or_else(|| {
        reader::error(
            &occurrence.source_path,
            "variant parent occurrence is missing",
        )
    })?;
    let definition = index.definition(&parent.source_path).ok_or_else(|| {
        reader::error(&parent.source_path, "variant parent definition is missing")
    })?;
    let sheet = &definition.sheets[sheet_index];
    let key = format!(
        "{}@{}@sheet:{}",
        parent.source_path, parent.occurrence_address, sheet.uuid
    );
    // Native sheet clauses carry the parent path, excluding this sheet UUID.
    let (instance, instance_ok) = select_instance(
        records[&parent.source_path].sheets.get(&sheet.uuid),
        &index.project_name,
        parent,
        &key,
        None,
        diagnostics,
    );
    let (variant, variant_ok) = authored(instance, name, selected, &key, None, diagnostics);
    let flags = variant.as_ref().map(|variant| &variant.flags);
    let (in_bom, version_ok) = normalized_bom(
        flags.and_then(|flags| flags.in_bom),
        definition.version.as_deref(),
        &key,
        None,
        diagnostics,
    );
    if flags.is_some_and(|flags| flags.in_pos_files.is_some()) {
        issue(
            diagnostics,
            false,
            "variant.sheet_pnp_not_inherited",
            &key,
            None,
            "Native sheet position-file slots are retained as evidence but do not supply an inherited symbol/PnP exclusion",
        );
    }
    let base = inherited.get(&parent_index).copied().ok_or_else(|| {
        reader::error(&key, "variant ancestry was not resolved in hierarchy order")
    })?;
    let qualified = base.qualified && instance_ok && variant_ok && version_ok;
    let mut result = Inherited {
        in_bom: base.in_bom && in_bom.unwrap_or(sheet.in_bom),
        on_board: base.on_board
            && flags
                .and_then(|flags| flags.on_board)
                .unwrap_or(sheet.on_board),
        dnp: base.dnp || flags.and_then(|flags| flags.dnp).unwrap_or(sheet.dnp),
        exclude_from_sim: base.exclude_from_sim
            || flags
                .and_then(|flags| flags.exclude_from_sim)
                .unwrap_or(sheet.exclude_from_sim),
        qualified,
    };
    let parent_records = &records[&parent.source_path];
    if !parent_records.rule_areas.is_empty()
        && let Some(&sheet_box) = parent_records.sheet_rects.get(&sheet.uuid)
    {
        let (dnp, exclude_from_sim, in_bom, on_board) = fold_rule_areas_for_box(
            &parent_records.rule_areas,
            sheet_box,
            &index.project_name,
            parent,
            name,
            selected,
            (
                result.dnp,
                result.exclude_from_sim,
                result.in_bom,
                result.on_board,
            ),
        );
        result.dnp = dnp;
        result.exclude_from_sim = exclude_from_sim;
        result.in_bom = in_bom;
        result.on_board = on_board;
    }
    output.push(KiCadVariantSheet {
        occurrence_index: occurrence.index,
        source_key: key,
        instance: instance.cloned(),
        authored: variant,
        qualified,
    });
    Ok(result)
}
