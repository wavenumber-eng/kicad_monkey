//! Canonical source-neutral assembly-designator fitting shared by `FabView`
//! virtual layers (`ASSEMBLY_DESIGNATORS_*`) and `kcr pcb-svg` / `toon`.
//!
//! Matches `pcbe`'s primary `assembly.rs` fitter: hole-preserving `MultiPolygon`
//! containment, deterministic multi-center candidate search (centroid, interior
//! point, bbox center, per-part centers, 3x3 interior grid), 12-step binary
//! search, and an explicit horizontal (`0 deg`) tie-breaker on equal/square fits.

use std::collections::HashMap;

use geo::{
    Area, BooleanOps, BoundingRect, Centroid, ConvexHull, Coord, Covers, InteriorPoint, LineString,
    MultiPolygon, Point, Polygon, Rect, Translate, algorithm::bool_ops::unary_union,
};

const TEXT_ADVANCE_PER_CHARACTER: f64 = 0.62;
const CENTER_GRID_DIVISIONS: usize = 4;
const BINARY_SEARCH_STEPS: usize = 12;
/// Minimum component aspect ratio (`long / short`) required before an oblique
/// component (e.g. `45 deg`) rotates its designator off horizontal/orthogonal.
pub const DEFAULT_OBLIQUE_MIN_ASPECT_RATIO: f64 = 1.2;

/// One fitted component designator placement in millimetres (`+Y` up or canvas space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignatorFit {
    pub center_mm: [f64; 2],
    pub font_size_mm: f64,
    pub rotation_degrees: f64,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FitKey {
    geometry: Vec<i64>,
    text_aspect: i64,
    rotations: Vec<i64>,
    fill_ratio: i64,
    maximum_font_size_mm: i64,
}

/// Relative-fit memoization session for fitting designators across a board.
#[derive(Default)]
pub struct DesignatorFitSession {
    fits: HashMap<FitKey, Option<DesignatorFit>>,
    pub requests: usize,
    pub hits: usize,
    pub misses: usize,
}

impl DesignatorFitSession {
    /// Fit `designator` inside `region` (preserving voids/holes) using
    /// [`DEFAULT_OBLIQUE_MIN_ASPECT_RATIO`].
    pub fn fit(
        &mut self,
        designator: &str,
        region: &MultiPolygon<f64>,
        fill_ratio: f64,
        maximum_font_size_mm: f64,
        auto_base_rotation_degrees: f64,
        manual_rotation_degrees: Option<f64>,
    ) -> Option<DesignatorFit> {
        self.fit_with_oblique_min_aspect_ratio(
            designator,
            region,
            fill_ratio,
            maximum_font_size_mm,
            auto_base_rotation_degrees,
            manual_rotation_degrees,
            DEFAULT_OBLIQUE_MIN_ASPECT_RATIO,
        )
    }

    /// Fit `designator` inside `region` (preserving voids/holes) with an
    /// explicit `oblique_min_aspect_ratio` threshold (`<= 1.0` always aligns
    /// oblique parts with the component axes).
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors fit() with the optional oblique_min_aspect_ratio threshold"
    )]
    pub fn fit_with_oblique_min_aspect_ratio(
        &mut self,
        designator: &str,
        region: &MultiPolygon<f64>,
        fill_ratio: f64,
        maximum_font_size_mm: f64,
        auto_base_rotation_degrees: f64,
        manual_rotation_degrees: Option<f64>,
        oblique_min_aspect_ratio: f64,
    ) -> Option<DesignatorFit> {
        self.requests += 1;
        if !fill_ratio.is_finite()
            || !maximum_font_size_mm.is_finite()
            || !auto_base_rotation_degrees.is_finite()
            || !oblique_min_aspect_ratio.is_finite()
            || manual_rotation_degrees.is_some_and(|r| !r.is_finite())
        {
            return None;
        }
        let bounds = region.bounding_rect()?;
        if !bounds.min().x.is_finite()
            || !bounds.min().y.is_finite()
            || !bounds.max().x.is_finite()
            || !bounds.max().y.is_finite()
        {
            return None;
        }
        let anchor = [bounds.min().x, bounds.min().y];
        let relative = region.translate(-anchor[0], -anchor[1]);
        let min_oblique_ar = oblique_min_aspect_ratio.max(1.0);
        let rotations = match manual_rotation_degrees {
            Some(rotation) => vec![normalize_designator_axis(rotation)],
            None => {
                let primary = normalize_designator_axis(auto_base_rotation_degrees);
                let secondary = normalize_designator_axis(primary + 90.0);
                let is_oblique = primary.abs() > 1.0e-3 && (primary.abs() - 90.0).abs() > 1.0e-3;
                if is_oblique
                    && min_oblique_ar > 1.0
                    && region_axis_aspect_ratio(&relative, primary) < min_oblique_ar
                {
                    vec![0.0, -90.0]
                } else if (primary - secondary).abs() <= 1.0e-9 {
                    vec![primary]
                } else {
                    vec![primary, secondary]
                }
            }
        };
        let text_aspect = (designator.chars().count() as f64 * TEXT_ADVANCE_PER_CHARACTER).max(1.0);
        let key = FitKey {
            geometry: geometry_key(&relative),
            text_aspect: quantize(text_aspect),
            rotations: rotations.iter().copied().map(quantize).collect(),
            fill_ratio: quantize(fill_ratio.clamp(0.05, 1.0)),
            maximum_font_size_mm: quantize(maximum_font_size_mm.max(0.0)),
        };
        let relative_fit = if let Some(cached) = self.fits.get(&key) {
            self.hits += 1;
            *cached
        } else {
            self.misses += 1;
            let fitted = fit_uncached(
                &relative,
                text_aspect,
                fill_ratio.clamp(0.05, 1.0),
                maximum_font_size_mm.max(0.0),
                &rotations,
            );
            self.fits.insert(key, fitted);
            fitted
        }?;
        Some(DesignatorFit {
            center_mm: [
                relative_fit.center_mm[0] + anchor[0],
                relative_fit.center_mm[1] + anchor[1],
            ],
            ..relative_fit
        })
    }
}

/// Normalize an orientation angle into `[-90, 90)` degrees.
#[must_use]
pub fn normalize_designator_axis(angle_degrees: f64) -> f64 {
    let normalized = (angle_degrees + 90.0).rem_euclid(180.0) - 90.0;
    if normalized.abs() <= 1.0e-12 {
        0.0
    } else {
        normalized
    }
}

/// Combine already-closed projected rings with SVG's even-odd rule per layer,
/// then union the visible layers into one annotation region.
#[must_use]
pub fn region_from_evenodd_layers(
    layers: impl IntoIterator<Item = Vec<Vec<[f64; 2]>>>,
) -> Option<MultiPolygon<f64>> {
    let mut visible_layers = Vec::new();
    for rings in layers {
        let mut layer = MultiPolygon::new(Vec::new());
        for ring in rings {
            let Some(polygon) = ring_polygon(&ring) else {
                continue;
            };
            layer = if layer.0.is_empty() {
                MultiPolygon::new(vec![polygon])
            } else {
                layer.xor(&polygon)
            };
        }
        if !layer.0.is_empty() {
            visible_layers.push(layer);
        }
    }
    if visible_layers.is_empty() {
        None
    } else {
        Some(unary_union(&visible_layers))
    }
}

/// Convex hull envelope over a component's pad polygons.
#[must_use]
pub fn pad_envelope(polygons: &[Polygon<f64>]) -> Option<MultiPolygon<f64>> {
    if polygons.is_empty() {
        return None;
    }
    Some(MultiPolygon::new(polygons.to_vec()).convex_hull().into())
}

/// Build a valid positive-area polygon from a ring of 2D mm coordinates.
#[must_use]
pub fn ring_polygon(points: &[[f64; 2]]) -> Option<Polygon<f64>> {
    if points.len() < 3
        || points
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite())
    {
        return None;
    }
    let mut coordinates = points
        .iter()
        .map(|point| Coord {
            x: point[0],
            y: point[1],
        })
        .collect::<Vec<_>>();
    if coordinates.first() != coordinates.last() {
        coordinates.push(coordinates[0]);
    }
    let polygon = Polygon::new(LineString::new(coordinates), Vec::new());
    (polygon.unsigned_area() > 1.0e-12).then_some(polygon)
}

/// Subtract board cutouts from an annotation region so labels never sit over empty air.
#[must_use]
pub fn subtract_cutouts(
    region: &MultiPolygon<f64>,
    cutouts: &MultiPolygon<f64>,
) -> Option<MultiPolygon<f64>> {
    if cutouts.0.is_empty() {
        return Some(region.clone());
    }
    let clipped = region.difference(cutouts);
    (!clipped.0.is_empty()).then_some(clipped)
}

fn region_axis_aspect_ratio(region: &MultiPolygon<f64>, axis_degrees: f64) -> f64 {
    let (sin, cos) = (-axis_degrees).to_radians().sin_cos();
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for poly in &region.0 {
        for coord in poly.exterior().coords() {
            let lx = coord.x * cos - coord.y * sin;
            let ly = coord.x * sin + coord.y * cos;
            min_x = min_x.min(lx);
            max_x = max_x.max(lx);
            min_y = min_y.min(ly);
            max_y = max_y.max(ly);
        }
    }
    if !min_x.is_finite() {
        return 1.0;
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    let short_side = w.min(h);
    if short_side <= 1.0e-9 {
        return f64::INFINITY;
    }
    w.max(h) / short_side
}

fn fit_uncached(
    region: &MultiPolygon<f64>,
    text_aspect: f64,
    fill_ratio: f64,
    maximum_font_size_mm: f64,
    rotations: &[f64],
) -> Option<DesignatorFit> {
    let centers = candidate_centers(region);
    let mut best = None;
    for &rotation in rotations {
        let (raw_font, center) =
            largest_font_at_candidates(region, &centers, text_aspect, rotation)?;
        let candidate = DesignatorFit {
            center_mm: center,
            font_size_mm: maximum_font_size_mm.min(raw_font * fill_ratio),
            rotation_degrees: rotation,
        };
        if candidate.font_size_mm <= 0.0 {
            continue;
        }
        if best.is_none_or(|current: DesignatorFit| {
            candidate.font_size_mm > current.font_size_mm + 1.0e-6
                || ((candidate.font_size_mm - current.font_size_mm).abs() <= 1.0e-6
                    && candidate.rotation_degrees.abs() < current.rotation_degrees.abs())
        }) {
            best = Some(candidate);
        }
    }
    best
}

fn candidate_centers(region: &MultiPolygon<f64>) -> Vec<[f64; 2]> {
    let Some(bounds) = region.bounding_rect() else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    if let Some(point) = region.centroid() {
        add_candidate(region, &mut candidates, point);
    }
    if let Some(point) = region.interior_point() {
        add_candidate(region, &mut candidates, point);
    }
    add_candidate(region, &mut candidates, rect_center(bounds));
    let mut parts = region.0.iter().collect::<Vec<_>>();
    parts.sort_by(|left, right| {
        polygon_bounds_key(left)
            .partial_cmp(&polygon_bounds_key(right))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for part in parts {
        if let Some(point) = part.centroid() {
            add_candidate(region, &mut candidates, point);
        }
        if let Some(point) = part.interior_point() {
            add_candidate(region, &mut candidates, point);
        }
        if let Some(bounds) = part.bounding_rect() {
            add_candidate(region, &mut candidates, rect_center(bounds));
        }
    }
    for x_index in 1..CENTER_GRID_DIVISIONS {
        let x = bounds.min().x + bounds.width() * x_index as f64 / CENTER_GRID_DIVISIONS as f64;
        for y_index in 1..CENTER_GRID_DIVISIONS {
            let y =
                bounds.min().y + bounds.height() * y_index as f64 / CENTER_GRID_DIVISIONS as f64;
            add_candidate(region, &mut candidates, Point::new(x, y));
        }
    }
    candidates
}

fn add_candidate(region: &MultiPolygon<f64>, candidates: &mut Vec<[f64; 2]>, point: Point<f64>) {
    let candidate = [point.x(), point.y()];
    if region.covers(&point)
        && !candidates.iter().any(|existing| {
            (existing[0] - candidate[0]).abs() <= 1.0e-12
                && (existing[1] - candidate[1]).abs() <= 1.0e-12
        })
    {
        candidates.push(candidate);
    }
}

fn largest_font_at_candidates(
    region: &MultiPolygon<f64>,
    centers: &[[f64; 2]],
    text_aspect: f64,
    rotation_degrees: f64,
) -> Option<(f64, [f64; 2])> {
    let bounds = region.bounding_rect()?;
    let upper_bound = bounds.width().max(bounds.height());
    let mut best_font = 0.0;
    let mut best_center = *centers.first()?;
    for &center in centers {
        let mut low = 0.0;
        let mut high = upper_bound;
        for _ in 0..BINARY_SEARCH_STEPS {
            let font_size = (low + high) / 2.0;
            if text_box_fits(region, center, font_size, text_aspect, rotation_degrees) {
                low = font_size;
            } else {
                high = font_size;
            }
        }
        if low > best_font + 1.0e-9 {
            best_font = low;
            best_center = center;
        }
    }
    Some((best_font, best_center))
}

fn text_box_fits(
    region: &MultiPolygon<f64>,
    center: [f64; 2],
    font_size: f64,
    text_aspect: f64,
    rotation_degrees: f64,
) -> bool {
    let half_width = text_aspect * font_size / 2.0;
    let half_height = font_size / 2.0;
    let angle = rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    let corners = [
        [-half_width, -half_height],
        [half_width, -half_height],
        [half_width, half_height],
        [-half_width, half_height],
    ]
    .map(|point| {
        [
            center[0] + point[0] * cos - point[1] * sin,
            center[1] + point[0] * sin + point[1] * cos,
        ]
    });
    let Some(rectangle) = ring_polygon(&corners) else {
        return false;
    };
    region.covers(&rectangle)
}

fn rect_center(bounds: Rect<f64>) -> Point<f64> {
    Point::new(
        (bounds.min().x + bounds.max().x) / 2.0,
        (bounds.min().y + bounds.max().y) / 2.0,
    )
}

fn polygon_bounds_key(polygon: &Polygon<f64>) -> [f64; 5] {
    let Some(bounds) = polygon.bounding_rect() else {
        return [
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            0.0,
        ];
    };
    [
        bounds.min().x,
        bounds.min().y,
        bounds.max().x,
        bounds.max().y,
        polygon.unsigned_area(),
    ]
}

fn geometry_key(region: &MultiPolygon<f64>) -> Vec<i64> {
    let mut result = Vec::new();
    for polygon in &region.0 {
        append_ring_key(&mut result, polygon.exterior());
        result.push(i64::MIN);
        for interior in polygon.interiors() {
            append_ring_key(&mut result, interior);
            result.push(i64::MIN + 1);
        }
        result.push(i64::MAX);
    }
    result
}

fn append_ring_key(result: &mut Vec<i64>, ring: &LineString<f64>) {
    for coordinate in ring.coords() {
        result.push(quantize(coordinate.x));
        result.push(quantize(coordinate.y));
    }
}

fn quantize(value: f64) -> i64 {
    let scaled = (value * 1_000_000_000.0).round();
    if scaled == 0.0 { 0 } else { scaled as i64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(x: f64, y: f64, width: f64, height: f64) -> Vec<[f64; 2]> {
        vec![
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ]
    }

    #[test]
    fn square_rotated_part_prefers_horizontal_tie_break() {
        // Mirrors U9 (7x7 mm QFN rotated -90 deg): horizontal 0 deg wins tie over -90 deg.
        let region = MultiPolygon::new(vec![ring_polygon(&rectangle(0.0, 0.0, 7.0, 7.0)).unwrap()]);
        let mut session = DesignatorFitSession::default();
        let fit = session.fit("U9", &region, 0.8, 2.5, -90.0, None).unwrap();
        assert_eq!(fit.rotation_degrees, 0.0);
        assert!((fit.center_mm[0] - 3.5).abs() < 1e-6);
        assert!((fit.center_mm[1] - 3.5).abs() < 1e-6);
    }

    #[test]
    fn tall_narrow_rotated_part_keeps_vertical_orientation() {
        let region = MultiPolygon::new(vec![ring_polygon(&rectangle(0.0, 0.0, 2.7, 3.2)).unwrap()]);
        let mut session = DesignatorFitSession::default();
        let fit = session.fit("L11", &region, 0.8, 2.5, 90.0, None).unwrap();
        assert_eq!(fit.rotation_degrees, -90.0);
    }

    fn rotated_rect(cx: f64, cy: f64, width: f64, height: f64, angle_deg: f64) -> Vec<[f64; 2]> {
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        let hw = width / 2.0;
        let hh = height / 2.0;
        [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]]
            .into_iter()
            .map(|[x, y]| [cx + x * cos - y * sin, cy + x * sin + y * cos])
            .collect()
    }

    #[test]
    fn square_part_at_45_deg_stays_horizontal() {
        // Mirrors U17 (TQFP128 at 135 deg), smaller QFNs, and near-square parts (AR < 1.2):
        // stays at normal horizontal 0 deg rather than rotating diagonally.
        for (w, h) in [(4.0, 4.0), (14.0, 14.0), (2.2, 2.0)] {
            let region = MultiPolygon::new(vec![
                ring_polygon(&rotated_rect(10.0, 10.0, w, h, 135.0)).unwrap(),
            ]);
            let mut session = DesignatorFitSession::default();
            let fit = session.fit("U17", &region, 0.78, 2.4, 135.0, None).unwrap();
            assert_eq!(fit.rotation_degrees, 0.0, "w={w} h={h}");
        }
        // Threshold override <= 1.0 restores oblique rotation on squarish parts.
        let near_sq = MultiPolygon::new(vec![
            ring_polygon(&rotated_rect(10.0, 10.0, 2.2, 2.0, 45.0)).unwrap(),
        ]);
        let mut session = DesignatorFitSession::default();
        let forced = session
            .fit_with_oblique_min_aspect_ratio("U19", &near_sq, 0.78, 2.4, 45.0, None, 1.0)
            .unwrap();
        assert!((forced.rotation_degrees - 45.0).abs() < 1e-6);
    }

    #[test]
    fn elongated_part_at_45_deg_rotates_along_long_axis() {
        // Mirrors Y2 (2520 xtal, AR=1.25) and 0805 / 0603 passives at 45 deg (AR >= 1.2).
        for (designator, w, h) in [("Y2", 2.5, 2.0), ("R138", 2.0, 1.0)] {
            let region = MultiPolygon::new(vec![
                ring_polygon(&rotated_rect(10.0, 10.0, w, h, 45.0)).unwrap(),
            ]);
            let mut session = DesignatorFitSession::default();
            let fit = session
                .fit(designator, &region, 0.78, 2.4, 45.0, None)
                .unwrap();
            assert!((fit.rotation_degrees - 45.0).abs() < 1e-6, "{designator}");
        }
        // Raising oblique_min_aspect_ratio above 2.0 keeps even 2:1 parts horizontal.
        let region = MultiPolygon::new(vec![
            ring_polygon(&rotated_rect(10.0, 10.0, 2.0, 1.0, 45.0)).unwrap(),
        ]);
        let mut session = DesignatorFitSession::default();
        let strict = session
            .fit_with_oblique_min_aspect_ratio("R138", &region, 0.78, 2.4, 45.0, None, 2.5)
            .unwrap();
        assert_eq!(strict.rotation_degrees, 0.0);
    }
}
