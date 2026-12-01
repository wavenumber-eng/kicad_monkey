//! KiCad layer stackup mapping to canonical FabView layer keys.

use crate::geom::{FabLayer, LayerRole, LayerSide};
use kicad_monkey_core::pcb::PcbLayer;
use std::collections::HashMap;

/// Canonical profile layer key.
pub const PROFILE_KEY: &str = "PROFILE";

/// Ordered copper stack + O(1) KiCad-name -> canonical FabLayerKey table.
#[derive(Clone, Debug)]
pub struct LayerMap {
    pub copper_stack: Vec<String>,
    pub kicad_to_fab: HashMap<String, String>,
    pub fab_to_kicad: HashMap<String, String>,
}

impl LayerMap {
    /// Build a layer map from a board's `(layers ...)` declarations.
    #[must_use]
    pub fn from_pcb_layers(layers: &[PcbLayer]) -> Self {
        let mut cu_entries: Vec<(u8, i64, String)> = layers
            .iter()
            .filter(|l| l.name.ends_with(".Cu"))
            .map(|l| {
                // KiCad 8/9/10 assigns B.Cu ordinal=2 while In1.Cu..InN.Cu use 4, 6, 8...
                // Always place F.Cu first, In*.Cu in ascending order, and B.Cu last.
                let rank = if l.name == "F.Cu" {
                    0
                } else if l.name == "B.Cu" {
                    2
                } else {
                    1
                };
                (rank, l.ordinal, l.name.clone())
            })
            .collect();
        cu_entries.sort_by_key(|(rank, ordinal, _)| (*rank, *ordinal));

        let copper_stack: Vec<String> = if cu_entries.is_empty() {
            vec!["F.Cu".to_owned(), "B.Cu".to_owned()]
        } else {
            cu_entries.into_iter().map(|(_, _, name)| name).collect()
        };

        let mut kicad_to_fab = HashMap::new();
        let mut fab_to_kicad = HashMap::new();
        insert_fixed_mappings(&mut kicad_to_fab, &mut fab_to_kicad);

        let n_cu = copper_stack.len();
        for (idx, name) in copper_stack.iter().enumerate() {
            let key = if idx == 0 {
                "TOP".to_owned()
            } else if idx + 1 == n_cu {
                "BOTTOM".to_owned()
            } else {
                format!("MID{idx}")
            };
            kicad_to_fab.insert(name.clone(), key.clone());
            fab_to_kicad.insert(key, name.clone());
        }

        Self {
            copper_stack,
            kicad_to_fab,
            fab_to_kicad,
        }
    }

    /// Look up the canonical FabLayerKey for a KiCad layer token.
    #[must_use]
    pub fn fab_key(&self, kicad_layer: &str) -> Option<&str> {
        self.kicad_to_fab
            .get(kicad_layer.trim())
            .map(String::as_str)
    }

    /// Expand KiCad wildcard layer selectors (`*.Cu`, `F&B.Cu`, `*.Mask`, `*.Paste`, `*.SilkS`).
    #[must_use]
    pub fn expand_layers(&self, tokens: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for raw in tokens {
            let tok = raw.trim();
            match tok {
                "*.Cu" => out.extend(self.copper_stack.iter().cloned()),
                "F&B.Cu" => {
                    if let Some(first) = self.copper_stack.first() {
                        out.push(first.clone());
                    }
                    if self.copper_stack.len() > 1
                        && let Some(last) = self.copper_stack.last()
                    {
                        out.push(last.clone());
                    }
                }
                "*.Mask" => {
                    out.push("F.Mask".to_owned());
                    out.push("B.Mask".to_owned());
                }
                "*.Paste" => {
                    out.push("F.Paste".to_owned());
                    out.push("B.Paste".to_owned());
                }
                "*.SilkS" | "*.Silkscreen" => {
                    out.push("F.SilkS".to_owned());
                    out.push("B.SilkS".to_owned());
                }
                "" => {}
                other => out.push(other.to_owned()),
            }
        }
        dedup_preserve_order(out)
    }

    /// Expand a via's start/end layer span into all spanned copper layer names.
    #[must_use]
    pub fn copper_span(&self, via_layers: &[String]) -> Vec<String> {
        if via_layers.len() < 2 {
            return self.copper_stack.clone();
        }
        let Some(i0) = self.copper_stack.iter().position(|l| l == &via_layers[0]) else {
            return self.copper_stack.clone();
        };
        let Some(i1) = self.copper_stack.iter().position(|l| l == &via_layers[1]) else {
            return self.copper_stack.clone();
        };
        let (lo, hi) = if i0 <= i1 { (i0, i1) } else { (i1, i0) };
        self.copper_stack[lo..=hi].to_vec()
    }

    /// Build ordered `FabLayer` descriptors for the board.
    #[must_use]
    pub fn standard_layers(&self) -> Vec<FabLayer> {
        let mut out = Vec::new();
        let n_cu = self.copper_stack.len();
        for (idx, kname) in self.copper_stack.iter().enumerate() {
            let Some(key) = self.fab_key(kname) else {
                continue;
            };
            let side = if idx == 0 {
                LayerSide::Top
            } else if idx + 1 == n_cu {
                LayerSide::Bottom
            } else {
                LayerSide::Internal
            };
            out.push(FabLayer {
                key: key.to_owned(),
                kicad_name: kname.clone(),
                role: LayerRole::Conductor,
                side,
                positive: true,
                copper_index: Some(idx + 1),
            });
        }
        for (key, kname, role, side, positive) in [
            // Solder mask openings are drawn positive/dark on the film (matching Altium's
            // layer_matrix.py and Python KiCadFabView); Gerber X2 %TF.FilePolarity,Negative*%
            // is derived from LayerRole::SolderMask in gerber.rs.
            (
                "TOPSOLDER",
                "F.Mask",
                LayerRole::SolderMask,
                LayerSide::Top,
                true,
            ),
            (
                "BOTTOMSOLDER",
                "B.Mask",
                LayerRole::SolderMask,
                LayerSide::Bottom,
                true,
            ),
            (
                "TOPPASTE",
                "F.Paste",
                LayerRole::Paste,
                LayerSide::Top,
                true,
            ),
            (
                "BOTTOMPASTE",
                "B.Paste",
                LayerRole::Paste,
                LayerSide::Bottom,
                true,
            ),
            (
                "TOPOVERLAY",
                "F.SilkS",
                LayerRole::Silkscreen,
                LayerSide::Top,
                true,
            ),
            (
                "BOTTOMOVERLAY",
                "B.SilkS",
                LayerRole::Silkscreen,
                LayerSide::Bottom,
                true,
            ),
            (
                PROFILE_KEY,
                "Edge.Cuts",
                LayerRole::Profile,
                LayerSide::None,
                true,
            ),
        ] {
            out.push(FabLayer {
                key: key.to_owned(),
                kicad_name: kname.to_owned(),
                role,
                side,
                positive,
                copper_index: None,
            });
        }
        out
    }
}

fn insert_fixed_mappings(k2f: &mut HashMap<String, String>, f2k: &mut HashMap<String, String>) {
    for (kicad, fab) in [
        ("F.Cu", "TOP"),
        ("B.Cu", "BOTTOM"),
        ("F.Mask", "TOPSOLDER"),
        ("B.Mask", "BOTTOMSOLDER"),
        ("F.Paste", "TOPPASTE"),
        ("B.Paste", "BOTTOMPASTE"),
        ("F.SilkS", "TOPOVERLAY"),
        ("F.Silkscreen", "TOPOVERLAY"),
        ("B.SilkS", "BOTTOMOVERLAY"),
        ("B.Silkscreen", "BOTTOMOVERLAY"),
        ("Edge.Cuts", PROFILE_KEY),
        ("F.Fab", "MECHANICAL1"),
        ("B.Fab", "MECHANICAL2"),
        ("F.CrtYd", "MECHANICAL3"),
        ("B.CrtYd", "MECHANICAL4"),
        ("User.Drawings", "MECHANICAL5"),
        ("Dwgs.User", "MECHANICAL5"),
        ("User.Comments", "MECHANICAL6"),
        ("Cmts.User", "MECHANICAL6"),
        ("User.Eco1", "MECHANICAL7"),
        ("Eco1.User", "MECHANICAL7"),
        ("User.Eco2", "MECHANICAL8"),
        ("Eco2.User", "MECHANICAL8"),
        ("F.Adhes", "MECHANICAL9"),
        ("B.Adhes", "MECHANICAL10"),
        ("Margin", "MECHANICAL11"),
    ] {
        k2f.insert(kicad.to_owned(), fab.to_owned());
        f2k.entry(fab.to_owned())
            .or_insert_with(|| kicad.to_owned());
    }
    for u in 1..=9 {
        let kname = format!("User.{u}");
        let mkey = format!("MECHANICAL{}", 11 + u);
        k2f.insert(kname.clone(), mkey.clone());
        f2k.insert(mkey, kname);
    }
}

fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}
