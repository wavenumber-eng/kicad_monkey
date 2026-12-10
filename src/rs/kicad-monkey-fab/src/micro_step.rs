//! Pure-Rust ISO 10303-21 Micro-STEP board substrate exporter (extruded profile + cutouts + holes).

use crate::FabViewData;
use crate::geom::{AreaShape, CoordNm, Ring2D, StrokePath};
use crate::gerber::shape_to_board_polygon;
use std::fmt::Write as _;

/// Options for pure-Rust per-layer STEP extrusion (`kcr pcb-layer-step`).
#[derive(Clone, Debug)]
pub struct LayerStepOptions {
    pub layer: String,
    pub thickness_mm: f64,
    pub z_mm: f64,
    pub include_copper: bool,
    pub include_board_outline: bool,
    pub include_board_cutouts: bool,
    pub include_drills: bool,
}

impl Default for LayerStepOptions {
    fn default() -> Self {
        Self {
            layer: "B.Cu".to_owned(),
            thickness_mm: 0.035,
            z_mm: 0.0,
            include_copper: true,
            include_board_outline: true,
            include_board_cutouts: true,
            include_drills: true,
        }
    }
}

/// Output produced by [`write_layer_step`].
#[derive(Clone, Debug)]
pub struct LayerStepResult {
    pub step_text: String,
    pub layer_key: String,
    pub solid_count: usize,
    pub copper_feature_count: usize,
    pub drill_count: usize,
}

/// Emit a pure-Rust ISO 10303-21 AP214 STEP model for one selected PCB layer.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single-pass STEP assembly writes substrate outline, copper pads/tracks/zones, and drills into one AP214 file"
)]
pub fn write_layer_step(view: &FabViewData, opts: &LayerStepOptions) -> LayerStepResult {
    let layer_key = resolve_layer_selector(view, &opts.layer);
    let mut b = StepBuilder::new(&format!("{}_{layer_key}", view.name));
    let z0 = opts.z_mm;
    let z1 = z0 + opts.thickness_mm.max(0.005);

    let mut solid_ids = Vec::new();
    let mut copper_count = 0usize;
    let mut drill_count = 0usize;

    if opts.include_board_outline
        && let Some(profile) = view.profile.as_ref()
    {
        let outer_pts = ring_points_mm(&profile.outer);
        if outer_pts.len() >= 3 {
            let mut inners: Vec<Vec<(f64, f64)>> = Vec::new();
            if opts.include_board_cutouts {
                inners.extend(
                    profile
                        .cutouts
                        .iter()
                        .map(ring_points_mm)
                        .filter(|p| p.len() >= 3),
                );
            }
            if opts.include_drills {
                for hole in &view.holes {
                    let r_mm = (hole.diameter as f64 / 2.0) / 1e6;
                    if r_mm > 0.02 {
                        inners.push(circle_points_mm(hole.center, r_mm, 12));
                        drill_count += 1;
                    }
                }
            }
            let mut faces = Vec::new();
            add_extruded_plate(&mut b, &outer_pts, &inners, z0, z1, &mut faces);
            let shell = b.push(format!("CLOSED_SHELL('',({}))", join_refs(&faces)));
            solid_ids.push(b.push(format!("MANIFOLD_SOLID_BREP('board_outline',#{shell})")));
        }
    }

    if opts.include_copper
        && let Some(items) = view.layers_items.get(&layer_key)
    {
        let cu_z0 = z1;
        let cu_z1 = z1 + opts.thickness_mm.max(0.01);
        for land in &items.lands {
            let pts = poly_mm_from_shape(&land.shape, land.placement);
            if pts.len() >= 3 {
                let mut faces = Vec::new();
                add_extruded_plate(&mut b, &pts, &[], cu_z0, cu_z1, &mut faces);
                let shell = b.push(format!("CLOSED_SHELL('',({}))", join_refs(&faces)));
                copper_count += 1;
                solid_ids.push(b.push(format!(
                    "MANIFOLD_SOLID_BREP('land_{copper_count}',#{shell})"
                )));
            }
        }
        for stroke in &items.strokes {
            if let StrokePath::Line { start, end } = stroke.path {
                let half_w = (stroke.width.max(50_000) as f64 / 2.0) / 1e6;
                if let Some(pts) = ribbon_mm(start, end, half_w) {
                    let mut faces = Vec::new();
                    add_extruded_plate(&mut b, &pts, &[], cu_z0, cu_z1, &mut faces);
                    let shell = b.push(format!("CLOSED_SHELL('',({}))", join_refs(&faces)));
                    copper_count += 1;
                    solid_ids.push(b.push(format!(
                        "MANIFOLD_SOLID_BREP('track_{copper_count}',#{shell})"
                    )));
                }
            }
        }
        for area in &items.areas {
            let (pts, hole_loops) = area_outer_and_holes_mm(&area.shape, area.placement);
            if pts.len() >= 3 {
                let mut faces = Vec::new();
                add_extruded_plate(&mut b, &pts, &hole_loops, cu_z0, cu_z1, &mut faces);
                let shell = b.push(format!("CLOSED_SHELL('',({}))", join_refs(&faces)));
                copper_count += 1;
                solid_ids.push(b.push(format!(
                    "MANIFOLD_SOLID_BREP('area_{copper_count}',#{shell})"
                )));
            }
        }
    }

    let solid_count = solid_ids.len();
    let origin = b.push("CARTESIAN_POINT('',(0.0,0.0,0.0))".to_owned());
    let dir_z = b.push("DIRECTION('',(0.0,0.0,1.0))".to_owned());
    let dir_x = b.push("DIRECTION('',(1.0,0.0,0.0))".to_owned());
    let axis = b.push(format!(
        "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
    ));
    let u_len = b.push("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".to_owned());
    let u_ang = b.push("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".to_owned());
    let u_sol = b.push("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".to_owned());
    let unc = b.push(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-05),#{u_len},'distance_accuracy_value','')"
    ));
    let ctx = b.push(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{u_len},#{u_ang},#{u_sol}))REPRESENTATION_CONTEXT('Context3D','3D Context'))"
    ));
    let mut rep_items = vec![axis];
    rep_items.extend(solid_ids);
    let shape = b.push(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),#{ctx})",
        join_refs(&rep_items)
    ));
    let app_ctx = b.push("APPLICATION_CONTEXT('automotive_design')".to_owned());
    let prod_ctx = b.push(format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
    let n = step_str(&format!("{}_{layer_key}", view.name));
    let prod = b.push(format!("PRODUCT('{n}','{n}','',(#{prod_ctx}))"));
    let pdf = b.push(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pdc = b.push(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
    ));
    let pd = b.push(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = b.push(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let _ = b.push(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{shape})"));

    LayerStepResult {
        step_text: b.finish(),
        layer_key,
        solid_count,
        copper_feature_count: copper_count,
        drill_count,
    }
}

fn resolve_layer_selector(view: &FabViewData, selector: &str) -> String {
    let trimmed = selector.trim();
    if view.layers_items.contains_key(trimmed) {
        return trimmed.to_owned();
    }
    let up = trimmed.to_ascii_uppercase();
    if view.layers_items.contains_key(&up) {
        return up;
    }
    for layer in &view.layers {
        if layer.kicad_name.eq_ignore_ascii_case(trimmed) || layer.key.eq_ignore_ascii_case(trimmed)
        {
            return layer.key.clone();
        }
    }
    match up.as_str() {
        "F.CU" | "TOP" => "TOP".to_owned(),
        "B.CU" | "BOTTOM" => "BOTTOM".to_owned(),
        _ => up,
    }
}

fn poly_mm_from_shape(shape: &AreaShape, pl: crate::geom::Placement2D) -> Vec<(f64, f64)> {
    shape_to_board_polygon(shape, pl)
        .into_iter()
        .map(|p| (p.x as f64 / 1e6, p.y as f64 / 1e6))
        .collect()
}

fn ribbon_mm(start: CoordNm, end: CoordNm, half_w: f64) -> Option<Vec<(f64, f64)>> {
    let x0 = start.x as f64 / 1e6;
    let y0 = start.y as f64 / 1e6;
    let x1 = end.x as f64 / 1e6;
    let y1 = end.y as f64 / 1e6;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy);
    if len < 1e-5 || half_w <= 0.0 {
        return None;
    }
    let nx = -dy / len * half_w;
    let ny = dx / len * half_w;
    Some(vec![
        (x0 - nx, y0 - ny),
        (x1 - nx, y1 - ny),
        (x1 + nx, y1 + ny),
        (x0 + nx, y0 + ny),
    ])
}

type Loop2D = Vec<(f64, f64)>;

fn area_outer_and_holes_mm(
    shape: &AreaShape,
    pl: crate::geom::Placement2D,
) -> (Loop2D, Vec<Loop2D>) {
    if let AreaShape::Region { outer, holes } = shape {
        let ext = outer
            .flatten_polygon(24)
            .into_iter()
            .map(|p| {
                let tp = pl.transform(p.x as f64, p.y as f64);
                (tp.x as f64 / 1e6, tp.y as f64 / 1e6)
            })
            .collect();
        let inners = holes
            .iter()
            .map(|h| {
                h.flatten_polygon(24)
                    .into_iter()
                    .map(|p| {
                        let tp = pl.transform(p.x as f64, p.y as f64);
                        (tp.x as f64 / 1e6, tp.y as f64 / 1e6)
                    })
                    .collect::<Loop2D>()
            })
            .filter(|h| h.len() >= 3)
            .collect();
        return (ext, inners);
    }
    (poly_mm_from_shape(shape, pl), Vec::new())
}

/// Emit a standalone ISO 10303-21 AP214 STEP file for the board's solid substrate.
#[must_use]
pub fn write_micro_step(view: &FabViewData) -> String {
    let mut b = StepBuilder::new(&view.name);
    let z_bot = 0.0;
    let z_top = (view.thickness_nm.max(100_000) as f64) / 1e6;

    let mut faces = Vec::new();
    if let Some(profile) = view.profile.as_ref() {
        let outer_pts = ring_points_mm(&profile.outer);
        if outer_pts.len() >= 3 {
            let mut inner_loops_mm: Vec<Vec<(f64, f64)>> = profile
                .cutouts
                .iter()
                .map(ring_points_mm)
                .filter(|p| p.len() >= 3)
                .collect();
            for hole in &view.holes {
                let r_mm = (hole.diameter as f64 / 2.0) / 1e6;
                if r_mm > 0.02 {
                    inner_loops_mm.push(circle_points_mm(hole.center, r_mm, 12));
                }
            }
            add_extruded_plate(
                &mut b,
                &outer_pts,
                &inner_loops_mm,
                z_bot,
                z_top,
                &mut faces,
            );
        }
    }

    let face_refs = join_refs(&faces);
    let shell = b.push(format!("CLOSED_SHELL('',({face_refs}))"));
    let solid = b.push(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        step_str(&view.name)
    ));
    let origin = b.push("CARTESIAN_POINT('',(0.0,0.0,0.0))".to_owned());
    let dir_z = b.push("DIRECTION('',(0.0,0.0,1.0))".to_owned());
    let dir_x = b.push("DIRECTION('',(1.0,0.0,0.0))".to_owned());
    let axis = b.push(format!(
        "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
    ));
    let u_len = b.push("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".to_owned());
    let u_ang = b.push("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".to_owned());
    let u_sol = b.push("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".to_owned());
    let unc = b.push(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-05),#{u_len},'distance_accuracy_value','')"
    ));
    let ctx = b.push(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{u_len},#{u_ang},#{u_sol}))REPRESENTATION_CONTEXT('Context3D','3D Context'))"
    ));
    let shape = b.push(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{axis},#{solid}),#{ctx})"
    ));
    let app_ctx = b.push("APPLICATION_CONTEXT('automotive_design')".to_owned());
    let prod_ctx = b.push(format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
    let prod = b.push(format!(
        "PRODUCT('{n}','{n}','',(#{prod_ctx}))",
        n = step_str(&view.name)
    ));
    let pdf = b.push(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pdc = b.push(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
    ));
    let pd = b.push(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = b.push(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let _ = b.push(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{shape})"));
    b.finish()
}

struct StepBuilder {
    name: String,
    lines: Vec<String>,
}

impl StepBuilder {
    fn new(name: &str) -> Self {
        Self {
            name: step_str(name),
            lines: Vec::with_capacity(256),
        }
    }

    fn push(&mut self, entity: String) -> usize {
        let id = self.lines.len() + 1;
        self.lines.push(format!("#{id}={entity};"));
        id
    }

    fn finish(self) -> String {
        let mut out = String::with_capacity(self.lines.len() * 48 + 512);
        out.push_str("ISO-10303-21;\nHEADER;\n");
        let _ = writeln!(
            out,
            "FILE_DESCRIPTION(('KiCad Monkey Micro-STEP substrate'),'2;1');"
        );
        let _ = writeln!(
            out,
            "FILE_NAME('{}.step','2026-01-01T00:00:00',('kicad-monkey-fab'),('KiCad Monkey'),'kicad-monkey-fab','kicad-monkey-fab','');",
            self.name
        );
        out.push_str("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\n");
        out.push_str("ENDSEC;\nDATA;\n");
        for line in self.lines {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        out
    }
}

fn add_extruded_plate(
    b: &mut StepBuilder,
    outer: &[(f64, f64)],
    inners: &[Vec<(f64, f64)>],
    z_bot: f64,
    z_top: f64,
    faces: &mut Vec<usize>,
) {
    let top_outer = add_planar_loop(b, outer, z_top, true);
    let bot_outer = add_planar_loop(b, outer, z_bot, false);
    let mut top_bounds = vec![b.push(format!("FACE_OUTER_BOUND('',#{top_outer},.T.)"))];
    let mut bot_bounds = vec![b.push(format!("FACE_OUTER_BOUND('',#{bot_outer},.T.)"))];
    for hole in inners {
        let tl = add_planar_loop(b, hole, z_top, false);
        let bl = add_planar_loop(b, hole, z_bot, true);
        top_bounds.push(b.push(format!("FACE_BOUND('',#{tl},.T.)")));
        bot_bounds.push(b.push(format!("FACE_BOUND('',#{bl},.T.)")));
    }
    faces.push(add_planar_face(
        b,
        &top_bounds,
        (0.0, 0.0, z_top),
        (0.0, 0.0, 1.0),
    ));
    faces.push(add_planar_face(
        b,
        &bot_bounds,
        (0.0, 0.0, z_bot),
        (0.0, 0.0, -1.0),
    ));
    add_side_walls(b, outer, z_bot, z_top, true, faces);
    for hole in inners {
        add_side_walls(b, hole, z_bot, z_top, false, faces);
    }
}

fn add_planar_loop(b: &mut StepBuilder, pts: &[(f64, f64)], z: f64, forward: bool) -> usize {
    let ordered: Vec<(f64, f64)> = if forward {
        pts.to_vec()
    } else {
        pts.iter().copied().rev().collect()
    };
    let verts: Vec<usize> = ordered
        .iter()
        .map(|&(x, y)| {
            let p = b.push(format!("CARTESIAN_POINT('',({x:.5},{y:.5},{z:.5}))"));
            b.push(format!("VERTEX_POINT('',#{p})"))
        })
        .collect();
    let n = verts.len();
    let mut oriented = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (x0, y0) = ordered[i];
        let (x1, y1) = ordered[j];
        let edge = add_line_edge(b, verts[i], verts[j], (x0, y0, z), (x1, y1, z));
        oriented.push(b.push(format!("ORIENTED_EDGE('',*,*,#{edge},.T.)")));
    }
    b.push(format!("EDGE_LOOP('',({}))", join_refs(&oriented)))
}

fn add_side_walls(
    b: &mut StepBuilder,
    pts: &[(f64, f64)],
    z_bot: f64,
    z_top: f64,
    outward: bool,
    faces: &mut Vec<usize>,
) {
    let n = pts.len();
    for i in 0..n {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % n];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if len < 1e-6 {
            continue;
        }
        let quad = if outward {
            [
                (x0, y0, z_bot),
                (x1, y1, z_bot),
                (x1, y1, z_top),
                (x0, y0, z_top),
            ]
        } else {
            [
                (x1, y1, z_bot),
                (x0, y0, z_bot),
                (x0, y0, z_top),
                (x1, y1, z_top),
            ]
        };
        let verts: Vec<usize> = quad
            .iter()
            .map(|&(x, y, z)| {
                let p = b.push(format!("CARTESIAN_POINT('',({x:.5},{y:.5},{z:.5}))"));
                b.push(format!("VERTEX_POINT('',#{p})"))
            })
            .collect();
        let mut oedges = Vec::with_capacity(4);
        for k in 0..4 {
            let kn = (k + 1) % 4;
            let e = add_line_edge(b, verts[k], verts[kn], quad[k], quad[kn]);
            oedges.push(b.push(format!("ORIENTED_EDGE('',*,*,#{e},.T.)")));
        }
        let loop_id = b.push(format!("EDGE_LOOP('',({}))", join_refs(&oedges)));
        let bound = b.push(format!("FACE_OUTER_BOUND('',#{loop_id},.T.)"));
        let normal = if outward {
            (dy / len, -dx / len, 0.0)
        } else {
            (-dy / len, dx / len, 0.0)
        };
        faces.push(add_planar_face(b, &[bound], quad[0], normal));
    }
}

fn add_line_edge(
    b: &mut StepBuilder,
    v0: usize,
    v1: usize,
    p0: (f64, f64, f64),
    p1: (f64, f64, f64),
) -> usize {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let dz = p1.2 - p0.2;
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-9);
    let pt = b.push(format!(
        "CARTESIAN_POINT('',({:.5},{:.5},{:.5}))",
        p0.0, p0.1, p0.2
    ));
    let dir = b.push(format!(
        "DIRECTION('',({:.6},{:.6},{:.6}))",
        dx / len,
        dy / len,
        dz / len
    ));
    let vec = b.push(format!("VECTOR('',#{dir},{len:.5})"));
    let line = b.push(format!("LINE('',#{pt},#{vec})"));
    b.push(format!("EDGE_CURVE('',#{v0},#{v1},#{line},.T.)"))
}

fn add_planar_face(
    b: &mut StepBuilder,
    bounds: &[usize],
    origin: (f64, f64, f64),
    normal: (f64, f64, f64),
) -> usize {
    let p = b.push(format!(
        "CARTESIAN_POINT('',({:.5},{:.5},{:.5}))",
        origin.0, origin.1, origin.2
    ));
    let n = b.push(format!(
        "DIRECTION('',({:.6},{:.6},{:.6}))",
        normal.0, normal.1, normal.2
    ));
    let rx = if normal.2.abs() < 0.9 {
        (0.0, 0.0, 1.0)
    } else {
        (1.0, 0.0, 0.0)
    };
    let r = b.push(format!(
        "DIRECTION('',({:.6},{:.6},{:.6}))",
        rx.0, rx.1, rx.2
    ));
    let ax = b.push(format!("AXIS2_PLACEMENT_3D('',#{p},#{n},#{r})"));
    let plane = b.push(format!("PLANE('',#{ax})"));
    b.push(format!(
        "ADVANCED_FACE('',({}),#{plane},.T.)",
        join_refs(bounds)
    ))
}

fn ring_points_mm(ring: &Ring2D) -> Vec<(f64, f64)> {
    ring.flatten_polygon(16)
        .into_iter()
        .map(|p| (p.x as f64 / 1e6, p.y as f64 / 1e6))
        .collect()
}

fn circle_points_mm(center: CoordNm, r_mm: f64, segments: usize) -> Vec<(f64, f64)> {
    let cx = center.x as f64 / 1e6;
    let cy = center.y as f64 / 1e6;
    (0..segments)
        .map(|i| {
            let ang = std::f64::consts::TAU * (i as f64) / (segments as f64);
            (cx + r_mm * ang.cos(), cy + r_mm * ang.sin())
        })
        .collect()
}

fn join_refs(ids: &[usize]) -> String {
    let mut s = String::with_capacity(ids.len() * 6);
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "#{id}");
    }
    s
}

fn step_str(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}
