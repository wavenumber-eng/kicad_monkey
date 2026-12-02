//! Board text, footprint text, and graphical property lowering to strokes or cached outlines.

use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabLayerItems, FabStroke, Placement2D, Ring2D,
    StrokeKind, StrokePath, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use cad_text_realization::{
    StrokeTextProfile, StrokeTextRequest, TextHorizontalAlignment, TextVerticalAlignment,
    realize_stroke_text_multiline_profile_a0,
};
use kicad_monkey_core::pcb::{PcbBoardText, PcbFootprint, PcbFootprintProperty, PcbFootprintText};
use kicad_monkey_core::text_metadata::KiCadTextEffects;
use kicad_monkey_core::text_render_cache::read_text_render_cache_a0;
use kicad_monkey_core::{is_builtin_stroke_font_face, keep_upright_draw_angle};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

struct TextEmitSpec<'a> {
    source: &'a str,
    text: &'a str,
    layer: &'a str,
    x_mm: f64,
    y_mm: f64,
    angle_deg: f64,
    effects: &'a KiCadTextEffects,
    render_cache_range: Option<&'a Range<usize>>,
    component: Option<&'a str>,
    uuid: Option<&'a str>,
}

/// Emit one board-level `(gr_text ...)` item onto its canonical fab layer.
pub fn emit_board_text(
    source: &str,
    bt: &PcbBoardText,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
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
            effects: &bt.effects,
            render_cache_range: bt.render_cache_range.as_ref(),
            component: None,
            uuid: bt.uuid.as_deref(),
        },
        layer_map,
        buckets,
    );
}

/// Emit one footprint `(fp_text ...)` item onto its canonical fab layer.
pub fn emit_footprint_text(
    source: &str,
    fp: &PcbFootprint,
    ft: &PcbFootprintText,
    comp_id: &str,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    designator_sources: &mut BTreeSet<String>,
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
            effects: &scaled_effects,
            render_cache_range: ft.render_cache_range.as_ref(),
            component: Some(comp_id),
            uuid,
        },
        layer_map,
        buckets,
    );
}

/// Emit one graphical footprint `(property ...)` item onto its canonical fab layer.
pub fn emit_footprint_property(
    source: &str,
    fp: &PcbFootprint,
    prop: &PcbFootprintProperty,
    comp_id: &str,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
    designator_sources: &mut BTreeSet<String>,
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
            effects: &scaled_effects,
            render_cache_range: prop.render_cache_range.as_ref(),
            component: Some(comp_id),
            uuid,
        },
        layer_map,
        buckets,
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

fn emit_text_item(
    spec: &TextEmitSpec<'_>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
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
        && emit_render_cache_polygons(spec, range, fab_key, buckets)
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
    let kind = stroke_kind_for_layer(fab_key);
    let bucket = buckets.entry(fab_key.to_owned()).or_default();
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

fn emit_render_cache_polygons(
    spec: &TextEmitSpec<'_>,
    range: &Range<usize>,
    fab_key: &str,
    buckets: &mut HashMap<String, FabLayerItems>,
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
    let kind = area_kind_for_layer(fab_key);
    let bucket = buckets.entry(fab_key.to_owned()).or_default();
    let mut emitted = false;
    for poly in cache.polygons {
        for contour in poly.contours {
            let pts: Vec<CoordNm> = contour.points.iter().map(|p| pt_up(p.x, p.y)).collect();
            let Some(ring) = Ring2D::from_points_oriented(&pts, true) else {
                continue;
            };
            bucket.areas.push(FabArea {
                kind,
                shape: AreaShape::Region {
                    outer: ring,
                    holes: Vec::new(),
                },
                placement: Placement2D::identity(),
                net: None,
                component: spec.component.map(str::to_owned),
                source: spec.uuid.map(str::to_owned),
            });
            emitted = true;
        }
    }
    emitted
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
