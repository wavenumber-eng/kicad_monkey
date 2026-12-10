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
        AreaShape::Region { outer, holes } => {
            let transform_ring = |ring: &Ring2D| -> Vec<CoordNm> {
                ring.flatten_polygon(24)
                    .into_iter()
                    .map(|p| area.placement.transform(p.x as f64, p.y as f64))
                    .collect()
            };
            let ext = transform_ring(outer);
            if ext.len() >= 3 {
                let hole_polys: Vec<Vec<CoordNm>> = holes
                    .iter()
                    .map(transform_ring)
                    .filter(|h| h.len() >= 3)
                    .collect();
                let joined = if hole_polys.is_empty() {
                    ext
                } else {
                    join_region_holes(ext, hole_polys)
                };
                if joined.len() >= 3 {
                    write_polygon_region(body, &joined, shift);
                }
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

fn signed_area_2x_nm(pts: &[CoordNm]) -> i128 {
    let n = pts.len();
    if n < 3 {
        return 0;
    }
    let origin = pts[0];
    let mut sum: i128 = 0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let ax = i128::from(a.x - origin.x);
        let ay = i128::from(a.y - origin.y);
        let bx = i128::from(b.x - origin.x);
        let by = i128::from(b.y - origin.y);
        sum += ax * by - bx * ay;
    }
    sum
}

fn orient_ring_nm(mut pts: Vec<CoordNm>, ccw: bool) -> Vec<CoordNm> {
    if pts.len() > 1 && pts.last() == pts.first() {
        pts.pop();
    }
    if pts.len() >= 3 && (signed_area_2x_nm(&pts) > 0) != ccw {
        pts.reverse();
    }
    pts
}

struct CutNode {
    pt: CoordNm,
    next: usize,
}

struct OrigSeg {
    start_node: usize,
    end_pt: CoordNm,
    rank: usize,
    splits: Vec<(f64, usize)>,
}

impl OrigSeg {
    fn start_for(&self, t: f64) -> usize {
        let idx = self.splits.partition_point(|(st, _)| *st <= t);
        if idx == 0 {
            self.start_node
        } else {
            self.splits[idx - 1].1
        }
    }

    fn add_split(&mut self, t: f64, rest_node: usize) {
        let idx = self.splits.partition_point(|(st, _)| *st <= t);
        self.splits.insert(idx, (t, rest_node));
    }
}

/// Find the leftmost `+X` hit from `hp` onto original ring segments with `rank < cur_rank`.
///
/// Because outer rings are CCW and hole rings are CW, the polygon interior is always
/// to the left of every directed segment. Therefore a ray travelling `+X` through the
/// interior hits front-facing upward edges (`end.y > start.y`) first; horizontal edges
/// are considered only if strictly closer than any upward hit. Bridge edges inserted by
/// prior holes are never indexed in `segs`, eliminating self-crossing splices at shared
/// bridge vertices.
fn find_orig_seg_hit(
    nodes: &[CutNode],
    segs: &[OrigSeg],
    hp: CoordNm,
    cur_rank: usize,
) -> Option<(usize, f64, CoordNm)> {
    let mut best: Option<(f64, bool, usize, f64, CoordNm)> = None;
    for (seg_idx, seg) in segs.iter().enumerate() {
        if seg.rank >= cur_rank {
            continue;
        }
        let a = nodes[seg.start_node].pt;
        let b = seg.end_pt;
        let (x, t, is_upward) = if b.y > a.y {
            if hp.y < a.y || hp.y > b.y {
                continue;
            }
            let t = (hp.y - a.y) as f64 / (b.y - a.y) as f64;
            let ix = a.x as f64 + t * (b.x - a.x) as f64;
            if ix < hp.x as f64 - 0.5 {
                continue;
            }
            (ix.max(hp.x as f64), t.clamp(0.0, 1.0), true)
        } else if a.y == hp.y && b.y == hp.y {
            let lo_x = a.x.min(b.x);
            let hi_x = a.x.max(b.x);
            if hi_x < hp.x {
                continue;
            }
            let hit_x = hp.x.max(lo_x);
            let t = if b.x == a.x {
                0.0
            } else {
                ((hit_x - a.x) as f64 / (b.x - a.x) as f64).clamp(0.0, 1.0)
            };
            (hit_x as f64, t, false)
        } else {
            continue;
        };
        let hit = CoordNm::new((x.round() as i64).max(hp.x), hp.y);
        let better = match best {
            None => true,
            Some((bx, bup, _, _, _)) => {
                x < bx - 0.5 || ((x - bx).abs() <= 0.5 && is_upward && !bup)
            }
        };
        if better {
            best = Some((x, is_upward, seg_idx, t, hit));
        }
    }
    best.map(|(_, _, seg_idx, t, hit)| (seg_idx, t, hit))
}

fn push_ring_nodes(
    nodes: &mut Vec<CutNode>,
    segs: &mut Vec<OrigSeg>,
    pts: &[CoordNm],
    rank: usize,
) -> usize {
    let base = nodes.len();
    let m = pts.len();
    for (i, &pt) in pts.iter().enumerate() {
        nodes.push(CutNode {
            pt,
            next: base + (i + 1) % m,
        });
    }
    for i in 0..m {
        segs.push(OrigSeg {
            start_node: base + i,
            end_pt: pts[(i + 1) % m],
            rank,
            splits: Vec::new(),
        });
    }
    base
}

/// Join interior holes into a single CCW outer contour via Ucamco 4.10.3
/// horizontal `+X` cut-in bridges (matching Python `fab/gerber/_regions.py`).
fn join_region_holes(outer: Vec<CoordNm>, holes: Vec<Vec<CoordNm>>) -> Vec<CoordNm> {
    let ext = orient_ring_nm(outer, true);
    if ext.len() < 3 || holes.is_empty() {
        return ext;
    }
    let mut ordered: Vec<Vec<CoordNm>> = holes
        .into_iter()
        .map(|h| orient_ring_nm(h, false))
        .filter(|h| h.len() >= 3)
        .collect();
    if ordered.is_empty() {
        return ext;
    }
    ordered.sort_by(|a, b| {
        let max_a = a.iter().map(|p| p.x).max().unwrap_or(i64::MIN);
        let max_b = b.iter().map(|p| p.x).max().unwrap_or(i64::MIN);
        max_b.cmp(&max_a)
    });

    let mut nodes: Vec<CutNode> = Vec::with_capacity(ext.len() * 2);
    let mut segs: Vec<OrigSeg> = Vec::with_capacity(ext.len() * 2);
    let ext_len = ext.len();
    let head = push_ring_nodes(&mut nodes, &mut segs, &ext, 0);

    for (hole_idx, hole) in ordered.into_iter().enumerate() {
        let rank = hole_idx + 1;
        let Some((at, &hp)) = hole
            .iter()
            .enumerate()
            .max_by(|(ia, a), (ib, b)| a.x.cmp(&b.x).then_with(|| ia.cmp(ib)))
        else {
            continue;
        };
        let hole_len = hole.len();
        let hole_base = push_ring_nodes(&mut nodes, &mut segs, &hole, rank);
        let entry = hole_base + at;
        let prev_in_hole = hole_base + (at + hole_len - 1) % hole_len;

        if let Some((seg_idx, t, hit)) = find_orig_seg_hit(&nodes, &segs, hp, rank) {
            let start = segs[seg_idx].start_for(t);
            let old_next = nodes[start].next;
            let out_node = nodes.len();
            nodes.push(CutNode {
                pt: hit,
                next: entry,
            });
            let rest_node = nodes.len();
            nodes.push(CutNode {
                pt: hit,
                next: old_next,
            });
            let back_node = nodes.len();
            nodes.push(CutNode {
                pt: hp,
                next: rest_node,
            });
            nodes[start].next = out_node;
            nodes[prev_in_hole].next = back_node;
            segs[seg_idx].add_split(t, rest_node);
        } else if let Some((near_idx, near_dist)) = (0..ext_len)
            .map(|i| {
                let p = nodes[head + i].pt;
                let d = ((p.x - hp.x) as f64).hypot((p.y - hp.y) as f64);
                (head + i, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            const TOUCH_NM: f64 = 100.0;
            let near_pt = nodes[near_idx].pt;
            let old_next = nodes[near_idx].next;
            let rest_node = nodes.len();
            nodes.push(CutNode {
                pt: near_pt,
                next: old_next,
            });
            let back_pt = if near_dist <= TOUCH_NM { near_pt } else { hp };
            let back_node = nodes.len();
            nodes.push(CutNode {
                pt: back_pt,
                next: rest_node,
            });
            nodes[near_idx].next = entry;
            nodes[prev_in_hole].next = back_node;
        }
    }

    let mut out: Vec<CoordNm> = Vec::with_capacity(nodes.len());
    let mut cur = head;
    for _ in 0..=nodes.len() {
        let pt = nodes[cur].pt;
        if out.last().copied() != Some(pt) {
            out.push(pt);
        }
        cur = nodes[cur].next;
        if cur == head {
            break;
        }
    }
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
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
        AreaShape::Region { outer, .. } => {
            return outer
                .flatten_polygon(24)
                .into_iter()
                .map(|p| placement.transform(p.x as f64, p.y as f64))
                .collect();
        }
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
