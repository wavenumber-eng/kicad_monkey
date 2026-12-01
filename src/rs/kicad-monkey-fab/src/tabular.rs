//! Pick-and-Place (centroid) CSV and grouped BOM CSV writers.

use crate::FabViewData;
use crate::geom::LayerSide;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Render Pick-and-Place (assembly centroid) CSV in millimetres (`+Y` up).
#[must_use]
pub fn write_pnp_csv(view: &FabViewData, use_aux_origin: bool) -> String {
    let (ox, oy) = if use_aux_origin {
        (view.aux_origin.x, view.aux_origin.y)
    } else {
        (0, 0)
    };
    let mut rows: Vec<_> = view
        .components
        .iter()
        .filter(|c| c.fitted && !c.exclude_from_pos && !c.board_only)
        .collect();
    rows.sort_by(|a, b| natural_cmp(&a.designator, &b.designator));

    let mut out = String::with_capacity(rows.len() * 64 + 64);
    out.push_str("Designator,Val,Package,Mid X,Mid Y,Rotation,Layer\n");
    for comp in rows {
        let layer = if comp.side == LayerSide::Bottom {
            "bottom"
        } else {
            "top"
        };
        let _ = writeln!(
            out,
            "{},{},{},{:.4},{:.4},{:.2},{layer}",
            csv_escape(&comp.designator),
            csv_escape(&comp.value),
            csv_escape(&comp.footprint),
            (comp.center.x - ox) as f64 / 1e6,
            (comp.center.y - oy) as f64 / 1e6,
            comp.rotation_deg.rem_euclid(360.0),
        );
    }
    out
}

/// Render grouped Bill of Materials CSV sorted by natural designator order.
#[must_use]
pub fn write_bom_csv(view: &FabViewData) -> String {
    let mut groups: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for comp in &view.components {
        if !comp.fitted || comp.exclude_from_bom || comp.board_only {
            continue;
        }
        groups
            .entry((
                comp.value.clone(),
                comp.footprint.clone(),
                comp.description.clone(),
            ))
            .or_default()
            .push(comp.designator.clone());
    }

    let mut ordered: Vec<_> = groups
        .into_iter()
        .map(|(key, mut des)| {
            des.sort_by(|a, b| natural_cmp(a, b));
            (key, des)
        })
        .collect();
    ordered.sort_by(|a, b| {
        let a_first = a.1.first().map(String::as_str).unwrap_or("");
        let b_first = b.1.first().map(String::as_str).unwrap_or("");
        natural_cmp(a_first, b_first)
    });

    let mut out = String::with_capacity(ordered.len() * 80 + 64);
    out.push_str("Item,Quantity,Designators,Value,Footprint,Description\n");
    for (idx, ((val, fp, desc), des)) in ordered.into_iter().enumerate() {
        let joined = des.join(" ");
        let _ = writeln!(
            out,
            "{},{},{},{},{},{}",
            idx + 1,
            des.len(),
            csv_escape(&joined),
            csv_escape(&val),
            csv_escape(&fp),
            csv_escape(&desc),
        );
    }
    out
}

fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (ap, an) = split_prefix_num(a);
    let (bp, bn) = split_prefix_num(b);
    ap.cmp(bp).then_with(|| an.cmp(&bn)).then_with(|| a.cmp(b))
}

fn split_prefix_num(s: &str) -> (&str, Option<u64>) {
    let split = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let num = s[split..].parse::<u64>().ok();
    (&s[..split], num)
}
