//! Analytic composite and per-layer SVG writers over canonical `FabViewData`.

use crate::geom::{
    AreaShape, ChamferCorners, CoordNm, FabArea, FabLand, FabLayer, FabLayerItems, FabProfile,
    FabStroke, LayerRole, LayerSide, Placement2D, Ring2D, RingSeg, StrokePath,
};
use crate::{FabFile, FabViewData};
use std::fmt::Write as _;

/// SVG export options.
#[derive(Clone, Debug)]
pub struct SvgOptions {
    pub stem: String,
    pub bottom: bool,
    pub padding_mm: f64,
    pub include_silk: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            stem: "board".to_owned(),
            bottom: false,
            padding_mm: 2.0,
            include_silk: true,
        }
    }
}

/// Render a composite board SVG (substrate, copper, mask tint, silk, drills).
#[must_use]
pub fn write_composite_svg(view: &FabViewData, opts: &SvgOptions) -> String {
    let bounds = view.bounds_nm().unwrap_or([0, 0, 10_000_000, 10_000_000]);
    let pad = (opts.padding_mm * 1_000_000.0).round() as i64;
    let vx = (bounds[0] - pad) as f64 / 1_000_000.0;
    let vy = (-(bounds[3] + pad)) as f64 / 1_000_000.0;
    let vw = ((bounds[2] - bounds[0]) + 2 * pad).max(1_000_000) as f64 / 1_000_000.0;
    let vh = ((bounds[3] - bounds[1]) + 2 * pad).max(1_000_000) as f64 / 1_000_000.0;

    let (cu_key, mask_key, silk_key) = if opts.bottom {
        ("BOTTOM", "BOTTOMSOLDER", "BOTTOMOVERLAY")
    } else {
        ("TOP", "TOPSOLDER", "TOPOVERLAY")
    };

    let mut out = String::with_capacity(8192);
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vx:.4} {vy:.4} {vw:.4} {vh:.4}\" width=\"{vw:.3}mm\" height=\"{vh:.3}mm\">"
    );
    let _ = writeln!(
        out,
        "  <rect x=\"{vx:.4}\" y=\"{vy:.4}\" width=\"{vw:.4}\" height=\"{vh:.4}\" fill=\"#11151a\"/>"
    );

    if let Some(profile) = view.profile.as_ref() {
        let outer_d = ring_path_d(&profile.outer, Placement2D::identity());
        if profile.cutouts.is_empty() {
            let _ = writeln!(
                out,
                "  <g id=\"substrate\"><path d=\"{outer_d}\" fill=\"#1a4d2e\" stroke=\"#c9d1d9\" stroke-width=\"0.12\"/></g>"
            );
        } else {
            let _ = writeln!(
                out,
                "  <defs><mask id=\"substrate-cutouts\" maskUnits=\"userSpaceOnUse\" x=\"{vx:.4}\" y=\"{vy:.4}\" width=\"{vw:.4}\" height=\"{vh:.4}\">"
            );
            let _ = writeln!(
                out,
                "    <path d=\"{outer_d}\" fill=\"white\" stroke=\"none\"/>"
            );
            for cutout in &profile.cutouts {
                let cd = ring_path_d(cutout, Placement2D::identity());
                let _ = writeln!(out, "    <path d=\"{cd}\" fill=\"black\" stroke=\"none\"/>");
            }
            out.push_str("  </mask></defs>\n");
            let _ = writeln!(
                out,
                "  <g id=\"substrate\"><path d=\"{outer_d}\" fill=\"#1a4d2e\" stroke=\"#c9d1d9\" stroke-width=\"0.12\" mask=\"url(#substrate-cutouts)\"/>"
            );
            for cutout in &profile.cutouts {
                let cd = ring_path_d(cutout, Placement2D::identity());
                let _ = writeln!(
                    out,
                    "    <path d=\"{cd}\" fill=\"none\" stroke=\"#c9d1d9\" stroke-width=\"0.12\"/>"
                );
            }
            out.push_str("  </g>\n");
        }
    }

    if let Some(items) = view.layers_items.get(cu_key) {
        let _ = writeln!(out, "  <g id=\"copper-{cu_key}\">");
        write_layer_items_svg(&mut out, items, "#c89d42");
        out.push_str("  </g>\n");
    }

    if let Some(items) = view.layers_items.get(mask_key) {
        let _ = writeln!(out, "  <g id=\"mask-{mask_key}\" opacity=\"0.85\">");
        write_layer_items_svg(&mut out, items, "#e5c158");
        out.push_str("  </g>\n");
    }

    if opts.include_silk
        && let Some(items) = view.layers_items.get(silk_key)
    {
        let _ = writeln!(out, "  <g id=\"silk-{silk_key}\">");
        write_layer_items_svg(&mut out, items, "#f0f3f6");
        out.push_str("  </g>\n");
    }

    if !view.holes.is_empty() {
        out.push_str("  <g id=\"drills\">\n");
        for hole in &view.holes {
            if let Some((p0, p1)) = hole.slot_rout {
                let _ = writeln!(
                    out,
                    "    <line x1=\"{:.4}\" y1=\"{:.4}\" x2=\"{:.4}\" y2=\"{:.4}\" stroke=\"#11151a\" stroke-width=\"{:.4}\" stroke-linecap=\"round\"/>",
                    p0.x as f64 / 1e6,
                    -(p0.y as f64) / 1e6,
                    p1.x as f64 / 1e6,
                    -(p1.y as f64) / 1e6,
                    hole.diameter as f64 / 1e6
                );
            } else {
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{:.4}\" cy=\"{:.4}\" r=\"{:.4}\" fill=\"#11151a\"/>",
                    hole.center.x as f64 / 1e6,
                    -(hole.center.y as f64) / 1e6,
                    (hole.diameter as f64 / 2.0) / 1e6
                );
            }
        }
        out.push_str("  </g>\n");
    }

    out.push_str("</svg>\n");
    out
}

/// Render individual per-layer SVG files for all non-empty manufacturing layers.
#[must_use]
pub fn write_layer_svgs(view: &FabViewData, opts: &SvgOptions) -> Vec<FabFile> {
    let bounds = view.bounds_nm().unwrap_or([0, 0, 10_000_000, 10_000_000]);
    let pad = (opts.padding_mm * 1_000_000.0).round() as i64;
    let vx = (bounds[0] - pad) as f64 / 1_000_000.0;
    let vy = (-(bounds[3] + pad)) as f64 / 1_000_000.0;
    let vw = ((bounds[2] - bounds[0]) + 2 * pad).max(1_000_000) as f64 / 1_000_000.0;
    let vh = ((bounds[3] - bounds[1]) + 2 * pad).max(1_000_000) as f64 / 1_000_000.0;

    let mut files = Vec::new();
    for layer in &view.layers {
        if layer.role == LayerRole::Profile {
            if let Some(profile) = view.profile.as_ref() {
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vx:.4} {vy:.4} {vw:.4} {vh:.4}\" width=\"{vw:.3}mm\" height=\"{vh:.3}mm\">\n  <path d=\"{}\" fill=\"none\" stroke=\"#eab308\" stroke-width=\"0.15\"/>\n</svg>\n",
                    profile_path_d(profile)
                );
                files.push(FabFile {
                    name: format!("{}-{}.svg", opts.stem, layer.key),
                    data: svg.into_bytes(),
                    key: Some(layer.key.clone()),
                    role: "svg_layer".to_owned(),
                    plated: None,
                    span: None,
                });
            }
            continue;
        }
        let Some(items) = view.layers_items.get(&layer.key) else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let color = layer_color(layer);
        let mut svg = String::with_capacity(4096);
        let _ = writeln!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vx:.4} {vy:.4} {vw:.4} {vh:.4}\" width=\"{vw:.3}mm\" height=\"{vh:.3}mm\">"
        );
        let _ = writeln!(
            svg,
            "  <rect x=\"{vx:.4}\" y=\"{vy:.4}\" width=\"{vw:.4}\" height=\"{vh:.4}\" fill=\"#0d1117\"/>"
        );
        write_layer_items_svg(&mut svg, items, color);
        svg.push_str("</svg>\n");
        files.push(FabFile {
            name: format!("{}-{}.svg", opts.stem, layer.key),
            data: svg.into_bytes(),
            key: Some(layer.key.clone()),
            role: "svg_layer".to_owned(),
            plated: None,
            span: None,
        });
    }
    files
}

fn layer_color(layer: &FabLayer) -> &'static str {
    match (layer.role, layer.side) {
        (LayerRole::Conductor, LayerSide::Top) => "#ef4444",
        (LayerRole::Conductor, LayerSide::Bottom) => "#3b82f6",
        (LayerRole::Conductor, _) => "#f59e0b",
        (LayerRole::SolderMask, _) => "#a855f7",
        (LayerRole::Paste, _) => "#94a3b8",
        (LayerRole::Silkscreen, _) => "#f8fafc",
        _ => "#22c55e",
    }
}

fn write_layer_items_svg(out: &mut String, items: &FabLayerItems, color: &str) {
    for area in &items.areas {
        write_area_svg(out, area, color);
    }
    for stroke in &items.strokes {
        write_stroke_svg(out, stroke, color);
    }
    for land in &items.lands {
        write_land_svg(out, land, color);
    }
}

fn write_land_svg(out: &mut String, land: &FabLand, color: &str) {
    write_shape_svg(out, &land.shape, land.placement, color);
}

fn write_area_svg(out: &mut String, area: &FabArea, color: &str) {
    write_shape_svg(out, &area.shape, area.placement, color);
}

fn write_shape_svg(out: &mut String, shape: &AreaShape, pl: Placement2D, color: &str) {
    match shape {
        AreaShape::Disk { radius } => {
            let _ = writeln!(
                out,
                "    <circle cx=\"{:.4}\" cy=\"{:.4}\" r=\"{:.4}\" fill=\"{color}\"/>",
                pl.tx as f64 / 1e6,
                -(pl.ty as f64) / 1e6,
                *radius as f64 / 1e6
            );
        }
        AreaShape::Rect { width, height } => {
            let w = *width as f64 / 1e6;
            let h = *height as f64 / 1e6;
            let tf = svg_transform(pl);
            let _ = writeln!(
                out,
                "    <rect x=\"{:.4}\" y=\"{:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" fill=\"{color}\"{tf}/>",
                -w / 2.0,
                -h / 2.0
            );
        }
        AreaShape::Capsule { length, width } => {
            let w = *length as f64 / 1e6;
            let h = *width as f64 / 1e6;
            let r = (w.min(h)) / 2.0;
            let tf = svg_transform(pl);
            let _ = writeln!(
                out,
                "    <rect x=\"{:.4}\" y=\"{:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" rx=\"{r:.4}\" ry=\"{r:.4}\" fill=\"{color}\"{tf}/>",
                -w / 2.0,
                -h / 2.0
            );
        }
        AreaShape::RoundedRect {
            width,
            height,
            radius,
        } => {
            let w = *width as f64 / 1e6;
            let h = *height as f64 / 1e6;
            let r = (*radius as f64 / 1e6).min(w.min(h) / 2.0);
            let tf = svg_transform(pl);
            let _ = writeln!(
                out,
                "    <rect x=\"{:.4}\" y=\"{:.4}\" width=\"{w:.4}\" height=\"{h:.4}\" rx=\"{r:.4}\" ry=\"{r:.4}\" fill=\"{color}\"{tf}/>",
                -w / 2.0,
                -h / 2.0
            );
        }
        AreaShape::ChamferedRect {
            width,
            height,
            chamfer,
            corners,
        } => {
            let pts = chamfered_rect_points(*width, *height, *chamfer, *corners, pl);
            write_polygon_svg(out, &pts, color);
        }
        AreaShape::Trapezoid {
            width,
            height,
            delta_x,
            delta_y,
        } => {
            let hw = *width as f64 / 2.0;
            let hh = *height as f64 / 2.0;
            let dx = *delta_x as f64 / 2.0;
            let dy = *delta_y as f64 / 2.0;
            let pts = [
                pl.transform(-hw - dy, -hh - dx),
                pl.transform(hw + dy, -hh + dx),
                pl.transform(hw - dy, hh - dx),
                pl.transform(-hw + dy, hh + dx),
            ];
            write_polygon_svg(out, &pts, color);
        }
        AreaShape::Region { outer, holes } => {
            let mut d = ring_path_d(outer, pl);
            for h in holes {
                d.push(' ');
                d.push_str(&ring_path_d(h, pl));
            }
            let _ = writeln!(
                out,
                "    <path d=\"{d}\" fill=\"{color}\" fill-rule=\"evenodd\"/>"
            );
        }
    }
}

fn write_stroke_svg(out: &mut String, stroke: &FabStroke, color: &str) {
    let w = (stroke.width.max(10_000) as f64) / 1e6;
    match stroke.path {
        StrokePath::Line { start, end } => {
            let _ = writeln!(
                out,
                "    <line x1=\"{:.4}\" y1=\"{:.4}\" x2=\"{:.4}\" y2=\"{:.4}\" stroke=\"{color}\" stroke-width=\"{w:.4}\" stroke-linecap=\"round\"/>",
                start.x as f64 / 1e6,
                -(start.y as f64) / 1e6,
                end.x as f64 / 1e6,
                -(end.y as f64) / 1e6
            );
        }
        StrokePath::Arc {
            start,
            end,
            center,
            ccw,
            major,
        } => {
            let r = ((start.x - center.x) as f64).hypot((start.y - center.y) as f64) / 1e6;
            // In SVG (+Y down), CCW in +Y-up corresponds to sweep=0.
            let sweep = if ccw { 0 } else { 1 };
            let large = i32::from(major);
            let _ = writeln!(
                out,
                "    <path d=\"M{:.4},{:.4} A{r:.4},{r:.4} 0 {large},{sweep} {:.4},{:.4}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{w:.4}\" stroke-linecap=\"round\"/>",
                start.x as f64 / 1e6,
                -(start.y as f64) / 1e6,
                end.x as f64 / 1e6,
                -(end.y as f64) / 1e6
            );
        }
        StrokePath::FullCircle { center, radius } => {
            let _ = writeln!(
                out,
                "    <circle cx=\"{:.4}\" cy=\"{:.4}\" r=\"{:.4}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{w:.4}\"/>",
                center.x as f64 / 1e6,
                -(center.y as f64) / 1e6,
                radius as f64 / 1e6
            );
        }
    }
}

fn svg_transform(pl: Placement2D) -> String {
    let tx = pl.tx as f64 / 1e6;
    let ty = -(pl.ty as f64) / 1e6;
    if pl.angle_deg.abs() < 1e-6 {
        format!(" transform=\"translate({tx:.4},{ty:.4})\"")
    } else {
        format!(
            " transform=\"translate({tx:.4},{ty:.4}) rotate({:.4})\"",
            -pl.angle_deg
        )
    }
}

fn write_polygon_svg(out: &mut String, pts: &[CoordNm], color: &str) {
    if pts.len() < 3 {
        return;
    }
    let mut s = String::with_capacity(pts.len() * 18);
    for (i, pt) in pts.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let _ = write!(s, "{:.4},{:.4}", pt.x as f64 / 1e6, -(pt.y as f64) / 1e6);
    }
    let _ = writeln!(out, "    <polygon points=\"{s}\" fill=\"{color}\"/>");
}

fn profile_path_d(profile: &FabProfile) -> String {
    let mut d = ring_path_d(&profile.outer, Placement2D::identity());
    for cutout in &profile.cutouts {
        d.push(' ');
        d.push_str(&ring_path_d(cutout, Placement2D::identity()));
    }
    d
}

fn ring_path_d(ring: &Ring2D, pl: Placement2D) -> String {
    let n = ring.points.len();
    if n < 2 {
        return String::new();
    }
    let xf = |p: CoordNm| -> CoordNm { pl.transform(p.x as f64, p.y as f64) };
    let first = xf(ring.points[0]);
    let mut d = format!(
        "M{:.4},{:.4}",
        first.x as f64 / 1e6,
        -(first.y as f64) / 1e6
    );
    for i in 0..n {
        let p0 = xf(ring.points[i]);
        let p1 = xf(ring.points[(i + 1) % n]);
        match ring.segs.get(i).copied().unwrap_or(RingSeg::Line) {
            RingSeg::Line => {
                let _ = write!(d, " L{:.4},{:.4}", p1.x as f64 / 1e6, -(p1.y as f64) / 1e6);
            }
            RingSeg::Arc { center, ccw, major } => {
                let c = xf(center);
                let r = ((p0.x - c.x) as f64).hypot((p0.y - c.y) as f64) / 1e6;
                let sweep = if ccw { 0 } else { 1 };
                let large = i32::from(major);
                let _ = write!(
                    d,
                    " A{r:.4},{r:.4} 0 {large},{sweep} {:.4},{:.4}",
                    p1.x as f64 / 1e6,
                    -(p1.y as f64) / 1e6
                );
            }
        }
    }
    d.push('Z');
    d
}

fn chamfered_rect_points(
    width: i64,
    height: i64,
    chamfer: i64,
    corners: ChamferCorners,
    pl: Placement2D,
) -> Vec<CoordNm> {
    let hw = width as f64 / 2.0;
    let hh = height as f64 / 2.0;
    let c = (chamfer as f64).min(hw).min(hh).max(0.0);
    let mut local = Vec::with_capacity(8);
    if corners.lower_left && c > 0.0 {
        local.push((-hw, -hh + c));
        local.push((-hw + c, -hh));
    } else {
        local.push((-hw, -hh));
    }
    if corners.lower_right && c > 0.0 {
        local.push((hw - c, -hh));
        local.push((hw, -hh + c));
    } else {
        local.push((hw, -hh));
    }
    if corners.upper_right && c > 0.0 {
        local.push((hw, hh - c));
        local.push((hw - c, hh));
    } else {
        local.push((hw, hh));
    }
    if corners.upper_left && c > 0.0 {
        local.push((-hw + c, hh));
        local.push((-hw, hh - c));
    } else {
        local.push((-hw, hh));
    }
    local.into_iter().map(|(x, y)| pl.transform(x, y)).collect()
}
