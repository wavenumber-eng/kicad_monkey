//! Authored board-text render-cache decoding and knockout restructuring.

use super::point_limit_error;
use super::text::{
    BoardTextOperation, BoardTextRenderCache, BoardTextRenderCacheCoordinateSpace,
    BoardTextRenderCacheSource,
};
use crate::TextRenderCache;
use crate::plotter_ir::{child, ensure_javascript_safe_integer, mm_to_nm, model_error, numeric_at};
use crate::sexpr::{Error, ErrorKind, ErrorPhase, Position, Sexp};

fn resource_limit_error(message: &'static str) -> Error {
    Error::at(
        ErrorPhase::Tree,
        ErrorKind::ResourceLimit,
        message,
        Position::START,
    )
}

/// Authored `(render_cache "text" angle (polygon (pts ...) ...) ...)` facts
/// in raw mm coordinates.
pub(super) struct AuthoredRenderCache {
    /// `None` marks a non-string cache text token, which can never match a
    /// resolved request text.
    text: Option<String>,
    angle: f64,
    polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

impl AuthoredRenderCache {
    pub(super) fn from_typed(cache: TextRenderCache) -> Self {
        Self {
            text: Some(cache.text),
            angle: cache.angle_degrees,
            polygons: cache
                .polygons
                .into_iter()
                .map(|polygon| {
                    polygon
                        .contours
                        .into_iter()
                        .map(|contour| contour.points.into_iter().map(|p| [p.x, p.y]).collect())
                        .collect()
                })
                .collect(),
        }
    }

    pub(super) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub(super) fn ensure_knockout_limits(
        &self,
        max_points: usize,
        max_contours: usize,
    ) -> Result<(), Error> {
        let (contours, points) = self
            .polygons
            .iter()
            .flat_map(|polygon| polygon.iter())
            .filter(|contour| contour.len() >= 3)
            .try_fold((0usize, 0usize), |(contours, points), contour| {
                Some((contours.checked_add(1)?, points.checked_add(contour.len())?))
            })
            .ok_or_else(point_limit_error)?;
        if contours.saturating_add(1) > max_contours {
            return Err(resource_limit_error(
                "Board text knockout exceeds max_cache_contours",
            ));
        }
        if points.saturating_add(8) > max_points {
            return Err(point_limit_error());
        }
        Ok(())
    }
}

fn list_values(form: &Sexp) -> Option<&[Sexp]> {
    match form {
        Sexp::List(values) => Some(values),
        _ => None,
    }
}

fn text_value(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}

fn children<'a>(form: &'a Sexp, head: &'a str) -> impl Iterator<Item = &'a Sexp> + 'a {
    list_values(form)
        .into_iter()
        .flatten()
        .filter(move |value| {
            list_values(value)
                .and_then(|values| values.first())
                .and_then(text_value)
                == Some(head)
        })
}

/// Python `RenderCache.from_sexp`: `None` below three header values.
pub(super) fn parse_render_cache(
    form: &Sexp,
    max_points: usize,
    max_polygons: usize,
    max_contours: usize,
) -> Result<Option<AuthoredRenderCache>, Error> {
    let Some(cache) = child(form, "render_cache") else {
        return Ok(None);
    };
    let Some(values) = list_values(cache).filter(|values| values.len() >= 3) else {
        return Ok(None);
    };
    let text = match &values[1] {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value.clone()),
        // Python `unquote_string` stringifies scalar tokens.
        Sexp::Integer(value) => Some(value.to_string()),
        _ => None,
    };
    let angle = numeric_at(cache, 2, Position::START)?;
    let mut polygons = Vec::new();
    let mut point_count = 0_usize;
    let mut polygon_count = 0_usize;
    let mut contour_count = 0_usize;
    for polygon in children(cache, "polygon") {
        polygon_count = polygon_count
            .checked_add(1)
            .filter(|count| *count <= max_polygons)
            .ok_or_else(|| resource_limit_error("Board text cache exceeds max_cache_polygons"))?;
        let mut contours = Vec::new();
        for points in children(polygon, "pts") {
            contour_count = contour_count
                .checked_add(1)
                .filter(|count| *count <= max_contours)
                .ok_or_else(|| {
                    resource_limit_error("Board text cache exceeds max_cache_contours")
                })?;
            let mut contour = Vec::new();
            for point in children(points, "xy") {
                // Python skips xy forms without both coordinates.
                if list_values(point).is_some_and(|values| values.len() >= 3) {
                    point_count = point_count
                        .checked_add(1)
                        .filter(|count| *count <= max_points)
                        .ok_or_else(point_limit_error)?;
                    contour.push([
                        numeric_at(point, 1, Position::START)?,
                        numeric_at(point, 2, Position::START)?,
                    ]);
                }
            }
            contours.push(contour);
        }
        polygons.push(contours);
    }
    Ok(Some(AuthoredRenderCache {
        text,
        angle,
        polygons,
    }))
}

/// Python `math.isclose` with the default 1e-9 relative and absolute
/// tolerances used by `RenderCacheRequest`.
fn python_isclose(left: f64, right: f64) -> bool {
    let tolerance = (1e-9 * left.abs().max(right.abs())).max(1e-9);
    (left - right).abs() <= tolerance
}

/// Python `RenderCacheResolver.validate_cache` reasons for board requests,
/// which always carry an angle and never a mirror/offset context.
pub(super) fn cache_is_valid(
    cache: &AuthoredRenderCache,
    request_text: &str,
    request_angle: f64,
) -> bool {
    cache.text.as_deref() == Some(request_text)
        && python_isclose(cache.angle, request_angle)
        // Python: empty polygons invalidate the cache for nonempty text.
        && (request_text.is_empty() || !cache.polygons.is_empty())
        && cache.polygons.iter().all(|contours| {
            contours.first().is_some_and(|exterior| exterior.len() >= 3)
                && contours.iter().skip(1).all(|hole| hole.len() >= 3)
        })
}

/// Table-cell cache requests intentionally omit angle context. Python accepts
/// any authored cache angle in that case and marks the attachment inexact.
pub(super) fn cache_is_valid_without_angle(
    cache: &AuthoredRenderCache,
    request_text: &str,
) -> bool {
    cache.text.as_deref() == Some(request_text)
        && (request_text.is_empty() || !cache.polygons.is_empty())
        && cache.polygons.iter().all(|contours| {
            contours.first().is_some_and(|exterior| exterior.len() >= 3)
                && contours.iter().skip(1).all(|hole| hole.len() >= 3)
        })
}

/// Python `_render_cache_polygons_nm` + `_op_with_render_cache_payload`
/// for a valid authored cache; `exact` is false only under the font-face
/// warning because board requests always provide an angle.
pub(super) fn attach_authored_cache(
    operation: &mut BoardTextOperation,
    cache: &AuthoredRenderCache,
    exact: bool,
    max_retained_points: usize,
    knockout: bool,
) -> Result<(), Error> {
    attach_authored_cache_mapped(
        operation,
        cache,
        exact,
        max_retained_points,
        knockout,
        BoardTextRenderCacheCoordinateSpace::Board,
        |x, y| Ok([mm_to_nm(x)?, mm_to_nm(y)?]),
    )
}

pub(super) fn attach_authored_cache_mapped(
    operation: &mut BoardTextOperation,
    cache: &AuthoredRenderCache,
    exact: bool,
    max_retained_points: usize,
    knockout: bool,
    coordinate_space: BoardTextRenderCacheCoordinateSpace,
    mut map_point: impl FnMut(f64, f64) -> Result<[i64; 2], Error>,
) -> Result<(), Error> {
    let retained_points = cache.polygons.iter().try_fold(0usize, |total, polygon| {
        let contour_points = polygon
            .iter()
            .try_fold(0usize, |count, contour| count.checked_add(contour.len()))?;
        total
            .checked_add(contour_points)?
            .checked_add(polygon.first().map_or(0, Vec::len))
    });
    if !knockout && retained_points.is_none_or(|points| points > max_retained_points) {
        return Err(point_limit_error());
    }
    let mut typed = Vec::new();
    let mut exteriors = Vec::new();
    for polygon in &cache.polygons {
        let mut contours = Vec::new();
        for contour in polygon {
            if contour.len() < 3 {
                continue;
            }
            let points = contour
                .iter()
                .map(|[x, y]| map_point(*x, *y))
                .collect::<Result<Vec<_>, Error>>()?;
            contours.push(points);
        }
        if contours.is_empty() {
            continue;
        }
        if !knockout {
            exteriors.push(contours[0].clone());
        }
        typed.push(contours);
    }
    if typed.is_empty() {
        return Ok(());
    }
    operation.render_cache_polygons = exteriors;
    operation.render_cache = Some(BoardTextRenderCache {
        text: cache.text.clone().unwrap_or_default(),
        angle: cache.angle,
        exact,
        knockout: false,
        source: BoardTextRenderCacheSource::ExistingFile,
        coordinate_space,
        polygons: typed,
    });
    Ok(())
}

/// Attach one cache produced by the accepted native hinted outline engine.
pub(super) fn attach_native_cache(
    operation: &mut BoardTextOperation,
    cache: TextRenderCache,
    max_retained_points: usize,
) -> Result<(), Error> {
    attach_native_cache_mapped(
        operation,
        cache,
        max_retained_points,
        BoardTextRenderCacheCoordinateSpace::Board,
        |x, y| Ok([mm_to_nm(x)?, mm_to_nm(y)?]),
    )
}

pub(super) fn attach_native_cache_mapped(
    operation: &mut BoardTextOperation,
    cache: TextRenderCache,
    max_retained_points: usize,
    coordinate_space: BoardTextRenderCacheCoordinateSpace,
    mut map_point: impl FnMut(f64, f64) -> Result<[i64; 2], Error>,
) -> Result<(), Error> {
    let retained_points = cache.polygons.iter().try_fold(0usize, |total, polygon| {
        let contour_points = polygon.contours.iter().try_fold(0usize, |count, contour| {
            count.checked_add(contour.points.len())
        })?;
        total.checked_add(contour_points)?.checked_add(
            polygon
                .contours
                .first()
                .map_or(0, |value| value.points.len()),
        )
    });
    if retained_points.is_none_or(|points| points > max_retained_points) {
        return Err(point_limit_error());
    }
    let mut polygons = Vec::with_capacity(cache.polygons.len());
    let mut exteriors = Vec::with_capacity(cache.polygons.len());
    for polygon in cache.polygons {
        let contours = polygon
            .contours
            .into_iter()
            .filter(|contour| contour.points.len() >= 3)
            .map(|contour| {
                contour
                    .points
                    .into_iter()
                    .map(|point| map_point(point.x, point.y))
                    .collect::<Result<Vec<_>, Error>>()
            })
            .collect::<Result<Vec<_>, Error>>()?;
        if let Some(exterior) = contours.first() {
            exteriors.push(exterior.clone());
            polygons.push(contours);
        }
    }
    if polygons.is_empty() {
        return Ok(());
    }
    operation.render_cache_polygons = exteriors;
    operation.render_cache = Some(BoardTextRenderCache {
        text: cache.text,
        angle: cache.angle_degrees,
        exact: false,
        knockout: false,
        source: BoardTextRenderCacheSource::NativeGenerated,
        coordinate_space,
        polygons,
    });
    Ok(())
}

/// The text frame KiCad builds a knockout box in, in the cache's coordinate
/// space: the text's `GetDrawPos` (nm) and `GetDrawRotation` (degrees).
#[derive(Clone, Copy, Debug)]
pub(crate) struct KnockoutFrame {
    pub(crate) origin: [i64; 2],
    pub(crate) angle_deg: f64,
}

/// Python `_apply_knockout_to_text_op`: coalesce every glyph contour under
/// one polygon whose first contour is KiCad's knockout box.
pub(super) fn apply_knockout(
    operation: &mut BoardTextOperation,
    frame: KnockoutFrame,
    margin_nm: i64,
    max_points: usize,
    max_contours: usize,
) -> Result<(), Error> {
    let Some(cache) = operation.render_cache.as_mut() else {
        return Ok(());
    };
    let Some(polygons) =
        knockout_polygons(&cache.polygons, frame, margin_nm, max_points, max_contours)?
    else {
        return Ok(());
    };
    let background = polygons[0][0].clone();
    cache.polygons = polygons;
    cache.knockout = true;
    operation.knockout = true;
    operation.render_cache_polygons = vec![background];
    Ok(())
}

fn knockout_overflow() -> Error {
    model_error("Board text knockout coordinate overflow", Position::START)
}

/// KiCad 10.0.8's integer `RotatePoint` about a centre
/// (libs/kimath/src/trigo.cpp:229-278): the angle normalized to [0, 360)
/// (`EDA_ANGLE::Normalize`, libs/kimath/include/geometry/eda_angle.h:229-238),
/// quarter turns exact, 45-degree sines and cosines exact (`:178-213`), and
/// each coordinate rounded half away from zero (`KiROUND`). The angle tests
/// are KiCad's own exact comparisons.
fn kicad_rotate_point(
    point: [i64; 2],
    origin: [i64; 2],
    angle_deg: f64,
) -> Result<[i64; 2], Error> {
    if !angle_deg.is_finite() {
        return Err(model_error(
            "Board text knockout angle is not finite",
            Position::START,
        ));
    }
    let x = point[0]
        .checked_sub(origin[0])
        .ok_or_else(knockout_overflow)?;
    let y = point[1]
        .checked_sub(origin[1])
        .ok_or_else(knockout_overflow)?;
    let mut angle = angle_deg.rem_euclid(360.0);
    if angle >= 360.0 {
        angle -= 360.0;
    }
    let negate = |value: i64| value.checked_neg().ok_or_else(knockout_overflow);
    let [x, y] = if angle == 0.0 {
        [x, y]
    } else if angle == 90.0 {
        [y, negate(x)?]
    } else if angle == 180.0 {
        [negate(x)?, negate(y)?]
    } else if angle == 270.0 {
        [negate(y)?, x]
    } else {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let (sin, cos) = if angle == 45.0 {
            (half, half)
        } else if angle == 135.0 {
            (half, -half)
        } else if angle == 225.0 {
            (-half, -half)
        } else if angle == 315.0 {
            (-half, half)
        } else {
            angle.to_radians().sin_cos()
        };
        let (x, y) = (x as f64, y as f64);
        [
            (y * sin + x * cos).round() as i64,
            (y * cos - x * sin).round() as i64,
        ]
    };
    Ok([
        ensure_javascript_safe_integer(x.checked_add(origin[0]).ok_or_else(knockout_overflow)?)?,
        ensure_javascript_safe_integer(y.checked_add(origin[1]).ok_or_else(knockout_overflow)?)?,
    ])
}

/// KiCad 10.0.8's knockout box (`PCB_TEXT::buildBoundingHull`,
/// pcbnew/pcb_text.cpp:602-627, used by `TransformTextToPolySet`, `:669-678`):
/// the glyph points turned upright about the draw position, their bounding
/// box grown by the margin in the text's own frame, and its four corners
/// turned back by the draw rotation. At 0 degrees it is the board-axis box.
/// `None` without points.
pub(crate) fn knockout_hull(
    points: impl IntoIterator<Item = [i64; 2]>,
    frame: KnockoutFrame,
    margin_nm: i64,
) -> Result<Option<Vec<[i64; 2]>>, Error> {
    let mut bounds: Option<[i64; 4]> = None;
    for point in points {
        let [x, y] = kicad_rotate_point(point, frame.origin, -frame.angle_deg)?;
        bounds = Some(match bounds {
            None => [x, y, x, y],
            Some([min_x, min_y, max_x, max_y]) => {
                [min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y)]
            }
        });
    }
    let Some([min_x, min_y, max_x, max_y]) = bounds else {
        return Ok(None);
    };
    let sub = |value: i64| value.checked_sub(margin_nm).ok_or_else(knockout_overflow);
    let add = |value: i64| value.checked_add(margin_nm).ok_or_else(knockout_overflow);
    let (left, top, right, bottom) = (sub(min_x)?, sub(min_y)?, add(max_x)?, add(max_y)?);
    [[left, top], [right, top], [right, bottom], [left, bottom]]
        .into_iter()
        .map(|corner| kicad_rotate_point(corner, frame.origin, frame.angle_deg))
        .collect::<Result<Vec<_>, Error>>()
        .map(Some)
}

pub(crate) type KnockoutPolygonContours = Vec<Vec<Vec<[i64; 2]>>>;

/// Existing Source knockout geometry, shared with exact inverse verification.
pub(crate) fn knockout_polygons(
    polygons: &[Vec<Vec<[i64; 2]>>],
    frame: KnockoutFrame,
    margin_nm: i64,
    max_points: usize,
    max_contours: usize,
) -> Result<Option<KnockoutPolygonContours>, Error> {
    if polygons.is_empty() {
        return Ok(None);
    }
    let glyphs = || {
        polygons
            .iter()
            .flatten()
            .filter(|contour| contour.len() >= 3)
    };
    let (glyph_contour_count, glyph_point_count) =
        glyphs().fold((0usize, 0usize), |(contours, points), contour| {
            (
                contours.saturating_add(1),
                points.saturating_add(contour.len()),
            )
        });
    let Some(background) = knockout_hull(glyphs().flatten().copied(), frame, margin_nm)? else {
        return Ok(None);
    };
    if glyph_contour_count.saturating_add(1) > max_contours {
        return Err(resource_limit_error(
            "Board text knockout exceeds max_cache_contours",
        ));
    }
    if glyph_point_count.saturating_add(8) > max_points {
        return Err(point_limit_error());
    }
    let mut contours = Vec::with_capacity(glyph_contour_count + 1);
    contours.push(background);
    contours.extend(glyphs().cloned());
    Ok(Some(vec![contours]))
}
