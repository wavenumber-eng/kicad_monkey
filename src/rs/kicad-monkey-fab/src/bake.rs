//! Bake canonical virtual fabrication layers onto KiCad `User.*` PCB layers (`kcr vdoc`).

use crate::geom::{AreaShape, CoordNm, FabLayerItems, Placement2D, StrokePath};
use crate::gerber::shape_to_board_polygon;
use crate::virtual_layers::{build_virtual_layer, resolve_virtual_layer_key};
use crate::{FabError, FabViewData};
use kicad_monkey_core::pcb::{PcbLimits, PcbView};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

/// Prefix used on KiCad `(group "Virtual_<KEY>" ...)` containers owned by `vdoc`.
pub const VIRTUAL_GROUP_PREFIX: &str = "Virtual_";

/// Default 15 virtual layers baked by `kcr vdoc` when no explicit list is configured.
pub const DEFAULT_VDOC_PCB_LAYERS: [&str; 15] = [
    "CUTOUTS",
    "PIN1_TOP",
    "PIN1_BOTTOM",
    "DIODES_TOP",
    "DIODES_BOTTOM",
    "CAPACITORS_TOP",
    "CAPACITORS_BOTTOM",
    "INDUCTORS_TOP",
    "INDUCTORS_BOTTOM",
    "RESISTORS_TOP",
    "RESISTORS_BOTTOM",
    "ASSEMBLY_OUTLINES_TOP",
    "ASSEMBLY_OUTLINES_BOTTOM",
    "ASSEMBLY_DESIGNATORS_TOP",
    "ASSEMBLY_DESIGNATORS_BOTTOM",
];

/// Built-in layer layout presets for `kcr vdoc`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdocLayerPreset {
    /// `F.Fab` / `B.Fab` carry BOTH assembly outlines and designators;
    /// other virtual layers go on `User.1`..`User.5` / `Eco1.User` / `Eco2.User`.
    Fab,
    /// `F.Fab` / `B.Fab` carry assembly outlines only; designators move to `User.6` / `User.7`.
    FabOutlines,
    /// Default: all virtual layers get dedicated `User.1`..`User.9` / `Eco1.User` / `Eco2.User` layers.
    #[default]
    UserOnly,
}

impl VdocLayerPreset {
    /// Parse a preset token (`user_only`/`user-only`, `fab`, `fab_outlines`/`fab-outlines`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "" | "default" | "user_only" | "user" | "users" | "all_user" | "all_users" => {
                Some(Self::UserOnly)
            }
            "fab" | "fab_combined" => Some(Self::Fab),
            "fab_outlines" | "fab_outline" | "outlines_on_fab" => Some(Self::FabOutlines),
            _ => None,
        }
    }
}

/// Default KiCad layer target for any of the 17 canonical virtual layers under a preset.
#[must_use]
pub fn default_kicad_layer_for_virtual_preset(
    canonical_key: &str,
    preset: VdocLayerPreset,
) -> Option<&'static str> {
    match canonical_key {
        "CUTOUTS" => Some("User.1"),
        "PIN1_TOP" => Some("User.2"),
        "PIN1_BOTTOM" => Some("User.3"),
        "DIODES_TOP" | "CAPACITORS_TOP" | "INDUCTORS_TOP" | "RESISTORS_TOP" => Some("User.4"),
        "DIODES_BOTTOM" | "CAPACITORS_BOTTOM" | "INDUCTORS_BOTTOM" | "RESISTORS_BOTTOM" => {
            Some("User.5")
        }
        "ASSEMBLY_OUTLINES_TOP" => Some(match preset {
            VdocLayerPreset::Fab | VdocLayerPreset::FabOutlines => "F.Fab",
            VdocLayerPreset::UserOnly => "User.6",
        }),
        "ASSEMBLY_OUTLINES_BOTTOM" => Some(match preset {
            VdocLayerPreset::Fab | VdocLayerPreset::FabOutlines => "B.Fab",
            VdocLayerPreset::UserOnly => "User.7",
        }),
        "ASSEMBLY_DESIGNATORS_TOP" => Some(match preset {
            VdocLayerPreset::Fab => "F.Fab",
            VdocLayerPreset::FabOutlines => "User.6",
            VdocLayerPreset::UserOnly => "User.8",
        }),
        "ASSEMBLY_DESIGNATORS_BOTTOM" => Some(match preset {
            VdocLayerPreset::Fab => "B.Fab",
            VdocLayerPreset::FabOutlines => "User.7",
            VdocLayerPreset::UserOnly => "User.9",
        }),
        "PAD_LABELS_TOP" => Some("Eco1.User"),
        "PAD_LABELS_BOTTOM" => Some("Eco2.User"),
        _ => None,
    }
}

/// Default KiCad layer target for any of the 17 canonical virtual layers (`VdocLayerPreset::UserOnly`).
#[must_use]
pub fn default_kicad_layer_for_virtual(canonical_key: &str) -> Option<&'static str> {
    default_kicad_layer_for_virtual_preset(canonical_key, VdocLayerPreset::UserOnly)
}

/// Default documentation layer cleanup options shared by `vdoc` and `pcb clean`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PcbCleanOptions {
    pub include_layers: Vec<String>,
    pub exclude_layers: Vec<String>,
    pub footprint_graphics: bool,
    pub board_graphics: bool,
    pub generated_graphics: bool,
    pub hide_reference_fields: bool,
    pub hide_value_fields: bool,
    pub reset_user_layer_names: bool,
}

impl Default for PcbCleanOptions {
    fn default() -> Self {
        Self {
            include_layers: vec![
                "F.Fab".to_owned(),
                "B.Fab".to_owned(),
                "User.*".to_owned(),
                "*.User".to_owned(),
            ],
            exclude_layers: vec![
                "F.Cu".to_owned(),
                "B.Cu".to_owned(),
                "In*.Cu".to_owned(),
                "Edge.Cuts".to_owned(),
                "*.SilkS".to_owned(),
                "*.Mask".to_owned(),
                "*.Paste".to_owned(),
                "*.CrtYd".to_owned(),
            ],
            footprint_graphics: true,
            board_graphics: true,
            generated_graphics: true,
            hide_reference_fields: true,
            hide_value_fields: true,
            reset_user_layer_names: true,
        }
    }
}

/// Summary report returned by [`clean_pcb_doc_layers_source`].
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PcbCleanReport {
    pub layer_user_names_reset: usize,
    pub footprint_graphics_removed: usize,
    pub board_graphics_removed: usize,
    pub generated_items_removed: usize,
    pub reference_fields_hidden: usize,
    pub value_fields_hidden: usize,
}

impl PcbCleanReport {
    /// Total number of individual cleanup mutations applied.
    #[must_use]
    pub const fn total_mutations(&self) -> usize {
        self.layer_user_names_reset
            + self.footprint_graphics_removed
            + self.board_graphics_removed
            + self.generated_items_removed
            + self.reference_fields_hidden
            + self.value_fields_hidden
    }
}

/// One occupied KiCad layer containing non-virtual user artwork.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UserLayerCollision {
    pub virtual_key: String,
    pub kicad_layer: String,
    pub existing_count: usize,
}

/// Options controlling [`bake_virtual_layers_source`].
#[derive(Clone, Debug)]
pub struct BakeVirtualLayersOptions {
    /// Ordered `(canonical_virtual_key, kicad_target_layer)` pairs.
    pub layer_map: Vec<(String, String)>,
    pub clear_existing: bool,
    pub force: bool,
    pub rename_user_layers: bool,
}

impl Default for BakeVirtualLayersOptions {
    fn default() -> Self {
        Self {
            layer_map: DEFAULT_VDOC_PCB_LAYERS
                .iter()
                .filter_map(|&k| {
                    default_kicad_layer_for_virtual(k).map(|l| (k.to_owned(), l.to_owned()))
                })
                .collect(),
            clear_existing: true,
            force: false,
            rename_user_layers: true,
        }
    }
}

/// Result summary for one baked virtual layer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BakeLayerReport {
    pub virtual_key: String,
    pub kicad_layer: String,
    pub group_name: String,
    pub items_written: usize,
    pub removed_previous: usize,
}

/// Aggregate result for a virtual-layer bake run.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BakeVirtualLayersReport {
    pub layers: Vec<BakeLayerReport>,
    pub collisions: Vec<UserLayerCollision>,
}

/// Detect non-virtual board graphics occupying any target KiCad layer in `layer_map`.
pub fn detect_user_layer_collisions(
    source: &str,
    layer_map: &[(String, String)],
) -> Result<Vec<UserLayerCollision>, FabError> {
    let view =
        PcbView::parse(source, PcbLimits::default()).map_err(|e| FabError::Parse(e.to_string()))?;
    let virtual_uuids = collect_virtual_member_uuids(&view, None)?;

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for g in view.graphics() {
        let g = g.map_err(|e| FabError::Parse(e.to_string()))?;
        if g.uuid.as_deref().is_some_and(|u| virtual_uuids.contains(u)) {
            continue;
        }
        if let Some(layer) = g.layer.as_deref() {
            *counts.entry(layer.to_owned()).or_insert(0) += 1;
        }
        if let Some(layers) = g.layers.as_ref() {
            for layer in layers {
                *counts.entry(layer.clone()).or_insert(0) += 1;
            }
        }
    }

    let mut collisions = Vec::new();
    for (vkey, klayer) in layer_map {
        if let Some(&count) = counts.get(klayer)
            && count > 0
        {
            collisions.push(UserLayerCollision {
                virtual_key: vkey.clone(),
                kicad_layer: klayer.clone(),
                existing_count: count,
            });
        }
    }
    Ok(collisions)
}

/// Remove previously baked `Virtual_*` graphics and groups for `keys` (or all if `None`).
pub fn clear_baked_virtual_layers(
    source: &str,
    keys: Option<&[String]>,
) -> Result<(String, usize), FabError> {
    let view =
        PcbView::parse(source, PcbLimits::default()).map_err(|e| FabError::Parse(e.to_string()))?;
    let target_groups: Option<HashSet<String>> = keys.map(|ks| {
        ks.iter()
            .map(|k| {
                let canon = resolve_virtual_layer_key(k).unwrap_or(k.as_str());
                format!("{VIRTUAL_GROUP_PREFIX}{canon}")
            })
            .collect()
    });
    let (cleaned, removed, _) = strip_virtual_groups(source, &view, target_groups.as_ref())?;
    Ok((cleaned, removed))
}

/// Bake selected virtual layers into `.kicad_pcb` source text, preserving all unrelated bytes.
pub fn bake_virtual_layers_source(
    source: &str,
    name: &str,
    opts: &BakeVirtualLayersOptions,
) -> Result<(String, BakeVirtualLayersReport), FabError> {
    let fab_view = FabViewData::from_pcb_source(source, name)?;
    bake_virtual_layers_with_view(source, &fab_view, opts)
}

/// Bake selected virtual layers from a pre-built [`FabViewData`] into `.kicad_pcb` source text.
///
/// Use this when running [`clean_pcb_doc_layers_source`] beforehand so `FabViewData` sees
/// the original untouched board before legacy `F.Fab` / `B.Fab` artwork is stripped.
pub fn bake_virtual_layers_with_view(
    source: &str,
    fab_view: &FabViewData,
    opts: &BakeVirtualLayersOptions,
) -> Result<(String, BakeVirtualLayersReport), FabError> {
    let mut normalized_map: Vec<(String, String)> = Vec::with_capacity(opts.layer_map.len());
    for (raw_key, klayer) in &opts.layer_map {
        let canon = resolve_virtual_layer_key(raw_key)
            .ok_or_else(|| FabError::UnknownVirtualLayer(raw_key.clone()))?;
        normalized_map.push((canon.to_owned(), klayer.trim().to_owned()));
    }

    let collisions = detect_user_layer_collisions(source, &normalized_map)?;
    if !collisions.is_empty() && !opts.force {
        return Ok((
            source.to_owned(),
            BakeVirtualLayersReport {
                layers: Vec::new(),
                collisions,
            },
        ));
    }

    let (working_source, removed_by_group) = if opts.clear_existing {
        let view = PcbView::parse(source, PcbLimits::default())
            .map_err(|e| FabError::Parse(e.to_string()))?;
        let target_groups: HashSet<String> = normalized_map
            .iter()
            .map(|(k, _)| format!("{VIRTUAL_GROUP_PREFIX}{k}"))
            .collect();
        let (stripped, _, per_group) = strip_virtual_groups(source, &view, Some(&target_groups))?;
        (stripped, per_group)
    } else {
        (source.to_owned(), BTreeMap::new())
    };

    let mut insert_buf = String::with_capacity(4096);
    let mut layer_reports = Vec::with_capacity(normalized_map.len());
    for (vkey, klayer) in &normalized_map {
        let group_name = format!("{VIRTUAL_GROUP_PREFIX}{vkey}");
        let items = build_virtual_layer(fab_view, vkey);
        let mut member_uuids = Vec::new();
        append_layer_items_sexpr(&mut insert_buf, vkey, klayer, &items, &mut member_uuids);
        let written = member_uuids.len();
        if written > 0 {
            let group_uuid = deterministic_uuid(&group_name, 0);
            let _ = write!(
                insert_buf,
                "\n\t(group \"{group_name}\"\n\t\t(uuid \"{group_uuid}\")\n\t\t(members"
            );
            for uid in &member_uuids {
                let _ = write!(insert_buf, "\n\t\t\t\"{uid}\"");
            }
            insert_buf.push_str("\n\t\t)\n\t)");
        }
        let removed_previous = removed_by_group.get(&group_name).copied().unwrap_or(0);
        layer_reports.push(BakeLayerReport {
            virtual_key: vkey.clone(),
            kicad_layer: klayer.clone(),
            group_name,
            items_written: written,
            removed_previous,
        });
    }

    let mut out = splice_before_root_close(&working_source, &insert_buf)?;
    if opts.rename_user_layers {
        out = apply_user_layer_names_source(&out, &normalized_map)?;
    }
    Ok((
        out,
        BakeVirtualLayersReport {
            layers: layer_reports,
            collisions,
        },
    ))
}

/// Clean legacy documentation-layer artwork and hide visible Reference/Value fields on
/// selected layers, preserving all unrelated bytes, copper, pads, 3D models, and mandatory fields.
pub fn clean_pcb_doc_layers_source(
    source: &str,
    opts: &PcbCleanOptions,
) -> Result<(String, PcbCleanReport), FabError> {
    let view =
        PcbView::parse(source, PcbLimits::default()).map_err(|e| FabError::Parse(e.to_string()))?;
    let mut report = PcbCleanReport::default();
    let mut edits: Vec<ByteEdit> = Vec::new();

    collect_layer_reset_edits(&view, opts, &mut edits, &mut report)?;
    collect_footprint_clean_edits(source, &view, opts, &mut edits, &mut report)?;
    collect_board_clean_edits(source, &view, opts, &mut edits, &mut report)?;

    Ok((apply_byte_edits(source, edits), report))
}

fn collect_layer_reset_edits(
    view: &PcbView<'_>,
    opts: &PcbCleanOptions,
    edits: &mut Vec<ByteEdit>,
    report: &mut PcbCleanReport,
) -> Result<(), FabError> {
    if !opts.reset_user_layer_names {
        return Ok(());
    }
    for layer in view.layers() {
        let layer = layer.map_err(|e| FabError::Parse(e.to_string()))?;
        if layer.user_name.is_some() && layer_allowed(&layer.name, opts) {
            edits.push(ByteEdit {
                start: layer.source_range.start,
                end: layer.source_range.end,
                replacement: format!("({} \"{}\" {})", layer.ordinal, layer.name, layer.kind),
                trim_line_prefix: false,
            });
            report.layer_user_names_reset += 1;
        }
    }
    Ok(())
}

pub(crate) fn collect_footprint_clean_edits(
    source: &str,
    view: &PcbView<'_>,
    opts: &PcbCleanOptions,
    edits: &mut Vec<ByteEdit>,
    report: &mut PcbCleanReport,
) -> Result<(), FabError> {
    if opts.footprint_graphics {
        for fg in view.footprint_graphics() {
            let fg = fg.map_err(|e| FabError::Parse(e.to_string()))?;
            if graphic_layer_allowed(&fg.graphic.layer, &fg.graphic.layers, opts) {
                edits.push(ByteEdit::drop(fg.graphic.source_range));
                report.footprint_graphics_removed += 1;
            }
        }
        for tb in view.footprint_text_boxes() {
            let tb = tb.map_err(|e| FabError::Parse(e.to_string()))?;
            if layer_allowed(&tb.layer, opts) {
                edits.push(ByteEdit::drop(tb.source_range));
                report.footprint_graphics_removed += 1;
            }
        }
    }
    collect_footprint_text_edits(source, view, opts, edits, report)?;
    collect_footprint_property_edits(source, view, opts, edits, report)
}

fn collect_footprint_text_edits(
    source: &str,
    view: &PcbView<'_>,
    opts: &PcbCleanOptions,
    edits: &mut Vec<ByteEdit>,
    report: &mut PcbCleanReport,
) -> Result<(), FabError> {
    for ft in view.footprint_texts() {
        let ft = ft.map_err(|e| FabError::Parse(e.to_string()))?;
        if !layer_allowed(&ft.layer, opts) {
            continue;
        }
        match ft.kind.as_str() {
            "reference" => {
                if opts.hide_reference_fields
                    && !ft.hidden
                    && let Some(edit) = make_hide_sexpr_edit(source, ft.source_range)
                {
                    edits.push(edit);
                    report.reference_fields_hidden += 1;
                }
            }
            "value" => {
                if opts.hide_value_fields
                    && !ft.hidden
                    && let Some(edit) = make_hide_sexpr_edit(source, ft.source_range)
                {
                    edits.push(edit);
                    report.value_fields_hidden += 1;
                }
            }
            _ => {
                if opts.footprint_graphics {
                    edits.push(ByteEdit::drop(ft.source_range));
                    report.footprint_graphics_removed += 1;
                }
            }
        }
    }
    Ok(())
}

fn collect_footprint_property_edits(
    source: &str,
    view: &PcbView<'_>,
    opts: &PcbCleanOptions,
    edits: &mut Vec<ByteEdit>,
    report: &mut PcbCleanReport,
) -> Result<(), FabError> {
    if !opts.hide_reference_fields && !opts.hide_value_fields {
        return Ok(());
    }
    for prop in view.footprint_properties() {
        let prop = prop.map_err(|e| FabError::Parse(e.to_string()))?;
        if !prop.graphical || prop.hidden || !layer_allowed(&prop.layer, opts) {
            continue;
        }
        let is_ref = prop.name == "Reference" && opts.hide_reference_fields;
        let is_val = prop.name == "Value" && opts.hide_value_fields;
        if (is_ref || is_val)
            && let Some(edit) = make_hide_sexpr_edit(source, prop.source_range)
        {
            edits.push(edit);
            if is_ref {
                report.reference_fields_hidden += 1;
            } else {
                report.value_fields_hidden += 1;
            }
        }
    }
    Ok(())
}

fn collect_board_clean_edits(
    source: &str,
    view: &PcbView<'_>,
    opts: &PcbCleanOptions,
    edits: &mut Vec<ByteEdit>,
    report: &mut PcbCleanReport,
) -> Result<(), FabError> {
    let mut removed_board_uuids: HashSet<String> = HashSet::new();
    if opts.board_graphics {
        for g in view.graphics() {
            let g = g.map_err(|e| FabError::Parse(e.to_string()))?;
            if graphic_layer_allowed(&g.layer, &g.layers, opts) {
                if let Some(uid) = g.uuid {
                    removed_board_uuids.insert(uid);
                }
                edits.push(ByteEdit::drop(g.source_range));
                report.board_graphics_removed += 1;
            }
        }
    }
    if !removed_board_uuids.is_empty() {
        for grp in view.groups() {
            let grp = grp.map_err(|e| FabError::Parse(e.to_string()))?;
            if grp.name.starts_with(VIRTUAL_GROUP_PREFIX)
                && !grp.members.is_empty()
                && grp.members.iter().all(|m| removed_board_uuids.contains(m))
            {
                edits.push(ByteEdit::drop(grp.source_range));
            }
        }
    }
    if opts.generated_graphics {
        for gen_item in view.generated_items() {
            let gen_item = gen_item.map_err(|e| FabError::Parse(e.to_string()))?;
            let slice = &source[gen_item.source_range.clone()];
            if extract_inline_layer(slice).is_some_and(|l| layer_allowed(&l, opts)) {
                edits.push(ByteEdit::drop(gen_item.source_range));
                report.generated_items_removed += 1;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub(crate) struct ByteEdit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) replacement: String,
    pub(crate) trim_line_prefix: bool,
}

impl ByteEdit {
    pub(crate) const fn drop(range: std::ops::Range<usize>) -> Self {
        Self {
            start: range.start,
            end: range.end,
            replacement: String::new(),
            trim_line_prefix: true,
        }
    }
}

pub(crate) fn apply_byte_edits(source: &str, mut edits: Vec<ByteEdit>) -> String {
    if edits.is_empty() {
        return source.to_owned();
    }
    edits.sort_by_key(|e| (e.start, e.end));
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for edit in edits {
        if edit.start < cursor {
            continue;
        }
        let cut_start = if edit.trim_line_prefix {
            let line_start = source[cursor..edit.start]
                .rfind('\n')
                .map_or(edit.start, |rel| cursor + rel);
            let prefix = &source[line_start..edit.start];
            if prefix
                .chars()
                .all(|c| matches!(c, '\n' | '\r' | ' ' | '\t'))
            {
                if line_start > cursor
                    && source.as_bytes().get(line_start) == Some(&b'\n')
                    && source.as_bytes().get(line_start - 1) == Some(&b'\r')
                {
                    line_start - 1
                } else {
                    line_start
                }
            } else {
                edit.start
            }
        } else {
            edit.start
        };
        out.push_str(&source[cursor..cut_start]);
        out.push_str(&edit.replacement);
        cursor = edit.end;
    }
    out.push_str(&source[cursor..]);
    out
}

fn make_hide_sexpr_edit(source: &str, range: std::ops::Range<usize>) -> Option<ByteEdit> {
    let slice = source.get(range.clone())?;
    if let Some(rel) = slice.find("(hide no)") {
        return Some(ByteEdit {
            start: range.start + rel,
            end: range.start + rel + "(hide no)".len(),
            replacement: "(hide yes)".to_owned(),
            trim_line_prefix: false,
        });
    }
    if slice.contains("(hide yes)") || slice.contains(" hide)") || slice.contains(" hide ") {
        return None;
    }
    let close_rel = slice.rfind(')')?;
    let insert_at = range.start + close_rel;
    let sep = if slice[..close_rel].contains('\n') {
        "\n\t\t\t(hide yes)\n\t\t"
    } else {
        " (hide yes)"
    };
    Some(ByteEdit {
        start: insert_at,
        end: insert_at,
        replacement: sep.to_owned(),
        trim_line_prefix: false,
    })
}

fn extract_inline_layer(sexpr: &str) -> Option<String> {
    let idx = sexpr.find("(layer ")?;
    let rest = sexpr[idx + "(layer ".len()..].trim_start();
    if let Some(after_quote) = rest.strip_prefix('"') {
        let end = after_quote.find('"')?;
        return Some(after_quote[..end].to_owned());
    }
    let end = rest.find(|c: char| c.is_whitespace() || c == ')')?;
    Some(rest[..end].to_owned())
}

pub(crate) fn glob_match(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn layer_allowed(layer: &str, opts: &PcbCleanOptions) -> bool {
    if layer.is_empty() {
        return false;
    }
    opts.include_layers.iter().any(|p| glob_match(layer, p))
        && !opts.exclude_layers.iter().any(|p| glob_match(layer, p))
}

fn graphic_layer_allowed(
    layer: &Option<String>,
    layers: &Option<Vec<String>>,
    opts: &PcbCleanOptions,
) -> bool {
    if let Some(l) = layer.as_deref()
        && layer_allowed(l, opts)
    {
        return true;
    }
    layers
        .as_ref()
        .is_some_and(|ls| ls.iter().any(|l| layer_allowed(l, opts)))
}

fn parse_user_layer_index(layer: &str) -> Option<i64> {
    let suffix = layer.strip_prefix("User.")?;
    let idx: i64 = suffix.parse().ok()?;
    (1..=45).contains(&idx).then_some(idx)
}

fn apply_user_layer_names_source(
    source: &str,
    layer_map: &[(String, String)],
) -> Result<String, FabError> {
    let mut labels_by_layer: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (vkey, klayer) in layer_map {
        if parse_user_layer_index(klayer).is_none() {
            continue;
        }
        let bucket = labels_by_layer.entry(klayer.clone()).or_default();
        if !bucket.contains(vkey) {
            bucket.push(vkey.clone());
        }
    }
    if labels_by_layer.is_empty() {
        return Ok(source.to_owned());
    }

    let view =
        PcbView::parse(source, PcbLimits::default()).map_err(|e| FabError::Parse(e.to_string()))?;
    let mut existing: BTreeMap<String, (i64, String, std::ops::Range<usize>)> = BTreeMap::new();
    let mut existing_user_ord: BTreeMap<i64, i64> = BTreeMap::new();
    let mut used_ordinals: HashSet<i64> = HashSet::new();
    for layer in view.layers() {
        let layer = layer.map_err(|e| FabError::Parse(e.to_string()))?;
        used_ordinals.insert(layer.ordinal);
        if let Some(idx) = parse_user_layer_index(&layer.name) {
            existing_user_ord.insert(idx, layer.ordinal);
        }
        existing.insert(layer.name, (layer.ordinal, layer.kind, layer.source_range));
    }

    let mut edits: Vec<ByteEdit> = Vec::new();
    let mut missing_entries = String::new();
    for (klayer, vkeys) in &labels_by_layer {
        let display = vkeys.join(" / ");
        if let Some((ordinal, kind, range)) = existing.get(klayer) {
            edits.push(ByteEdit {
                start: range.start,
                end: range.end,
                replacement: format!("({ordinal} \"{klayer}\" {kind} \"{display}\")"),
                trim_line_prefix: false,
            });
        } else if let Some(user_idx) = parse_user_layer_index(klayer) {
            let mut ord = if let (Some(&o1), Some(&o2)) =
                (existing_user_ord.get(&1), existing_user_ord.get(&2))
                && o2 > o1
            {
                o1 + (o2 - o1) * (user_idx - 1)
            } else {
                39 + 2 * (user_idx - 1)
            };
            while used_ordinals.contains(&ord) {
                ord += 1;
            }
            used_ordinals.insert(ord);
            let _ = write!(
                missing_entries,
                "\n\t\t({ord} \"{klayer}\" user \"{display}\")"
            );
        }
    }

    if !missing_entries.is_empty()
        && let Some(layers_span) = view
            .top_level_forms()
            .find(|span| span.head.as_deref() == Some("layers"))
        && let Some(close_rel) = source[layers_span.range.clone()].rfind(')')
    {
        let insert_at = layers_span.range.start + close_rel;
        edits.push(ByteEdit {
            start: insert_at,
            end: insert_at,
            replacement: format!("{missing_entries}\n\t"),
            trim_line_prefix: false,
        });
    }

    Ok(apply_byte_edits(source, edits))
}

fn collect_virtual_member_uuids(
    view: &PcbView<'_>,
    target_groups: Option<&HashSet<String>>,
) -> Result<HashSet<String>, FabError> {
    let mut uuids = HashSet::new();
    for g in view.groups() {
        let g = g.map_err(|e| FabError::Parse(e.to_string()))?;
        if !g.name.starts_with(VIRTUAL_GROUP_PREFIX) {
            continue;
        }
        if let Some(filter) = target_groups
            && !filter.contains(&g.name)
        {
            continue;
        }
        for m in g.members {
            uuids.insert(m);
        }
    }
    Ok(uuids)
}

fn strip_virtual_groups(
    source: &str,
    view: &PcbView<'_>,
    target_groups: Option<&HashSet<String>>,
) -> Result<(String, usize, BTreeMap<String, usize>), FabError> {
    let mut member_to_group: BTreeMap<String, String> = BTreeMap::new();
    let mut ranges_to_drop: Vec<(usize, usize)> = Vec::new();
    for g in view.groups() {
        let g = g.map_err(|e| FabError::Parse(e.to_string()))?;
        if !g.name.starts_with(VIRTUAL_GROUP_PREFIX) {
            continue;
        }
        if let Some(filter) = target_groups
            && !filter.contains(&g.name)
        {
            continue;
        }
        for m in &g.members {
            member_to_group.insert(m.clone(), g.name.clone());
        }
        ranges_to_drop.push((g.source_range.start, g.source_range.end));
    }

    let mut removed_items = 0usize;
    let mut per_group: BTreeMap<String, usize> = BTreeMap::new();
    if !member_to_group.is_empty() {
        for g in view.graphics() {
            let g = g.map_err(|e| FabError::Parse(e.to_string()))?;
            if let Some(uid) = g.uuid.as_deref()
                && let Some(gname) = member_to_group.get(uid)
            {
                ranges_to_drop.push((g.source_range.start, g.source_range.end));
                removed_items += 1;
                *per_group.entry(gname.clone()).or_insert(0) += 1;
            }
        }
    }

    if ranges_to_drop.is_empty() {
        return Ok((source.to_owned(), 0, per_group));
    }
    ranges_to_drop.sort_by_key(|r| r.0);

    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for (start, end) in ranges_to_drop {
        if start < cursor {
            continue;
        }
        // Trim preceding line indentation when removing a standalone top-level form.
        let line_start = source[cursor..start]
            .rfind('\n')
            .map_or(start, |rel| cursor + rel);
        let prefix = &source[line_start..start];
        let cut_start = if prefix
            .chars()
            .all(|c| matches!(c, '\n' | '\r' | ' ' | '\t'))
        {
            line_start
        } else {
            start
        };
        out.push_str(&source[cursor..cut_start]);
        cursor = end;
    }
    out.push_str(&source[cursor..]);
    Ok((out, removed_items, per_group))
}

pub(crate) fn splice_before_root_close(source: &str, insertion: &str) -> Result<String, FabError> {
    if insertion.is_empty() {
        return Ok(source.to_owned());
    }
    let close_idx = source
        .rfind(')')
        .ok_or_else(|| FabError::Parse("missing closing ')' on kicad_pcb root".to_owned()))?;
    let mut out = String::with_capacity(source.len() + insertion.len() + 4);
    out.push_str(&source[..close_idx]);
    out.push_str(insertion);
    if !insertion.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&source[close_idx..]);
    Ok(out)
}

fn append_layer_items_sexpr(
    out: &mut String,
    vkey: &str,
    klayer: &str,
    items: &FabLayerItems,
    member_uuids: &mut Vec<String>,
) {
    let mut seq = 1usize;
    for stroke in &items.strokes {
        let w_mm = (stroke.width.max(50_000) as f64) / 1e6;
        let uid = deterministic_uuid(vkey, seq);
        seq += 1;
        match stroke.path {
            StrokePath::Line { start, end } => {
                let (x0, y0) = nm_to_kicad_mm(start);
                let (x1, y1) = nm_to_kicad_mm(end);
                let _ = write!(
                    out,
                    "\n\t(gr_line\n\t\t(start {x0:.6} {y0:.6})\n\t\t(end {x1:.6} {y1:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(layer \"{klayer}\")\n\t\t(uuid \"{uid}\")\n\t)"
                );
                member_uuids.push(uid);
            }
            StrokePath::Arc {
                start,
                end,
                center,
                ccw,
                ..
            } => {
                let mid = arc_midpoint(start, end, center, ccw);
                let (x0, y0) = nm_to_kicad_mm(start);
                let (xm, ym) = nm_to_kicad_mm(mid);
                let (x1, y1) = nm_to_kicad_mm(end);
                let _ = write!(
                    out,
                    "\n\t(gr_arc\n\t\t(start {x0:.6} {y0:.6})\n\t\t(mid {xm:.6} {ym:.6})\n\t\t(end {x1:.6} {y1:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(layer \"{klayer}\")\n\t\t(uuid \"{uid}\")\n\t)"
                );
                member_uuids.push(uid);
            }
            StrokePath::FullCircle { center, radius } => {
                let (cx, cy) = nm_to_kicad_mm(center);
                let ex = cx + (radius as f64 / 1e6);
                let _ = write!(
                    out,
                    "\n\t(gr_circle\n\t\t(center {cx:.6} {cy:.6})\n\t\t(end {ex:.6} {cy:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(fill none)\n\t\t(layer \"{klayer}\")\n\t\t(uuid \"{uid}\")\n\t)"
                );
                member_uuids.push(uid);
            }
        }
    }

    for area in &items.areas {
        append_area_sexpr(
            out,
            vkey,
            klayer,
            &area.shape,
            area.placement,
            &mut seq,
            member_uuids,
        );
    }
    for land in &items.lands {
        append_area_sexpr(
            out,
            vkey,
            klayer,
            &land.shape,
            land.placement,
            &mut seq,
            member_uuids,
        );
    }
}

fn append_area_sexpr(
    out: &mut String,
    vkey: &str,
    klayer: &str,
    shape: &AreaShape,
    placement: Placement2D,
    seq: &mut usize,
    member_uuids: &mut Vec<String>,
) {
    let uid = deterministic_uuid(vkey, *seq);
    *seq += 1;
    if let AreaShape::Disk { radius } = shape {
        let (cx, cy) = nm_to_kicad_mm(CoordNm::new(placement.tx, placement.ty));
        let ex = cx + (*radius as f64 / 1e6);
        let _ = write!(
            out,
            "\n\t(gr_circle\n\t\t(center {cx:.6} {cy:.6})\n\t\t(end {ex:.6} {cy:.6})\n\t\t(stroke\n\t\t\t(width 0.05)\n\t\t\t(type solid)\n\t\t)\n\t\t(fill solid)\n\t\t(layer \"{klayer}\")\n\t\t(uuid \"{uid}\")\n\t)"
        );
        member_uuids.push(uid);
        return;
    }
    let pts = shape_to_board_polygon(shape, placement);
    if pts.len() < 3 {
        return;
    }
    out.push_str("\n\t(gr_poly\n\t\t(pts");
    for pt in pts {
        let (x, y) = nm_to_kicad_mm(pt);
        let _ = write!(out, "\n\t\t\t(xy {x:.6} {y:.6})");
    }
    let _ = write!(
        out,
        "\n\t\t)\n\t\t(stroke\n\t\t\t(width 0.05)\n\t\t\t(type solid)\n\t\t)\n\t\t(fill solid)\n\t\t(layer \"{klayer}\")\n\t\t(uuid \"{uid}\")\n\t)"
    );
    member_uuids.push(uid);
}

pub(crate) fn nm_to_kicad_mm(pt: CoordNm) -> (f64, f64) {
    (pt.x as f64 / 1e6, -(pt.y as f64) / 1e6)
}

pub(crate) fn arc_midpoint(start: CoordNm, end: CoordNm, center: CoordNm, ccw: bool) -> CoordNm {
    let r = ((start.x - center.x) as f64).hypot((start.y - center.y) as f64);
    let a0 = ((start.y - center.y) as f64).atan2((start.x - center.x) as f64);
    let a1 = ((end.y - center.y) as f64).atan2((end.x - center.x) as f64);
    let tau = std::f64::consts::TAU;
    let da = if ccw {
        let d = (a1 - a0).rem_euclid(tau);
        if d < 1e-9 { tau } else { d }
    } else {
        let d = (a0 - a1).rem_euclid(tau);
        -if d < 1e-9 { tau } else { d }
    };
    let am = a0 + da * 0.5;
    let (s, c) = am.sin_cos();
    CoordNm::new(
        center.x + (r * c).round() as i64,
        center.y + (r * s).round() as i64,
    )
}

pub(crate) fn deterministic_uuid(tag: &str, seq: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"kicad-monkey-fab:vdoc:");
    hasher.update(tag.as_bytes());
    hasher.update(b":");
    hasher.update(seq.to_string().as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}
