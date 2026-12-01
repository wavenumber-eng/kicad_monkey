//! Full-parity Pin 1 & Polarity virtual layer (`PIN1_TOP`, `PIN1_BOTTOM`).
//!
//! Matches `acr`, `pcbe` (`virtual_layers/pin1.rs`), and Python `_pin1.py`:
//! 1. Explicit `POSITIVE_PAD` / `NEGATIVE_PAD` -> `+` / `-` pad-bounded labels.
//! 2. Explicit `PIN1_PAD` parameter -> Pin 1 marker (or suppresses if `NONE`/`OFF`/`FALSE`).
//! 3. Polarized inductors -> Pin 1 marker on winding-start pad.
//! 4. Resolved diodes (`diode_ak_labels = true`) -> `A` / `K` pad-bounded stroke labels.
//! 5. Polarized capacitors (`cap_polarity_labels = true`) -> `+` / `-` pad-bounded labels.
//! 6. Generic multi-pin ICs / connectors / BGAs (excluding `R`/`C`/`L` and 2-pin `X`/`Y`) ->
//!    exact `"1"` -> `"A1"` -> smallest BGA/LGA grid pad -> smart marker sizing.

use crate::FabViewData;
use crate::diodes::{DiodeOptions, ResolvedDiode, resolve_diodes};
use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabComponent, FabLand, FabLayerItems, FabStroke,
    LayerSide, Placement2D, StrokeKind, StrokePath, mm_to_nm,
};
use crate::passives::{
    designator_prefix, is_suppress_token, match_pin_list_ci, pad_min_dim_nm, param_ci,
    resolve_capacitor, resolve_inductor,
};
use crate::view::text::realize_stroke_label;
use std::collections::{HashMap, HashSet};

const MIN_DOT_FLOOR_NM: i64 = 10_000;
const MIN_LABEL_HEIGHT_MM: f64 = 0.08;
const MAX_LABEL_HEIGHT_MM: f64 = 2.00;
const LABEL_FILL_RATIO: f64 = 0.62;

/// Per-component override for `PIN1_TOP` / `PIN1_BOTTOM`.
#[derive(Clone, Debug, Default)]
pub struct Pin1Override {
    pub enabled: Option<bool>,
    pub pad: Option<String>,
}

/// Semantic role of one emitted Pin 1 / polarity marker (used for SVG DOM attributes).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pin1Role {
    Dot,
    GridPad,
    DiodeA,
    DiodeK,
    PolarityPos,
    PolarityNeg,
}

/// Structured Pin 1 marker with its lowered `FabLayerItems` geometry.
#[derive(Clone, Debug)]
pub struct Pin1Marker {
    pub component_id: String,
    pub designator: String,
    pub pin: String,
    pub role: Pin1Role,
    pub dot_diameter_mm: Option<f64>,
    pub items: FabLayerItems,
}

/// Orientation policy for pad-bounded Pin 1 / polarity text labels (`A`/`K`, `+`/`-`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PadLabelOrientation {
    /// Align oblique components/pads along their upright angle in `(-90°, +90]`; keep orthogonal parts upright.
    #[default]
    Pad,
    /// Keep polarity labels horizontal (`0°`).
    Orthogonal,
    /// Keep all pad labels upright (`0°`).
    Upright,
}

/// Configuration for `PIN1_TOP` / `PIN1_BOTTOM` synthesis.
#[derive(Clone, Debug)]
pub struct Pin1Options {
    pub diode_ak_labels: bool,
    pub cap_polarity_labels: bool,
    pub inductor_polarity_markers: bool,
    pub exclude_single_pin: bool,
    pub exclude_prefixes: Vec<String>,
    pub exclude_two_pin_prefixes: Vec<String>,
    pub grid_pad_fill: bool,
    pub fixed_dot_diameter_mm: Option<f64>,
    pub min_dot_diameter_mm: f64,
    pub max_dot_diameter_mm: f64,
    pub label_orientation: PadLabelOrientation,
    pub diode_options: DiodeOptions,
    /// Per-component overrides keyed by uppercase designator.
    pub overrides: HashMap<String, Pin1Override>,
}

impl Default for Pin1Options {
    fn default() -> Self {
        Self {
            diode_ak_labels: true,
            cap_polarity_labels: true,
            inductor_polarity_markers: true,
            exclude_single_pin: true,
            exclude_prefixes: vec![
                "R".to_owned(),
                "C".to_owned(),
                "L".to_owned(),
                "F".to_owned(),
                "FB".to_owned(),
                "FU".to_owned(),
                "SW".to_owned(),
            ],
            exclude_two_pin_prefixes: vec!["X".to_owned(), "Y".to_owned()],
            grid_pad_fill: true,
            fixed_dot_diameter_mm: None,
            min_dot_diameter_mm: 0.40,
            max_dot_diameter_mm: 0.90,
            label_orientation: PadLabelOrientation::Pad,
            diode_options: DiodeOptions::default(),
            overrides: HashMap::new(),
        }
    }
}

/// Build structured Pin 1 / polarity markers for `side`.
#[must_use]
pub fn build_pin1_markers(
    view: &FabViewData,
    side: LayerSide,
    opts: &Pin1Options,
) -> Vec<Pin1Marker> {
    let layer_key = if side == LayerSide::Bottom {
        "BOTTOM"
    } else {
        "TOP"
    };
    let Some(layer_items) = view.layers_items.get(layer_key) else {
        return Vec::new();
    };
    let mirrored = side == LayerSide::Bottom;
    let lands_by_comp = index_lands(layer_items);
    let holes_by_comp = index_holes(view);
    let diodes_by_comp: HashMap<String, ResolvedDiode> = if opts.diode_ak_labels {
        resolve_diodes(view, side, &opts.diode_options)
            .into_iter()
            .map(|d| (d.component_id.clone(), d))
            .collect()
    } else {
        HashMap::new()
    };

    let mut markers = Vec::new();
    for comp in &view.components {
        if comp.side != side || !comp.fitted || comp.board_only {
            continue;
        }
        let Some(comp_lands) = lands_by_comp.get(comp.id.as_str()) else {
            continue;
        };
        let comp_holes = holes_by_comp.get(comp.id.as_str());
        emit_component_pin1(
            comp,
            comp_lands,
            comp_holes,
            diodes_by_comp.get(&comp.id),
            mirrored,
            opts,
            &mut markers,
        );
    }
    markers
}

/// Synthesize flat `FabLayerItems` for `PIN1_TOP` / `PIN1_BOTTOM` (used by Gerbers & bake).
#[must_use]
pub fn build_pin1_layer(view: &FabViewData, side: LayerSide, opts: &Pin1Options) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    for marker in build_pin1_markers(view, side, opts) {
        out.lands.extend(marker.items.lands);
        out.strokes.extend(marker.items.strokes);
        out.areas.extend(marker.items.areas);
    }
    out
}

fn emit_explicit_polarity_params(
    comp: &FabComponent,
    lands: &HashMap<String, Vec<&FabLand>>,
    mirrored: bool,
    opts: &Pin1Options,
    out: &mut Vec<Pin1Marker>,
) -> bool {
    let pos_val = param_ci(comp, "POSITIVE_PAD").filter(|p| !is_suppress_token(p));
    let neg_val = param_ci(comp, "NEGATIVE_PAD").filter(|n| !is_suppress_token(n));
    if pos_val.is_none() && neg_val.is_none() {
        return false;
    }
    let mut pos_pins = pos_val
        .map(|p| match_pin_list_ci(&comp.pins, p))
        .unwrap_or_default();
    let mut neg_pins = neg_val
        .map(|n| match_pin_list_ci(&comp.pins, n))
        .unwrap_or_default();
    if comp.pins.len() == 2 {
        if pos_pins.is_empty() && !neg_pins.is_empty() {
            pos_pins = comp
                .pins
                .iter()
                .filter(|p| !neg_pins.iter().any(|n| n.eq_ignore_ascii_case(p)))
                .cloned()
                .collect();
        } else if neg_pins.is_empty() && !pos_pins.is_empty() {
            neg_pins = comp
                .pins
                .iter()
                .filter(|p| !pos_pins.iter().any(|pp| pp.eq_ignore_ascii_case(p)))
                .cloned()
                .collect();
        }
    }
    for p in &pos_pins {
        emit_pad_label_marker(
            comp,
            lands,
            p,
            "+",
            Pin1Role::PolarityPos,
            mirrored,
            opts.label_orientation,
            out,
        );
    }
    for n in &neg_pins {
        emit_pad_label_marker(
            comp,
            lands,
            n,
            "-",
            Pin1Role::PolarityNeg,
            mirrored,
            opts.label_orientation,
            out,
        );
    }
    true
}

fn emit_component_pin1(
    comp: &FabComponent,
    lands: &HashMap<String, Vec<&FabLand>>,
    holes: Option<&HashMap<String, i64>>,
    diode: Option<&ResolvedDiode>,
    mirrored: bool,
    opts: &Pin1Options,
    out: &mut Vec<Pin1Marker>,
) {
    let override_entry = opts
        .overrides
        .get(&comp.designator.trim().to_ascii_uppercase())
        .or_else(|| opts.overrides.get(comp.designator.trim()));
    if override_entry.is_some_and(|ov| ov.enabled == Some(false)) {
        return;
    }
    if let Some(ov_pad) = override_entry.and_then(|ov| ov.pad.as_deref()) {
        if !is_suppress_token(ov_pad) {
            emit_dot_or_pad_marker(comp, lands, holes, ov_pad, opts, out);
        }
        return;
    }
    let explicit_opt_in = override_entry.is_some_and(|ov| ov.enabled == Some(true));

    // Stage 2.1: Explicit POSITIVE_PAD / NEGATIVE_PAD
    if emit_explicit_polarity_params(comp, lands, mirrored, opts, out) {
        return;
    }

    // Stage 2.2a: Explicit PIN1_PAD parameter
    if let Some(p1) = param_ci(comp, "PIN1_PAD") {
        if !is_suppress_token(p1) {
            emit_dot_or_pad_marker(comp, lands, holes, p1, opts, out);
        }
        return;
    }

    // Stage 2.2b: Polarized inductor
    if opts.inductor_polarity_markers
        && let Some(ind) = resolve_inductor(comp)
        && ind.polarized
        && let Some(pin) = ind.polarity_pins.first()
    {
        emit_dot_or_pad_marker(comp, lands, holes, pin, opts, out);
        return;
    }

    // Stage 2.3: Diode A / K labels
    if let Some(d) = diode {
        for pin in &d.anode_pins {
            emit_pad_label_marker(
                comp,
                lands,
                pin,
                "A",
                Pin1Role::DiodeA,
                mirrored,
                opts.label_orientation,
                out,
            );
        }
        for pin in &d.cathode_pins {
            emit_pad_label_marker(
                comp,
                lands,
                pin,
                "K",
                Pin1Role::DiodeK,
                mirrored,
                opts.label_orientation,
                out,
            );
        }
        return;
    }

    // Stage 2.4: Polarized capacitor + / - labels
    if opts.cap_polarity_labels
        && let Some(cap) = resolve_capacitor(comp)
        && cap.polarized
    {
        for pin in &cap.positive_pins {
            emit_pad_label_marker(
                comp,
                lands,
                pin,
                "+",
                Pin1Role::PolarityPos,
                mirrored,
                opts.label_orientation,
                out,
            );
        }
        for pin in &cap.negative_pins {
            emit_pad_label_marker(
                comp,
                lands,
                pin,
                "-",
                Pin1Role::PolarityNeg,
                mirrored,
                opts.label_orientation,
                out,
            );
        }
        return;
    }

    // Stage 2.5: Generic multi-pin IC / connector / BGA
    emit_generic_pin1(comp, lands, holes, explicit_opt_in, opts, out);
}

fn emit_generic_pin1(
    comp: &FabComponent,
    lands: &HashMap<String, Vec<&FabLand>>,
    holes: Option<&HashMap<String, i64>>,
    explicit_opt_in: bool,
    opts: &Pin1Options,
    out: &mut Vec<Pin1Marker>,
) {
    let prefix = designator_prefix(&comp.designator);
    if !explicit_opt_in
        && opts
            .exclude_prefixes
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&prefix))
    {
        return;
    }
    if opts.exclude_single_pin && comp.pins.len() < 2 && !explicit_opt_in {
        return;
    }
    if !explicit_opt_in
        && comp.pins.len() == 2
        && opts
            .exclude_two_pin_prefixes
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&prefix))
    {
        return;
    }
    if let Some(pin) = choose_pin1_designator(&comp.pins, &prefix) {
        emit_dot_or_pad_marker(comp, lands, holes, &pin, opts, out);
    }
}

const PAD_ELONGATION_MIN_RATIO: f64 = 0.80;

fn upright_angle_deg(angle_deg: f64) -> f64 {
    let mut norm = (angle_deg + 90.0).rem_euclid(180.0) - 90.0;
    if (norm + 90.0).abs() <= 1e-6 {
        norm = 90.0;
    }
    if norm.abs() <= 1e-6 { 0.0 } else { norm }
}

fn nearly_square_primary_angle_deg(e0: f64, a0: f64, e1: f64, a1: f64) -> Option<f64> {
    let best = if (a0.abs() - a1.abs()).abs() <= 1e-3 {
        if (e0 - e1).abs() > 1.0 {
            if e0 >= e1 { a0 } else { a1 }
        } else if a0 >= a1 {
            a0
        } else {
            a1
        }
    } else if a0.abs() <= a1.abs() {
        a0
    } else {
        a1
    };
    (best.abs() > 1e-3).then_some(best)
}

fn component_oblique_angle_deg(comp: &FabComponent) -> Option<f64> {
    let norm = upright_angle_deg(comp.rotation_deg);
    if norm.abs() <= 1e-3 || (norm.abs() - 90.0).abs() <= 1e-3 {
        None
    } else {
        Some(norm)
    }
}

fn land_primary_angle_deg(land: &FabLand) -> Option<f64> {
    let ang = land.placement.angle_deg;
    match &land.shape {
        AreaShape::Disk { .. } | AreaShape::Region { .. } => None,
        AreaShape::Rect { width, height }
        | AreaShape::RoundedRect { width, height, .. }
        | AreaShape::ChamferedRect { width, height, .. }
        | AreaShape::Trapezoid { width, height, .. } => {
            let e0 = (*width).abs() as f64;
            let e1 = (*height).abs() as f64;
            let max_e = e0.max(e1);
            if max_e <= 1.0 {
                return None;
            }
            if e0.min(e1) / max_e >= PAD_ELONGATION_MIN_RATIO {
                let a0 = upright_angle_deg(ang);
                let a1 = upright_angle_deg(ang + 90.0);
                return nearly_square_primary_angle_deg(e0, a0, e1, a1);
            }
            Some(upright_angle_deg(if e0 >= e1 { ang } else { ang + 90.0 }))
        }
        AreaShape::Capsule { length, width } => {
            let span = (*length - *width).max(0) as f64;
            if span <= 1.0 {
                return None;
            }
            let r = (*width as f64) * 0.5;
            let a = upright_angle_deg(ang);
            if span <= 0.5 * r && (a.abs() <= 1e-3 || (a.abs() - 90.0).abs() <= 1e-3) {
                None
            } else {
                Some(a)
            }
        }
    }
}

fn polarity_label_angle_deg(
    comp: &FabComponent,
    land: &FabLand,
    orientation: PadLabelOrientation,
) -> f64 {
    if orientation != PadLabelOrientation::Pad {
        return 0.0;
    }
    if let Some(comp_ang) = component_oblique_angle_deg(comp) {
        return comp_ang;
    }
    if let Some(pad_ang) = land_primary_angle_deg(land)
        && pad_ang.abs() > 1e-3
        && (pad_ang.abs() - 90.0).abs() > 1e-3
    {
        return pad_ang;
    }
    0.0
}

#[allow(
    clippy::too_many_arguments,
    reason = "pad-label marker helper takes explicit placement/orientation/output context"
)]
fn emit_pad_label_marker(
    comp: &FabComponent,
    lands: &HashMap<String, Vec<&FabLand>>,
    pin: &str,
    label: &str,
    role: Pin1Role,
    mirrored: bool,
    orientation: PadLabelOrientation,
    out: &mut Vec<Pin1Marker>,
) {
    let Some(pad_list) = lands.get(&pin.trim().to_ascii_uppercase()) else {
        return;
    };
    for land in pad_list {
        let min_dim_mm = pad_min_dim_nm(land) as f64 / 1e6;
        let raw_height_mm = min_dim_mm * LABEL_FILL_RATIO;
        if raw_height_mm < MIN_LABEL_HEIGHT_MM {
            continue;
        }
        let height_mm = raw_height_mm.min(MAX_LABEL_HEIGHT_MM);
        let center = CoordNm::new(land.placement.tx, land.placement.ty);
        let stroke_w = (height_mm * 0.16).clamp(0.03, 0.16);
        let angle_deg = polarity_label_angle_deg(comp, land, orientation);
        let (polylines, width_nm) = realize_stroke_label(
            label,
            center,
            height_mm,
            angle_deg,
            mirrored,
            Some(stroke_w),
        );
        let mut items = FabLayerItems::default();
        for pl in polylines {
            for pair in pl.windows(2) {
                items.strokes.push(FabStroke {
                    kind: StrokeKind::Virtual,
                    path: StrokePath::Line {
                        start: pair[0],
                        end: pair[1],
                    },
                    width: width_nm,
                    net: None,
                    component: Some(comp.id.clone()),
                    source: land.source.clone(),
                });
            }
        }
        if !items.is_empty() {
            out.push(Pin1Marker {
                component_id: comp.id.clone(),
                designator: comp.designator.clone(),
                pin: pin.to_owned(),
                role,
                dot_diameter_mm: None,
                items,
            });
        }
    }
}

fn emit_dot_or_pad_marker(
    comp: &FabComponent,
    lands: &HashMap<String, Vec<&FabLand>>,
    holes: Option<&HashMap<String, i64>>,
    pin: &str,
    opts: &Pin1Options,
    out: &mut Vec<Pin1Marker>,
) {
    let key = pin.trim().to_ascii_uppercase();
    let Some(pad_list) = lands.get(&key) else {
        return;
    };
    let min_r = mm_to_nm(opts.min_dot_diameter_mm / 2.0).max(MIN_DOT_FLOOR_NM);
    let max_r = mm_to_nm(opts.max_dot_diameter_mm / 2.0).max(min_r);
    let is_grid = is_grid_pad_designator(pin);

    for land in pad_list {
        let mut items = FabLayerItems::default();
        let hole_r = holes.and_then(|h| h.get(&key).copied()).map(|dia| dia / 2);
        let (role, dot_dia) = if hole_r.is_none() && is_grid && opts.grid_pad_fill {
            items.areas.push(FabArea {
                kind: AreaKind::Virtual,
                shape: land.shape.clone(),
                placement: land.placement,
                net: None,
                component: Some(comp.id.clone()),
                source: land.source.clone(),
            });
            (Pin1Role::GridPad, None)
        } else {
            let radius = if let Some(fixed_d) = opts.fixed_dot_diameter_mm {
                mm_to_nm(fixed_d / 2.0).max(MIN_DOT_FLOOR_NM)
            } else if let Some(hr) = hole_r {
                hr.max(min_r)
            } else {
                let scaled = ((pad_min_dim_nm(land) as f64) * 0.35).round() as i64;
                scaled.clamp(min_r, max_r)
            };
            items.areas.push(FabArea {
                kind: AreaKind::Virtual,
                shape: AreaShape::Disk { radius },
                placement: Placement2D::translate(land.placement.tx, land.placement.ty),
                net: None,
                component: Some(comp.id.clone()),
                source: land.source.clone(),
            });
            (Pin1Role::Dot, Some(radius as f64 * 2.0 / 1e6))
        };
        out.push(Pin1Marker {
            component_id: comp.id.clone(),
            designator: comp.designator.clone(),
            pin: pin.to_owned(),
            role,
            dot_diameter_mm: dot_dia,
            items,
        });
    }
}

fn choose_pin1_designator(pins: &[String], prefix: &str) -> Option<String> {
    if let Some(p) = pins.iter().find(|p| p.trim() == "1") {
        return Some(p.clone());
    }
    if let Some(p) = pins.iter().find(|p| p.trim().eq_ignore_ascii_case("A1")) {
        return Some(p.clone());
    }
    if matches!(prefix, "J" | "JP" | "P" | "CN" | "CON" | "HDR" | "USB") {
        return None;
    }
    let parsed: Vec<(String, u32, &str)> = pins
        .iter()
        .filter_map(|pin| {
            parse_grid_pin(pin).map(|(r, c)| (r.to_ascii_uppercase(), c, pin.as_str()))
        })
        .collect();
    let other_rows: HashSet<&str> = parsed
        .iter()
        .map(|(r, _, _)| r.as_str())
        .filter(|&r| r != "M")
        .collect();
    let mut best: Option<((u32, usize, String), &str)> = None;
    for (row, col, raw_pin) in &parsed {
        // Mechanical mounting pads M1/M2 are only BGA rows when >= 4 other letter rows exist.
        if row == "M" && other_rows.len() < 4 {
            continue;
        }
        let key = (*col, grid_row_index(row), raw_pin.to_ascii_uppercase());
        if best.as_ref().is_none_or(|(bk, _)| key < *bk) {
            best = Some((key, *raw_pin));
        }
    }
    best.map(|(_, p)| p.to_owned())
}

/// Return true if a pin designator uses BGA/LGA letter-number syntax (e.g. `A1`, `AA12`),
/// excluding mechanical/shield/mounting names.
#[must_use]
pub fn is_grid_pad_designator(pin: &str) -> bool {
    parse_grid_pin(pin).is_some()
}

fn parse_grid_pin(pin: &str) -> Option<(&str, u32)> {
    let trimmed = pin.trim();
    let split = trimmed.find(|c: char| !c.is_ascii_alphabetic())?;
    if split == 0 {
        return None;
    }
    let (letters, digits) = trimmed.split_at(split);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let upper = letters.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "MH" | "MP"
            | "MTG"
            | "MOUNT"
            | "SH"
            | "SHLD"
            | "SHIELD"
            | "ALIGN"
            | "LOC"
            | "PEG"
            | "TAB"
            | "CASE"
            | "CHAS"
            | "CHASSIS"
            | "GND"
            | "EP"
            | "EPAD"
            | "PAD"
            | "NC"
            | "TH"
    ) {
        return None;
    }
    let col: u32 = digits.parse().ok()?;
    Some((letters, col))
}

fn grid_row_index(row: &str) -> usize {
    let mut value = 0usize;
    for b in row.bytes() {
        let u = b.to_ascii_uppercase();
        if !u.is_ascii_uppercase() {
            return usize::MAX;
        }
        value = value
            .saturating_mul(26)
            .saturating_add((u - b'A' + 1) as usize);
    }
    value
}

fn index_lands(items: &FabLayerItems) -> HashMap<&str, HashMap<String, Vec<&FabLand>>> {
    let mut map: HashMap<&str, HashMap<String, Vec<&FabLand>>> = HashMap::new();
    for land in &items.lands {
        let (Some(cid), Some(pin)) = (land.component.as_deref(), land.pin.as_deref()) else {
            continue;
        };
        map.entry(cid)
            .or_default()
            .entry(pin.trim().to_ascii_uppercase())
            .or_default()
            .push(land);
    }
    map
}

fn index_holes(view: &FabViewData) -> HashMap<&str, HashMap<String, i64>> {
    let mut map: HashMap<&str, HashMap<String, i64>> = HashMap::new();
    for hole in &view.holes {
        let (Some(cid), Some(pin)) = (hole.component.as_deref(), hole.pin.as_deref()) else {
            continue;
        };
        let entry = map
            .entry(cid)
            .or_default()
            .entry(pin.trim().to_ascii_uppercase())
            .or_insert(0);
        *entry = (*entry).max(hole.diameter);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diode_emits_ak_labels_instead_of_dot_and_ic_emits_dot() {
        let pcb = r#"(kicad_pcb (version 20240108) (generator pcbnew)
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 20 20) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (footprint "Diode_SMD:D_SOD-123" (layer "F.Cu") (at 5 10)
            (property "Reference" "D1" (at 0 0) (layer "F.SilkS"))
            (property "Value" "1N4148" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -1.5 0) (size 1.0 1.2) (layers "F.Cu"))
            (pad "2" smd rect (at 1.5 0) (size 1.0 1.2) (layers "F.Cu")))
          (footprint "Package_SO:SOIC-8" (layer "F.Cu") (at 14 10)
            (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
            (property "Value" "LM358" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -2 -1) (size 1.0 0.6) (layers "F.Cu"))
            (pad "2" smd rect (at -2 1) (size 1.0 0.6) (layers "F.Cu"))))"#;
        let view = FabViewData::from_pcb_source(pcb, "pin1_demo").unwrap();
        let markers = build_pin1_markers(&view, LayerSide::Top, &Pin1Options::default());
        assert!(
            markers
                .iter()
                .any(|m| m.designator == "D1" && m.role == Pin1Role::DiodeA)
        );
        assert!(
            markers
                .iter()
                .any(|m| m.designator == "D1" && m.role == Pin1Role::DiodeK)
        );
        assert!(
            markers
                .iter()
                .any(|m| m.designator == "U1" && m.role == Pin1Role::Dot)
        );
    }

    #[test]
    fn bga_grid_sorts_column_first_and_guards_mechanical_m_row() {
        let depop = vec!["A2".to_owned(), "B1".to_owned(), "B2".to_owned()];
        assert_eq!(choose_pin1_designator(&depop, "U").as_deref(), Some("B1"));

        let mech = vec![
            "M1".to_owned(),
            "M2".to_owned(),
            "S1".to_owned(),
            "S2".to_owned(),
        ];
        assert_eq!(choose_pin1_designator(&mech, "U").as_deref(), Some("S1"));
    }

    #[test]
    fn oblique_diode_and_round_pad_cap_rotate_with_part_while_orthogonal_stays_upright() {
        let pcb = r#"(kicad_pcb (version 20240108) (generator pcbnew)
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 40 20) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (footprint "Diode_SMD:D_SMB" (layer "F.Cu") (at 10 10 45)
            (property "Reference" "D8" (at 0 0) (layer "F.SilkS"))
            (property "Value" "SMBJ100A" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -2.15 0 45) (size 2.5 2.3) (layers "F.Cu"))
            (pad "2" smd rect (at 2.15 0 225) (size 2.5 2.3) (layers "F.Cu")))
          (footprint "Capacitor_SMD:CP_Elec" (layer "F.Cu") (at 22 10 -90)
            (property "Reference" "C2" (at 0 0) (layer "F.SilkS"))
            (property "Value" "100uF" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -2 0 270) (size 3.0 1.4) (layers "F.Cu"))
            (pad "2" smd rect (at 2 0 270) (size 3.0 1.4) (layers "F.Cu")))
          (footprint "Capacitor_THT:CP_Radial_Elec" (layer "F.Cu") (at 32 10 30)
            (property "Reference" "C3" (at 0 0) (layer "F.SilkS"))
            (property "Value" "10uF" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole circle (at -1.5 0 30) (size 1.8 1.8) (drill 0.8) (layers "*.Cu"))
            (pad "2" thru_hole circle (at 1.5 0 30) (size 1.8 1.8) (drill 0.8) (layers "*.Cu"))))"#;
        let view = FabViewData::from_pcb_source(pcb, "oblique_pin1").unwrap();

        let longest_angle = |m: &Pin1Marker| -> f64 {
            let mut best_len = -1.0_f64;
            let mut best_ang = 0.0_f64;
            for s in &m.items.strokes {
                if let StrokePath::Line { start, end } = s.path {
                    let dx = (end.x - start.x) as f64;
                    let dy = (end.y - start.y) as f64;
                    let len = dx.hypot(dy);
                    if len > best_len {
                        best_len = len;
                        best_ang = dy.atan2(dx).to_degrees().rem_euclid(180.0);
                    }
                }
            }
            best_ang
        };

        // Default ("pad"): D8 K stem rotated +45 deg from vertical -> 135 deg; C2 '-' stays 0 deg; C3 '-' at 30 deg.
        let pad_markers = build_pin1_markers(&view, LayerSide::Top, &Pin1Options::default());
        let d8_k = pad_markers
            .iter()
            .find(|m| m.designator == "D8" && m.role == Pin1Role::DiodeK)
            .expect("D8 K marker");
        assert!(
            (longest_angle(d8_k) - 135.0).abs() < 2.0,
            "expected D8 K stem at ~135 deg, got {}",
            longest_angle(d8_k)
        );
        let c2_neg = pad_markers
            .iter()
            .find(|m| m.designator == "C2" && m.role == Pin1Role::PolarityNeg)
            .expect("C2 - marker");
        let c2_ang = longest_angle(c2_neg);
        assert!(
            c2_ang.abs() < 2.0 || (c2_ang - 180.0).abs() < 2.0,
            "expected orthogonal C2 '-' horizontal, got {c2_ang}"
        );
        let c3_neg = pad_markers
            .iter()
            .find(|m| m.designator == "C3" && m.role == Pin1Role::PolarityNeg)
            .expect("C3 - marker");
        assert!(
            (longest_angle(c3_neg) - 30.0).abs() < 2.0,
            "expected oblique round-pad C3 '-' at ~30 deg, got {}",
            longest_angle(c3_neg)
        );

        // Upright / Orthogonal: D8 K stem returns to 90 deg vertical; C3 '-' returns to 0 deg horizontal.
        for mode in [
            PadLabelOrientation::Upright,
            PadLabelOrientation::Orthogonal,
        ] {
            let opts = Pin1Options {
                label_orientation: mode,
                ..Pin1Options::default()
            };
            let ms = build_pin1_markers(&view, LayerSide::Top, &opts);
            let k = ms
                .iter()
                .find(|m| m.designator == "D8" && m.role == Pin1Role::DiodeK)
                .expect("D8 K");
            assert!(
                (longest_angle(k) - 90.0).abs() < 2.0,
                "mode {mode:?}: expected D8 K stem at 90 deg, got {}",
                longest_angle(k)
            );
            let neg = ms
                .iter()
                .find(|m| m.designator == "C3" && m.role == Pin1Role::PolarityNeg)
                .expect("C3 -");
            let ang = longest_angle(neg);
            assert!(
                ang.abs() < 2.0 || (ang - 180.0).abs() < 2.0,
                "mode {mode:?}: expected C3 '-' horizontal, got {ang}"
            );
        }
    }
}
