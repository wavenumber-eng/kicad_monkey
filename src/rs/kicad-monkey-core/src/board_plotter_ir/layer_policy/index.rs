//! Compact spatial grid, copper-layer bitmask, and 2D shape collision
//! primitives for [`super::BoardLayerFlashResolver`].

use crate::pcb::PcbRoutingArc;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

pub(super) const GEOMETRY_TOLERANCE_MM: f64 = 1e-6;
/// Half of pcbnew's 1 nm unit: shapes collide only when they overlap
/// (`SHAPE_CIRCLE` and the other collisions test a distance strictly below
/// the reach), so items that just touch, such as 0.8 mm vias 0.8 mm apart,
/// are not connected.
const HALF_IU_MM: f64 = 0.5e-6;
const SPATIAL_CELL_MM: f64 = 2.0;
const SPATIAL_MAX_SPAN_CELLS: i64 = 16;
const BBOX_PAD_MM: f64 = 1e-5;

pub(super) type Point = (f64, f64);

#[derive(Clone, Debug)]
pub(super) enum CopperShape {
    Circle {
        center: Point,
        radius: f64,
    },
    Capsule {
        start: Point,
        end: Point,
        radius: f64,
    },
    Polygon(Vec<Point>),
}

impl CopperShape {
    pub(super) fn bbox(&self) -> BBox {
        match self {
            Self::Circle { center, radius } => BBox {
                min_x: center.0 - *radius,
                min_y: center.1 - *radius,
                max_x: center.0 + *radius,
                max_y: center.1 + *radius,
            },
            Self::Capsule { start, end, radius } => BBox {
                min_x: start.0.min(end.0) - *radius,
                min_y: start.1.min(end.1) - *radius,
                max_x: start.0.max(end.0) + *radius,
                max_y: start.1.max(end.1) + *radius,
            },
            Self::Polygon(points) => polygon_bbox(points),
        }
    }
}

fn polygon_bbox(points: &[Point]) -> BBox {
    let mut bbox = BBox::empty();
    for &(x, y) in points {
        bbox.merge(BBox {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        });
    }
    bbox
}

pub(super) fn shapes_bbox(shapes: &[CopperShape]) -> BBox {
    let mut bbox = BBox::empty();
    for shape in shapes {
        bbox.merge(shape.bbox());
    }
    bbox
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BBox {
    pub(super) min_x: f64,
    pub(super) min_y: f64,
    pub(super) max_x: f64,
    pub(super) max_y: f64,
}

impl BBox {
    pub(super) const fn empty() -> Self {
        Self {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
        }
    }

    pub(super) fn is_finite(&self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x.is_finite()
            && self.max_y.is_finite()
            && self.min_x <= self.max_x
            && self.min_y <= self.max_y
    }

    pub(super) fn merge(&mut self, other: Self) {
        if other.min_x < self.min_x {
            self.min_x = other.min_x;
        }
        if other.min_y < self.min_y {
            self.min_y = other.min_y;
        }
        if other.max_x > self.max_x {
            self.max_x = other.max_x;
        }
        if other.max_y > self.max_y {
            self.max_y = other.max_y;
        }
    }

    pub(super) fn intersects(&self, other: &Self) -> bool {
        self.min_x <= other.max_x + BBOX_PAD_MM
            && other.min_x <= self.max_x + BBOX_PAD_MM
            && self.min_y <= other.max_y + BBOX_PAD_MM
            && other.min_y <= self.max_y + BBOX_PAD_MM
    }

    fn cell_range(&self) -> Option<(i32, i32, i32, i32)> {
        if !self.is_finite() {
            return None;
        }
        let x0 = ((self.min_x - BBOX_PAD_MM) / SPATIAL_CELL_MM).floor() as i64;
        let x1 = ((self.max_x + BBOX_PAD_MM) / SPATIAL_CELL_MM).floor() as i64;
        let y0 = ((self.min_y - BBOX_PAD_MM) / SPATIAL_CELL_MM).floor() as i64;
        let y1 = ((self.max_y + BBOX_PAD_MM) / SPATIAL_CELL_MM).floor() as i64;
        if x1 - x0 > SPATIAL_MAX_SPAN_CELLS || y1 - y0 > SPATIAL_MAX_SPAN_CELLS {
            return None;
        }
        Some((
            i32::try_from(x0).ok()?,
            i32::try_from(x1).ok()?,
            i32::try_from(y0).ok()?,
            i32::try_from(y1).ok()?,
        ))
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct SpatialGrid {
    cells: HashMap<(i32, i32), Vec<usize>>,
    large: Vec<usize>,
}

impl SpatialGrid {
    pub(super) fn insert(&mut self, index: usize, bbox: BBox) {
        if !bbox.is_finite() {
            return;
        }
        let Some((x0, x1, y0, y1)) = bbox.cell_range() else {
            self.large.push(index);
            return;
        };
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                self.cells.entry((cx, cy)).or_default().push(index);
            }
        }
    }

    pub(super) fn any_in(&self, bbox: BBox, mut predicate: impl FnMut(usize) -> bool) -> bool {
        if !bbox.is_finite() {
            return false;
        }
        if self.large.iter().any(|&index| predicate(index)) {
            return true;
        }
        let Some((x0, x1, y0, y1)) = bbox.cell_range() else {
            return self.cells.values().flatten().any(|&index| predicate(index));
        };
        for cx in x0..=x1 {
            if self.any_in_column(cx, y0, y1, &mut predicate) {
                return true;
            }
        }
        false
    }

    fn any_in_column(
        &self,
        cx: i32,
        y0: i32,
        y1: i32,
        predicate: &mut impl FnMut(usize) -> bool,
    ) -> bool {
        for cy in y0..=y1 {
            if let Some(bucket) = self.cells.get(&(cx, cy))
                && bucket.iter().any(|&index| predicate(index))
            {
                return true;
            }
        }
        false
    }

    pub(super) fn for_each_in(&self, bbox: BBox, mut visit: impl FnMut(usize)) {
        if !bbox.is_finite() {
            return;
        }
        for &index in &self.large {
            visit(index);
        }
        let Some((x0, x1, y0, y1)) = bbox.cell_range() else {
            for &index in self.cells.values().flatten() {
                visit(index);
            }
            return;
        };
        for cx in x0..=x1 {
            self.visit_column(cx, y0, y1, &mut visit);
        }
    }

    fn visit_column(&self, cx: i32, y0: i32, y1: i32, visit: &mut impl FnMut(usize)) {
        for cy in y0..=y1 {
            if let Some(bucket) = self.cells.get(&(cx, cy)) {
                for &index in bucket {
                    visit(index);
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct RoutingLayer {
    shapes: Vec<(BBox, CopperShape)>,
    grid: SpatialGrid,
}

impl RoutingLayer {
    pub(super) fn push(&mut self, shape: CopperShape) {
        let bbox = shape.bbox();
        let index = self.shapes.len();
        self.shapes.push((bbox, shape));
        self.grid.insert(index, bbox);
    }

    pub(super) fn intersects(&self, target_bbox: BBox, target_shapes: &[CopperShape]) -> bool {
        self.grid.any_in(target_bbox, |index| {
            let (bbox, shape) = &self.shapes[index];
            bbox.intersects(&target_bbox)
                && target_shapes
                    .iter()
                    .any(|target| shapes_intersect(target, shape))
        })
    }
}

/// Bitset of copper-stack indices. Boards with up to 64 copper layers avoid
/// all heap allocation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct LayerMask {
    low: u64,
    extra: Vec<u64>,
}

impl LayerMask {
    pub(super) const fn empty() -> Self {
        Self {
            low: 0,
            extra: Vec::new(),
        }
    }

    pub(super) fn from_indices(indices: &[usize]) -> Self {
        let mut mask = Self::empty();
        for &index in indices {
            mask.insert(index);
        }
        mask
    }

    pub(super) fn from_range(len: usize) -> Self {
        let mut mask = Self::empty();
        for index in 0..len {
            mask.insert(index);
        }
        mask
    }

    pub(super) fn insert(&mut self, index: usize) {
        if index < 64 {
            self.low |= 1u64 << index;
            return;
        }
        let word = (index - 64) / 64;
        if self.extra.len() <= word {
            self.extra.resize(word + 1, 0);
        }
        self.extra[word] |= 1u64 << (index % 64);
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        if index < 64 {
            return (self.low & (1u64 << index)) != 0;
        }
        let word = (index - 64) / 64;
        self.extra
            .get(word)
            .is_some_and(|bits| (bits & (1u64 << (index % 64))) != 0)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.low == 0 && self.extra.iter().all(|&bits| bits == 0)
    }

    pub(super) fn intersects(&self, other: &Self) -> bool {
        if (self.low & other.low) != 0 {
            return true;
        }
        self.extra
            .iter()
            .zip(&other.extra)
            .any(|(left, right)| (left & right) != 0)
    }

    fn trim_extra(&mut self) {
        while self.extra.last() == Some(&0) {
            self.extra.pop();
        }
    }

    pub(super) fn intersection(&self, other: &Self) -> Self {
        let extra = self
            .extra
            .iter()
            .zip(&other.extra)
            .map(|(left, right)| left & right)
            .collect();
        let mut out = Self {
            low: self.low & other.low,
            extra,
        };
        out.trim_extra();
        out
    }

    pub(super) fn difference(&self, other: &Self) -> Self {
        let extra = self
            .extra
            .iter()
            .enumerate()
            .map(|(word, &bits)| bits & !other.extra.get(word).copied().unwrap_or(0))
            .collect();
        let mut out = Self {
            low: self.low & !other.low,
            extra,
        };
        out.trim_extra();
        out
    }

    pub(super) fn union_with(&mut self, other: &Self) {
        self.low |= other.low;
        if other.extra.len() > self.extra.len() {
            self.extra.resize(other.extra.len(), 0);
        }
        for (slot, &bits) in self.extra.iter_mut().zip(&other.extra) {
            *slot |= bits;
        }
    }

    pub(super) fn is_superset_of(&self, other: &Self) -> bool {
        if (other.low & !self.low) != 0 {
            return false;
        }
        other
            .extra
            .iter()
            .enumerate()
            .all(|(word, &bits)| (bits & !self.extra.get(word).copied().unwrap_or(0)) == 0)
    }
}

pub(super) fn shape_sets_intersect(left: &[CopperShape], right: &[CopperShape]) -> bool {
    left.iter().any(|left_shape| {
        right
            .iter()
            .any(|right_shape| shapes_intersect(left_shape, right_shape))
    })
}

fn shapes_intersect(left: &CopperShape, right: &CopperShape) -> bool {
    match (left, right) {
        (
            CopperShape::Circle {
                center: left_center,
                radius: left_radius,
            },
            CopperShape::Circle {
                center: right_center,
                radius: right_radius,
            },
        ) => circles_intersect(*left_center, *left_radius, *right_center, *right_radius),
        (
            CopperShape::Capsule {
                start: left_start,
                end: left_end,
                radius: left_radius,
            },
            CopperShape::Capsule {
                start: right_start,
                end: right_end,
                radius: right_radius,
            },
        ) => capsules_intersect(
            (*left_start, *left_end, *left_radius),
            (*right_start, *right_end, *right_radius),
        ),
        (
            CopperShape::Circle { center, radius },
            CopperShape::Capsule {
                start,
                end,
                radius: other,
            },
        )
        | (
            CopperShape::Capsule {
                start,
                end,
                radius: other,
            },
            CopperShape::Circle { center, radius },
        ) => circle_capsule_intersect(*center, *radius, *start, *end, *other),
        (CopperShape::Circle { center, radius }, CopperShape::Polygon(points))
        | (CopperShape::Polygon(points), CopperShape::Circle { center, radius }) => {
            circle_polygon_intersect(*center, *radius, points)
        }
        (CopperShape::Capsule { start, end, radius }, CopperShape::Polygon(points))
        | (CopperShape::Polygon(points), CopperShape::Capsule { start, end, radius }) => {
            capsule_polygon_intersect(*start, *end, *radius, points)
        }
        (CopperShape::Polygon(left_points), CopperShape::Polygon(right_points)) => {
            polygons_intersect(left_points, right_points)
        }
    }
}

fn overlaps(distance: f64, reach: f64) -> bool {
    distance == 0.0 || distance < reach - HALF_IU_MM
}

fn circles_intersect(left: Point, left_radius: f64, right: Point, right_radius: f64) -> bool {
    overlaps(distance(left, right), left_radius + right_radius)
}

fn capsules_intersect(left: (Point, Point, f64), right: (Point, Point, f64)) -> bool {
    overlaps(
        segment_distance(left.0, left.1, right.0, right.1),
        left.2 + right.2,
    )
}

fn circle_capsule_intersect(
    center: Point,
    radius: f64,
    start: Point,
    end: Point,
    capsule_radius: f64,
) -> bool {
    overlaps(
        point_segment_distance(center, start, end),
        radius + capsule_radius,
    )
}

fn circle_polygon_intersect(center: Point, radius: f64, points: &[Point]) -> bool {
    point_in_polygon(center, points)
        || polygon_edges(points)
            .any(|(start, end)| overlaps(point_segment_distance(center, start, end), radius))
}

fn capsule_polygon_intersect(start: Point, end: Point, radius: f64, points: &[Point]) -> bool {
    point_in_polygon(start, points)
        || point_in_polygon(end, points)
        || polygon_edges(points).any(|(edge_start, edge_end)| {
            overlaps(segment_distance(start, end, edge_start, edge_end), radius)
        })
}

fn polygons_intersect(left: &[Point], right: &[Point]) -> bool {
    left.first()
        .is_some_and(|point| point_in_polygon(*point, right))
        || right
            .first()
            .is_some_and(|point| point_in_polygon(*point, left))
        || polygon_edges(left).any(|(left_start, left_end)| {
            polygon_edges(right).any(|(right_start, right_end)| {
                segments_intersect(left_start, left_end, right_start, right_end)
            })
        })
}

fn polygon_edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .take(points.len())
}

fn point_in_polygon(point: Point, polygon: &[Point]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut inside = false;
    for (start, end) in polygon_edges(polygon) {
        if point_segment_distance(point, start, end) <= GEOMETRY_TOLERANCE_MM {
            return true;
        }
        if (start.1 > point.1) != (end.1 > point.1) {
            let intersect = start.0 + (point.1 - start.1) * (end.0 - start.0) / (end.1 - start.1);
            if point.0 < intersect {
                inside = !inside;
            }
        }
    }
    inside
}

fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    segment_distance(a, b, c, d) <= GEOMETRY_TOLERANCE_MM
}

fn segment_distance(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if proper_segments_intersect(a, b, c, d) {
        return 0.0;
    }
    point_segment_distance(a, c, d)
        .min(point_segment_distance(b, c, d))
        .min(point_segment_distance(c, a, b))
        .min(point_segment_distance(d, a, b))
}

fn proper_segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let orient =
        |p: Point, q: Point, r: Point| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    o1 * o2 < 0.0 && o3 * o4 < 0.0
}

fn point_segment_distance(point: Point, start: Point, end: Point) -> f64 {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= GEOMETRY_TOLERANCE_MM * GEOMETRY_TOLERANCE_MM {
        return distance(point, start);
    }
    let projection =
        (((point.0 - start.0) * dx + (point.1 - start.1) * dy) / length_squared).clamp(0.0, 1.0);
    distance(
        point,
        (start.0 + projection * dx, start.1 + projection * dy),
    )
}

pub(super) fn distance(left: Point, right: Point) -> f64 {
    (right.0 - left.0).hypot(right.1 - left.1)
}

pub(super) fn arc_shapes(arc: &PcbRoutingArc) -> Vec<CopperShape> {
    let start = (arc.start.x, arc.start.y);
    let mid = (arc.mid.x, arc.mid.y);
    let end = (arc.end.x, arc.end.y);
    let radius = arc.width.unwrap_or_default().abs() / 2.0;
    let Some(center) = circumcenter(start, mid, end) else {
        return vec![CopperShape::Capsule { start, end, radius }];
    };
    let circle_radius = distance(center, start);
    if circle_radius <= GEOMETRY_TOLERANCE_MM {
        return vec![CopperShape::Circle {
            center: start,
            radius,
        }];
    }
    let start_angle = (start.1 - center.1).atan2(start.0 - center.0);
    let mid_angle = (mid.1 - center.1).atan2(mid.0 - center.0);
    let end_angle = (end.1 - center.1).atan2(end.0 - center.0);
    let ccw_end = positive_angle(end_angle - start_angle);
    let ccw_mid = positive_angle(mid_angle - start_angle);
    let sweep = if ccw_mid <= ccw_end + GEOMETRY_TOLERANCE_MM {
        ccw_end
    } else {
        -(TAU - ccw_end)
    };
    let steps = ((sweep.abs() / (PI / 72.0)).ceil() as usize).clamp(1, 288);
    let step_angle = sweep / steps as f64;
    let sagitta = circle_radius * (1.0 - (step_angle.abs() / 2.0).cos());
    let mut shapes = Vec::with_capacity(steps);
    let mut previous = start;
    for index in 1..=steps {
        let theta = start_angle + step_angle * index as f64;
        let current = (
            center.0 + circle_radius * theta.cos(),
            center.1 + circle_radius * theta.sin(),
        );
        shapes.push(CopperShape::Capsule {
            start: previous,
            end: current,
            radius: radius + sagitta,
        });
        previous = current;
    }
    shapes
}

fn positive_angle(value: f64) -> f64 {
    value.rem_euclid(TAU)
}

fn circumcenter(a: Point, b: Point, c: Point) -> Option<Point> {
    let denominator = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if denominator.abs() <= GEOMETRY_TOLERANCE_MM {
        return None;
    }
    let aa = a.0 * a.0 + a.1 * a.1;
    let bb = b.0 * b.0 + b.1 * b.1;
    let cc = c.0 * c.0 + c.1 * c.1;
    Some((
        (aa * (b.1 - c.1) + bb * (c.1 - a.1) + cc * (a.1 - b.1)) / denominator,
        (aa * (c.0 - b.0) + bb * (a.0 - c.0) + cc * (b.0 - a.0)) / denominator,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_mask_handles_inline_and_overflow_indices() {
        let a = LayerMask::from_indices(&[0, 3, 63, 64, 130]);
        let b = LayerMask::from_indices(&[3, 64, 99]);
        assert!(a.contains(0) && a.contains(64) && a.contains(130) && !a.contains(65));
        assert!(a.intersects(&b));
        assert_eq!(a.intersection(&b), LayerMask::from_indices(&[3, 64]));
        assert_eq!(a.difference(&b), LayerMask::from_indices(&[0, 63, 130]));
        assert_eq!(
            LayerMask::from_indices(&[64, 130]).difference(&LayerMask::from_indices(&[130])),
            LayerMask::from_indices(&[64]),
        );
        assert_eq!(
            LayerMask::from_indices(&[130]).intersection(&LayerMask::from_indices(&[64])),
            LayerMask::empty(),
        );
        let mut union = a.clone();
        union.union_with(&b);
        assert!(union.is_superset_of(&a));
        assert!(union.is_superset_of(&b));
        assert!(!a.is_superset_of(&b));
    }

    #[test]
    fn spatial_grid_ignores_empty_bboxes() {
        let mut grid = SpatialGrid::default();
        grid.insert(1, BBox::empty());
        assert!(grid.large.is_empty());
        assert!(grid.cells.is_empty());
        let item = BBox {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1.0,
            max_y: 1.0,
        };
        grid.insert(2, item);
        assert!(!grid.any_in(BBox::empty(), |_| true));
        let mut visited = Vec::new();
        grid.for_each_in(BBox::empty(), |idx| visited.push(idx));
        assert!(visited.is_empty());
    }

    #[test]
    fn spatial_grid_indexes_local_and_large_shapes_conservatively() {
        let mut grid = SpatialGrid::default();
        let small = BBox {
            min_x: 1.999_995,
            min_y: 0.0,
            max_x: 1.999_999,
            max_y: 0.1,
        };
        let large = BBox {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 100.0,
            max_y: 100.0,
        };
        grid.insert(1, small);
        grid.insert(2, large);
        let query = BBox {
            min_x: 2.0,
            min_y: 0.0,
            max_x: 2.1,
            max_y: 0.1,
        };
        let mut found = Vec::new();
        grid.for_each_in(query, |idx| found.push(idx));
        assert!(found.contains(&1));
        assert!(found.contains(&2));
    }
}
