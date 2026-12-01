//! Excellon NC Drill writer supporting multi-span PTH, NPTH, and `G85` routed oval slots.

use crate::geom::{CoordNm, FabHole};
use crate::{FabFile, FabViewData};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// NC drill writer options.
#[derive(Clone, Debug)]
pub struct DrillOptions {
    pub stem: String,
    pub use_aux_origin: bool,
}

impl Default for DrillOptions {
    fn default() -> Self {
        Self {
            stem: "board".to_owned(),
            use_aux_origin: false,
        }
    }
}

/// Emit Excellon `.DRL` files grouped by `(plated, drill_pair)`.
#[must_use]
pub fn write_nc_drill(view: &FabViewData, opts: &DrillOptions) -> Vec<FabFile> {
    let shift = if opts.use_aux_origin {
        CoordNm::new(-view.aux_origin.x, -view.aux_origin.y)
    } else {
        CoordNm::new(0, 0)
    };

    let mut groups: BTreeMap<(bool, String, String), Vec<&FabHole>> = BTreeMap::new();
    for hole in &view.holes {
        let pair = view.drill_pairs.iter().find(|p| p.id == hole.drill_pair);
        let (start_k, end_k) = pair.map_or(("TOP", "BOTTOM"), |p| {
            (p.start_key.as_str(), p.end_key.as_str())
        });
        groups
            .entry((hole.plated, start_k.to_owned(), end_k.to_owned()))
            .or_default()
            .push(hole);
    }

    let mut files = Vec::new();
    for ((plated, start_k, end_k), holes) in groups {
        if holes.is_empty() {
            continue;
        }
        let is_through = start_k == "TOP" && end_k == "BOTTOM";
        let suffix = if !plated {
            "-NPTH.drl".to_owned()
        } else if is_through {
            "-PTH.drl".to_owned()
        } else {
            format!("-{start_k}-{end_k}.drl")
        };
        let text = render_excellon_file(&holes, plated, shift);
        files.push(FabFile {
            name: format!("{}{suffix}", opts.stem),
            data: text.into_bytes(),
            key: None,
            role: if plated { "drill_pth" } else { "drill_npth" }.to_owned(),
            plated: Some(plated),
            span: Some((start_k, end_k)),
        });
    }
    files
}

fn render_excellon_file(holes: &[&FabHole], plated: bool, shift: CoordNm) -> String {
    let mut by_tool: BTreeMap<i64, Vec<&FabHole>> = BTreeMap::new();
    for &hole in holes {
        by_tool.entry(hole.diameter.max(1)).or_default().push(hole);
    }

    let mut out = String::with_capacity(holes.len() * 28 + 256);
    out.push_str("M48\n");
    let _ = writeln!(
        out,
        "; DRILL file kicad-monkey-fab ({})",
        if plated { "Plated" } else { "NonPlated" }
    );
    out.push_str("FMAT,2\nMETRIC,TZ\n");

    let mut tool_ids: Vec<(usize, i64)> = Vec::with_capacity(by_tool.len());
    for (idx, &diam) in by_tool.keys().enumerate() {
        let tid = idx + 1;
        let _ = writeln!(out, "T{tid}C{:.4}", diam as f64 / 1_000_000.0);
        tool_ids.push((tid, diam));
    }
    out.push_str("%\nG90\nG05\n");

    for (tid, diam) in tool_ids {
        let _ = writeln!(out, "T{tid}");
        if let Some(group) = by_tool.get(&diam) {
            for hole in group {
                if let Some((p0, p1)) = hole.slot_rout {
                    let _ = writeln!(
                        out,
                        "X{:.4}Y{:.4}G85X{:.4}Y{:.4}",
                        (p0.x + shift.x) as f64 / 1_000_000.0,
                        (p0.y + shift.y) as f64 / 1_000_000.0,
                        (p1.x + shift.x) as f64 / 1_000_000.0,
                        (p1.y + shift.y) as f64 / 1_000_000.0,
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "X{:.4}Y{:.4}",
                        (hole.center.x + shift.x) as f64 / 1_000_000.0,
                        (hole.center.y + shift.y) as f64 / 1_000_000.0,
                    );
                }
            }
        }
    }
    out.push_str("M30\n");
    out
}
