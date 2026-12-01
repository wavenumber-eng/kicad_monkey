//! Full-parity passive orientation/symbol virtual layers:
//! `CAPACITORS_TOP/BOTTOM`, `INDUCTORS_TOP/BOTTOM`, `RESISTORS_TOP/BOTTOM`.
//!
//! Mirrors Python `kicad_monkey/fab/virtual/{_capacitors,_inductors,_resistors}.py`.

use crate::FabViewData;
use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabComponent, FabLand, FabLayerItems, FabStroke,
    LayerSide, Placement2D, StrokeKind, StrokePath, mm_to_nm,
};
use std::collections::HashMap;
use std::f64::consts::PI;

const MIN_LINE_WIDTH_NM: i64 = 35_000;
const MAX_LINE_WIDTH_NM: i64 = 180_000;

/// Exact 6-peak IEEE resistor zig-zag normalized to `u in [-0.5, +0.5]`, `v in [-0.12, +0.12]`.
const ZIGZAG_POINTS: [(f64, f64); 10] = [
    (-0.50, 0.00),
    (-0.30, 0.00),
    (-0.25, -0.12),
    (-0.15, 0.12),
    (-0.05, -0.12),
    (0.05, 0.12),
    (0.15, -0.12),
    (0.25, 0.12),
    (0.30, 0.00),
    (0.50, 0.00),
];

const MLCC_GUARD_TOKENS: [&str; 12] = [
    "mlcc", "ceramic", "cer", "x7r", "x5r", "x7s", "x6s", "c0g", "np0", "npo", "film", "mica",
];

const POLARIZED_CAP_KEYWORDS: [&str; 25] = [
    "tantalum",
    "tant",
    "electrolytic",
    "elec",
    "polymer",
    "supercap",
    "niobium",
    "polarized",
    "polarised",
    "alum",
    "aluminum",
    "aluminium",
    "cpol",
    "cap_pol",
    "oscon",
    "poscap",
    "eia-a",
    "eia-b",
    "eia-c",
    "eia-d",
    "eia-e",
    "case_a",
    "case_b",
    "case_c",
    "case_d",
];

/// Options for `CAPACITORS_TOP` / `CAPACITORS_BOTTOM` (matches Python `CapacitorLayerOptions`).
#[derive(Clone, Copy, Debug, Default)]
pub struct CapacitorOptions {
    /// When `false` (default), skip non-polarized MLCC/ceramic capacitors.
    pub include_non_polarized: bool,
}

/// Options for `INDUCTORS_TOP` / `INDUCTORS_BOTTOM` (matches Python `InductorLayerOptions`).
#[derive(Clone, Copy, Debug, Default)]
pub struct InductorOptions {
    /// When `false` (default), skip non-polarized inductors / ferrite beads.
    pub include_non_polarized: bool,
}

/// Classified capacitor polarity & pin split (reused by `PIN1_*` and `CAPACITORS_*`).
#[derive(Clone, Debug)]
pub struct ResolvedCapacitor {
    pub component_id: String,
    pub designator: String,
    pub positive_pins: Vec<String>,
    pub negative_pins: Vec<String>,
    pub polarized: bool,
}

/// Classified inductor polarity & pin split (reused by `PIN1_*` and `INDUCTORS_*`).
#[derive(Clone, Debug)]
pub struct ResolvedInductor {
    pub component_id: String,
    pub designator: String,
    pub polarity_pins: Vec<String>,
    pub other_pins: Vec<String>,
    pub polarized: bool,
}

struct InterPadFrame {
    mid: (f64, f64),
    ux: f64,
    uy: f64,
    vx: f64,
    vy: f64,
    span: f64,
}

impl InterPadFrame {
    fn pt(&self, u: f64, v: f64) -> CoordNm {
        let x = self.mid.0 + (u * self.ux + v * self.vx) * self.span;
        let y = self.mid.1 + (u * self.uy + v * self.vy) * self.span;
        CoordNm::new(x.round() as i64, y.round() as i64)
    }

    fn stroke_width(&self) -> i64 {
        ((self.span * 0.055).round() as i64).clamp(MIN_LINE_WIDTH_NM, MAX_LINE_WIDTH_NM)
    }
}

/// Classify a component as a capacitor and infer whether it is polarized.
#[must_use]
pub fn resolve_capacitor(comp: &FabComponent) -> Option<ResolvedCapacitor> {
    if !comp.fitted || comp.board_only {
        return None;
    }
    let prefix = designator_prefix(&comp.designator);
    let type_param = param_ci(comp, "CAPACITOR_TYPE");
    if let Some(tp) = type_param
        && is_suppress_token(tp)
    {
        return None;
    }
    if prefix != "C" && type_param.is_none() {
        return None;
    }
    if comp.pins.len() < 2 {
        return None;
    }
    let blob = text_blob(comp);
    let pos_param = param_ci(comp, "POSITIVE_PAD").filter(|p| !is_suppress_token(p));
    let neg_param = param_ci(comp, "NEGATIVE_PAD").filter(|p| !is_suppress_token(p));

    let explicit_polarized = type_param.and_then(parse_polarized_token);
    let has_pos_neg_param = pos_param.is_some() || neg_param.is_some();
    let has_pos_pin_tok = comp.pins.iter().any(|p| is_pos_pin_token(p));
    let has_neg_pin_tok = comp.pins.iter().any(|p| is_neg_pin_token(p));
    let has_mlcc_guard = MLCC_GUARD_TOKENS.iter().any(|t| has_word(&blob, t));
    let has_pol_kw = POLARIZED_CAP_KEYWORDS.iter().any(|t| has_word(&blob, t));

    let polarized = if let Some(pol) = explicit_polarized {
        pol
    } else if has_pos_neg_param || (has_pos_pin_tok && has_neg_pin_tok) {
        true
    } else if has_mlcc_guard {
        false
    } else {
        has_pol_kw
    };

    let (positive_pins, negative_pins) = split_polarity_pins(comp, pos_param, neg_param, "1");
    if positive_pins.is_empty() || negative_pins.is_empty() {
        return None;
    }
    Some(ResolvedCapacitor {
        component_id: comp.id.clone(),
        designator: comp.designator.clone(),
        positive_pins,
        negative_pins,
        polarized,
    })
}

/// Classify a component as an inductor and infer whether it has a declared polarity/start pad.
#[must_use]
pub fn resolve_inductor(comp: &FabComponent) -> Option<ResolvedInductor> {
    if !comp.fitted || comp.board_only || comp.pins.len() < 2 {
        return None;
    }
    let prefix = designator_prefix(&comp.designator);
    let type_param = param_ci(comp, "INDUCTOR_TYPE");
    if let Some(tp) = type_param
        && is_suppress_token(tp)
    {
        return None;
    }
    if !matches!(prefix.as_str(), "L" | "FB" | "IND") && type_param.is_none() {
        return None;
    }
    let raw_pol = param_ci(comp, "INDUCTOR_POLARITY_PAD").or_else(|| param_ci(comp, "PIN1_PAD"));
    let suppressed_pol = raw_pol.is_some_and(is_suppress_token);
    let pol_param = raw_pol.filter(|p| !is_suppress_token(p));
    let polarized = if suppressed_pol {
        false
    } else {
        type_param
            .and_then(parse_polarized_token)
            .unwrap_or_else(|| pol_param.is_some())
    };
    let start_pin = pol_param.unwrap_or("1");
    let (polarity_pins, other_pins) = split_polarity_pins(comp, Some(start_pin), None, "1");
    if polarity_pins.is_empty() || other_pins.is_empty() {
        return None;
    }
    Some(ResolvedInductor {
        component_id: comp.id.clone(),
        designator: comp.designator.clone(),
        polarity_pins,
        other_pins,
        polarized,
    })
}

/// Synthesize `CAPACITORS_TOP` or `CAPACITORS_BOTTOM` schematic symbols (polarized-only default).
#[must_use]
pub fn build_capacitors_layer(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    build_capacitors_layer_with_options(view, side, CapacitorOptions::default())
}

/// Synthesize `CAPACITORS_TOP` or `CAPACITORS_BOTTOM` with explicit options.
#[must_use]
pub fn build_capacitors_layer_with_options(
    view: &FabViewData,
    side: LayerSide,
    opts: CapacitorOptions,
) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let pads = pad_centers_by_comp(view, side);
    for comp in &view.components {
        if comp.side != side {
            continue;
        }
        let Some(cap) = resolve_capacitor(comp) else {
            continue;
        };
        if !opts.include_non_polarized && !cap.polarized {
            continue;
        }
        let Some(frame) = frame_for_groups(&pads, &comp.id, &cap.positive_pins, &cap.negative_pins)
        else {
            continue;
        };
        let w = frame.stroke_width();
        // Leads from pad centers to plates
        push_line(
            &mut out,
            frame.pt(-0.50, 0.0),
            frame.pt(-0.08, 0.0),
            w,
            &comp.id,
        );
        push_line(
            &mut out,
            frame.pt(0.08, 0.0),
            frame.pt(0.50, 0.0),
            w,
            &comp.id,
        );
        // Flat anode plate
        push_line(
            &mut out,
            frame.pt(-0.08, -0.22),
            frame.pt(-0.08, 0.22),
            w,
            &comp.id,
        );
        if cap.polarized {
            // Curved +/-29 deg cathode plate + off-axis '+' sign
            let steps = 8;
            let mut prev = None;
            for i in 0..=steps {
                let t = -1.0 + 2.0 * (i as f64 / steps as f64);
                let ang = t * (29.0_f64.to_radians());
                let u = 0.08 + 0.06 * (1.0 - ang.cos()) / (1.0 - 29.0_f64.to_radians().cos());
                let v = 0.22 * (ang.sin() / 29.0_f64.to_radians().sin());
                let pt = frame.pt(u, v);
                if let Some(p0) = prev {
                    push_line(&mut out, p0, pt, w, &comp.id);
                }
                prev = Some(pt);
            }
            push_line(
                &mut out,
                frame.pt(-0.26, 0.14),
                frame.pt(-0.14, 0.14),
                w,
                &comp.id,
            );
            push_line(
                &mut out,
                frame.pt(-0.20, 0.08),
                frame.pt(-0.20, 0.20),
                w,
                &comp.id,
            );
        } else {
            push_line(
                &mut out,
                frame.pt(0.08, -0.22),
                frame.pt(0.08, 0.22),
                w,
                &comp.id,
            );
        }
    }
    out
}

/// Synthesize `INDUCTORS_TOP` or `INDUCTORS_BOTTOM` schematic coil symbols (polarized-only default).
#[must_use]
pub fn build_inductors_layer(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    build_inductors_layer_with_options(view, side, InductorOptions::default())
}

/// Synthesize `INDUCTORS_TOP` or `INDUCTORS_BOTTOM` with explicit options.
#[must_use]
pub fn build_inductors_layer_with_options(
    view: &FabViewData,
    side: LayerSide,
    opts: InductorOptions,
) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let pads = pad_centers_by_comp(view, side);
    for comp in &view.components {
        if comp.side != side {
            continue;
        }
        let Some(ind) = resolve_inductor(comp) else {
            continue;
        };
        if !opts.include_non_polarized && !ind.polarized {
            continue;
        }
        let Some(frame) = frame_for_groups(&pads, &comp.id, &ind.polarity_pins, &ind.other_pins)
        else {
            continue;
        };
        let w = frame.stroke_width();
        let bulge = inductor_bulge_sign(&frame, side);
        push_line(
            &mut out,
            frame.pt(-0.50, 0.0),
            frame.pt(-0.32, 0.0),
            w,
            &comp.id,
        );
        push_line(
            &mut out,
            frame.pt(0.32, 0.0),
            frame.pt(0.50, 0.0),
            w,
            &comp.id,
        );
        // 4 semicircular coil humps across u in [-0.32, +0.32]
        let humps = 4;
        let r = 0.64 / (2.0 * humps as f64);
        let segs = 6;
        for h in 0..humps {
            let cu = -0.32 + (2.0 * h as f64 + 1.0) * r;
            let mut prev = None;
            for s in 0..=segs {
                let ang = PI * (1.0 - s as f64 / segs as f64);
                let pt = frame.pt(cu + r * ang.cos(), bulge * r * ang.sin());
                if let Some(p0) = prev {
                    push_line(&mut out, p0, pt, w, &comp.id);
                }
                prev = Some(pt);
            }
        }
        if ind.polarized {
            let dot_r = ((frame.span * 0.055).round() as i64).clamp(mm_to_nm(0.06), mm_to_nm(0.25));
            let dot_pt = frame.pt(-0.32, bulge * r * 1.45);
            out.areas.push(FabArea {
                kind: AreaKind::Virtual,
                shape: AreaShape::Disk { radius: dot_r },
                placement: Placement2D::translate(dot_pt.x, dot_pt.y),
                net: None,
                component: Some(comp.id.clone()),
                source: None,
            });
        }
    }
    out
}

/// Choose coil hump bulge sign matching Python `_inductors.py::_inductor_bulge_normal`.
fn inductor_bulge_sign(frame: &InterPadFrame, side: LayerSide) -> f64 {
    let mut sign = if frame.vy < -1.0e-6 || (frame.vy.abs() <= 1.0e-6 && frame.vx < 0.0) {
        -1.0
    } else {
        1.0
    };
    if side == LayerSide::Bottom && frame.vy.abs() <= 1.0e-6 {
        sign = -sign;
    }
    sign
}

/// Synthesize `RESISTORS_TOP` or `RESISTORS_BOTTOM` IEEE zig-zag (or IEC box) schematic symbols.
#[must_use]
pub fn build_resistors_layer(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let pads = pad_centers_by_comp(view, side);
    for comp in &view.components {
        if comp.side != side || !comp.fitted || comp.board_only || comp.pins.len() != 2 {
            continue;
        }
        let style_param = param_ci(comp, "RESISTOR_STYLE");
        if let Some(st) = style_param
            && is_suppress_token(st)
        {
            continue;
        }
        if designator_prefix(&comp.designator) != "R" && style_param.is_none() {
            continue;
        }
        let p0 = [comp.pins[0].clone()];
        let p1 = [comp.pins[1].clone()];
        let Some(frame) = frame_for_groups(&pads, &comp.id, &p0, &p1) else {
            continue;
        };
        let w = frame.stroke_width();
        if style_param
            .is_some_and(|s| s.eq_ignore_ascii_case("box") || s.eq_ignore_ascii_case("iec"))
        {
            push_line(
                &mut out,
                frame.pt(-0.50, 0.0),
                frame.pt(-0.30, 0.0),
                w,
                &comp.id,
            );
            push_line(
                &mut out,
                frame.pt(0.30, 0.0),
                frame.pt(0.50, 0.0),
                w,
                &comp.id,
            );
            let rect = [
                frame.pt(-0.30, -0.11),
                frame.pt(0.30, -0.11),
                frame.pt(0.30, 0.11),
                frame.pt(-0.30, 0.11),
                frame.pt(-0.30, -0.11),
            ];
            for pair in rect.windows(2) {
                push_line(&mut out, pair[0], pair[1], w, &comp.id);
            }
        } else {
            let pts: Vec<CoordNm> = ZIGZAG_POINTS.iter().map(|&(u, v)| frame.pt(u, v)).collect();
            for pair in pts.windows(2) {
                push_line(&mut out, pair[0], pair[1], w, &comp.id);
            }
        }
    }
    out
}

fn push_line(out: &mut FabLayerItems, start: CoordNm, end: CoordNm, width: i64, comp_id: &str) {
    if start == end {
        return;
    }
    out.strokes.push(FabStroke {
        kind: StrokeKind::Virtual,
        path: StrokePath::Line { start, end },
        width,
        net: None,
        component: Some(comp_id.to_owned()),
        source: None,
    });
}

fn pad_centers_by_comp(
    view: &FabViewData,
    side: LayerSide,
) -> HashMap<&str, HashMap<String, Vec<CoordNm>>> {
    let layer_key = if side == LayerSide::Bottom {
        "BOTTOM"
    } else {
        "TOP"
    };
    let mut map: HashMap<&str, HashMap<String, Vec<CoordNm>>> = HashMap::new();
    if let Some(items) = view.layers_items.get(layer_key) {
        for land in &items.lands {
            let (Some(cid), Some(pin)) = (land.component.as_deref(), land.pin.as_deref()) else {
                continue;
            };
            map.entry(cid)
                .or_default()
                .entry(pin.trim().to_ascii_uppercase())
                .or_default()
                .push(CoordNm::new(land.placement.tx, land.placement.ty));
        }
    }
    map
}

fn frame_for_groups(
    pads: &HashMap<&str, HashMap<String, Vec<CoordNm>>>,
    comp_id: &str,
    group_a: &[String],
    group_b: &[String],
) -> Option<InterPadFrame> {
    let by_pin = pads.get(comp_id)?;
    let ca = group_centroid(by_pin, group_a)?;
    let cb = group_centroid(by_pin, group_b)?;
    let dx = cb.0 - ca.0;
    let dy = cb.1 - ca.1;
    let span = dx.hypot(dy);
    if span < 50_000.0 {
        return None;
    }
    let ux = dx / span;
    let uy = dy / span;
    Some(InterPadFrame {
        mid: (0.5 * (ca.0 + cb.0), 0.5 * (ca.1 + cb.1)),
        ux,
        uy,
        vx: -uy,
        vy: ux,
        span,
    })
}

fn group_centroid(by_pin: &HashMap<String, Vec<CoordNm>>, pins: &[String]) -> Option<(f64, f64)> {
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut n = 0usize;
    for pin in pins {
        if let Some(pts) = by_pin.get(&pin.trim().to_ascii_uppercase()) {
            for pt in pts {
                sx += pt.x as f64;
                sy += pt.y as f64;
                n += 1;
            }
        }
    }
    (n > 0).then(|| (sx / n as f64, sy / n as f64))
}

pub(crate) fn match_pin_list_ci(pins: &[String], raw_list: &str) -> Vec<String> {
    let targets: Vec<&str> = raw_list
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    pins.iter()
        .filter(|p| targets.iter().any(|t| p.eq_ignore_ascii_case(t)))
        .cloned()
        .collect()
}

fn exclude_pins_ci(pins: &[String], excluded: &[String]) -> Vec<String> {
    pins.iter()
        .filter(|p| !excluded.iter().any(|e| e.eq_ignore_ascii_case(p)))
        .cloned()
        .collect()
}

fn split_polarity_pins(
    comp: &FabComponent,
    pos_param: Option<&str>,
    neg_param: Option<&str>,
    default_pos: &str,
) -> (Vec<String>, Vec<String>) {
    let mut pos = pos_param
        .map(|pp| match_pin_list_ci(&comp.pins, pp))
        .unwrap_or_default();
    let mut neg = neg_param
        .map(|np| match_pin_list_ci(&comp.pins, np))
        .unwrap_or_default();
    if pos.is_empty() && neg.is_empty() {
        pos = comp
            .pins
            .iter()
            .filter(|p| is_pos_pin_token(p))
            .cloned()
            .collect();
        neg = comp
            .pins
            .iter()
            .filter(|p| is_neg_pin_token(p))
            .cloned()
            .collect();
    }
    let unique_count = {
        let mut uniq: Vec<String> = comp
            .pins
            .iter()
            .map(|p| p.trim().to_ascii_uppercase())
            .filter(|p| !p.is_empty())
            .collect();
        uniq.sort();
        uniq.dedup();
        uniq.len()
    };
    if pos.is_empty() && neg.is_empty() {
        pos = match_pin_list_ci(&comp.pins, default_pos);
        neg = exclude_pins_ci(&comp.pins, &pos);
    } else if pos.is_empty() && unique_count == 2 {
        pos = exclude_pins_ci(&comp.pins, &neg);
    } else if neg.is_empty() && unique_count == 2 {
        neg = exclude_pins_ci(&comp.pins, &pos);
    }
    (pos, neg)
}

pub(crate) fn designator_prefix(designator: &str) -> String {
    designator
        .trim()
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_ascii_uppercase()
}

pub(crate) fn param_ci<'a>(comp: &'a FabComponent, key: &str) -> Option<&'a str> {
    comp.parameters
        .iter()
        .find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.trim().is_empty())
        .map(|(_, v)| v.trim())
}

fn text_blob(comp: &FabComponent) -> String {
    format!("{} {} {}", comp.value, comp.footprint, comp.description).to_ascii_lowercase()
}

fn has_word(blob: &str, token: &str) -> bool {
    blob.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == token)
}

fn parse_polarized_token(raw: &str) -> Option<bool> {
    let tok = raw.trim().to_ascii_lowercase();
    if matches!(
        tok.as_str(),
        "polarized"
            | "polarised"
            | "pol"
            | "tantalum"
            | "tant"
            | "electrolytic"
            | "elec"
            | "polymer"
            | "supercap"
            | "niobium"
            | "coupled"
            | "dot"
            | "start"
    ) {
        Some(true)
    } else if matches!(
        tok.as_str(),
        "non_polarized"
            | "non-polarized"
            | "nonpolarized"
            | "unpolarized"
            | "np"
            | "bipolar"
            | "mlcc"
            | "ceramic"
            | "film"
            | "mica"
            | "standard"
            | "normal"
    ) {
        Some(false)
    } else {
        None
    }
}

fn is_pos_pin_token(pin: &str) -> bool {
    matches!(
        pin.trim().to_ascii_uppercase().as_str(),
        "+" | "POS" | "POSITIVE" | "A" | "ANODE"
    )
}

fn is_neg_pin_token(pin: &str) -> bool {
    matches!(
        pin.trim().to_ascii_uppercase().as_str(),
        "-" | "NEG" | "NEGATIVE" | "K" | "CATHODE"
    )
}

pub(crate) fn is_suppress_token(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "none" | "false" | "off" | "no" | "0" | "disable" | "disabled"
    )
}

pub(crate) fn pad_min_dim_nm(land: &FabLand) -> i64 {
    match &land.shape {
        AreaShape::Disk { radius } => radius * 2,
        AreaShape::Rect { width, height }
        | AreaShape::RoundedRect { width, height, .. }
        | AreaShape::ChamferedRect { width, height, .. }
        | AreaShape::Trapezoid { width, height, .. } => (*width).min(*height),
        AreaShape::Capsule { width, .. } => *width,
        AreaShape::Region { outer, .. } => outer
            .bounds()
            .map_or(600_000, |b| (b[2] - b[0]).min(b[3] - b[1])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_polarized_caps_and_inductors_are_skipped_by_default() {
        let pcb = r#"(kicad_pcb (version 20240108) (generator pcbnew)
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 20 20) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (footprint "Capacitor_SMD:C_0603" (layer "F.Cu") (at 5 10)
            (property "Reference" "C1" (at 0 0) (layer "F.SilkS"))
            (property "Value" "100nF X7R" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
            (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
          (footprint "Inductor_SMD:L_0603" (layer "F.Cu") (at 12 10)
            (property "Reference" "L1" (at 0 0) (layer "F.SilkS"))
            (property "Value" "1uH" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
            (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))))"#;
        let view = FabViewData::from_pcb_source(pcb, "passives_demo").unwrap();
        assert!(build_capacitors_layer(&view, LayerSide::Top).is_empty());
        assert!(build_inductors_layer(&view, LayerSide::Top).is_empty());
        assert!(
            !build_capacitors_layer_with_options(
                &view,
                LayerSide::Top,
                CapacitorOptions {
                    include_non_polarized: true,
                },
            )
            .is_empty()
        );
        assert!(
            !build_inductors_layer_with_options(
                &view,
                LayerSide::Top,
                InductorOptions {
                    include_non_polarized: true,
                },
            )
            .is_empty()
        );
    }
}
