//! Board text, footprint text, and graphical property lowering to strokes or cached outlines.

use super::knockout::{
    KnockoutEntry, build_knockout_hull_up_nm, capsule_polygon_nm, emit_knockout_regions,
    normalize_polygon_nm,
};
use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabLayerItems, FabStroke, Placement2D, Ring2D,
    StrokeKind, StrokePath, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use cad_text_realization::{
    StrokeTextProfile, StrokeTextRequest, TextHorizontalAlignment, TextVerticalAlignment,
    realize_stroke_text_multiline_profile_a0,
};
use geo::{Polygon, unary_union};
use kicad_monkey_core::board_plotter_ir::{KnockoutFrame, knockout_margin_nm_with_face};
use kicad_monkey_core::pcb::{PcbBoardText, PcbFootprint, PcbFootprintProperty, PcbFootprintText};
use kicad_monkey_core::text_metadata::KiCadTextEffects;
use kicad_monkey_core::text_render_cache::read_text_render_cache_a0;
use kicad_monkey_core::{is_builtin_stroke_font_face, keep_upright_draw_angle};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

/// Per-layer knockout glyph polygons accumulated during text emission.
pub(crate) type KnockoutGlyphMap = HashMap<String, Vec<KnockoutEntry>>;

struct TextEmitSpec<'a> {
    source: &'a str,
    text: &'a str,
    layer: &'a str,
    x_mm: f64,
    y_mm: f64,
    angle_deg: f64,
    knockout: bool,
    effects: &'a KiCadTextEffects,
    render_cache_range: Option<&'a Range<usize>>,
    component: Option<&'a str>,
    uuid: Option<&'a str>,
}

/// Emit one board-level `(gr_text ...)` item onto its canonical fab layer.
pub(crate) fn emit_board_text(
    source: &str,
    bt: &PcbBoardText,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    knockout_glyphs: &mut KnockoutGlyphMap,
) {
    if bt.hidden || bt.effects.hidden || bt.text.trim().is_empty() {
        return;
    }
    emit_text_item(
        &TextEmitSpec {
            source,
            text: &bt.text,
            layer: &bt.layer,
            x_mm: bt.at.x,
            y_mm: bt.at.y,
            angle_deg: bt.angle,
            knockout: bt.knockout,
            effects: &bt.effects,
            render_cache_range: bt.render_cache_range.as_ref(),
            component: None,
            uuid: bt.uuid.as_deref(),
        },
        layer_map,
        buckets,
        knockout_glyphs,
    );
}

/// Emit one footprint `(fp_text ...)` item onto its canonical fab layer.
#[allow(
    clippy::too_many_arguments,
    reason = "footprint text lowering threads source, parent footprint, buckets, designators, and knockout glyphs"
)]
pub(crate) fn emit_footprint_text(
    source: &str,
    fp: &PcbFootprint,
    ft: &PcbFootprintText,
    comp_id: &str,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    designator_sources: &mut BTreeSet<String>,
    knockout_glyphs: &mut KnockoutGlyphMap,
) {
    if ft.hidden || ft.effects.hidden || ft.text.trim().is_empty() {
        return;
    }
    let (bx, by) = fp.map_local_mm(ft.at.x, ft.at.y);
    let mut scaled_effects = ft.effects.clone();
    if !fp.is_unit_scale() {
        scaled_effects.font.size_x *= fp.effective_scale_x().abs();
        scaled_effects.font.size_y *= fp.effective_scale_y().abs();
        if let Some(t) = scaled_effects.font.thickness {
            scaled_effects.font.thickness = Some(t * fp.linear_scale());
        }
    }
    let draw_angle = if ft.unlocked {
        ft.angle
    } else {
        keep_upright_draw_angle(ft.angle)
    };
    let is_ref = ft.kind.eq_ignore_ascii_case("reference");
    let synthetic_uid;
    let uuid = if is_ref {
        if let Some(u) = ft.uuid.as_deref().filter(|s| !s.is_empty()) {
            designator_sources.insert(u.to_owned());
            Some(u)
        } else {
            synthetic_uid = format!("designator:{comp_id}:{}", ft.layer);
            designator_sources.insert(synthetic_uid.clone());
            Some(synthetic_uid.as_str())
        }
    } else {
        ft.uuid.as_deref()
    };
    emit_text_item(
        &TextEmitSpec {
            source,
            text: &ft.text,
            layer: &ft.layer,
            x_mm: bx,
            y_mm: by,
            angle_deg: draw_angle,
            knockout: ft.knockout,
            effects: &scaled_effects,
            render_cache_range: ft.render_cache_range.as_ref(),
            component: Some(comp_id),
            uuid,
        },
        layer_map,
        buckets,
        knockout_glyphs,
    );
}

/// Emit one graphical footprint `(property ...)` item onto its canonical fab layer.
#[allow(
    clippy::too_many_arguments,
    reason = "footprint property lowering threads source, parent footprint, buckets, designators, and knockout glyphs"
)]
pub(crate) fn emit_footprint_property(
    source: &str,
    fp: &PcbFootprint,
    prop: &PcbFootprintProperty,
    comp_id: &str,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    designator_sources: &mut BTreeSet<String>,
    knockout_glyphs: &mut KnockoutGlyphMap,
) {
    if !prop.graphical || prop.hidden || prop.effects.hidden || prop.value.trim().is_empty() {
        return;
    }
    let (bx, by) = fp.map_local_mm(prop.at.x, prop.at.y);
    let mut scaled_effects = prop.effects.clone();
    if !fp.is_unit_scale() {
        scaled_effects.font.size_x *= fp.effective_scale_x().abs();
        scaled_effects.font.size_y *= fp.effective_scale_y().abs();
        if let Some(t) = scaled_effects.font.thickness {
            scaled_effects.font.thickness = Some(t * fp.linear_scale());
        }
    }
    let draw_angle = if prop.unlocked {
        prop.angle
    } else {
        keep_upright_draw_angle(prop.angle)
    };
    let is_ref = prop.name.eq_ignore_ascii_case("reference");
    let synthetic_uid;
    let uuid = if is_ref {
        if let Some(u) = prop.uuid.as_deref().filter(|s| !s.is_empty()) {
            designator_sources.insert(u.to_owned());
            Some(u)
        } else {
            synthetic_uid = format!("designator:{comp_id}:{}", prop.layer);
            designator_sources.insert(synthetic_uid.clone());
            Some(synthetic_uid.as_str())
        }
    } else {
        prop.uuid.as_deref()
    };
    emit_text_item(
        &TextEmitSpec {
            source,
            text: &prop.value,
            layer: &prop.layer,
            x_mm: bx,
            y_mm: by,
            angle_deg: draw_angle,
            knockout: prop.knockout,
            effects: &scaled_effects,
            render_cache_range: prop.render_cache_range.as_ref(),
            component: Some(comp_id),
            uuid,
        },
        layer_map,
        buckets,
        knockout_glyphs,
    );
}

/// Realize arbitrary stroke text in `+Y`-up whole-nm space using KiCad's Newstroke font.
#[must_use]
pub fn realize_stroke_label(
    text: &str,
    center: CoordNm,
    height_mm: f64,
    angle_deg: f64,
    mirrored: bool,
    stroke_width_mm: Option<f64>,
) -> (Vec<Vec<CoordNm>>, i64) {
    if text.trim().is_empty() || height_mm <= 0.0 {
        return (Vec::new(), 0);
    }
    let request = StrokeTextRequest {
        text,
        position_x_mm: center.x as f64 / 1_000_000.0,
        position_y_mm: -(center.y as f64) / 1_000_000.0,
        size_x_mm: height_mm,
        size_y_mm: height_mm,
        angle_degrees: angle_deg,
        horizontal_alignment: TextHorizontalAlignment::Center,
        vertical_alignment: TextVerticalAlignment::Center,
        mirrored,
        italic: false,
        bold: false,
        stroke_width_mm,
    };
    let Ok(output) =
        realize_stroke_text_multiline_profile_a0(request, None, StrokeTextProfile::kicad())
    else {
        return (Vec::new(), 0);
    };
    let width_nm = mm_to_nm(output.effective_stroke_width_mm).max(15_000);
    let polylines = output
        .polylines
        .into_iter()
        .map(|pl| {
            pl.points
                .into_iter()
                .map(|p| pt_up(p.x_mm, p.y_mm))
                .collect::<Vec<_>>()
        })
        .filter(|pts| pts.len() >= 2)
        .collect();
    (polylines, width_nm)
}

fn text_knockout_margin_nm(spec: &TextEmitSpec<'_>) -> i64 {
    let font = &spec.effects.font;
    knockout_margin_nm_with_face(
        font.size_x,
        font.size_y,
        font.thickness,
        font.bold,
        font.face.as_deref(),
    )
    .unwrap_or_else(|_| ((mm_to_nm(font.size_y) as f64 / 9.0).round() as i64).max(1))
}

fn emit_text_item(
    spec: &TextEmitSpec<'_>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    knockout_glyphs: &mut KnockoutGlyphMap,
) {
    if spec.layer == "Edge.Cuts" {
        return;
    }
    let Some(fab_key) = layer_map.fab_key(spec.layer) else {
        return;
    };

    let face = spec.effects.font.face.as_deref().unwrap_or("");
    let is_stroke_font = face.is_empty() || is_builtin_stroke_font_face(face);
    if !is_stroke_font
        && let Some(range) = spec.render_cache_range
        && emit_render_cache_polygons(spec, range, fab_key, buckets, knockout_glyphs)
    {
        return;
    }

    let font = &spec.effects.font;
    let size_x = font.size_x;
    let size_y = font.size_y;
    if size_x <= 0.0 || size_y <= 0.0 {
        return;
    }
    let (h_align, v_align, mirrored) = parse_justify(&spec.effects.justify);
    let effective_thick = kicad_monkey_core::ellipse_math::effective_v11_bold_stroke_width_mm(
        font.thickness.filter(|&t| t > 0.0),
        size_x,
        size_y,
        font.bold,
        font.face.as_deref(),
        kicad_monkey_core::ellipse_math::active_file_version(),
    );
    let request = StrokeTextRequest {
        text: spec.text,
        position_x_mm: spec.x_mm,
        position_y_mm: spec.y_mm,
        size_x_mm: size_x,
        size_y_mm: size_y,
        angle_degrees: spec.angle_deg,
        horizontal_alignment: h_align,
        vertical_alignment: v_align,
        mirrored,
        italic: font.italic,
        bold: font.bold,
        stroke_width_mm: Some(effective_thick),
    };
    let line_spacing = font.line_spacing.filter(|&s| s.is_finite() && s > 0.0);
    let Ok(output) =
        realize_stroke_text_multiline_profile_a0(request, line_spacing, StrokeTextProfile::kicad())
    else {
        return;
    };
    let stroke_w = mm_to_nm(output.effective_stroke_width_mm).max(1);
    let bucket = buckets.entry(fab_key.to_owned()).or_default();
    if spec.knockout {
        emit_stroke_knockout(
            spec,
            fab_key,
            &output.polylines,
            stroke_w,
            bucket,
            knockout_glyphs,
        );
        return;
    }

    let kind = stroke_kind_for_layer(fab_key);
    for pl in output.polylines {
        for pair in pl.points.windows(2) {
            let p0 = pt_up(pair[0].x_mm, pair[0].y_mm);
            let p1 = pt_up(pair[1].x_mm, pair[1].y_mm);
            if p0 == p1 {
                continue;
            }
            bucket.push_stroke_or_dot(FabStroke {
                kind,
                path: StrokePath::Line { start: p0, end: p1 },
                width: stroke_w,
                net: None,
                component: spec.component.map(str::to_owned),
                source: spec.uuid.map(str::to_owned),
            });
        }
    }
}

fn emit_stroke_knockout(
    spec: &TextEmitSpec<'_>,
    fab_key: &str,
    polylines: &[cad_text_realization::StrokeTextPolyline],
    stroke_w: i64,
    bucket: &mut FabLayerItems,
    knockout_glyphs: &mut KnockoutGlyphMap,
) {
    let radius_nm = (stroke_w as f64) * 0.5;
    let mut capsules: Vec<Polygon<f64>> = Vec::new();
    for pl in polylines {
        if pl.points.len() == 1 {
            let p = pt_up(pl.points[0].x_mm, pl.points[0].y_mm);
            if let Some(cap) = capsule_polygon_nm(p, p, radius_nm) {
                capsules.push(cap);
            }
        }
        for pair in pl.points.windows(2) {
            let p0 = pt_up(pair[0].x_mm, pair[0].y_mm);
            let p1 = pt_up(pair[1].x_mm, pair[1].y_mm);
            if let Some(cap) = capsule_polygon_nm(p0, p1, radius_nm) {
                capsules.push(cap);
            }
        }
    }
    if capsules.is_empty() {
        return;
    }
    let glyph_union = unary_union(capsules.iter());
    let pts_down: Vec<[i64; 2]> = glyph_union
        .0
        .iter()
        .flat_map(|p| p.exterior().coords())
        .map(|c| [c.x.round() as i64, -(c.y.round() as i64)])
        .collect();
    let frame = KnockoutFrame {
        origin: [mm_to_nm(spec.x_mm), mm_to_nm(spec.y_mm)],
        angle_deg: spec.angle_deg,
    };
    if let Some(hull) = build_knockout_hull_up_nm(pts_down, frame, text_knockout_margin_nm(spec))
        && let Some(own_areas) = emit_knockout_regions(
            &hull,
            &glyph_union,
            area_kind_for_layer(fab_key),
            spec.component,
            spec.uuid,
            bucket,
        )
    {
        knockout_glyphs
            .entry(fab_key.to_owned())
            .or_default()
            .push(KnockoutEntry {
                glyph: glyph_union,
                own_areas,
            });
    }
}

fn emit_render_cache_polygons(
    spec: &TextEmitSpec<'_>,
    range: &Range<usize>,
    fab_key: &str,
    buckets: &mut HashMap<String, FabLayerItems>,
    knockout_glyphs: &mut KnockoutGlyphMap,
) -> bool {
    let Some(slice) = spec.source.get(range.start..range.end) else {
        return false;
    };
    let Ok(cache) = read_text_render_cache_a0(slice.as_bytes()) else {
        return false;
    };
    if cache.polygons.is_empty() {
        return false;
    }
    // Reject stale render_cache whose literal text or angle no longer matches the item.
    // Variable placeholders (`${...}`) are accepted because KiCad stores the expanded text in render_cache.
    if !spec.text.contains("${") && cache.text != spec.text {
        return false;
    }
    let ang_diff = (cache.angle_degrees - spec.angle_deg).rem_euclid(360.0);
    if ang_diff.min(360.0 - ang_diff) > 1e-3 {
        return false;
    }
    let kind = area_kind_for_layer(fab_key);
    let bucket = buckets.entry(fab_key.to_owned()).or_default();

    if spec.knockout {
        return emit_render_cache_knockout(
            spec,
            fab_key,
            &cache.polygons,
            kind,
            bucket,
            knockout_glyphs,
        );
    }

    let mut emitted = false;
    for poly in cache.polygons {
        let Some(first) = poly.contours.first() else {
            continue;
        };
        let outer_pts: Vec<CoordNm> = first.points.iter().map(|p| pt_up(p.x, p.y)).collect();
        let Some(outer) = Ring2D::from_points_oriented(&outer_pts, true) else {
            continue;
        };
        let holes: Vec<Ring2D> = poly
            .contours
            .iter()
            .skip(1)
            .filter_map(|c| {
                let pts: Vec<CoordNm> = c.points.iter().map(|p| pt_up(p.x, p.y)).collect();
                Ring2D::from_points_oriented(&pts, false)
            })
            .collect();
        bucket.areas.push(FabArea {
            kind,
            shape: AreaShape::Region { outer, holes },
            placement: Placement2D::identity(),
            net: None,
            component: spec.component.map(str::to_owned),
            source: spec.uuid.map(str::to_owned),
        });
        emitted = true;
    }
    emitted
}

fn emit_render_cache_knockout(
    spec: &TextEmitSpec<'_>,
    fab_key: &str,
    polygons: &[kicad_monkey_core::text_render_cache::TextRenderCachePolygon],
    kind: AreaKind,
    bucket: &mut FabLayerItems,
    knockout_glyphs: &mut KnockoutGlyphMap,
) -> bool {
    let mut pts_down: Vec<[i64; 2]> = Vec::new();
    let mut glyph_polys: Vec<Polygon<f64>> = Vec::new();
    for poly in polygons {
        let Some(first) = poly.contours.first() else {
            continue;
        };
        if first.points.len() < 3 {
            continue;
        }
        for contour in &poly.contours {
            if contour.points.len() < 3 {
                continue;
            }
            for p in &contour.points {
                pts_down.push([mm_to_nm(p.x), mm_to_nm(p.y)]);
            }
        }
        let outer_pts: Vec<CoordNm> = first.points.iter().map(|p| pt_up(p.x, p.y)).collect();
        let hole_pts: Vec<Vec<CoordNm>> = poly
            .contours
            .iter()
            .skip(1)
            .filter(|c| c.points.len() >= 3)
            .map(|c| c.points.iter().map(|p| pt_up(p.x, p.y)).collect())
            .collect();
        let normalized = normalize_polygon_nm(&outer_pts, &hole_pts);
        glyph_polys.extend(normalized.0);
    }
    if glyph_polys.is_empty() {
        return false;
    }
    let glyph_union = unary_union(glyph_polys.iter());
    let frame = KnockoutFrame {
        origin: [mm_to_nm(spec.x_mm), mm_to_nm(spec.y_mm)],
        angle_deg: spec.angle_deg,
    };
    let Some(hull) = build_knockout_hull_up_nm(pts_down, frame, text_knockout_margin_nm(spec))
    else {
        return false;
    };
    if let Some(own_areas) =
        emit_knockout_regions(&hull, &glyph_union, kind, spec.component, spec.uuid, bucket)
    {
        knockout_glyphs
            .entry(fab_key.to_owned())
            .or_default()
            .push(KnockoutEntry {
                glyph: glyph_union,
                own_areas,
            });
        return true;
    }
    false
}

fn parse_justify(tokens: &[String]) -> (TextHorizontalAlignment, TextVerticalAlignment, bool) {
    let mut h = TextHorizontalAlignment::Center;
    let mut v = TextVerticalAlignment::Center;
    let mut mirror = false;
    for tok in tokens {
        match tok.as_str() {
            "left" => h = TextHorizontalAlignment::Left,
            "right" => h = TextHorizontalAlignment::Right,
            "top" => v = TextVerticalAlignment::Top,
            "bottom" => v = TextVerticalAlignment::Bottom,
            "mirror" => mirror = true,
            _ => {}
        }
    }
    (h, v, mirror)
}

fn stroke_kind_for_layer(fab_key: &str) -> StrokeKind {
    match fab_key {
        "TOPSOLDER" | "BOTTOMSOLDER" => StrokeKind::SolderMaskText,
        "TOPPASTE" | "BOTTOMPASTE" => StrokeKind::PasteText,
        _ => StrokeKind::TextStroke,
    }
}

fn area_kind_for_layer(fab_key: &str) -> AreaKind {
    match fab_key {
        "TOPSOLDER" | "BOTTOMSOLDER" => AreaKind::SolderMaskText,
        "TOPPASTE" | "BOTTOMPASTE" => AreaKind::PasteText,
        _ => AreaKind::TextOutline,
    }
}
