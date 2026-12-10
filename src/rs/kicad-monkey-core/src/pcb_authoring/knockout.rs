//! Exact inverse of the existing Source board-text knockout transformation.

use super::{AuthoredBoardText, PcbAuthoringLimits, validate};
use crate::board_plotter_ir::{
    KnockoutFrame, authored_knockout_margin_nm, knockout_hull, knockout_polygons,
};
use crate::plotter_ir::mm_to_nm;
use crate::sexpr::{Error, ErrorKind};
use crate::{TextContour, TextPoint, TextRenderCache, TextRenderCachePolygon};
use cad_text_realization::{TextContourRegion, group_text_contours_a0};

type Ring = Vec<[i64; 2]>;
type Region = Vec<Ring>;

fn invalid(message: &'static str) -> Error {
    Error::build(ErrorKind::UnexpectedToken, message)
}

fn integer_contour(contour: &TextContour) -> Result<Ring, Error> {
    contour
        .points
        .iter()
        .map(|point| {
            let coordinates = [mm_to_nm(point.x)?, mm_to_nm(point.y)?];
            if coordinates[0] as f64 / 1_000_000. != point.x
                || coordinates[1] as f64 / 1_000_000. != point.y
            {
                return Err(invalid(
                    "knockout final coordinates are not exact integer Source transport",
                ));
            }
            Ok(coordinates)
        })
        .collect()
}

fn text_contour(points: &Ring, divisor: f64) -> TextContour {
    TextContour {
        points: points
            .iter()
            .map(|point| TextPoint {
                x: point[0] as f64 / divisor,
                y: point[1] as f64 / divisor,
            })
            .collect(),
    }
}

fn topology(contours: &[Ring], _limits: PcbAuthoringLimits) -> Result<Vec<Region>, Error> {
    let contours = contours
        .iter()
        .map(|ring| text_contour(ring, 1.))
        .collect::<Vec<_>>();
    group_text_contours_a0(&contours)
        .map_err(|_| invalid("knockout contour topology is unqualified"))?
        .into_iter()
        .map(|TextContourRegion { outer, holes }| {
            std::iter::once(outer)
                .chain(holes)
                .map(|ring| {
                    ring.points
                        .into_iter()
                        .map(|p| {
                            if p.x.fract() != 0. || p.y.fract() != 0. {
                                return Err(invalid(
                                    "knockout topology changed integer coordinates",
                                ));
                            }
                            Ok([p.x as i64, p.y as i64])
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

fn canonical_ring(ring: &Ring, outer: bool) -> Result<Ring, Error> {
    let mut ring = ring.clone();
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 3 {
        return Err(invalid("knockout contour is degenerate"));
    }
    let mut area = 0_i128;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let term = i128::from(a[0])
            .checked_mul(i128::from(b[1]))
            .and_then(|left| {
                i128::from(a[1])
                    .checked_mul(i128::from(b[0]))
                    .and_then(|right| left.checked_sub(right))
            })
            .ok_or_else(|| invalid("knockout exact area overflow"))?;
        area = area
            .checked_add(term)
            .ok_or_else(|| invalid("knockout exact area overflow"))?;
    }
    if area == 0 {
        return Err(invalid("knockout contour has zero area"));
    }
    if (area > 0) != outer {
        ring.reverse();
    }
    let first = ring.iter().enumerate().min_by_key(|(_, p)| **p).unwrap().0;
    ring.rotate_left(first);
    Ok(ring)
}

fn canonical_regions(regions: &[Region]) -> Result<Vec<Region>, Error> {
    // Preserve polygon/hole ordering; only each ring's cyclic representation
    // and role winding are compared through the same Source topology boundary.
    regions
        .iter()
        .map(|region| {
            region
                .iter()
                .enumerate()
                .map(|(index, ring)| canonical_ring(ring, index == 0))
                .collect()
        })
        .collect()
}

/// Exact whole-region equivalence at the Source inverse boundary only. Each
/// key keeps its outer and ordered holes inseparable; multiplicity is counted.
fn same_complete_region_multiset(left: &[Region], right: &[Region]) -> Result<bool, Error> {
    if left.len() != right.len() {
        return Ok(false);
    }
    let mut counts = std::collections::BTreeMap::<&Region, usize>::new();
    for region in left {
        let count = counts.entry(region).or_default();
        *count = count
            .checked_add(1)
            .ok_or_else(|| invalid("knockout region count overflow"))?;
    }
    for region in right {
        let Some(count) = counts.get_mut(region) else {
            return Ok(false);
        };
        let Some(next) = count.checked_sub(1) else {
            return Ok(false);
        };
        *count = next;
    }
    Ok(counts.values().all(|count| *count == 0))
}

/// The board text's knockout frame: its position and angle.
fn board_text_frame(actual: &AuthoredBoardText) -> Result<KnockoutFrame, Error> {
    Ok(KnockoutFrame {
        origin: [mm_to_nm(actual.at.x_mm)?, mm_to_nm(actual.at.y_mm)?],
        angle_deg: actual.angle_degrees,
    })
}

/// Whether `ring` is the knockout box `hull`: its four distinct corners in
/// the same cyclic order, from any start, either way round.
fn is_knockout_box(ring: &Ring, hull: &Ring) -> bool {
    let corners = hull.iter().collect::<std::collections::BTreeSet<_>>();
    ring.len() == 4
        && hull.len() == 4
        && corners.len() == 4
        && (0..4).any(|start| {
            (0..4).all(|index| ring[(start + index) % 4] == hull[index])
                || (0..4).all(|index| ring[(start + 4 - index) % 4] == hull[index])
        })
}

#[cfg(test)]
fn rectangle(ring: &Ring) -> Option<[i64; 4]> {
    if ring.len() != 4 {
        return None;
    }
    let left = ring.iter().map(|p| p[0]).min()?;
    let right = ring.iter().map(|p| p[0]).max()?;
    let top = ring.iter().map(|p| p[1]).min()?;
    let bottom = ring.iter().map(|p| p[1]).max()?;
    if left >= right || top >= bottom {
        return None;
    }
    let corners = std::collections::BTreeSet::from([
        [left, top],
        [right, top],
        [right, bottom],
        [left, bottom],
    ]);
    if ring
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
        != corners
    {
        return None;
    }
    if ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .any(|(a, b)| (a[0] == b[0]) == (a[1] == b[1]))
    {
        return None;
    }
    Some([left, top, right, bottom])
}

/// Recover pre-knockout glyph/counter contours from final Source cache regions.
/// Reapplication must reproduce exact complete integer regions, ordered owned
/// holes and multiplicity. Filled-region traversal order alone may differ.
/// This does not regenerate fonts, change receipts, or prove board membership.
pub fn recover_board_text_knockout_cache(
    actual: &AuthoredBoardText,
    final_cache: &TextRenderCache,
    limits: PcbAuthoringLimits,
) -> Result<TextRenderCache, Error> {
    if !actual.knockout {
        return Err(invalid("knockout recovery requires actual knockout text"));
    }
    validate::knockout_input(actual, final_cache, limits)?;
    let margin = authored_knockout_margin_nm(&actual.effects)?;
    let regions = final_cache
        .polygons
        .iter()
        .map(|polygon| {
            polygon
                .contours
                .iter()
                .map(integer_contour)
                .collect::<Result<Region, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    if regions.iter().any(|region| region.is_empty()) {
        return Err(invalid("knockout final region is empty"));
    }
    let frame = board_text_frame(actual)?;
    let mut candidates = Vec::new();
    for (index, region) in regions.iter().enumerate() {
        if region[0].len() != 4 {
            continue;
        }
        let points = regions.iter().enumerate().flat_map(|(other, r)| {
            r.iter()
                .enumerate()
                .filter(move |(contour, _)| other != index || *contour != 0)
                .flat_map(|(_, ring)| ring.iter().copied())
        });
        let Some(hull) = knockout_hull(points, frame, margin)? else {
            continue;
        };
        if is_knockout_box(&region[0], &hull) {
            candidates.push(index);
        }
    }
    let [background] = candidates.as_slice() else {
        return Err(invalid(
            "knockout background is missing or ambiguous for current effects",
        ));
    };
    let glyph_contours = regions
        .iter()
        .enumerate()
        .flat_map(|(index, region)| {
            region
                .iter()
                .enumerate()
                .filter(move |(contour, _)| index != *background || *contour != 0)
                .map(|(_, ring)| ring.clone())
        })
        .collect::<Vec<_>>();
    let glyph_regions = topology(&glyph_contours, limits)?;
    let forward = knockout_polygons(
        &glyph_regions,
        frame,
        margin,
        limits.max_points,
        limits.max_objects,
    )?
    .ok_or_else(|| invalid("recovered knockout glyph cache is empty"))?;
    let regenerated = topology(&forward.into_iter().flatten().collect::<Vec<_>>(), limits)?;
    let regenerated = canonical_regions(&regenerated)?;
    let expected = canonical_regions(&regions)?;
    if regenerated != expected && !same_complete_region_multiset(&regenerated, &expected)? {
        return Err(invalid(
            "knockout recovery does not reproduce exact final region order and geometry",
        ));
    }
    Ok(TextRenderCache {
        text: final_cache.text.clone(),
        angle_degrees: final_cache.angle_degrees,
        polygons: glyph_regions
            .iter()
            .map(|region| TextRenderCachePolygon {
                contours: region
                    .iter()
                    .map(|ring| text_contour(ring, 1_000_000.))
                    .collect(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthoredPoint, AuthoredTextEffects};

    /// External private facts stay outside Git; this probe uses the actual
    /// owning recovery/forward routines and emits counts/permutation only.
    #[test]
    #[ignore = "requires an explicit external actual Source/canonical fact file"]
    #[allow(
        clippy::too_many_lines,
        reason = "external oracle probe test exercises full knockout region order verification"
    )]
    fn actual_runtime_knockout_region_order_probe() {
        use sha2::{Digest, Sha256};
        let path = std::env::var("TASK_KNOCKOUT_SOURCE_FACTS").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let source = &data["owner"];
        let mut actual = owner();
        actual.text = source["text"].as_str().unwrap().into();
        actual.uuid = source["uuid"].as_str().unwrap().into();
        actual.at = AuthoredPoint {
            x_mm: source["at"][0].as_f64().unwrap(),
            y_mm: source["at"][1].as_f64().unwrap(),
        };
        actual.angle_degrees = source["angle"].as_f64().unwrap();
        actual.layer = source["layer"].as_str().unwrap().into();
        actual.effects.face = source["face"].as_str().map(str::to_owned);
        actual.effects.size_x_mm = source["size"][0].as_f64().unwrap();
        actual.effects.size_y_mm = source["size"][1].as_f64().unwrap();
        actual.effects.thickness_mm = source["thickness"].as_f64();
        actual.effects.line_spacing = source["line_spacing"].as_f64();
        actual.effects.bold = source["bold"].as_bool().unwrap_or_default();
        actual.effects.italic = source["italic"].as_bool().unwrap_or_default();
        let justification = source["justify"].as_array().cloned().unwrap_or_default();
        actual.effects.mirrored = justification.iter().any(|v| v.as_str() == Some("mirror"));
        actual.effects.horizontal_justify =
            if justification.iter().any(|v| v.as_str() == Some("left")) {
                crate::AuthoredTextHorizontalJustification::Left
            } else if justification.iter().any(|v| v.as_str() == Some("right")) {
                crate::AuthoredTextHorizontalJustification::Right
            } else {
                crate::AuthoredTextHorizontalJustification::Center
            };
        actual.effects.vertical_justify = if justification.iter().any(|v| v.as_str() == Some("top"))
        {
            crate::AuthoredTextVerticalJustification::Top
        } else if justification.iter().any(|v| v.as_str() == Some("bottom")) {
            crate::AuthoredTextVerticalJustification::Bottom
        } else {
            crate::AuthoredTextVerticalJustification::Center
        };
        let regions: Vec<Region> =
            serde_json::from_value(data["regions_nm_source_frame"].clone()).unwrap();
        let mut final_cache = cache(data["presented_text"].as_str().unwrap(), &regions);
        final_cache.angle_degrees = actual.angle_degrees;
        let before = final_cache.clone();
        let limits = PcbAuthoringLimits::default();
        let recovered = recover_board_text_knockout_cache(&actual, &final_cache, limits).unwrap();
        assert_eq!(recovered.polygons.len(), 10);
        assert!(recovered.polygons.iter().all(|polygon| {
            let contours = polygon
                .contours
                .iter()
                .map(integer_contour)
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            topology(&contours, limits).unwrap().len() == 1
        }));
        let background = regions
            .iter()
            .position(|r| rectangle(&r[0]).is_some())
            .unwrap();
        let glyph_contours = regions
            .iter()
            .enumerate()
            .flat_map(|(index, region)| {
                region
                    .iter()
                    .enumerate()
                    .filter(move |(contour, _)| index != background || *contour != 0)
                    .map(|(_, ring)| ring.clone())
            })
            .collect::<Vec<_>>();
        let glyph_regions = topology(&glyph_contours, limits).unwrap();
        let forward = knockout_polygons(
            &glyph_regions,
            board_text_frame(&actual).unwrap(),
            authored_knockout_margin_nm(&actual.effects).unwrap(),
            limits.max_points,
            limits.max_objects,
        )
        .unwrap()
        .unwrap();
        let regenerated =
            topology(&forward.into_iter().flatten().collect::<Vec<_>>(), limits).unwrap();
        let expected = canonical_regions(&regions).unwrap();
        let regenerated = canonical_regions(&regenerated).unwrap();
        let permutation = regenerated
            .iter()
            .map(|region| expected.iter().position(|r| r == region).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(permutation, vec![0, 2, 1, 3, 5, 4]);
        assert_ne!(regenerated, expected);
        assert!(same_complete_region_multiset(&regenerated, &expected).unwrap());
        // Diagnostic algebra only: pinned KiCad ParseRenderCache treats later
        // contours as holes. Disjoint outers in this flat list are not a valid
        // native glyph-cache polygon and must never be returned.
        let flat_forward = knockout_polygons(
            &[glyph_contours],
            board_text_frame(&actual).unwrap(),
            authored_knockout_margin_nm(&actual.effects).unwrap(),
            limits.max_points,
            limits.max_objects,
        )
        .unwrap()
        .unwrap();
        let flat_final = topology(
            &flat_forward.into_iter().flatten().collect::<Vec<_>>(),
            limits,
        )
        .unwrap();
        let flat_exact = canonical_regions(&flat_final).unwrap() == expected;
        assert!(flat_exact);
        assert_eq!(final_cache, before);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        eprintln!(
            "OWNING_KNOCKOUT_ORDER_PROBE {}",
            serde_json::json!({
                "input_sha256": Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                "regions": regions.len(), "glyph_regions": glyph_regions.len(),
                "region_correspondence": permutation, "all_regions_exact": true,
                "ordered_equality": false, "exact_complete_region_equivalence": true,
            "flat_candidate_source_forward_exact": flat_exact,
            "flat_candidate_native_cache_valid": false,
            })
        );
    }

    fn owner() -> AuthoredBoardText {
        AuthoredBoardText {
            text: "AB".into(),
            at: AuthoredPoint { x_mm: 0., y_mm: 0. },
            angle_degrees: 0.,
            layer: "F.SilkS".into(),
            locked: false,
            knockout: true,
            effects: AuthoredTextEffects {
                face: Some("Arial".into()),
                size_x_mm: 1.,
                size_y_mm: 0.9,
                thickness_mm: Some(0.1),
                ..Default::default()
            },
            render_cache: None,
            uuid: "00000000-0000-4000-8000-000000000101".into(),
            custom_properties: Default::default(),
        }
    }
    fn cache(text: &str, regions: &[Region]) -> TextRenderCache {
        TextRenderCache {
            text: text.into(),
            angle_degrees: 0.,
            polygons: regions
                .iter()
                .map(|region| TextRenderCachePolygon {
                    contours: region.iter().map(|r| text_contour(r, 1e6)).collect(),
                })
                .collect(),
        }
    }
    fn glyphs() -> Vec<Region> {
        vec![
            vec![
                vec![
                    [1_000_000, 1_000_000],
                    [3_000_000, 1_000_000],
                    [3_000_000, 3_000_000],
                    [1_000_000, 3_000_000],
                ],
                vec![
                    [1_500_000, 1_500_000],
                    [1_500_000, 2_500_000],
                    [2_500_000, 2_500_000],
                    [2_500_000, 1_500_000],
                ],
            ],
            vec![vec![
                [8_000_000, 1_000_000],
                [10_000_000, 1_000_000],
                [10_000_000, 3_000_000],
                [8_000_000, 3_000_000],
            ]],
        ]
    }
    fn final_cache(actual: &AuthoredBoardText) -> TextRenderCache {
        let limits = PcbAuthoringLimits::default();
        let forward = knockout_polygons(
            &glyphs(),
            board_text_frame(actual).unwrap(),
            authored_knockout_margin_nm(&actual.effects).unwrap(),
            limits.max_points,
            limits.max_objects,
        )
        .unwrap()
        .unwrap();
        cache(
            &actual.text,
            &topology(&forward.into_iter().flatten().collect::<Vec<_>>(), limits).unwrap(),
        )
    }
    #[test]
    fn exact_multiglyph_counter_inverse_reuses_forward_source_geometry() {
        let actual = owner();
        let final_cache = final_cache(&actual);
        let before = final_cache.clone();
        let recovered =
            recover_board_text_knockout_cache(&actual, &final_cache, PcbAuthoringLimits::default())
                .unwrap();
        assert_eq!(recovered.polygons.len(), 2);
        assert_eq!(recovered.polygons[0].contours.len(), 2);
        assert_eq!(final_cache, before);
        assert_eq!(
            canonical_regions(&glyphs()).unwrap(),
            canonical_regions(
                &recovered
                    .polygons
                    .iter()
                    .map(|p| p
                        .contours
                        .iter()
                        .map(integer_contour)
                        .collect::<Result<Region, _>>()
                        .unwrap())
                    .collect::<Vec<_>>()
            )
            .unwrap()
        );
    }

    #[test]
    fn independent_counter_order_keeps_valid_native_polygon_grouping() {
        let actual = owner();
        let limits = PcbAuthoringLimits::default();
        let mut glyphs = glyphs();
        glyphs[1].push(vec![
            [8_500_000, 1_500_000],
            [8_500_000, 2_500_000],
            [9_500_000, 2_500_000],
            [9_500_000, 1_500_000],
        ]);
        let margin = authored_knockout_margin_nm(&actual.effects).unwrap();
        let frame = board_text_frame(&actual).unwrap();
        let forward = knockout_polygons(
            &glyphs,
            frame,
            margin,
            limits.max_points,
            limits.max_objects,
        )
        .unwrap()
        .unwrap();
        let mut regions =
            topology(&forward.into_iter().flatten().collect::<Vec<_>>(), limits).unwrap();
        assert_eq!(regions.len(), 3);
        // This authored final-cache order is the target: background holes keep
        // parent glyph order while counter-island regions have their own order.
        regions.swap(1, 2);
        let final_cache = cache(&actual.text, &regions);
        let before = final_cache.clone();
        let recovered = recover_board_text_knockout_cache(&actual, &final_cache, limits).unwrap();
        assert_eq!(recovered.polygons.len(), 2);
        assert!(
            recovered
                .polygons
                .iter()
                .all(|polygon| polygon.contours.len() == 2)
        );
        assert_eq!(final_cache, before);
    }

    #[test]
    fn complete_region_matching_preserves_multiplicity_points_and_owned_hole_order() {
        let mut original = glyphs();
        original[0].push(vec![
            [1_100_000, 1_100_000],
            [1_100_000, 1_200_000],
            [1_200_000, 1_200_000],
            [1_200_000, 1_100_000],
        ]);
        let mut permuted = original.clone();
        permuted.reverse();
        assert!(same_complete_region_multiset(&original, &permuted).unwrap());
        let mut duplicate = original.clone();
        duplicate[1] = duplicate[0].clone();
        assert!(!same_complete_region_multiset(&original, &duplicate).unwrap());
        assert!(!same_complete_region_multiset(&original, &original[..1]).unwrap());
        let repeated = vec![
            original[0].clone(),
            original[0].clone(),
            original[1].clone(),
        ];
        let split = vec![
            original[0].clone(),
            original[1].clone(),
            original[1].clone(),
        ];
        assert!(!same_complete_region_multiset(&repeated, &split).unwrap());
        let mut changed = original.clone();
        changed[1][0][0][0] += 1;
        assert!(!same_complete_region_multiset(&original, &changed).unwrap());
        let mut moved = original.clone();
        let hole = moved[0].pop().unwrap();
        moved[1].push(hole);
        assert!(!same_complete_region_multiset(&original, &moved).unwrap());
        let mut reordered_holes = original.clone();
        reordered_holes[0].swap(1, 2);
        assert!(!same_complete_region_multiset(&original, &reordered_holes).unwrap());
    }
    #[test]
    fn original_yoshi_a_background_and_counter_recover_exactly() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/data/yoshi_board_knockout_inverse.json"
        ))
        .unwrap();
        let mut actual = owner();
        actual.text = data["raw_text"].as_str().unwrap().into();
        actual.uuid = data["source_owner_uuid"].as_str().unwrap().into();
        actual.at = AuthoredPoint {
            x_mm: data["source_at_mm"][0].as_f64().unwrap(),
            y_mm: data["source_at_mm"][1].as_f64().unwrap(),
        };
        actual.effects.bold = true;
        actual.effects.size_x_mm = 1.75;
        actual.effects.size_y_mm = 1.75;
        actual.effects.thickness_mm = Some(0.2);
        actual.effects.mirrored = true;
        let regions: Vec<Region> = serde_json::from_value(data["polygons_nm"].clone()).unwrap();
        let final_cache = cache("A", &regions);
        let before = final_cache.clone();
        assert_eq!(
            authored_knockout_margin_nm(&actual.effects).unwrap(),
            194444
        );
        let glyph =
            recover_board_text_knockout_cache(&actual, &final_cache, PcbAuthoringLimits::default())
                .unwrap();
        assert_eq!(glyph.polygons.len(), 1);
        assert_eq!(glyph.polygons[0].contours.len(), 2);
        assert_eq!(final_cache, before);
    }
    #[test]
    fn changed_style_background_and_unqualified_topology_refuse() {
        let actual = owner();
        let final_cache = final_cache(&actual);
        let mut changed = actual.clone();
        changed.effects.size_y_mm *= 2.;
        assert!(
            recover_board_text_knockout_cache(
                &changed,
                &final_cache,
                PcbAuthoringLimits::default()
            )
            .is_err()
        );
        let mut changed = actual.clone();
        changed.knockout = false;
        assert!(
            recover_board_text_knockout_cache(
                &changed,
                &final_cache,
                PcbAuthoringLimits::default()
            )
            .is_err()
        );
        let mut changed = final_cache.clone();
        changed.polygons[0].contours[0].points[0].x += 0.000001;
        assert!(
            recover_board_text_knockout_cache(&actual, &changed, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut changed = final_cache.clone();
        changed.polygons.push(changed.polygons[0].clone());
        assert!(
            recover_board_text_knockout_cache(&actual, &changed, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut changed = final_cache.clone();
        changed.polygons[0].contours[0].points[0].x = f64::INFINITY;
        assert!(
            recover_board_text_knockout_cache(&actual, &changed, PcbAuthoringLimits::default())
                .is_err()
        );
        assert!(
            recover_board_text_knockout_cache(
                &actual,
                &final_cache,
                PcbAuthoringLimits {
                    max_points: 1,
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn complete_region_permutation_is_exact_and_owned_hole_order_is_preserved() {
        let actual = owner();
        let final_cache = final_cache(&actual);
        let mut swapped = final_cache.clone();
        swapped.polygons.swap(0, 1);
        let swapped_recovered =
            recover_board_text_knockout_cache(&actual, &swapped, PcbAuthoringLimits::default())
                .unwrap();
        let mut holes = final_cache.clone();
        holes.polygons[0].contours.swap(1, 2);
        // This current contour order can be represented, but must not be
        // silently sorted back to the original source cache order.
        let original =
            recover_board_text_knockout_cache(&actual, &final_cache, PcbAuthoringLimits::default())
                .unwrap();
        assert_eq!(swapped_recovered, original);
        let recovered =
            recover_board_text_knockout_cache(&actual, &holes, PcbAuthoringLimits::default())
                .unwrap();
        assert_ne!(recovered.polygons, original.polygons);
        assert_eq!(
            integer_contour(&recovered.polygons[0].contours[0]).unwrap(),
            integer_contour(&original.polygons[1].contours[0]).unwrap()
        );
    }

    #[test]
    fn text_angle_unresolved_values_and_nonintegral_transport_refuse() {
        let actual = owner();
        let cache = final_cache(&actual);
        let mut wrong = cache.clone();
        wrong.text = "OTHER".into();
        assert!(
            recover_board_text_knockout_cache(&actual, &wrong, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut expression = actual.clone();
        expression.text = "${VARIABLE}".into();
        let mut wrong = cache.clone();
        wrong.text = "${OTHER}".into();
        assert!(
            recover_board_text_knockout_cache(&expression, &wrong, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut wrong = cache.clone();
        wrong.angle_degrees = 1.;
        assert!(
            recover_board_text_knockout_cache(&actual, &wrong, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut wrong = cache.clone();
        wrong.polygons[0].contours[0].points[0].x += 0.0000001;
        assert!(
            recover_board_text_knockout_cache(&actual, &wrong, PcbAuthoringLimits::default())
                .is_err()
        );
        let mut wrong = cache.clone();
        wrong.polygons[0].contours[0].points[0].x = 1e20;
        assert!(
            recover_board_text_knockout_cache(&actual, &wrong, PcbAuthoringLimits::default())
                .is_err()
        );
    }
}
