//! KiCad v11 stroke line endings / arrowheads (`20260710` sym, `20260818` sch/pcb).
//!
//! Mirrors KiCad's `common/line_ending.cpp` and `common/eda_shape.cpp` for
//! effective size defaults, body shortening, outward tangent directions, and
//! cap/arrowhead polygon generation.

use crate::plotter_types::{PlotterFill, PlotterOperation, PlotterPoly};
use crate::sexpr::Sexp;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub const DEFAULT_RATIO_LENGTH: f64 = 5.0;
pub const DEFAULT_RATIO_WIDTH: f64 = 5.0;

pub const FIRST_SYM_LINE_ENDING_VERSION: i64 = 20260710;
pub const FIRST_SCH_LINE_ENDING_VERSION: i64 = 20260818;
pub const FIRST_PCB_LINE_ENDING_VERSION: i64 = 20260818;

const GL16_NODES: [f64; 16] = [
    0.005_299_532_504_175_034,
    0.027_712_488_463_383_71,
    0.067_184_398_806_084_14,
    0.122_297_795_822_498_48,
    0.191_061_877_798_678_14,
    0.270_991_611_171_386_3,
    0.359_198_224_610_370_54,
    0.452_493_745_081_181_3,
    0.547_506_254_918_818_7,
    0.640_801_775_389_629_5,
    0.729_008_388_828_613_7,
    0.808_938_122_201_321_9,
    0.877_702_204_177_501_5,
    0.932_815_601_193_915_9,
    0.972_287_511_536_616_3,
    0.994_700_467_495_825,
];

const GL16_WEIGHTS: [f64; 16] = [
    0.013_576_229_705_877_047,
    0.031_126_761_969_323_946,
    0.047_579_255_841_246_39,
    0.062_314_485_627_766_94,
    0.074_797_994_408_288_37,
    0.084_578_259_697_501_27,
    0.091_301_707_522_461_79,
    0.094_725_305_227_534_25,
    0.094_725_305_227_534_25,
    0.091_301_707_522_461_79,
    0.084_578_259_697_501_27,
    0.074_797_994_408_288_37,
    0.062_314_485_627_766_94,
    0.047_579_255_841_246_39,
    0.031_126_761_969_323_946,
    0.013_576_229_705_877_047,
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineEndingStyle {
    #[default]
    None,
    Arrow,
    ArrowOpen,
    Circle,
    Square,
}

impl LineEndingStyle {
    #[must_use]
    pub fn from_token(token: &str) -> Self {
        match token.trim() {
            "arrow" => Self::Arrow,
            "arrow_open" => Self::ArrowOpen,
            "circle" => Self::Circle,
            "square" => Self::Square,
            _ => Self::None,
        }
    }

    #[must_use]
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Arrow => "arrow",
            Self::ArrowOpen => "arrow_open",
            Self::Circle => "circle",
            Self::Square => "square",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineEnding {
    pub style: LineEndingStyle,
    pub length_mm: Option<f64>,
    pub width_mm: Option<f64>,
    pub stroke_width_mm: Option<f64>,
    pub stroke_kind: Option<String>,
}

impl LineEnding {
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self.style, LineEndingStyle::None)
    }

    #[must_use]
    pub const fn is_filled(&self) -> bool {
        self.is_active() && !matches!(self.style, LineEndingStyle::ArrowOpen)
    }

    #[must_use]
    pub fn effective_stroke_width_mm(&self) -> f64 {
        self.stroke_width_mm.unwrap_or(0.0).max(0.0)
    }

    #[must_use]
    pub fn effective_size_mm(&self, line_width_mm: f64) -> (f64, f64) {
        let lw = line_width_mm.max(0.0);
        let auto_len = lw * DEFAULT_RATIO_LENGTH;
        let auto_wid = lw * DEFAULT_RATIO_WIDTH;
        let raw_len = self.length_mm.unwrap_or(0.0);
        let raw_wid = self.width_mm.unwrap_or(0.0);
        let len = if raw_len > 0.0 {
            raw_len
        } else if raw_wid > 0.0 {
            raw_wid
        } else {
            auto_len
        };
        let wid = if raw_wid > 0.0 {
            raw_wid
        } else if raw_len > 0.0 {
            raw_len
        } else {
            auto_wid
        };
        (len, wid)
    }

    #[must_use]
    pub fn shorten_depth_mm(&self, line_width_mm: f64) -> f64 {
        if !self.is_active() {
            return 0.0;
        }
        let (eff_len, _) = self.effective_size_mm(line_width_mm);
        let mut raw = match self.style {
            LineEndingStyle::None => 0.0,
            LineEndingStyle::Arrow => eff_len,
            LineEndingStyle::ArrowOpen => 0.0,
            LineEndingStyle::Circle | LineEndingStyle::Square => 0.5 * eff_len,
        };
        let sw = self.effective_stroke_width_mm();
        if sw > 0.0 {
            raw = (raw - 0.5 * sw).max(0.0);
        }
        raw
    }

    #[must_use]
    pub fn curve_orientation_depth_mm(&self, line_width_mm: f64) -> f64 {
        if matches!(self.style, LineEndingStyle::ArrowOpen) {
            return self.effective_size_mm(line_width_mm).0;
        }
        self.shorten_depth_mm(line_width_mm)
    }

    #[must_use]
    pub fn plot_stroke_width_mm(&self, line_width_mm: f64) -> f64 {
        let sw = self.effective_stroke_width_mm();
        if matches!(self.style, LineEndingStyle::ArrowOpen) {
            if sw > 0.0 { sw } else { line_width_mm.max(0.0) }
        } else {
            sw
        }
    }

    #[must_use]
    pub fn polygon_mm(
        &self,
        point: [f64; 2],
        tangent_rad: f64,
        line_width_mm: f64,
    ) -> Vec<[f64; 2]> {
        if !self.is_active() {
            return Vec::new();
        }
        let (size_x, size_y) = self.effective_size_mm(line_width_mm);
        if size_x <= 0.0 && size_y <= 0.0 {
            return Vec::new();
        }
        let local: Vec<[f64; 2]> = match self.style {
            LineEndingStyle::Arrow => {
                let hw = 0.5 * size_y;
                vec![[0.0, 0.0], [-size_x, hw], [-size_x, -hw], [0.0, 0.0]]
            }
            LineEndingStyle::ArrowOpen => {
                let hw = 0.5 * size_y;
                vec![[-size_x, -hw], [0.0, 0.0], [-size_x, hw]]
            }
            LineEndingStyle::Circle => {
                let hx = 0.5 * size_x;
                let hy = 0.5 * size_y;
                let n_seg = 32usize;
                (0..=n_seg)
                    .map(|idx| {
                        let angle = TAU * (idx as f64) / (n_seg as f64);
                        [hx * angle.cos(), hy * angle.sin()]
                    })
                    .collect()
            }
            LineEndingStyle::Square => {
                let hx = 0.5 * size_x;
                let hy = 0.5 * size_y;
                vec![[hx, hy], [hx, -hy], [-hx, -hy], [-hx, hy], [hx, hy]]
            }
            LineEndingStyle::None => return Vec::new(),
        };
        let (sin, cos) = tangent_rad.sin_cos();
        local
            .into_iter()
            .map(|[x, y]| [point[0] + x * cos - y * sin, point[1] + x * sin + y * cos])
            .collect()
    }
}

fn sexp_text(node: &Sexp) -> Option<&str> {
    match node {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value.as_str()),
        Sexp::List(_) | Sexp::Integer(_) | Sexp::Float(_) => None,
    }
}

fn sexp_number(node: &Sexp) -> Option<f64> {
    match node {
        Sexp::Integer(value) => Some(*value as f64),
        Sexp::Float(value) if value.is_finite() => Some(*value),
        Sexp::Atom(value) | Sexp::Quoted(value) => {
            value.parse::<f64>().ok().filter(|v| v.is_finite())
        }
        Sexp::List(_) | Sexp::Float(_) => None,
    }
}

/// Parse one `(start_shape ...)` or `(end_shape ...)` S-expression form.
#[must_use]
pub fn parse_line_ending_sexp(form: &Sexp) -> Option<LineEnding> {
    let items = match form {
        Sexp::List(items) if items.len() >= 2 => items,
        _ => return None,
    };
    let style = LineEndingStyle::from_token(sexp_text(&items[1])?);
    if !matches!(
        style,
        LineEndingStyle::Arrow
            | LineEndingStyle::ArrowOpen
            | LineEndingStyle::Circle
            | LineEndingStyle::Square
    ) {
        return None;
    }
    let mut length_mm = None;
    let mut width_mm = None;
    let mut stroke_width_mm = None;
    let mut stroke_kind = None;
    for child in &items[2..] {
        let Sexp::List(parts) = child else {
            continue;
        };
        match parts.first().and_then(sexp_text) {
            Some("length") => length_mm = parts.get(1).and_then(sexp_number),
            Some("width") => width_mm = parts.get(1).and_then(sexp_number),
            Some("stroke") => {
                for leaf in &parts[1..] {
                    let Sexp::List(leaf_parts) = leaf else {
                        continue;
                    };
                    match leaf_parts.first().and_then(sexp_text) {
                        Some("width") => stroke_width_mm = leaf_parts.get(1).and_then(sexp_number),
                        Some("type") => {
                            stroke_kind = leaf_parts.get(1).and_then(sexp_text).map(str::to_owned);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(LineEnding {
        style,
        length_mm,
        width_mm,
        stroke_width_mm,
        stroke_kind,
    })
}

/// Extract optional `(start_shape ...)` and `(end_shape ...)` siblings from a parent form.
#[must_use]
pub fn parse_line_endings_from_form(form: &Sexp) -> (Option<LineEnding>, Option<LineEnding>) {
    let Sexp::List(items) = form else {
        return (None, None);
    };
    let mut start = None;
    let mut end = None;
    for child in items.iter().skip(1) {
        let Sexp::List(parts) = child else {
            continue;
        };
        match parts.first().and_then(sexp_text) {
            Some("start_shape") => start = parse_line_ending_sexp(child),
            Some("end_shape") => end = parse_line_ending_sexp(child),
            _ => {}
        }
    }
    (start, end)
}

#[must_use]
pub fn has_active_endings(start: Option<&LineEnding>, end: Option<&LineEnding>) -> bool {
    start.is_some_and(LineEnding::is_active) || end.is_some_and(LineEnding::is_active)
}

#[must_use]
pub fn segment_tangents(start: [f64; 2], end: [f64; 2]) -> (f64, f64) {
    let end_t = (end[1] - start[1]).atan2(end[0] - start[0]);
    (end_t + PI, end_t)
}

#[must_use]
pub fn shorten_segment_mm(
    start: [f64; 2],
    end: [f64; 2],
    start_shape: Option<&LineEnding>,
    end_shape: Option<&LineEnding>,
    line_width_mm: f64,
) -> Option<([f64; 2], [f64; 2])> {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let len = dx.hypot(dy);
    if len <= 1e-12 {
        return Some((start, end));
    }
    let sd = start_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    let ed = end_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    if sd + ed >= len {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    Some((
        [start[0] + ux * sd, start[1] + uy * sd],
        [end[0] - ux * ed, end[1] - uy * ed],
    ))
}

#[must_use]
pub fn is_closed_polyline(points: &[[f64; 2]]) -> bool {
    points.len() >= 3
        && (points[0][0] - points[points.len() - 1][0])
            .hypot(points[0][1] - points[points.len() - 1][1])
            <= 1e-6
}

#[must_use]
pub fn polyline_tangents(points: &[[f64; 2]]) -> Option<(f64, f64)> {
    if points.len() < 2 || is_closed_polyline(points) {
        return None;
    }
    let n = points.len();
    let start_t = (points[0][1] - points[1][1]).atan2(points[0][0] - points[1][0]);
    let end_t = (points[n - 1][1] - points[n - 2][1]).atan2(points[n - 1][0] - points[n - 2][0]);
    Some((start_t, end_t))
}

#[must_use]
pub fn shorten_polyline_mm(
    points: &[[f64; 2]],
    start_shape: Option<&LineEnding>,
    end_shape: Option<&LineEnding>,
    line_width_mm: f64,
) -> Option<Vec<[f64; 2]>> {
    let mut pts = points.to_vec();
    if pts.len() < 2 || is_closed_polyline(&pts) {
        return Some(pts);
    }
    if pts.len() == 2 {
        let (s, e) = shorten_segment_mm(pts[0], pts[1], start_shape, end_shape, line_width_mm)?;
        return Some(vec![s, e]);
    }
    let sd = start_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    let ed = end_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    if sd > 0.0 {
        let dx = pts[1][0] - pts[0][0];
        let dy = pts[1][1] - pts[0][1];
        let seg_len = dx.hypot(dy);
        if seg_len > 1e-12 {
            pts[0] = if sd >= seg_len {
                pts[1]
            } else {
                [
                    pts[0][0] + dx * (sd / seg_len),
                    pts[0][1] + dy * (sd / seg_len),
                ]
            };
        }
    }
    if ed > 0.0 {
        let n = pts.len();
        let dx = pts[n - 2][0] - pts[n - 1][0];
        let dy = pts[n - 2][1] - pts[n - 1][1];
        let seg_len = dx.hypot(dy);
        if seg_len > 1e-12 {
            pts[n - 1] = if ed >= seg_len {
                pts[n - 2]
            } else {
                [
                    pts[n - 1][0] + dx * (ed / seg_len),
                    pts[n - 1][1] + dy * (ed / seg_len),
                ]
            };
        }
    }
    Some(pts)
}

fn arc_from_3pts(
    start: [f64; 2],
    mid: [f64; 2],
    end: [f64; 2],
) -> Option<(f64, f64, f64, f64, f64)> {
    let [ax, ay] = start;
    let [bx, by] = mid;
    let [cx, cy] = end;
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() <= 1e-9 {
        return None;
    }
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let r = (ax - ux).hypot(ay - uy);
    if !r.is_finite() || r <= 1e-9 {
        return None;
    }
    let a0 = (ay - uy).atan2(ax - ux);
    let am = (by - uy).atan2(bx - ux);
    let a1 = (cy - uy).atan2(cx - ux);
    let ccw_m = (am - a0).rem_euclid(TAU);
    let ccw_1 = (a1 - a0).rem_euclid(TAU);
    let sweep = if ccw_m <= ccw_1 { ccw_1 } else { ccw_1 - TAU };
    Some((ux, uy, r, a0, sweep))
}

/// Optional shortened 3-point arc `(start, mid, end)` in millimeters.
pub type ShortenedArc = Option<([f64; 2], [f64; 2], [f64; 2])>;

#[must_use]
pub fn arc_tangents_and_shortened(
    start: [f64; 2],
    mid: [f64; 2],
    end: [f64; 2],
    start_shape: Option<&LineEnding>,
    end_shape: Option<&LineEnding>,
    line_width_mm: f64,
) -> (ShortenedArc, f64, f64) {
    let Some((cx, cy, r, a0, sweep)) = arc_from_3pts(start, mid, end) else {
        let (st, et) = segment_tangents(start, end);
        let short = shorten_segment_mm(start, end, start_shape, end_shape, line_width_mm)
            .map(|(s, e)| (s, [0.5 * (s[0] + e[0]), 0.5 * (s[1] + e[1])], e));
        return (short, st, et);
    };
    let a1 = a0 + sweep;
    let (start_t, end_t) = if sweep < 0.0 {
        (a0 + FRAC_PI_2, a1 - FRAC_PI_2)
    } else {
        (a0 - FRAC_PI_2, a1 + FRAC_PI_2)
    };
    let arc_len = (r * sweep).abs();
    let sd = start_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    let ed = end_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    if sd + ed >= arc_len {
        return (None, start_t, end_t);
    }
    let sign = if sweep >= 0.0 { 1.0 } else { -1.0 };
    let new_a0 = a0 + sign * (sd / r);
    let new_sweep = sign * (sweep.abs() - (sd + ed) / r);
    let new_am = new_a0 + 0.5 * new_sweep;
    let new_a1 = new_a0 + new_sweep;
    (
        Some((
            [cx + r * new_a0.cos(), cy + r * new_a0.sin()],
            [cx + r * new_am.cos(), cy + r * new_am.sin()],
            [cx + r * new_a1.cos(), cy + r * new_a1.sin()],
        )),
        start_t,
        end_t,
    )
}

fn bezier_eval(pts: [[f64; 2]; 4], t: f64) -> [f64; 2] {
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let mt3 = mt2 * mt;
    let t2 = t * t;
    let t3 = t2 * t;
    [
        mt3 * pts[0][0] + 3.0 * mt2 * t * pts[1][0] + 3.0 * mt * t2 * pts[2][0] + t3 * pts[3][0],
        mt3 * pts[0][1] + 3.0 * mt2 * t * pts[1][1] + 3.0 * mt * t2 * pts[2][1] + t3 * pts[3][1],
    ]
}

fn bezier_speed(pts: [[f64; 2]; 4], t: f64) -> f64 {
    let mt = 1.0 - t;
    let dx = 3.0
        * (mt * mt * (pts[1][0] - pts[0][0])
            + 2.0 * mt * t * (pts[2][0] - pts[1][0])
            + t * t * (pts[3][0] - pts[2][0]));
    let dy = 3.0
        * (mt * mt * (pts[1][1] - pts[0][1])
            + 2.0 * mt * t * (pts[2][1] - pts[1][1])
            + t * t * (pts[3][1] - pts[2][1]));
    dx.hypot(dy)
}

fn bezier_arc_length(pts: [[f64; 2]; 4], t_end: f64) -> f64 {
    if t_end <= 0.0 {
        return 0.0;
    }
    let mut total = 0.0;
    for idx in 0..16 {
        total += GL16_WEIGHTS[idx] * bezier_speed(pts, GL16_NODES[idx] * t_end);
    }
    total * t_end
}

fn bezier_t_at_distance(pts: [[f64; 2]; 4], target: f64) -> f64 {
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bezier_arc_length(pts, mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn bezier_split(pts: [[f64; 2]; 4], t: f64) -> ([[f64; 2]; 4], [[f64; 2]; 4]) {
    let lerp = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let q0 = lerp(pts[0], pts[1]);
    let q1 = lerp(pts[1], pts[2]);
    let q2 = lerp(pts[2], pts[3]);
    let r0 = lerp(q0, q1);
    let r1 = lerp(q1, q2);
    let s0 = lerp(r0, r1);
    ([pts[0], q0, r0, s0], [s0, r1, q2, pts[3]])
}

fn bezier_subcurve(pts: [[f64; 2]; 4], t0: f64, t1: f64) -> [[f64; 2]; 4] {
    let (_, right) = bezier_split(pts, t0);
    if t1 >= 1.0 || t0 >= 1.0 {
        return right;
    }
    let u = (t1 - t0) / (1.0 - t0);
    bezier_split(right, u).0
}

#[must_use]
pub fn bezier_tangents_and_shortened(
    pts: [[f64; 2]; 4],
    start_shape: Option<&LineEnding>,
    end_shape: Option<&LineEnding>,
    line_width_mm: f64,
) -> (Option<[[f64; 2]; 4]>, f64, f64) {
    let total_len = bezier_arc_length(pts, 1.0);
    let sd = start_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    let ed = end_shape.map_or(0.0, |e| e.shorten_depth_mm(line_width_mm));
    let shortened = if total_len <= 1e-12 || sd + ed >= total_len {
        None
    } else {
        let t0 = if sd > 0.0 {
            bezier_t_at_distance(pts, sd)
        } else {
            0.0
        };
        let t1 = if ed > 0.0 {
            bezier_t_at_distance(pts, total_len - ed)
        } else {
            1.0
        };
        (t1 > t0).then(|| bezier_subcurve(pts, t0, t1))
    };

    let start_t = if let Some(s) = start_shape
        && matches!(s.style, LineEndingStyle::ArrowOpen)
        && total_len > 1e-12
    {
        let d = s.curve_orientation_depth_mm(line_width_mm).min(total_len);
        let sample = bezier_eval(pts, bezier_t_at_distance(pts, d));
        (pts[0][1] - sample[1]).atan2(pts[0][0] - sample[0])
    } else if let Some(sub) = shortened
        && sd > 0.0
    {
        (pts[0][1] - sub[0][1]).atan2(pts[0][0] - sub[0][0])
    } else {
        let mut dx = pts[0][0] - pts[1][0];
        let mut dy = pts[0][1] - pts[1][1];
        if dx.hypot(dy) <= 1e-12 {
            dx = pts[0][0] - pts[3][0];
            dy = pts[0][1] - pts[3][1];
        }
        dy.atan2(dx)
    };

    let end_t = if let Some(e) = end_shape
        && matches!(e.style, LineEndingStyle::ArrowOpen)
        && total_len > 1e-12
    {
        let d = e.curve_orientation_depth_mm(line_width_mm).min(total_len);
        let sample = bezier_eval(pts, bezier_t_at_distance(pts, (total_len - d).max(0.0)));
        (pts[3][1] - sample[1]).atan2(pts[3][0] - sample[0])
    } else if let Some(sub) = shortened
        && ed > 0.0
    {
        (pts[3][1] - sub[3][1]).atan2(pts[3][0] - sub[3][0])
    } else {
        let mut dx = pts[3][0] - pts[2][0];
        let mut dy = pts[3][1] - pts[2][1];
        if dx.hypot(dy) <= 1e-12 {
            dx = pts[3][0] - pts[0][0];
            dy = pts[3][1] - pts[0][1];
        }
        dy.atan2(dx)
    };

    (shortened, start_t, end_t)
}

/// Emit one `PlotPoly` `PlotterOperation` for an active line ending in IR mm coordinates.
#[must_use]
pub fn ending_plot_poly_op(
    point_mm: [f64; 2],
    tangent_rad: f64,
    ending: Option<&LineEnding>,
    line_width_mm: f64,
    layer: Option<String>,
    stroke_color: Option<String>,
) -> Option<PlotterOperation> {
    let ending = ending.filter(|e| e.is_active())?;
    let poly_mm = ending.polygon_mm(point_mm, tangent_rad, line_width_mm);
    if poly_mm.len() < 2 {
        return None;
    }
    let points = poly_mm
        .into_iter()
        .map(|[x, y]| {
            [
                (x * 1_000_000.0).round() as i64,
                (y * 1_000_000.0).round() as i64,
            ]
        })
        .collect();
    let fill = if ending.is_filled() {
        PlotterFill::FilledShape
    } else {
        PlotterFill::NoFill
    };
    let width_nm = (ending.plot_stroke_width_mm(line_width_mm) * 1_000_000.0).round() as i64;
    let fill_color = if ending.is_filled() {
        stroke_color.clone()
    } else {
        None
    };
    let line_style = stroke_color
        .as_ref()
        .map(|_| crate::plotter_types::PlotterLineStyle::Solid);
    Some(PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill,
        width_nm: width_nm.max(0),
        layer,
        stroke_color,
        fill_color,
        line_style,
    }))
}
