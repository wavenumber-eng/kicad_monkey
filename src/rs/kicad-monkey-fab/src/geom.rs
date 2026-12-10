//! Whole-nanometre (`i64`), `+Y`-up canonical geometry and fabrication records.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Millimetres to whole nanometres multiplier.
pub const MM_TO_NM: f64 = 1_000_000.0;

/// Convert KiCad millimetres to whole nanometres.
#[must_use]
pub fn mm_to_nm(mm: f64) -> i64 {
    if !mm.is_finite() {
        return 0;
    }
    (mm * MM_TO_NM).round() as i64
}

/// Convert KiCad board coordinates (`+Y` down, mm) to FabView coordinates (`+Y` up, whole nm).
#[must_use]
pub fn pt_up(x_mm: f64, y_mm: f64) -> CoordNm {
    CoordNm {
        x: mm_to_nm(x_mm),
        y: -mm_to_nm(y_mm),
    }
}

/// Transform footprint-local KiCad mm (`+Y` down) to board-space KiCad mm (`+Y` down).
#[must_use]
pub fn fp_local_to_board_mm(
    fp_x: f64,
    fp_y: f64,
    fp_angle_deg: f64,
    lx: f64,
    ly: f64,
) -> (f64, f64) {
    let rad = fp_angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    (fp_x + lx * c + ly * s, fp_y - lx * s + ly * c)
}

/// Whole-nanometre 2D coordinate (`+Y` up).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct CoordNm {
    pub x: i64,
    pub y: i64,
}

impl CoordNm {
    #[must_use]
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }
}

/// Rigid translation + CCW rotation (`+Y` up) in whole nanometres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement2D {
    pub tx: i64,
    pub ty: i64,
    /// Absolute CCW rotation angle in degrees (`+Y` up).
    pub angle_deg: f64,
}

impl Placement2D {
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            tx: 0,
            ty: 0,
            angle_deg: 0.0,
        }
    }

    #[must_use]
    pub const fn translate(tx: i64, ty: i64) -> Self {
        Self {
            tx,
            ty,
            angle_deg: 0.0,
        }
    }

    #[must_use]
    pub const fn new(tx: i64, ty: i64, angle_deg: f64) -> Self {
        Self { tx, ty, angle_deg }
    }

    /// Apply this rigid transform to a local whole-nm point (`+Y` up).
    #[must_use]
    pub fn transform(self, lx: f64, ly: f64) -> CoordNm {
        if self.angle_deg.abs() < 1e-9 {
            return CoordNm::new(
                self.tx.saturating_add(lx.round() as i64),
                self.ty.saturating_add(ly.round() as i64),
            );
        }
        let (s, c) = self.angle_deg.to_radians().sin_cos();
        let rx = lx * c - ly * s;
        let ry = lx * s + ly * c;
        CoordNm::new(
            self.tx.saturating_add(rx.round() as i64),
            self.ty.saturating_add(ry.round() as i64),
        )
    }
}

/// Closed ring segment kind (straight line or circular arc).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RingSeg {
    Line,
    Arc {
        center: CoordNm,
        ccw: bool,
        major: bool,
    },
}

/// Closed 2D ring in whole nanometres (`+Y` up).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Ring2D {
    pub points: Vec<CoordNm>,
    pub segs: Vec<RingSeg>,
}

impl Ring2D {
    /// Build a straight-segment ring oriented CCW (`ccw = true`) or CW (`ccw = false`).
    #[must_use]
    pub fn from_points_oriented(pts: &[CoordNm], ccw: bool) -> Option<Self> {
        let mut cleaned: Vec<CoordNm> = Vec::with_capacity(pts.len());
        for &pt in pts {
            if cleaned.last() != Some(&pt) {
                cleaned.push(pt);
            }
        }
        if cleaned.len() > 1 && cleaned.last() == cleaned.first() {
            cleaned.pop();
        }
        if cleaned.len() < 3 {
            return None;
        }
        if (signed_area_2x(&cleaned) > 0.0) != ccw {
            cleaned.reverse();
        }
        let n = cleaned.len();
        Some(Self {
            points: cleaned,
            segs: vec![RingSeg::Line; n],
        })
    }

    /// Reorient a ring (including circular arc segments) to requested winding.
    #[must_use]
    pub fn ensure_orientation(mut self, ccw: bool) -> Self {
        let sampled = self.flatten_polygon(32);
        if sampled.len() < 3 {
            return self;
        }
        if (signed_area_2x(&sampled) > 0.0) == ccw {
            return self;
        }
        let n = self.points.len();
        if n < 2 {
            return self;
        }
        let mut rev_pts = Vec::with_capacity(n);
        rev_pts.push(self.points[0]);
        for idx in (1..n).rev() {
            rev_pts.push(self.points[idx]);
        }
        let mut rev_segs = Vec::with_capacity(n);
        for idx in 0..n {
            let orig = self.segs[(n - 1 - idx) % n];
            let flipped = match orig {
                RingSeg::Line => RingSeg::Line,
                RingSeg::Arc {
                    center,
                    ccw: arc_ccw,
                    major,
                } => RingSeg::Arc {
                    center,
                    ccw: !arc_ccw,
                    major,
                },
            };
            rev_segs.push(flipped);
        }
        self.points = rev_pts;
        self.segs = rev_segs;
        self
    }

    /// Flatten arcs into a polyline ring for area/containment/polygon export.
    #[must_use]
    pub fn flatten_polygon(&self, max_arc_steps: usize) -> Vec<CoordNm> {
        let n = self.points.len();
        if n < 2 {
            return self.points.clone();
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let p0 = self.points[i];
            let p1 = self.points[(i + 1) % n];
            out.push(p0);
            if let Some(RingSeg::Arc { center, ccw, .. }) = self.segs.get(i).copied() {
                append_arc_interior_points(&mut out, p0, p1, center, ccw, max_arc_steps);
            }
        }
        out
    }

    /// Signed area in square nanometres (`> 0` for CCW, `< 0` for CW).
    #[must_use]
    pub fn signed_area(&self) -> f64 {
        let poly = self.flatten_polygon(24);
        0.5 * signed_area_2x(&poly)
    }

    /// Axis-aligned bounding box `[min_x, min_y, max_x, max_y]`.
    #[must_use]
    pub fn bounds(&self) -> Option<[i64; 4]> {
        let poly = self.flatten_polygon(16);
        let first = *poly.first()?;
        let mut b = [first.x, first.y, first.x, first.y];
        for pt in poly.iter().skip(1) {
            b[0] = b[0].min(pt.x);
            b[1] = b[1].min(pt.y);
            b[2] = b[2].max(pt.x);
            b[3] = b[3].max(pt.y);
        }
        Some(b)
    }
}

/// Twice the signed area of a closed polygon in nm^2.
#[must_use]
pub fn signed_area_2x(pts: &[CoordNm]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut area2 = 0.0;
    let mut prev = pts[n - 1];
    for &cur in pts {
        area2 += (prev.x as f64) * (cur.y as f64) - (cur.x as f64) * (prev.y as f64);
        prev = cur;
    }
    area2
}

/// Compute circumcircle `((cx, cy), radius, ccw)` from 3 points in `+Y`-up nm.
#[must_use]
pub fn circle_from_3pts(
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
) -> Option<((f64, f64), f64, bool)> {
    let (ax, ay) = p1;
    let (bx, by) = p2;
    let (cx, cy) = p3;
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-3 {
        return None;
    }
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let r = (ax - ux).hypot(ay - uy);
    if !r.is_finite() || r <= 0.0 {
        return None;
    }
    let cross = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    Some(((ux, uy), r, cross > 0.0))
}

/// Append intermediate chord points along a circular arc (excluding `p0` and `p1`).
pub fn append_arc_interior_points(
    out: &mut Vec<CoordNm>,
    p0: CoordNm,
    p1: CoordNm,
    center: CoordNm,
    ccw: bool,
    max_steps: usize,
) {
    let r = ((p0.x - center.x) as f64).hypot((p0.y - center.y) as f64);
    if r <= 1.0 {
        return;
    }
    let a0 = ((p0.y - center.y) as f64).atan2((p0.x - center.x) as f64);
    let a1 = ((p1.y - center.y) as f64).atan2((p1.x - center.x) as f64);
    let tau = std::f64::consts::TAU;
    let da = if ccw {
        let raw = (a1 - a0).rem_euclid(tau);
        if raw < 1e-9 { tau } else { raw }
    } else {
        let raw = (a0 - a1).rem_euclid(tau);
        -if raw < 1e-9 { tau } else { raw }
    };
    let steps =
        ((da.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).clamp(4, max_steps.max(4));
    for step in 1..steps {
        let ang = a0 + da * (step as f64 / steps as f64);
        let (s, c) = ang.sin_cos();
        out.push(CoordNm::new(
            center.x.saturating_add((r * c).round() as i64),
            center.y.saturating_add((r * s).round() as i64),
        ));
    }
}

/// Chamfered rectangle corner flags (`+Y` up).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ChamferCorners {
    pub upper_left: bool,
    pub upper_right: bool,
    pub lower_left: bool,
    pub lower_right: bool,
}

impl ChamferCorners {
    #[must_use]
    pub const fn any(self) -> bool {
        self.upper_left || self.upper_right || self.lower_left || self.lower_right
    }
}

/// Analytic 2D area shape (in local coordinates, `+Y` up, whole nm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AreaShape {
    Disk {
        radius: i64,
    },
    Rect {
        width: i64,
        height: i64,
    },
    /// Capsule (obround) with `length >= width` along local X.
    Capsule {
        length: i64,
        width: i64,
    },
    RoundedRect {
        width: i64,
        height: i64,
        radius: i64,
    },
    ChamferedRect {
        width: i64,
        height: i64,
        chamfer: i64,
        corners: ChamferCorners,
    },
    Trapezoid {
        width: i64,
        height: i64,
        delta_x: i64,
        delta_y: i64,
    },
    Region {
        outer: Ring2D,
        holes: Vec<Ring2D>,
    },
}

/// Role of a flashed pad or via land.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LandRole {
    SmdPad,
    PlatedPad,
    NonPlatedPad,
    Via,
}

/// Kind of a fabrication land item.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LandKind {
    PadLand,
    ViaLand,
    MaskLand,
    PasteLand,
}

/// One flashed pad or via land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabLand {
    pub kind: LandKind,
    pub role: LandRole,
    pub shape: AreaShape,
    pub placement: Placement2D,
    pub net: Option<String>,
    pub component: Option<String>,
    pub pin: Option<String>,
    pub source: Option<String>,
}

/// Kind of a swept stroke item.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum StrokeKind {
    Route,
    TextStroke,
    SolderMaskText,
    PasteText,
    Virtual,
}

/// Swept line or circular arc path (round caps/joins, whole nm, `+Y` up).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StrokePath {
    Line {
        start: CoordNm,
        end: CoordNm,
    },
    Arc {
        start: CoordNm,
        end: CoordNm,
        center: CoordNm,
        ccw: bool,
        major: bool,
    },
    FullCircle {
        center: CoordNm,
        radius: i64,
    },
}

/// One swept stroke item (track, graphic line/arc, text glyph stroke).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabStroke {
    pub kind: StrokeKind,
    pub path: StrokePath,
    pub width: i64,
    pub net: Option<String>,
    pub component: Option<String>,
    pub source: Option<String>,
}

/// Kind of a filled area item.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AreaKind {
    PolygonCopper,
    Region,
    TextOutline,
    SolderMaskText,
    PasteText,
    ProfileBoard,
    ProfileCutout,
    Virtual,
}

/// One filled area item (zone pour, custom pad polygon, filled graphic, text outline).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabArea {
    pub kind: AreaKind,
    pub shape: AreaShape,
    pub placement: Placement2D,
    pub net: Option<String>,
    pub component: Option<String>,
    pub source: Option<String>,
}

/// Drill pair span (through, blind, buried, microvia).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FabDrillPair {
    pub id: usize,
    pub is_micro: bool,
    pub start_key: String,
    pub end_key: String,
}

/// One drilled hole or routed oval slot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabHole {
    pub id: String,
    pub center: CoordNm,
    pub diameter: i64,
    pub plated: bool,
    pub drill_pair: usize,
    pub is_via: bool,
    /// When `Some((p0, p1))`, this hole is a routed slot from `p0` to `p1` with tool `diameter`.
    pub slot_rout: Option<(CoordNm, CoordNm)>,
    pub net: Option<String>,
    #[serde(default)]
    pub component: Option<String>,
    #[serde(default)]
    pub pin: Option<String>,
    pub source: Option<String>,
}

/// Closed board outline + interior cutouts (`outer` CCW, `cutouts` CW).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabProfile {
    pub outer: Ring2D,
    pub cutouts: Vec<Ring2D>,
}

/// Board layer metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LayerRole {
    Conductor,
    SolderMask,
    Paste,
    Silkscreen,
    Profile,
    Mechanical,
    Virtual,
}

/// Board side classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LayerSide {
    Top,
    Internal,
    Bottom,
    None,
}

/// Layer descriptor in stackup order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FabLayer {
    pub key: String,
    pub kicad_name: String,
    pub role: LayerRole,
    pub side: LayerSide,
    pub positive: bool,
    pub copper_index: Option<usize>,
}

/// Maximum stroke centreline length / arc diameter (100 nm) treated as a dot disk,
/// matching Python `kicad_monkey.fab.geometry.placed.DOT_NM`.
pub const DOT_NM: f64 = 100.0;

/// All items on one canonical layer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FabLayerItems {
    pub lands: Vec<FabLand>,
    pub strokes: Vec<FabStroke>,
    pub areas: Vec<FabArea>,
}

impl FabLayerItems {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lands.is_empty() && self.strokes.is_empty() && self.areas.is_empty()
    }

    /// Push `stroke`, or lower it to a `GeomDisk2D` (`AreaShape::Disk`) `FabArea` when its
    /// centreline is a dot (`<= DOT_NM`), matching Python `KiCadFabView`.
    pub fn push_stroke_or_dot(&mut self, stroke: FabStroke) {
        if stroke.width <= 0 {
            return;
        }
        let half = stroke.width as f64 / 2.0;
        let dot = match stroke.path {
            StrokePath::Line { start, end } => {
                let dx = end.x as f64 - start.x as f64;
                let dy = end.y as f64 - start.y as f64;
                (dx.hypot(dy) <= DOT_NM).then(|| {
                    let mx = ((start.x as f64 + end.x as f64) * 0.5).round_ties_even() as i64;
                    let my = ((start.y as f64 + end.y as f64) * 0.5).round_ties_even() as i64;
                    (CoordNm::new(mx, my), half.round_ties_even() as i64)
                })
            }
            StrokePath::Arc { start, center, .. } => {
                let dx = start.x as f64 - center.x as f64;
                let dy = start.y as f64 - center.y as f64;
                let r = dx.hypot(dy);
                (2.0 * r <= DOT_NM).then(|| (center, (r + half).round_ties_even() as i64))
            }
            StrokePath::FullCircle { center, radius } => {
                if radius < 0 {
                    return;
                }
                let r = radius as f64;
                (2.0 * r <= DOT_NM).then(|| (center, (r + half).round_ties_even() as i64))
            }
        };
        if let Some((center, radius)) = dot {
            if radius <= 0 {
                return;
            }
            let kind = match stroke.kind {
                StrokeKind::TextStroke => AreaKind::TextOutline,
                StrokeKind::SolderMaskText => AreaKind::SolderMaskText,
                StrokeKind::PasteText => AreaKind::PasteText,
                StrokeKind::Virtual => AreaKind::Virtual,
                StrokeKind::Route => AreaKind::Region,
            };
            self.areas.push(FabArea {
                kind,
                shape: AreaShape::Disk { radius },
                placement: Placement2D::translate(center.x, center.y),
                net: stroke.net,
                component: stroke.component,
                source: stroke.source,
            });
            return;
        }
        self.strokes.push(stroke);
    }
}

/// One placed component summary (for PnP, BOM, IPC-2581, and virtual layers).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabComponent {
    pub id: String,
    pub designator: String,
    pub value: String,
    pub footprint: String,
    pub description: String,
    pub side: LayerSide,
    pub center: CoordNm,
    pub rotation_deg: f64,
    pub fitted: bool,
    pub exclude_from_bom: bool,
    pub exclude_from_pos: bool,
    pub board_only: bool,
    /// Deduplicated non-empty pad numbers in footprint pad order.
    #[serde(default)]
    pub pins: Vec<String>,
    /// Footprint properties (`name -> value`), e.g. `DIODE_TYPE`, `CATHODE_PAD`, `DIODE_COLOR`.
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
}

/// Physical stackup row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabStackRow {
    pub name: String,
    pub kind: String,
    pub layer_key: Option<String>,
    pub thickness_nm: i64,
    pub material: String,
    /// Relative permittivity (`epsilon_r`) for dielectric / solder-mask rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epsilon_r: Option<f64>,
    /// Dielectric loss tangent (`loss_tangent`) for dielectric / solder-mask rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_tangent: Option<f64>,
    /// Authored KiCad stackup colour string (e.g. `"Green"`, `"White"`, `"#176B3A"`), when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}
