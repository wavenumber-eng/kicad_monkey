//! Bake canonical FabView virtual layers into standalone KiCad `.kicad_mod` footprints.
//!
//! Mirrors Python `kicad_monkey.fab.virtual._bake_footprint`:
//! - Wraps the `.kicad_mod` in a transient 1-footprint `kicad_pcb` at `(0, 0, 0)` on `F.Cu`
//!   so all pad, component, polarity, diode, and passive heuristics run through the exact
//!   same `FabViewData` + `virtual_layers` engine as board `vdoc`.
//! - Cleans legacy documentation-layer artwork using lossless byte-range edits shared with
//!   [`crate::bake::clean_pcb_doc_layers_source`].
//! - Emits native footprint-local `fp_line`, `fp_arc`, `fp_circle`, and `fp_poly` primitives
//!   before the `.kicad_mod` closing parenthesis while preserving all untouched bytes.

use crate::bake::{
    BakeLayerReport, ByteEdit, PcbCleanOptions, PcbCleanReport, UserLayerCollision,
    VIRTUAL_GROUP_PREFIX, VdocLayerPreset, apply_byte_edits, arc_midpoint,
    collect_footprint_clean_edits, default_kicad_layer_for_virtual_preset, deterministic_uuid,
    nm_to_kicad_mm,
};
use crate::geom::{
    AreaShape, CoordNm, FabLayerItems, FabStroke, LayerSide, Placement2D, StrokeKind, StrokePath,
};
use crate::gerber::shape_to_board_polygon;
use crate::virtual_layers::{build_virtual_layer, resolve_virtual_layer_key};
use crate::{FabError, FabViewData};
use kicad_monkey_core::pcb::{PcbFootprint, PcbLimits, PcbView};
use kicad_monkey_core::sexpr::{Sexp, build_with_limit};
use kicad_monkey_core::{FootprintLimits, FootprintView};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

/// Default 6 footprint-applicable canonical virtual layers (top-side authored in `.kicad_mod`).
pub const DEFAULT_FOOTPRINT_VIRTUAL_LAYERS: [&str; 6] = [
    "ASSEMBLY_OUTLINES_TOP",
    "PIN1_TOP",
    "DIODES_TOP",
    "CAPACITORS_TOP",
    "INDUCTORS_TOP",
    "RESISTORS_TOP",
];

/// All 7 canonical virtual layers supported for standalone `.kicad_mod` footprints.
pub const FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS: [&str; 7] = [
    "ASSEMBLY_OUTLINES_TOP",
    "PIN1_TOP",
    "DIODES_TOP",
    "CAPACITORS_TOP",
    "INDUCTORS_TOP",
    "RESISTORS_TOP",
    "PAD_LABELS_TOP",
];

/// Fixed transient `(kicad_pcb ...)` wrapper prefix with known byte length so byte ranges
/// inside the wrapped footprint map 1-to-1 back to the original `.kicad_mod` source.
const TRANSIENT_PCB_PREFIX: &str = "\
(kicad_pcb\n\
\t(version 20241229)\n\
\t(generator \"kicad_monkey\")\n\
\t(general (thickness 1.6))\n\
\t(layers\n\
\t\t(0 \"F.Cu\" signal)\n\
\t\t(31 \"B.Cu\" signal)\n\
\t\t(32 \"B.Adhes\" user)\n\
\t\t(33 \"F.Adhes\" user)\n\
\t\t(34 \"B.Paste\" user)\n\
\t\t(35 \"F.Paste\" user)\n\
\t\t(36 \"B.SilkS\" user)\n\
\t\t(37 \"F.SilkS\" user)\n\
\t\t(38 \"B.Mask\" user)\n\
\t\t(39 \"F.Mask\" user)\n\
\t\t(44 \"Edge.Cuts\" user)\n\
\t\t(46 \"B.CrtYd\" user)\n\
\t\t(47 \"F.CrtYd\" user)\n\
\t\t(48 \"B.Fab\" user)\n\
\t\t(49 \"F.Fab\" user)\n\
\t)\n";

/// Resolve a footprint virtual layer key (including side-agnostic short aliases).
///
/// Returns `None` for unknown keys or board-only/bottom-side keys (e.g. `CUTOUTS`, `DIODES_BOTTOM`).
#[must_use]
pub fn resolve_footprint_virtual_layer_key(raw: &str) -> Option<&'static str> {
    let norm = raw.trim().to_ascii_uppercase().replace(['-', ' '], "_");
    match norm.as_str() {
        "ASSEMBLY_OUTLINES" | "OUTLINES" | "FAB" => return Some("ASSEMBLY_OUTLINES_TOP"),
        "PIN1" | "PIN_1" | "POLARITY" => return Some("PIN1_TOP"),
        "DIODES" | "DIODE" => return Some("DIODES_TOP"),
        "CAPACITORS" | "CAPACITOR" | "CAPS" => return Some("CAPACITORS_TOP"),
        "INDUCTORS" | "INDUCTOR" => return Some("INDUCTORS_TOP"),
        "RESISTORS" | "RESISTOR" => return Some("RESISTORS_TOP"),
        "PAD_LABELS" => return Some("PAD_LABELS_TOP"),
        _ => {}
    }
    let canon = resolve_virtual_layer_key(&norm)?;
    FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS
        .contains(&canon)
        .then_some(canon)
}

/// Options controlling [`bake_virtual_layers_to_footprint_source`].
#[derive(Clone, Debug)]
pub struct BakeFootprintVirtualLayersOptions {
    /// Ordered `(virtual_key_or_alias, kicad_target_layer)` pairs.
    pub layer_map: Vec<(String, String)>,
    pub force: bool,
}

impl Default for BakeFootprintVirtualLayersOptions {
    fn default() -> Self {
        Self {
            layer_map: DEFAULT_FOOTPRINT_VIRTUAL_LAYERS
                .iter()
                .filter_map(|&k| {
                    default_kicad_layer_for_virtual_preset(k, VdocLayerPreset::Fab)
                        .map(|l| (k.to_owned(), l.to_owned()))
                })
                .collect(),
            force: false,
        }
    }
}

/// Result summary for baking virtual layers into one standalone `.kicad_mod` footprint.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BakeFootprintVirtualLayersReport {
    pub footprint_name: String,
    pub synthetic_designator: String,
    pub layers: Vec<BakeLayerReport>,
    pub collisions: Vec<UserLayerCollision>,
}

impl BakeFootprintVirtualLayersReport {
    /// Total primitive items written across all baked layers.
    #[must_use]
    pub fn total_items_written(&self) -> usize {
        self.layers.iter().map(|l| l.items_written).sum()
    }
}

fn wrap_footprint_as_transient_pcb(fp_source: &str) -> Result<String, FabError> {
    // Validate standalone footprint structure first so malformed inputs fail cleanly.
    FootprintView::parse(fp_source, FootprintLimits::default())
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let mut wrapped = String::with_capacity(TRANSIENT_PCB_PREFIX.len() + fp_source.len() + 4);
    wrapped.push_str(TRANSIENT_PCB_PREFIX);
    wrapped.push_str(fp_source);
    if !fp_source.ends_with('\n') {
        wrapped.push('\n');
    }
    wrapped.push_str(")\n");
    Ok(wrapped)
}

/// Clean legacy documentation-layer artwork and hide visible Reference/Value fields on
/// selected layers of a standalone `.kicad_mod` file, preserving all untouched bytes.
pub fn clean_footprint_doc_layers_source(
    source: &str,
    opts: &PcbCleanOptions,
) -> Result<(String, PcbCleanReport), FabError> {
    let wrapped = wrap_footprint_as_transient_pcb(source)?;
    let view = PcbView::parse(&wrapped, PcbLimits::default())
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let mut report = PcbCleanReport::default();
    let mut wrapped_edits: Vec<ByteEdit> = Vec::new();
    collect_footprint_clean_edits(&wrapped, &view, opts, &mut wrapped_edits, &mut report)?;

    let prefix_len = TRANSIENT_PCB_PREFIX.len();
    let source_len = source.len();
    let mut edits = Vec::with_capacity(wrapped_edits.len());
    for mut edit in wrapped_edits {
        if edit.start >= prefix_len && edit.end <= prefix_len + source_len {
            edit.start -= prefix_len;
            edit.end -= prefix_len;
            edits.push(edit);
        }
    }
    Ok((apply_byte_edits(source, edits), report))
}

/// Detect existing footprint graphics or user texts occupying any target layer in `layer_map`.
pub fn detect_footprint_layer_collisions(
    source: &str,
    layer_map: &[(String, String)],
) -> Result<Vec<UserLayerCollision>, FabError> {
    let wrapped = wrap_footprint_as_transient_pcb(source)?;
    let view = PcbView::parse(&wrapped, PcbLimits::default())
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();

    for fg in view.footprint_graphics() {
        let fg = fg.map_err(|e| FabError::Parse(e.to_string()))?;
        if let Some(layer) = fg.graphic.layer.as_deref() {
            *counts.entry(layer.to_owned()).or_insert(0) += 1;
        }
        if let Some(layers) = fg.graphic.layers.as_ref() {
            for layer in layers {
                *counts.entry(layer.clone()).or_insert(0) += 1;
            }
        }
    }
    for tb in view.footprint_text_boxes() {
        let tb = tb.map_err(|e| FabError::Parse(e.to_string()))?;
        if !tb.layer.is_empty() {
            *counts.entry(tb.layer).or_insert(0) += 1;
        }
    }
    for ft in view.footprint_texts() {
        let ft = ft.map_err(|e| FabError::Parse(e.to_string()))?;
        if !matches!(ft.kind.as_str(), "reference" | "value") && !ft.layer.is_empty() {
            *counts.entry(ft.layer).or_insert(0) += 1;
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

/// Build a canonical single-component [`FabViewData`] for a standalone `.kicad_mod` file,
/// returning `(fab_view, footprint_name, synthetic_designator)`.
pub fn build_footprint_fab_view(
    source: &str,
    library_name: Option<&str>,
    synthetic_designator_override: Option<&str>,
    extra_parameters: &BTreeMap<String, String>,
) -> Result<(FabViewData, String, String), FabError> {
    let wrapped = wrap_footprint_as_transient_pcb(source)?;
    let pcb_view = PcbView::parse(&wrapped, PcbLimits::default())
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let fp_meta = pcb_view
        .footprints()
        .next()
        .transpose()
        .map_err(|e| FabError::Parse(e.to_string()))?
        .ok_or_else(|| FabError::Parse("missing footprint in standalone file".to_owned()))?;
    let fp_name = fp_meta.library_link.clone();
    let (legacy_ref, legacy_val) = extract_legacy_primary_texts(&pcb_view)?;
    let mut fab_view = FabViewData::from_pcb_view(&pcb_view, &fp_name)?;

    let unique_pad_count = fab_view.components.first().map_or(0, |c| c.pins.len());
    let effective_ref = fp_meta
        .reference
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or(legacy_ref.as_deref());
    let synthetic_designator = infer_synthetic_designator(
        &fp_meta,
        effective_ref,
        unique_pad_count,
        library_name,
        synthetic_designator_override,
    );

    if let Some(comp) = fab_view.components.first_mut() {
        comp.designator = synthetic_designator.clone();
        // Standalone library footprints are always authored for top-side baking even if
        // marked DNP or authored with `(layer "B.Cu")`.
        comp.fitted = true;
        comp.side = LayerSide::Top;
        if comp.value.trim().is_empty()
            && let Some(val) = legacy_val
        {
            comp.value = val;
        }
        normalize_component_metadata(comp, &fp_meta, library_name, extra_parameters);
    }
    // If a standalone footprint was authored on B.Cu with bottom-only SMD pads, mirror
    // those lands into TOP so top-side virtual layers see its pads cleanly.
    let top_has_lands = fab_view
        .layers_items
        .get("TOP")
        .is_some_and(|i| !i.lands.is_empty());
    if !top_has_lands
        && let Some(bot_lands) = fab_view
            .layers_items
            .get("BOTTOM")
            .filter(|i| !i.lands.is_empty())
            .map(|i| i.lands.clone())
    {
        fab_view
            .layers_items
            .entry("TOP".to_owned())
            .or_default()
            .lands
            .extend(bot_lands);
    }
    Ok((fab_view, fp_name, synthetic_designator))
}

fn extract_legacy_primary_texts(
    view: &PcbView<'_>,
) -> Result<(Option<String>, Option<String>), FabError> {
    let mut ref_text = None;
    let mut val_text = None;
    for ft in view.footprint_texts() {
        let ft = ft.map_err(|e| FabError::Parse(e.to_string()))?;
        let text = ft.text.trim();
        if text.is_empty() {
            continue;
        }
        if ft.kind == "reference" && ref_text.is_none() {
            ref_text = Some(text.to_owned());
        } else if ft.kind == "value" && val_text.is_none() {
            val_text = Some(text.to_owned());
        }
    }
    Ok((ref_text, val_text))
}

fn has_param_ci(params: &BTreeMap<String, String>, key: &str) -> bool {
    params
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case(key) && !v.trim().is_empty())
}

fn set_param_ci(params: &mut BTreeMap<String, String>, key: &str, value: String) {
    let existing: Vec<String> = params
        .keys()
        .filter(|k| k.eq_ignore_ascii_case(key))
        .cloned()
        .collect();
    for old in existing {
        params.remove(&old);
    }
    params.insert(key.to_owned(), value);
}

fn normalize_component_metadata(
    comp: &mut crate::geom::FabComponent,
    fp_meta: &PcbFootprint,
    library_name: Option<&str>,
    extra_parameters: &BTreeMap<String, String>,
) {
    if let Some(lib) = library_name.filter(|s| !s.trim().is_empty())
        && !comp.footprint.contains(':')
    {
        comp.footprint = format!("{}:{}", lib.trim(), fp_meta.library_link);
    }
    if let Some(ki_desc) = comp
        .parameters
        .iter()
        .find(|(k, v)| k.eq_ignore_ascii_case("ki_description") && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_owned())
    {
        if comp.description.trim().is_empty() {
            comp.description = ki_desc.clone();
        }
        if !has_param_ci(&comp.parameters, "Description") {
            comp.parameters.insert("Description".to_owned(), ki_desc);
        }
    }
    if !fp_meta.description.trim().is_empty() {
        let descr = fp_meta.description.trim().to_owned();
        if comp.description.trim().is_empty() {
            comp.description = descr.clone();
        }
        if !has_param_ci(&comp.parameters, "Description") {
            comp.parameters.insert("Description".to_owned(), descr);
        }
    }
    if !fp_meta.tags.trim().is_empty() && !has_param_ci(&comp.parameters, "Keywords") {
        comp.parameters
            .insert("Keywords".to_owned(), fp_meta.tags.trim().to_owned());
    }
    for (k, v) in extra_parameters {
        if !k.trim().is_empty() && !v.trim().is_empty() {
            set_param_ci(&mut comp.parameters, k.trim(), v.trim().to_owned());
        }
    }
}

/// Infer a synthetic designator for a standalone library footprint (typically `REF**`).
///
/// Mirrors Python `kicad_monkey.fab.virtual._bake_footprint._infer_synthetic_designator`.
#[must_use]
pub fn infer_synthetic_designator(
    fp: &PcbFootprint,
    raw_reference: Option<&str>,
    unique_electrical_pads: usize,
    library_name: Option<&str>,
    override_ref: Option<&str>,
) -> String {
    if let Some(ov) = override_ref.map(str::trim).filter(|s| !s.is_empty()) {
        return ov.to_owned();
    }
    if let Some(ref_val) = raw_reference.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(prefix) = parse_placeholder_prefix(ref_val) {
            if !matches!(prefix.as_str(), "REF" | "VAL" | "FP" | "PART") {
                return format!("{prefix}1");
            }
        } else if !ref_val.contains('*')
            && !ref_val.contains('?')
            && !ref_val.to_ascii_uppercase().starts_with("REF")
        {
            return ref_val.to_owned();
        }
    }

    let name = fp.library_link.trim();
    let name_up = name.to_ascii_uppercase();
    let lib_up = library_name.unwrap_or("").trim().to_ascii_uppercase();
    let descr_up = fp.description.to_ascii_uppercase();
    let tags_up = fp.tags.to_ascii_uppercase();
    let blob_up = format!("{name_up} {lib_up} {descr_up} {tags_up}");

    if name_up.starts_with("FIDUCIAL") || name_up.starts_with("FID_") || name_up.starts_with("FID-")
    {
        return "FID1".to_owned();
    }
    if name_up.starts_with("MOUNTINGHOLE")
        || name_up.starts_with("MH_")
        || name_up.starts_with("MH-")
    {
        return "MH1".to_owned();
    }
    if is_testpoint_hint(&name_up, &lib_up, &descr_up, unique_electrical_pads) {
        return "TP1".to_owned();
    }
    if is_connector_name_or_lib(&name_up, &lib_up) {
        return "J1".to_owned();
    }
    if unique_electrical_pads == 2
        && let Some(two_pad) = classify_two_pad_footprint(&name_up, &lib_up, &blob_up)
    {
        return two_pad.to_owned();
    }
    if name_up.starts_with("Q_") || name_up.starts_with("Q-") || lib_up.contains("TRANSISTOR") {
        return "Q1".to_owned();
    }
    if unique_electrical_pads == 1 {
        return "TP1".to_owned();
    }
    "U1".to_owned()
}

fn parse_placeholder_prefix(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let prefix_len = trimmed
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if prefix_len == 0 || prefix_len == trimmed.len() {
        return None;
    }
    let suffix = &trimmed[prefix_len..];
    if suffix.bytes().all(|b| b == b'*' || b == b'?') {
        Some(trimmed[..prefix_len].to_ascii_uppercase())
    } else {
        None
    }
}

fn has_ascii_word(haystack_up: &str, words: &[&str]) -> bool {
    haystack_up
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| words.contains(&tok))
}

fn is_testpoint_hint(name_up: &str, lib_up: &str, descr_up: &str, pads: usize) -> bool {
    name_up.starts_with("TP_")
        || name_up.starts_with("TP-")
        || name_up.starts_with("TESTPOINT")
        || lib_up.contains("TESTPOINT")
        || (pads == 1 && (descr_up.contains("TEST POINT") || descr_up.contains("TESTPOINT")))
}

fn is_connector_name_or_lib(name_up: &str, lib_up: &str) -> bool {
    const NAME_PREFIXES: &[&str] = &[
        "J_",
        "J-",
        "CONN_",
        "CONN-",
        "PINHEADER",
        "PINSOCKET",
        "TERMINALBLOCK",
        "USB_",
        "USB-",
        "D-SUB",
        "D_SUB",
        "DSUB",
        "JST_",
        "MOLEX_",
        "HEADER_",
    ];
    name_up == "CONN"
        || NAME_PREFIXES.iter().any(|p| name_up.starts_with(p))
        || lib_up.contains("CONNECTOR")
        || lib_up.contains("HEADER")
}

fn is_connector_word_blob(blob_up: &str) -> bool {
    has_ascii_word(
        blob_up,
        &[
            "CONNECTOR",
            "HEADER",
            "SOCKET",
            "RECEPTACLE",
            "TERMINAL",
            "PLUG",
            "JACK",
            "USB",
            "DSUB",
        ],
    )
}

fn classify_two_pad_footprint(name_up: &str, lib_up: &str, blob_up: &str) -> Option<&'static str> {
    if name_up.starts_with("LED_") || name_up.starts_with("LED-") || lib_up.starts_with("LED") {
        return Some("LED1");
    }
    if name_up.starts_with("D_")
        || name_up.starts_with("D-")
        || name_up.starts_with("DIODE_")
        || lib_up.starts_with("DIODE")
    {
        return Some("D1");
    }
    if name_up.starts_with("CP_")
        || name_up.starts_with("CP-")
        || name_up.starts_with("C_")
        || name_up.starts_with("C-")
        || name_up.starts_with("CAP_")
        || lib_up.starts_with("CAPACITOR")
    {
        return Some("C1");
    }
    if name_up.starts_with("FB_")
        || name_up.starts_with("FB-")
        || name_up.starts_with("L_")
        || name_up.starts_with("L-")
        || name_up.starts_with("IND_")
        || lib_up.starts_with("INDUCTOR")
        || lib_up.contains("FERRITE")
    {
        return Some("L1");
    }
    if name_up.starts_with("R_")
        || name_up.starts_with("R-")
        || name_up.starts_with("RES_")
        || lib_up.starts_with("RESISTOR")
    {
        return Some("R1");
    }
    if has_ascii_word(blob_up, &["LED"]) && !is_connector_word_blob(blob_up) {
        return Some("LED1");
    }
    if has_ascii_word(blob_up, &["DIODE", "SCHOTTKY", "ZENER", "TVS"])
        && !is_connector_word_blob(blob_up)
    {
        return Some("D1");
    }
    if has_ascii_word(blob_up, &["CAPACITOR", "TANTALUM", "ELECTROLYTIC"]) {
        return Some("C1");
    }
    if has_ascii_word(blob_up, &["INDUCTOR", "CHOKE"]) {
        return Some("L1");
    }
    if has_ascii_word(blob_up, &["RESISTOR"]) {
        return Some("R1");
    }
    if is_connector_word_blob(blob_up) {
        return Some("J1");
    }
    None
}

/// Compute a clean pad-envelope outline for a standalone footprint (used as fallback when
/// no 3D STEP HLR outline is available).
#[must_use]
pub fn build_footprint_pad_outline(view: &FabViewData) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let Some(comp) = view.components.first() else {
        return out;
    };
    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;
    let mut single_disk: Option<(CoordNm, i64)> = None;
    let mut land_count = 0usize;

    for key in ["TOP", "BOTTOM"] {
        let Some(items) = view.layers_items.get(key) else {
            continue;
        };
        for land in &items.lands {
            if land.component.as_deref() != Some(comp.id.as_str()) {
                continue;
            }
            land_count += 1;
            if let AreaShape::Disk { radius } = land.shape {
                single_disk = Some((CoordNm::new(land.placement.tx, land.placement.ty), radius));
            }
            for pt in shape_to_board_polygon(&land.shape, land.placement) {
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
        }
    }
    for hole in &view.holes {
        if hole.component.as_deref() != Some(comp.id.as_str()) {
            continue;
        }
        let r = hole.diameter / 2;
        min_x = min_x.min(hole.center.x - r);
        min_y = min_y.min(hole.center.y - r);
        max_x = max_x.max(hole.center.x + r);
        max_y = max_y.max(hole.center.y + r);
    }

    if land_count == 1
        && let Some((center, radius)) = single_disk
        && radius > 1
    {
        out.strokes.push(FabStroke {
            kind: StrokeKind::Virtual,
            path: StrokePath::FullCircle { center, radius },
            width: 100_000,
            net: None,
            component: Some(comp.id.clone()),
            source: None,
        });
        return out;
    }

    if min_x < max_x && min_y < max_y {
        let corners = [
            CoordNm::new(min_x, min_y),
            CoordNm::new(max_x, min_y),
            CoordNm::new(max_x, max_y),
            CoordNm::new(min_x, max_y),
        ];
        for i in 0..4 {
            out.strokes.push(FabStroke {
                kind: StrokeKind::Virtual,
                path: StrokePath::Line {
                    start: corners[i],
                    end: corners[(i + 1) % 4],
                },
                width: 100_000,
                net: None,
                component: Some(comp.id.clone()),
                source: None,
            });
        }
    }
    out
}

fn format_kicad_layer_quoted(klayer: &str) -> Result<String, FabError> {
    let trimmed = klayer.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err(FabError::Parse(format!(
            "invalid KiCad layer name: {klayer:?}"
        )));
    }
    build_with_limit(&Sexp::Quoted(trimmed.to_owned()), 1024)
        .map_err(|e| FabError::Parse(e.to_string()))
}

fn splice_before_footprint_root_close(source: &str, insertion: &str) -> Result<String, FabError> {
    if insertion.is_empty() {
        return Ok(source.to_owned());
    }
    let view = FootprintView::parse(source, FootprintLimits::default())
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let meta = view
        .metadata()
        .map_err(|e| FabError::Parse(e.to_string()))?;
    let root_slice = source
        .get(meta.source_range.clone())
        .ok_or_else(|| FabError::Parse("footprint root span out of bounds".to_owned()))?;
    let rel_close = root_slice
        .rfind(')')
        .ok_or_else(|| FabError::Parse("missing closing ')' on footprint root".to_owned()))?;
    let close_idx = meta.source_range.start + rel_close;
    let mut out = String::with_capacity(source.len() + insertion.len() + 4);
    out.push_str(&source[..close_idx]);
    out.push_str(insertion);
    if !insertion.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&source[close_idx..]);
    Ok(out)
}

/// Bake selected virtual layers from a pre-built [`FabViewData`] into standalone `.kicad_mod`
/// source text as native `fp_line`/`fp_arc`/`fp_circle`/`fp_poly` primitives.
pub fn bake_virtual_layers_to_footprint_source(
    source: &str,
    fab_view: &FabViewData,
    footprint_name: &str,
    synthetic_designator: &str,
    opts: &BakeFootprintVirtualLayersOptions,
    outline_override: Option<&FabLayerItems>,
) -> Result<(String, BakeFootprintVirtualLayersReport), FabError> {
    let mut normalized_map: Vec<(String, String)> = Vec::with_capacity(opts.layer_map.len());
    let mut seen_keys = HashSet::new();
    for (raw_key, klayer) in &opts.layer_map {
        let canon = resolve_footprint_virtual_layer_key(raw_key)
            .ok_or_else(|| FabError::UnknownVirtualLayer(raw_key.clone()))?;
        let trimmed_layer = klayer.trim();
        let _ = format_kicad_layer_quoted(trimmed_layer)?;
        if seen_keys.insert(canon) {
            normalized_map.push((canon.to_owned(), trimmed_layer.to_owned()));
        }
    }

    let collisions = detect_footprint_layer_collisions(source, &normalized_map)?;
    if !collisions.is_empty() && !opts.force {
        return Ok((
            source.to_owned(),
            BakeFootprintVirtualLayersReport {
                footprint_name: footprint_name.to_owned(),
                synthetic_designator: synthetic_designator.to_owned(),
                layers: Vec::new(),
                collisions,
            },
        ));
    }

    let mut insert_buf = String::with_capacity(2048);
    let mut layer_reports = Vec::with_capacity(normalized_map.len());
    for (vkey, klayer) in &normalized_map {
        let quoted_layer = format_kicad_layer_quoted(klayer)?;
        let items = if vkey == "ASSEMBLY_OUTLINES_TOP" {
            match outline_override {
                Some(ov) if !ov.is_empty() => ov.clone(),
                _ => build_footprint_pad_outline(fab_view),
            }
        } else {
            build_virtual_layer(fab_view, vkey)
        };
        let written = append_fp_layer_items_sexpr(
            &mut insert_buf,
            footprint_name,
            vkey,
            &quoted_layer,
            &items,
        );
        layer_reports.push(BakeLayerReport {
            virtual_key: vkey.clone(),
            kicad_layer: klayer.clone(),
            group_name: format!("{VIRTUAL_GROUP_PREFIX}{vkey}"),
            items_written: written,
            removed_previous: 0,
        });
    }

    let out = splice_before_footprint_root_close(source, &insert_buf)?;
    Ok((
        out,
        BakeFootprintVirtualLayersReport {
            footprint_name: footprint_name.to_owned(),
            synthetic_designator: synthetic_designator.to_owned(),
            layers: layer_reports,
            collisions,
        },
    ))
}

fn append_fp_layer_items_sexpr(
    out: &mut String,
    fp_name: &str,
    vkey: &str,
    quoted_layer: &str,
    items: &FabLayerItems,
) -> usize {
    let tag = format!("fp:{fp_name}:{vkey}");
    let mut seq = 1usize;
    let mut written = 0usize;

    for stroke in &items.strokes {
        let w_mm = (stroke.width.max(50_000) as f64) / 1e6;
        match stroke.path {
            StrokePath::Line { start, end } => {
                if start == end {
                    continue;
                }
                let uid = deterministic_uuid(&tag, seq);
                seq += 1;
                let (x0, y0) = nm_to_kicad_mm(start);
                let (x1, y1) = nm_to_kicad_mm(end);
                let _ = write!(
                    out,
                    "\n\t(fp_line\n\t\t(start {x0:.6} {y0:.6})\n\t\t(end {x1:.6} {y1:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
                );
                written += 1;
            }
            StrokePath::Arc {
                start,
                end,
                center,
                ccw,
                major,
            } => {
                let r = ((start.x - center.x) as f64).hypot((start.y - center.y) as f64);
                if r <= 1.0 {
                    continue;
                }
                if start == end {
                    if major {
                        let uid = deterministic_uuid(&tag, seq);
                        seq += 1;
                        let (cx, cy) = nm_to_kicad_mm(center);
                        let ex = cx + (r / 1e6);
                        let _ = write!(
                            out,
                            "\n\t(fp_circle\n\t\t(center {cx:.6} {cy:.6})\n\t\t(end {ex:.6} {cy:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(fill none)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
                        );
                        written += 1;
                    }
                    continue;
                }
                let uid = deterministic_uuid(&tag, seq);
                seq += 1;
                let mid = arc_midpoint(start, end, center, ccw);
                let (x0, y0) = nm_to_kicad_mm(start);
                let (xm, ym) = nm_to_kicad_mm(mid);
                let (x1, y1) = nm_to_kicad_mm(end);
                let _ = write!(
                    out,
                    "\n\t(fp_arc\n\t\t(start {x0:.6} {y0:.6})\n\t\t(mid {xm:.6} {ym:.6})\n\t\t(end {x1:.6} {y1:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
                );
                written += 1;
            }
            StrokePath::FullCircle { center, radius } => {
                if radius <= 1 {
                    continue;
                }
                let uid = deterministic_uuid(&tag, seq);
                seq += 1;
                let (cx, cy) = nm_to_kicad_mm(center);
                let ex = cx + (radius as f64 / 1e6);
                let _ = write!(
                    out,
                    "\n\t(fp_circle\n\t\t(center {cx:.6} {cy:.6})\n\t\t(end {ex:.6} {cy:.6})\n\t\t(stroke\n\t\t\t(width {w_mm:.4})\n\t\t\t(type solid)\n\t\t)\n\t\t(fill none)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
                );
                written += 1;
            }
        }
    }

    for area in &items.areas {
        written += append_fp_area_sexpr(
            out,
            &tag,
            quoted_layer,
            &area.shape,
            area.placement,
            &mut seq,
        );
    }
    for land in &items.lands {
        written += append_fp_area_sexpr(
            out,
            &tag,
            quoted_layer,
            &land.shape,
            land.placement,
            &mut seq,
        );
    }
    written
}

fn append_fp_area_sexpr(
    out: &mut String,
    tag: &str,
    quoted_layer: &str,
    shape: &AreaShape,
    placement: Placement2D,
    seq: &mut usize,
) -> usize {
    if let AreaShape::Disk { radius } = shape {
        if *radius <= 1 {
            return 0;
        }
        let uid = deterministic_uuid(tag, *seq);
        *seq += 1;
        let (cx, cy) = nm_to_kicad_mm(CoordNm::new(placement.tx, placement.ty));
        let ex = cx + (*radius as f64 / 1e6);
        let _ = write!(
            out,
            "\n\t(fp_circle\n\t\t(center {cx:.6} {cy:.6})\n\t\t(end {ex:.6} {cy:.6})\n\t\t(stroke\n\t\t\t(width 0.05)\n\t\t\t(type solid)\n\t\t)\n\t\t(fill solid)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
        );
        return 1;
    }
    let pts = shape_to_board_polygon(shape, placement);
    if pts.len() < 3 {
        return 0;
    }
    let uid = deterministic_uuid(tag, *seq);
    *seq += 1;
    out.push_str("\n\t(fp_poly\n\t\t(pts");
    for pt in pts {
        let (x, y) = nm_to_kicad_mm(pt);
        let _ = write!(out, "\n\t\t\t(xy {x:.6} {y:.6})");
    }
    let _ = write!(
        out,
        "\n\t\t)\n\t\t(stroke\n\t\t\t(width 0.05)\n\t\t\t(type solid)\n\t\t)\n\t\t(fill solid)\n\t\t(layer {quoted_layer})\n\t\t(uuid \"{uid}\")\n\t)"
    );
    1
}

/// Glob match helper exposed for footprint library `--filter` patterns.
#[must_use]
pub fn footprint_glob_match(text: &str, pattern: &str) -> bool {
    crate::bake::glob_match(text, pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_diode_mod() -> &'static str {
        r#"(footprint "D_SOD-123"
	(version 20241229)
	(generator "pcbnew")
	(layer "F.Cu")
	(descr "Schottky Diode SOD-123")
	(tags "diode schottky")
	(property "Reference" "REF**" (at 0 -1.8) (layer "F.SilkS")
		(effects (font (size 1 1) (thickness 0.15)))
	)
	(property "Value" "D_SOD-123" (at 0 1.8) (layer "F.Fab")
		(effects (font (size 1 1) (thickness 0.15)))
	)
	(attr smd)
	(fp_line (start -1.6 -0.9) (end 1.6 -0.9) (stroke (width 0.12) (type solid)) (layer "F.SilkS"))
	(fp_line (start -1.5 -0.8) (end 1.5 -0.8) (stroke (width 0.1) (type solid)) (layer "F.Fab"))
	(fp_text user "${REFERENCE}" (at 0 0) (layer "F.Fab") (effects (font (size 0.5 0.5) (thickness 0.08))))
	(pad "1" smd rect (at -1.2 0) (size 0.9 1.0) (layers "F.Cu" "F.Mask" "F.Paste"))
	(pad "2" smd rect (at 1.2 0) (size 0.9 1.0) (layers "F.Cu" "F.Mask" "F.Paste"))
)
"#
    }

    #[test]
    fn clean_and_bake_diode_footprint_roundtrips_cleanly() {
        let src = sample_diode_mod();
        let (view, fp_name, synth) =
            build_footprint_fab_view(src, Some("Diode_SMD"), None, &BTreeMap::new()).unwrap();
        assert_eq!(fp_name, "D_SOD-123");
        assert_eq!(synth, "D1");

        let clean_opts = PcbCleanOptions::default();
        let (cleaned, clean_rep) = clean_footprint_doc_layers_source(src, &clean_opts).unwrap();
        assert_eq!(clean_rep.footprint_graphics_removed, 2); // fp_line on F.Fab + ${REFERENCE} fp_text
        assert_eq!(clean_rep.value_fields_hidden, 1);
        assert!(cleaned.contains("F.SilkS"));
        assert!(!cleaned.contains("${REFERENCE}"));

        let opts = BakeFootprintVirtualLayersOptions::default();
        let (baked, bake_rep) =
            bake_virtual_layers_to_footprint_source(&cleaned, &view, &fp_name, &synth, &opts, None)
                .unwrap();
        assert!(bake_rep.collisions.is_empty());
        assert!(bake_rep.total_items_written() > 0);
        // Must still parse cleanly as a valid KiCad standalone footprint!
        let parsed = FootprintView::parse(&baked, FootprintLimits::default()).unwrap();
        assert_eq!(parsed.name().unwrap(), "D_SOD-123");
        let by_key: BTreeMap<_, _> = bake_rep
            .layers
            .iter()
            .map(|l| (l.virtual_key.as_str(), l.items_written))
            .collect();
        assert!(*by_key.get("ASSEMBLY_OUTLINES_TOP").unwrap_or(&0) > 0);
        assert!(*by_key.get("PIN1_TOP").unwrap_or(&0) > 0);
        assert!(*by_key.get("DIODES_TOP").unwrap_or(&0) > 0);
    }

    #[test]
    fn infer_designator_guards_multipin_and_connectors() {
        let dsub = r#"(footprint "D-Sub_DB9"
	(version 20241229) (layer "F.Cu") (descr "9-pin D-Sub")
	(property "Reference" "REF**" (at 0 -2) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
	(pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "3" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu"))
)"#;
        let (_, _, ref_dsub) =
            build_footprint_fab_view(dsub, None, None, &BTreeMap::new()).unwrap();
        assert_eq!(ref_dsub, "J1");

        let r_arr = r#"(footprint "R_Array_4x0603"
	(version 20241229) (layer "F.Cu") (descr "4x resistor array")
	(property "Reference" "REF**" (at 0 -2) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
	(pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "3" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "4" smd rect (at 3 0) (size 0.5 0.5) (layers "F.Cu"))
)"#;
        let (_, _, ref_arr) =
            build_footprint_fab_view(r_arr, None, None, &BTreeMap::new()).unwrap();
        assert_eq!(ref_arr, "U1");

        let conn_tvs = r#"(footprint "Conn_01x02_Pin"
	(version 20241229) (layer "F.Cu") (descr "2-pin connector for TVS test")
	(property "Reference" "REF**" (at 0 -2) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
	(pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu"))
	(pad "2" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu"))
)"#;
        let (_, _, ref_conn) =
            build_footprint_fab_view(conn_tvs, None, None, &BTreeMap::new()).unwrap();
        assert_eq!(ref_conn, "J1");
    }
}
