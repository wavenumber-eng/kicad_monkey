//! High-speed Gerber X2/X1 writer over canonical whole-nm `+Y`-up `FabViewData`.

use crate::geom::{
    AreaShape, ChamferCorners, CoordNm, FabArea, FabLand, FabLayer, FabLayerItems, FabProfile,
    FabStroke, LayerRole, LayerSide, Placement2D, Ring2D, RingSeg, StrokePath,
};
use crate::layer_map::PROFILE_KEY;
use crate::{FabFile, FabViewData};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Gerber generation options.
#[derive(Clone, Debug)]
pub struct GerberOptions {
    pub stem: String,
    pub x2: bool,
    pub use_aux_origin: bool,
    pub include_profile: bool,
    pub include_silk: bool,
}

impl Default for GerberOptions {
    fn default() -> Self {
        Self {
            stem: "board".to_owned(),
            x2: true,
            use_aux_origin: false,
            include_profile: true,
            include_silk: true,
        }
    }
}

/// Emit Gerber X2/X1 files for all standard manufacturing layers of `view`.
#[must_use]
pub fn write_gerbers(view: &FabViewData, opts: &GerberOptions) -> Vec<FabFile> {
    let shift = if opts.use_aux_origin {
        CoordNm::new(-view.aux_origin.x, -view.aux_origin.y)
    } else {
        CoordNm::new(0, 0)
    };
    let mut files = Vec::new();
    for layer in &view.layers {
        if layer.role == LayerRole::Profile {
            if opts.include_profile
                && let Some(profile) = view.profile.as_ref()
            {
                let text = render_profile_gerber(profile, shift, opts.x2);
                files.push(FabFile {
                    name: format!("{}.GM1", opts.stem),
                    data: text.into_bytes(),
                    key: Some(PROFILE_KEY.to_owned()),
                    role: "profile".to_owned(),
                    plated: None,
                    span: None,
                });
            }
            continue;
        }
        if layer.role == LayerRole::Silkscreen && !opts.include_silk {
            continue;
        }
        if !matches!(
            layer.role,
            LayerRole::Conductor | LayerRole::SolderMask | LayerRole::Paste | LayerRole::Silkscreen
        ) {
            continue;
        }
        let items = view.layers_items.get(&layer.key);
        let empty = FabLayerItems::default();
        let items = items.unwrap_or(&empty);
        if items.is_empty() {
            continue;
        }
        let text = render_layer_gerber(layer, view.copper_count, items, shift, opts.x2);
        let ext = protel_extension(layer);
        files.push(FabFile {
            name: format!("{}.{ext}", opts.stem),
            data: text.into_bytes(),
            key: Some(layer.key.clone()),
            role: role_name(layer.role).to_owned(),
            plated: None,
            span: None,
        });
    }
    files
}

/// Render a single virtual layer's items as a Gerber X2/X1 file.
#[must_use]
pub fn render_virtual_gerber(key: &str, items: &FabLayerItems, shift: CoordNm, x2: bool) -> String {
    let layer = FabLayer {
        key: key.to_owned(),
        kicad_name: key.to_owned(),
        role: LayerRole::Virtual,
        side: LayerSide::None,
        positive: true,
        copper_index: None,
    };
    render_layer_gerber(&layer, 2, items, shift, x2)
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum ApertureKey {
    Circle(i64),
    Rect(i64, i64),
    Obround(i64, i64),
}

struct ApertureTable {
    map: HashMap<ApertureKey, usize>,
    ordered: Vec<(usize, ApertureKey)>,
}

impl ApertureTable {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            ordered: Vec::new(),
        }
    }

    fn intern(&mut self, key: ApertureKey) -> usize {
        if let Some(&code) = self.map.get(&key) {
            return code;
        }
        let code = 10 + self.ordered.len();
        self.map.insert(key.clone(), code);
        self.ordered.push((code, key));
        code
    }

    fn write_defs(&self, out: &mut String) {
        for (code, key) in &self.ordered {
            match *key {
                ApertureKey::Circle(d) => {
                    let _ = writeln!(out, "%ADD{code}C,{:.6}*%", nm_to_mm(d.max(1)));
                }
                ApertureKey::Rect(w, h) => {
                    let _ = writeln!(
                        out,
                        "%ADD{code}R,{:.6}X{:.6}*%",
                        nm_to_mm(w.max(1)),
                        nm_to_mm(h.max(1))
                    );
                }
                ApertureKey::Obround(w, h) => {
                    let _ = writeln!(
                        out,
                        "%ADD{code}O,{:.6}X{:.6}*%",
                        nm_to_mm(w.max(1)),
                        nm_to_mm(h.max(1))
                    );
                }
            }
        }
    }
}

fn render_layer_gerber(
    layer: &FabLayer,
    copper_count: usize,
    items: &FabLayerItems,
    shift: CoordNm,
    x2: bool,
) -> String {
    let mut apertures = ApertureTable::new();
    let mut body = String::with_capacity(4096);
    let mut cur_d: Option<usize> = None;

    // 1. Filled areas (zones, custom pad polygons, text outlines)
    for area in &items.areas {
        write_area(&mut body, area, shift, &mut apertures, &mut cur_d);
    }

    // 2. Flashed lands (pads and vias)
    for land in &items.lands {
        write_land(&mut body, land, shift, &mut apertures, &mut cur_d);
    }

    // 3. Swept strokes (tracks, graphics, text strokes)
    for stroke in &items.strokes {
        write_stroke(&mut body, stroke, shift, &mut apertures, &mut cur_d);
    }

    let mut out = String::with_capacity(body.len() + 512);
    write_header(&mut out, layer, copper_count, x2);
    apertures.write_defs(&mut out);
    out.push_str(&body);
    out.push_str("M02*\n");
    out
}

fn render_profile_gerber(profile: &FabProfile, shift: CoordNm, x2: bool) -> String {
    let mut out = String::with_capacity(1024);
    if x2 {
        out.push_str(concat!(
            "%TF.GenerationSoftware,Wavenumber,kicad-monkey-fab,",
            env!("CARGO_PKG_VERSION"),
            "*%\n"
        ));
        out.push_str("%TF.FileFunction,Profile,NP*%\n");
        out.push_str("%TF.FilePolarity,Positive*%\n");
    }
    out.push_str("%FSLAX46Y46*%\n%MOMM*%\n%LPD*%\n%ADD10C,0.100000*%\nD10*\nG75*\n");
    write_ring_outline_stroke(&mut out, &profile.outer, shift);
    for cutout in &profile.cutouts {
        write_ring_outline_stroke(&mut out, cutout, shift);
    }
    out.push_str("M02*\n");
    out
}

fn write_header(out: &mut String, layer: &FabLayer, copper_count: usize, x2: bool) {
    if x2 {
        out.push_str(concat!(
            "%TF.GenerationSoftware,Wavenumber,kicad-monkey-fab,",
            env!("CARGO_PKG_VERSION"),
            "*%\n"
        ));
        let func = file_function(layer, copper_count);
        let _ = writeln!(out, "%TF.FileFunction,{func}*%");
        let pol = if layer.role == LayerRole::SolderMask || !layer.positive {
            "Negative"
        } else {
            "Positive"
        };
        let _ = writeln!(out, "%TF.FilePolarity,{pol}*%");
    }
    out.push_str("%FSLAX46Y46*%\n%MOMM*%\n%LPD*%\nG75*\n");
}

fn file_function(layer: &FabLayer, copper_count: usize) -> String {
    match layer.role {
        LayerRole::Conductor => {
            let idx = layer.copper_index.unwrap_or(1);
            let side = match layer.side {
                LayerSide::Top => "Top",
                LayerSide::Bottom => "Bot",
                LayerSide::Internal | LayerSide::None => "Inr",
            };
            format!("Copper,L{idx},{side}")
        }
        LayerRole::SolderMask => match layer.side {
            LayerSide::Bottom => "Soldermask,Bot".to_owned(),
            _ => "Soldermask,Top".to_owned(),
        },
        LayerRole::Paste => match layer.side {
            LayerSide::Bottom => "Paste,Bot".to_owned(),
            _ => "Paste,Top".to_owned(),
        },
        LayerRole::Silkscreen => match layer.side {
            LayerSide::Bottom => "Legend,Bot".to_owned(),
            _ => "Legend,Top".to_owned(),
        },
        LayerRole::Profile => format!("Profile,NP,L{copper_count}"),
        LayerRole::Mechanical | LayerRole::Virtual => format!("Other,{}", layer.key),
    }
}

fn select_aperture(body: &mut String, cur_d: &mut Option<usize>, d: usize) {
    if *cur_d != Some(d) {
        let _ = writeln!(body, "D{d}*");
        *cur_d = Some(d);
    }
}

fn write_land(
    body: &mut String,
    land: &FabLand,
    shift: CoordNm,
    apertures: &mut ApertureTable,
    cur_d: &mut Option<usize>,
) {
    let p = land.placement;
    let angle_norm = p.angle_deg.rem_euclid(360.0);
    let is_0_180 = angle_norm.abs() < 1e-4
        || (angle_norm - 180.0).abs() < 1e-4
        || (angle_norm - 360.0).abs() < 1e-4;
    let is_90_270 = (angle_norm - 90.0).abs() < 1e-4 || (angle_norm - 270.0).abs() < 1e-4;

    match &land.shape {
        AreaShape::Disk { radius } => {
            let d = apertures.intern(ApertureKey::Circle((radius * 2).max(1)));
            select_aperture(body, cur_d, d);
            let _ = writeln!(body, "X{}Y{}D03*", p.tx + shift.x, p.ty + shift.y);
        }
        AreaShape::Rect { width, height } if is_0_180 || is_90_270 => {
            let (w, h) = if is_90_270 {
                (*height, *width)
            } else {
                (*width, *height)
            };
            let d = apertures.intern(ApertureKey::Rect(w, h));
            select_aperture(body, cur_d, d);
            let _ = writeln!(body, "X{}Y{}D03*", p.tx + shift.x, p.ty + shift.y);
        }
        AreaShape::Capsule { length, width } if is_0_180 || is_90_270 => {
            let (w, h) = if is_90_270 {
                (*width, *length)
            } else {
                (*length, *width)
            };
            let d = apertures.intern(ApertureKey::Obround(w, h));
            select_aperture(body, cur_d, d);
            let _ = writeln!(body, "X{}Y{}D03*", p.tx + shift.x, p.ty + shift.y);
        }
        other => {
            let poly = shape_to_board_polygon(other, p);
            if poly.len() >= 3 {
                write_polygon_region(body, &poly, shift);
            }
        }
    }
}

fn write_area(
    body: &mut String,
    area: &FabArea,
    shift: CoordNm,
    apertures: &mut ApertureTable,
    cur_d: &mut Option<usize>,
) {
    match &area.shape {
        AreaShape::Disk { radius } => {
            let d = apertures.intern(ApertureKey::Circle((radius * 2).max(1)));
            select_aperture(body, cur_d, d);
            let _ = writeln!(
                body,
                "X{}Y{}D03*",
                area.placement.tx + shift.x,
                area.placement.ty + shift.y
            );
        }
        AreaShape::Region { outer, .. } => {
            let poly = outer.flatten_polygon(24);
            if poly.len() >= 3 {
                write_polygon_region(body, &poly, shift);
            }
        }
        other => {
            let poly = shape_to_board_polygon(other, area.placement);
            if poly.len() >= 3 {
                write_polygon_region(body, &poly, shift);
            }
        }
    }
}

fn write_stroke(
    body: &mut String,
    stroke: &FabStroke,
    shift: CoordNm,
    apertures: &mut ApertureTable,
    cur_d: &mut Option<usize>,
) {
    let d = apertures.intern(ApertureKey::Circle(stroke.width.max(1)));
    select_aperture(body, cur_d, d);
    match stroke.path {
        StrokePath::Line { start, end } => {
            let _ = writeln!(
                body,
                "G01*\nX{}Y{}D02*\nX{}Y{}D01*",
                start.x + shift.x,
                start.y + shift.y,
                end.x + shift.x,
                end.y + shift.y
            );
        }
        StrokePath::Arc {
            start,
            end,
            center,
            ccw,
            ..
        } => {
            let cmd = if ccw { "G03" } else { "G02" };
            let i = center.x - start.x;
            let j = center.y - start.y;
            let _ = writeln!(
                body,
                "X{}Y{}D02*\n{cmd}*X{}Y{}I{i}J{j}D01*\nG01*",
                start.x + shift.x,
                start.y + shift.y,
                end.x + shift.x,
                end.y + shift.y
            );
        }
        StrokePath::FullCircle { center, radius } => {
            let sx = center.x + radius + shift.x;
            let sy = center.y + shift.y;
            let _ = writeln!(
                body,
                "X{sx}Y{sy}D02*\nG03*X{sx}Y{sy}I{}J0D01*\nG01*",
                -radius
            );
        }
    }
}

fn write_polygon_region(body: &mut String, pts: &[CoordNm], shift: CoordNm) {
    if pts.len() < 3 {
        return;
    }
    body.push_str("G36*\nG01*\n");
    let first = pts[0];
    let _ = writeln!(body, "X{}Y{}D02*", first.x + shift.x, first.y + shift.y);
    for pt in pts.iter().skip(1) {
        let _ = writeln!(body, "X{}Y{}D01*", pt.x + shift.x, pt.y + shift.y);
    }
    let _ = writeln!(
        body,
        "X{}Y{}D01*\nG37*",
        first.x + shift.x,
        first.y + shift.y
    );
}

fn write_ring_outline_stroke(out: &mut String, ring: &Ring2D, shift: CoordNm) {
    let n = ring.points.len();
    if n < 2 {
        return;
    }
    let first = ring.points[0];
    let _ = writeln!(
        out,
        "G01*\nX{}Y{}D02*",
        first.x + shift.x,
        first.y + shift.y
    );
    for i in 0..n {
        let p0 = ring.points[i];
        let p1 = ring.points[(i + 1) % n];
        match ring.segs.get(i).copied().unwrap_or(RingSeg::Line) {
            RingSeg::Line => {
                let _ = writeln!(out, "G01*X{}Y{}D01*", p1.x + shift.x, p1.y + shift.y);
            }
            RingSeg::Arc { center, ccw, .. } => {
                let cmd = if ccw { "G03" } else { "G02" };
                let dx = center.x - p0.x;
                let dy = center.y - p0.y;
                let _ = writeln!(
                    out,
                    "{cmd}*X{}Y{}I{dx}J{dy}D01*",
                    p1.x + shift.x,
                    p1.y + shift.y
                );
            }
        }
    }
}

/// Tessellate any local `AreaShape` into board-space polygon vertices (`+Y` up, whole nm).
#[must_use]
pub fn shape_to_board_polygon(shape: &AreaShape, placement: Placement2D) -> Vec<CoordNm> {
    let local: Vec<(f64, f64)> = match shape {
        AreaShape::Disk { radius } => {
            let r = *radius as f64;
            (0..32)
                .map(|i| {
                    let a = std::f64::consts::TAU * (i as f64 / 32.0);
                    let (s, c) = a.sin_cos();
                    (r * c, r * s)
                })
                .collect()
        }
        AreaShape::Rect { width, height } => {
            let hw = *width as f64 * 0.5;
            let hh = *height as f64 * 0.5;
            vec![(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
        }
        AreaShape::Capsule { length, width } => capsule_local_pts(*length as f64, *width as f64),
        AreaShape::RoundedRect {
            width,
            height,
            radius,
        } => roundrect_local_pts(*width as f64, *height as f64, *radius as f64),
        AreaShape::ChamferedRect {
            width,
            height,
            chamfer,
            corners,
        } => chamfered_local_pts(*width as f64, *height as f64, *chamfer as f64, *corners),
        AreaShape::Trapezoid {
            width,
            height,
            delta_x,
            delta_y,
        } => trapezoid_local_pts(
            *width as f64,
            *height as f64,
            *delta_x as f64,
            *delta_y as f64,
        ),
        AreaShape::Region { outer, .. } => return outer.flatten_polygon(24),
    };
    local
        .into_iter()
        .map(|(lx, ly)| placement.transform(lx, ly))
        .collect()
}

fn capsule_local_pts(length: f64, width: f64) -> Vec<(f64, f64)> {
    let r = width * 0.5;
    let half_flat = ((length - width) * 0.5).max(0.0);
    let mut pts = Vec::with_capacity(32);
    let steps = 12;
    for i in 0..=steps {
        let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * (i as f64 / steps as f64);
        let (s, c) = a.sin_cos();
        pts.push((half_flat + r * c, r * s));
    }
    for i in 0..=steps {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * (i as f64 / steps as f64);
        let (s, c) = a.sin_cos();
        pts.push((-half_flat + r * c, r * s));
    }
    pts
}

fn roundrect_local_pts(width: f64, height: f64, radius: f64) -> Vec<(f64, f64)> {
    let r = radius.min(width * 0.5).min(height * 0.5);
    let ix = width * 0.5 - r;
    let iy = height * 0.5 - r;
    let corners = [
        (ix, -iy, -std::f64::consts::FRAC_PI_2),
        (ix, iy, 0.0),
        (-ix, iy, std::f64::consts::FRAC_PI_2),
        (-ix, -iy, std::f64::consts::PI),
    ];
    let steps = 6;
    let mut pts = Vec::with_capacity(4 * (steps + 1));
    for (cx, cy, a0) in corners {
        for i in 0..=steps {
            let a = a0 + std::f64::consts::FRAC_PI_2 * (i as f64 / steps as f64);
            let (s, c) = a.sin_cos();
            pts.push((cx + r * c, cy + r * s));
        }
    }
    pts
}

fn chamfered_local_pts(
    width: f64,
    height: f64,
    chamfer: f64,
    corners: ChamferCorners,
) -> Vec<(f64, f64)> {
    let hw = width * 0.5;
    let hh = height * 0.5;
    let c = chamfer.min(hw).min(hh);
    let mut pts = Vec::with_capacity(8);
    if corners.lower_left {
        pts.push((-hw, -hh + c));
        pts.push((-hw + c, -hh));
    } else {
        pts.push((-hw, -hh));
    }
    if corners.lower_right {
        pts.push((hw - c, -hh));
        pts.push((hw, -hh + c));
    } else {
        pts.push((hw, -hh));
    }
    if corners.upper_right {
        pts.push((hw, hh - c));
        pts.push((hw - c, hh));
    } else {
        pts.push((hw, hh));
    }
    if corners.upper_left {
        pts.push((-hw + c, hh));
        pts.push((-hw, hh - c));
    } else {
        pts.push((-hw, hh));
    }
    pts
}

fn trapezoid_local_pts(width: f64, height: f64, dx: f64, dy: f64) -> Vec<(f64, f64)> {
    let hw = width * 0.5;
    let hh = height * 0.5;
    let hdx = dx * 0.5;
    let hdy = dy * 0.5;
    vec![
        (-hw - hdy, -hh + hdx),
        (hw + hdy, -hh - hdx),
        (hw - hdy, hh + hdx),
        (-hw + hdy, hh - hdx),
    ]
}

fn protel_extension(layer: &FabLayer) -> String {
    match layer.key.as_str() {
        "TOP" => "GTL".to_owned(),
        "BOTTOM" => "GBL".to_owned(),
        "TOPSOLDER" => "GTS".to_owned(),
        "BOTTOMSOLDER" => "GBS".to_owned(),
        "TOPPASTE" => "GTP".to_owned(),
        "BOTTOMPASTE" => "GBP".to_owned(),
        "TOPOVERLAY" => "GTO".to_owned(),
        "BOTTOMOVERLAY" => "GBO".to_owned(),
        PROFILE_KEY => "GM1".to_owned(),
        other if other.starts_with("MID") => format!("G{}", other.trim_start_matches("MID")),
        other => format!("{other}.gbr"),
    }
}

fn role_name(role: LayerRole) -> &'static str {
    match role {
        LayerRole::Conductor => "conductor",
        LayerRole::SolderMask => "solder_mask",
        LayerRole::Paste => "paste",
        LayerRole::Silkscreen => "silkscreen",
        LayerRole::Profile => "profile",
        LayerRole::Mechanical => "mechanical",
        LayerRole::Virtual => "virtual",
    }
}

fn nm_to_mm(nm: i64) -> f64 {
    nm as f64 / 1_000_000.0
}
