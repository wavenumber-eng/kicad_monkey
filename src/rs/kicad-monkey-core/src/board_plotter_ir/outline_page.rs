//! The board SVG's page as kicad-cli's fit-to-board page: the board outline
//! without its stroke.
//!
//! kicad-cli takes the board outline polygon's box when the board has one,
//! "so that origin is not influenced by Edge.Cuts line width", and the item
//! bounds only when it has none (`pcb_plotter.cpp:96-103`). Python's
//! `board_outline_bounding_box` (`kicad_pcb_bounds.py`) follows the same rule.

use crate::pcb::{PcbFootprint, PcbGraphic, PcbGraphicKind, PcbPoint, PcbView};
use crate::sexpr::Error;

use super::stroke_text_bounds::cubic_axis_bounds;

/// KiCad's `DEFAULT_CHAINING_EPSILON_MM` (`board.h`): the gap two outline ends
/// may leave and still close.
const CHAINING_EPSILON_MM: f64 = 0.01;

const EDGE_CUTS: &str = "Edge.Cuts";

/// The board outline's extent in nanometres, `[min_x, min_y, max_x, max_y]`:
/// the centrelines of the board's and its footprints' Edge.Cuts lines, arcs,
/// circles, rectangles and polygons and the board's curves, stroke excluded.
/// `None` when they form no closed outline: no Edge.Cuts shape, or a line, arc
/// or curve end that meets no other end within KiCad's chaining epsilon. The
/// board SVG's page is this box, else the board's drawn bounds.
pub fn board_outline_page_bounds(view: &PcbView<'_>) -> Result<Option<[i64; 4]>, Error> {
    let footprints = view.footprints().collect::<Result<Vec<_>, _>>()?;
    let mut outline = Outline::default();
    for graphic in view.graphics() {
        let graphic = graphic?;
        if graphic.layer.as_deref() == Some(EDGE_CUTS) {
            outline.add(&graphic, &|point| [point.x, point.y], true);
        }
    }
    for graphic in view.footprint_graphics() {
        let graphic = graphic?;
        let Some(footprint) = footprints.get(graphic.footprint_index) else {
            continue;
        };
        if graphic.graphic.layer.as_deref() == Some(EDGE_CUTS) {
            outline.add(&graphic.graphic, &|point| place(point, footprint), false);
        }
    }
    Ok(outline.bounds())
}

/// A footprint-local point on the board, as KiCad places footprint shapes.
fn place(point: PcbPoint, footprint: &PcbFootprint) -> [f64; 2] {
    let (bx, by) = footprint.map_local_mm(point.x, point.y);
    [bx, by]
}

#[derive(Default)]
struct Outline {
    /// `[min_x, min_y, max_x, max_y]` in millimetres.
    bounds: Option<[f64; 4]>,
    /// Every line, arc and curve end, which another end must meet.
    ends: Vec<[f64; 2]>,
}

impl Outline {
    fn point(&mut self, [x, y]: [f64; 2]) {
        let bounds = self.bounds.get_or_insert([x, y, x, y]);
        *bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x),
            bounds[3].max(y),
        ];
    }

    /// One Edge.Cuts shape; footprint curves do not count, as in Python.
    fn add(&mut self, graphic: &PcbGraphic, map: &dyn Fn(PcbPoint) -> [f64; 2], board: bool) {
        match graphic.kind {
            PcbGraphicKind::Line => {
                if let (Some(start), Some(end)) = (graphic.start, graphic.end) {
                    let (start, end) = (map(start), map(end));
                    self.point(start);
                    self.point(end);
                    self.ends.extend([start, end]);
                }
            }
            PcbGraphicKind::Arc => {
                if let (Some(start), Some(mid), Some(end)) =
                    (graphic.start, graphic.mid, graphic.end)
                {
                    let (start, mid, end) = (map(start), map(mid), map(end));
                    for point in arc_extent(start, mid, end) {
                        self.point(point);
                    }
                    self.ends.extend([start, end]);
                }
            }
            PcbGraphicKind::Circle => {
                if let (Some(center), Some(end)) = (graphic.center, graphic.end) {
                    let (center, end) = (map(center), map(end));
                    let radius = (end[0] - center[0]).hypot(end[1] - center[1]);
                    self.point([center[0] - radius, center[1] - radius]);
                    self.point([center[0] + radius, center[1] + radius]);
                }
            }
            PcbGraphicKind::Ellipse | PcbGraphicKind::EllipseArc => {
                if let Some(center) = graphic.center {
                    let (start_deg, end_deg) = if graphic.kind == PcbGraphicKind::EllipseArc {
                        (
                            Some(graphic.start_angle.unwrap_or(0.0)),
                            Some(graphic.end_angle.unwrap_or(90.0)),
                        )
                    } else {
                        (None, None)
                    };
                    let pts = crate::ellipse_math::sample_ellipse_points_mm(
                        center.x,
                        center.y,
                        graphic.major_radius.unwrap_or(0.0),
                        graphic.minor_radius.unwrap_or(0.0),
                        graphic.rotation_angle.unwrap_or(0.0),
                        start_deg,
                        end_deg,
                        0.02,
                        48,
                    );
                    for p in &pts {
                        self.point(map(PcbPoint { x: p[0], y: p[1] }));
                    }
                    if graphic.kind == PcbGraphicKind::EllipseArc && pts.len() >= 2 {
                        let first = map(PcbPoint {
                            x: pts[0][0],
                            y: pts[0][1],
                        });
                        let last = map(PcbPoint {
                            x: pts[pts.len() - 1][0],
                            y: pts[pts.len() - 1][1],
                        });
                        self.ends.extend([first, last]);
                    }
                }
            }
            PcbGraphicKind::Rect => {
                if let (Some(start), Some(end)) = (graphic.start, graphic.end) {
                    for (x, y) in [
                        (start.x, start.y),
                        (end.x, start.y),
                        (end.x, end.y),
                        (start.x, end.y),
                    ] {
                        self.point(map(PcbPoint { x, y }));
                    }
                }
            }
            PcbGraphicKind::Poly => {
                for point in &graphic.points {
                    self.point(map(*point));
                }
            }
            PcbGraphicKind::Curve if board && graphic.points.len() >= 4 => {
                let [p0, p1, p2, p3] = [0, 1, 2, 3].map(|index| map(graphic.points[index]));
                let (min_x, max_x) = cubic_axis_bounds(p0[0], p1[0], p2[0], p3[0]);
                let (min_y, max_y) = cubic_axis_bounds(p0[1], p1[1], p2[1], p3[1]);
                self.point([min_x, min_y]);
                self.point([max_x, max_y]);
                self.ends.extend([p0, p3]);
            }
            _ => {}
        }
    }

    /// The box in nanometres when every end meets another, else `None`.
    fn bounds(mut self) -> Option<[i64; 4]> {
        let bounds = self.bounds?;
        self.ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let closed = (0..self.ends.len()).all(|index| {
            let [x, y] = self.ends[index];
            let meets = |other: usize| {
                let [ox, oy] = self.ends[other];
                (ox - x).hypot(oy - y) <= CHAINING_EPSILON_MM
            };
            (index + 1..self.ends.len())
                .take_while(|other| self.ends[*other][0] - x <= CHAINING_EPSILON_MM)
                .any(meets)
                || (0..index)
                    .rev()
                    .take_while(|other| x - self.ends[*other][0] <= CHAINING_EPSILON_MM)
                    .any(meets)
        });
        closed.then(|| bounds.map(|value| (value * 1_000_000.0).round() as i64))
    }
}

/// The points that bound an arc through `start`, `mid` and `end`: its ends
/// and each axis extreme its sweep passes.
fn arc_extent(start: [f64; 2], mid: [f64; 2], end: [f64; 2]) -> Vec<[f64; 2]> {
    let mut points = vec![start, end];
    let (ax, ay) = (start[0], start[1]);
    let (bx, by) = (mid[0], mid[1]);
    let (cx, cy) = (end[0], end[1]);
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1.0e-12 {
        points.push(mid);
        return points;
    }
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let radius = (ax - ux).hypot(ay - uy);
    let angle = |[x, y]: [f64; 2]| (y - uy).atan2(x - ux);
    let tau = std::f64::consts::TAU;
    let (a0, am, a1) = (angle(start), angle(mid), angle(end));
    // The sweep from start to end that passes mid, as a counter-clockwise
    // span from `from`.
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(tau);
    let (from, span) = if ccw(a0, am) <= ccw(a0, a1) {
        (a0, ccw(a0, a1))
    } else {
        (a1, ccw(a1, a0))
    };
    for (axis, point) in [
        (0.0, [ux + radius, uy]),
        (std::f64::consts::FRAC_PI_2, [ux, uy + radius]),
        (std::f64::consts::PI, [ux - radius, uy]),
        (3.0 * std::f64::consts::FRAC_PI_2, [ux, uy - radius]),
    ] {
        if ccw(from, axis) <= span {
            points.push(point);
        }
    }
    points
}
