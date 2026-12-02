//! Shared KiCad v11 ellipse geometry, bold 1.6x stroke multiplier, and
//! filled-polyline closing-edge normalization helpers.
//!
//! Calibrated directly against KiCad 10.99 / 11.0 source:
//! - `libs/kimath/src/geometry/ellipse.cpp` & `shape_ellipse.cpp` (`20260508`)
//! - `common/eda_text.cpp` `GetEffectiveTextPenWidth` / `BOLD_STROKE_MULTIPLIER` (`20260826`)
//! - `eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp` (`20260803`)

use std::cell::Cell;
use std::f64::consts::PI;

pub const BOLD_STROKE_MULTIPLIER: f64 = 1.6;
pub const VERSION_BOLD_STROKE_MULTIPLIER: u32 = 20260826;
pub const VERSION_PNG_PPI_FIX: u32 = 20260623;

thread_local! {
    static ACTIVE_FILE_VERSION: Cell<Option<u32>> = const { Cell::new(None) };
}

/// RAII guard restoring the thread-local KiCad file version on drop.
pub struct FileVersionGuard {
    previous: Option<u32>,
}

impl Drop for FileVersionGuard {
    fn drop(&mut self) {
        ACTIVE_FILE_VERSION.with(|cell| cell.set(self.previous));
    }
}

/// Scope the active KiCad file version for nested Plotter-IR / Fab-view helpers.
#[must_use]
pub fn scoped_file_version(version: Option<u32>) -> FileVersionGuard {
    let previous = ACTIVE_FILE_VERSION.with(|cell| cell.replace(version));
    FileVersionGuard { previous }
}

/// Return the currently scoped KiCad file version, if any.
#[must_use]
pub fn active_file_version() -> Option<u32> {
    ACTIVE_FILE_VERSION.with(Cell::get)
}

/// Normalize ellipse parameters so `major_r >= minor_r` (KiCad `SHAPE_ELLIPSE::SetMajorRadius` rule).
fn normalize_ellipse_params(
    major_r: f64,
    minor_r: f64,
    rot_deg: f64,
    start_deg: Option<f64>,
    end_deg: Option<f64>,
) -> (f64, f64, f64, Option<f64>, Option<f64>) {
    let mut a = major_r.abs();
    let mut b = minor_r.abs();
    let mut rot = rot_deg;
    let mut s = start_deg;
    let mut e = end_deg;
    if a < b {
        std::mem::swap(&mut a, &mut b);
        rot += 90.0;
        s = s.map(|v| v - 90.0);
        e = e.map(|v| v - 90.0);
    }
    (a, b, rot, s, e)
}

/// Evaluate one point on an ellipse in KiCad's Y-down coordinate frame.
#[inline]
pub fn eval_ellipse_point_mm(
    cx: f64,
    cy: f64,
    a: f64,
    b: f64,
    cos_r: f64,
    sin_r: f64,
    t_rad: f64,
) -> [f64; 2] {
    let lx = a * t_rad.cos();
    let ly = b * t_rad.sin();
    [cx + lx * cos_r - ly * sin_r, cy + lx * sin_r + ly * cos_r]
}

/// Sample a full ellipse or elliptical arc into millimetres in KiCad's Y-down frame.
///
/// Full ellipse (`start_deg`/`end_deg` `None`) returns a closed loop where the last
/// point equals the first.
#[allow(
    clippy::too_many_arguments,
    reason = "ellipse sampling takes center, radii, rotation, optional arc bounds, and tolerance"
)]
pub fn sample_ellipse_points_mm(
    cx: f64,
    cy: f64,
    major_r: f64,
    minor_r: f64,
    rot_deg: f64,
    start_deg: Option<f64>,
    end_deg: Option<f64>,
    max_error_mm: f64,
    min_segments: usize,
) -> Vec<[f64; 2]> {
    let (a, b, rot, s_opt, e_opt) =
        normalize_ellipse_params(major_r, minor_r, rot_deg, start_deg, end_deg);
    if a <= 1e-12 && b <= 1e-12 {
        return vec![[cx, cy]];
    }
    let rot_rad = rot.to_radians();
    let (sin_r, cos_r) = rot_rad.sin_cos();

    let (t_start, sweep, is_closed) = match (s_opt, e_opt) {
        (None, _) | (_, None) => (0.0, 2.0 * PI, true),
        (Some(s_deg), Some(e_deg)) => {
            let mut sw = (e_deg - s_deg).rem_euclid(360.0);
            if sw <= 1e-9 {
                sw = 360.0;
            }
            (s_deg.to_radians(), sw.to_radians(), sw >= 360.0 - 1e-7)
        }
    };

    let r_max = a.max(b).max(1e-6);
    let err = max_error_mm.max(1e-4);
    let dtheta = if err < r_max {
        2.0 * (1.0 - err / r_max).clamp(-1.0, 1.0).acos()
    } else {
        PI / 8.0
    };
    let n_err = if dtheta > 1e-9 {
        (sweep / dtheta).ceil() as usize
    } else {
        min_segments
    };
    let min_for_arc = if is_closed {
        min_segments.max(32)
    } else {
        ((min_segments as f64) * (sweep / (2.0 * PI))).ceil() as usize
    };
    let segments = n_err.max(min_for_arc.max(8)).min(4096);

    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let frac = (i as f64) / (segments as f64);
        let t = if is_closed && i == segments {
            t_start
        } else {
            t_start + sweep * frac
        };
        pts.push(eval_ellipse_point_mm(cx, cy, a, b, cos_r, sin_r, t));
    }
    pts
}

/// Compute `(min_xy, max_xy)` bounding box of an ellipse/arc in mm (including half stroke width).
#[allow(
    clippy::too_many_arguments,
    reason = "ellipse bounds takes center, radii, rotation, optional arc bounds, and stroke width"
)]
pub fn ellipse_bounds_mm(
    cx: f64,
    cy: f64,
    major_r: f64,
    minor_r: f64,
    rot_deg: f64,
    start_deg: Option<f64>,
    end_deg: Option<f64>,
    stroke_width_mm: f64,
) -> ([f64; 2], [f64; 2]) {
    let pts = sample_ellipse_points_mm(
        cx, cy, major_r, minor_r, rot_deg, start_deg, end_deg, 0.02, 48,
    );
    let hw = stroke_width_mm.max(0.0) * 0.5;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for [x, y] in pts {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    ([min_x - hw, min_y - hw], [max_x + hw, max_y + hw])
}

/// KiCad `20260803` closing-edge normalization for filled schematic/symbol polylines.
///
/// If filled, `points.len() >= 3`, and the last vertex duplicates the penultimate
/// vertex (legacy double-click finish artifact), replace the last vertex with the first.
pub fn normalize_filled_polyline_points(
    mut points: Vec<[i64; 2]>,
    is_filled: bool,
) -> Vec<[i64; 2]> {
    let n = points.len();
    if is_filled && n >= 3 && points[n - 1] == points[n - 2] {
        points[n - 1] = points[0];
    }
    points
}

/// Return `true` if `face` resolves to KiCad's built-in stroke font.
pub fn is_kicad_stroke_font(face: Option<&str>) -> bool {
    match face {
        None => true,
        Some(raw) => {
            let trimmed = raw.trim();
            trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("kicad font")
                || trimmed.eq_ignore_ascii_case("default")
        }
    }
}

/// Resolve KiCad `EDA_TEXT::GetEffectiveTextPenWidth()` in mm with `20260826` bold `1.6x` gating.
pub fn effective_v11_bold_stroke_width_mm(
    thickness: Option<f64>,
    size_x: f64,
    size_y: f64,
    bold: bool,
    face: Option<&str>,
    file_version: Option<u32>,
) -> f64 {
    let min_size = size_x.abs().min(size_y.abs());
    if let Some(explicit) = thickness
        && explicit > 0.0
    {
        let mut pen = explicit;
        if bold
            && file_version.is_some_and(|v| v >= VERSION_BOLD_STROKE_MULTIPLIER)
            && is_kicad_stroke_font(face)
        {
            pen *= BOLD_STROKE_MULTIPLIER;
            if min_size > 0.0 {
                pen = pen.min(min_size * 0.25);
            }
        }
        return pen;
    }

    let text_width = if size_x.abs() > 0.0 {
        size_x.abs()
    } else {
        size_y.abs()
    };
    if text_width <= 0.0 {
        return 0.15;
    }
    let mut pen = if bold {
        text_width / 5.0
    } else {
        text_width / 8.0
    };
    if min_size > 0.0 {
        pen = pen.min(min_size * 0.25);
    }
    pen
}

/// Apply KiCad `20260826` bold `1.6x` stroke multiplier to an explicit positive nm pen width.
pub fn apply_v11_bold_stroke_multiplier_nm(
    pen_width_nm: i64,
    size_x_nm: i64,
    size_y_nm: i64,
    bold: bool,
    face: Option<&str>,
    file_version: Option<u32>,
) -> i64 {
    if pen_width_nm > 0
        && bold
        && file_version.is_some_and(|v| v >= VERSION_BOLD_STROKE_MULTIPLIER)
        && is_kicad_stroke_font(face)
    {
        let scaled = ((pen_width_nm as f64) * BOLD_STROKE_MULTIPLIER).round() as i64;
        let min_size = size_x_nm.abs().min(size_y_nm.abs());
        if min_size > 0 {
            let max_pen = ((min_size as f64) * 0.25 + 0.5) as i64;
            return scaled.min(max_pen);
        }
        return scaled;
    }
    pen_width_nm
}

/// Style parameters for lowering sampled ellipse/ellipse-arc polyline points into Plotter IR ops.
#[derive(Clone, Debug)]
pub struct EllipsePolyStyle {
    pub fill: crate::plotter_types::PlotterFill,
    pub width_nm: i64,
    pub layer: Option<String>,
    pub stroke_color: Option<String>,
    pub fill_color: Option<String>,
    pub line_style: Option<crate::plotter_types::PlotterLineStyle>,
}

/// Convert sampled mm points of an ellipse or ellipse arc (plus optional v11 line endings) into
/// `PlotterOperation`s.
pub fn ellipse_points_to_plotter_ops(
    pts_mm: &[[f64; 2]],
    is_arc: bool,
    start_shape: Option<&crate::line_ending::LineEnding>,
    end_shape: Option<&crate::line_ending::LineEnding>,
    style: &EllipsePolyStyle,
) -> Result<Vec<crate::plotter_types::PlotterOperation>, crate::sexpr::Error> {
    use crate::plotter_types::{PlotterOperation, PlotterPoly};
    if pts_mm.len() < 2 {
        return Ok(Vec::new());
    }
    let to_nm = |pts: &[[f64; 2]]| -> Result<Vec<[i64; 2]>, crate::sexpr::Error> {
        pts.iter()
            .map(|p| {
                Ok([
                    crate::plotter_ir::mm_to_nm(p[0])?,
                    crate::plotter_ir::mm_to_nm(p[1])?,
                ])
            })
            .collect()
    };
    if is_arc
        && crate::line_ending::has_active_endings(start_shape, end_shape)
        && let Some((st, et)) = crate::line_ending::polyline_tangents(pts_mm)
    {
        let lw_mm = style.width_nm as f64 / 1_000_000.0;
        let mut ops = Vec::new();
        if let Some(short) =
            crate::line_ending::shorten_polyline_mm(pts_mm, start_shape, end_shape, lw_mm)
            && short.len() >= 2
        {
            ops.push(PlotterOperation::PlotPoly(PlotterPoly {
                points: to_nm(&short)?,
                fill: style.fill,
                width_nm: style.width_nm,
                layer: style.layer.clone(),
                stroke_color: style.stroke_color.clone(),
                fill_color: style.fill_color.clone(),
                line_style: style.line_style,
            }));
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            pts_mm[0],
            st,
            start_shape,
            lw_mm,
            style.layer.clone(),
            style.stroke_color.clone(),
        ) {
            ops.push(op);
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            pts_mm[pts_mm.len() - 1],
            et,
            end_shape,
            lw_mm,
            style.layer.clone(),
            style.stroke_color.clone(),
        ) {
            ops.push(op);
        }
        return Ok(ops);
    }
    Ok(vec![PlotterOperation::PlotPoly(PlotterPoly {
        points: to_nm(pts_mm)?,
        fill: style.fill,
        width_nm: style.width_nm,
        layer: style.layer.clone(),
        stroke_color: style.stroke_color.clone(),
        fill_color: style.fill_color.clone(),
        line_style: style.line_style,
    })])
}
