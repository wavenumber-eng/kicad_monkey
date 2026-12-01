//! Virtual diode orientation layers (`DIODES_TOP`, `DIODES_BOTTOM`).
//!
//! Full pure-Rust parity with Python's `kicad_monkey.fab.virtual._diodes`:
//!
//! Resolution precedence per fitted component on the requested side:
//! 1. Per-component config override (`DiodeOptions.overrides.<ref>`)
//! 2. Footprint parameters on `FabComponent.parameters`:
//!    - `CATHODE_PAD` (if present, skips auto-detection heuristics; value
//!      `"none"`/`"false"`/`"off"`/`"no"`/`"0"`/`"disable"`/`"disabled"` suppresses)
//!    - optional `ANODE_PAD`
//!    - optional `DIODE_TYPE` (`normal`, `led`, `schottky`, `zener`, `tvs`)
//!    - optional `DIODE_COLOR` (hex `#RRGGBB` or named color for SVG shading)
//!    - optional `DIODE_SYMBOL` visibility boolean
//! 3. Auto-detection heuristics (only when neither override nor `CATHODE_PAD` decided):
//!    - 2-terminal fitted part matching `designator_prefixes` (e.g. `D`, `LED`)
//!      or ASCII word-boundary `keywords` across designator, description, value,
//!      footprint, and parameters (blocked when prefix belongs to another passive
//!      family such as `C`/`L`/`R`)
//!    - Pad name polarity hints (`K`/`C`/`CATHODE`/`CAT`/`-` vs `A`/`ANODE`/`ANO`/`+`),
//!      falling back to `default_cathode_pad` (default `"2"`)
//!
//! Glyph geometry follows PCBE's `terminal_presentation_geometry.rs`:
//! axis shaft, filled triangle pointing anode -> cathode, subtype-specific
//! cathode bar (straight / Schottky S-hook / Zener & TVS angled wings), and
//! LED light-ray arrows.

use crate::FabViewData;
use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabComponent, FabLand, FabLayerItems, FabStroke,
    LayerSide, Placement2D, Ring2D, StrokeKind, StrokePath,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const SYMBOL_HALF_WIDTH_RATIO: f64 = 1.0 / 6.0;
const LINE_WIDTH_RATIO: f64 = 0.35;
const MIN_LINE_WIDTH_NM: f64 = 35_000.0;
const MIN_RAY_WIDTH_NM: f64 = 25_000.0;
const MIN_TRI_OUTLINE_NM: f64 = 40_000.0;
const MIN_SPAN_LEN_NM: f64 = 100_000.0;
const COINCIDENT_NM: f64 = 1.0;

const ANODE_TOKENS: &[&str] = &["A", "ANODE", "ANO", "+"];
const DEFAULT_CATHODE_TOKENS: &[&str] = &["K", "C", "CATHODE", "CAT", "-"];
const SUPPRESS_VALUES: &[&str] = &["none", "false", "off", "no", "0", "disable", "disabled"];
const TRUE_VIS_TOKENS: &[&str] = &[
    "1", "true", "yes", "on", "show", "include", "enable", "enabled",
];
const FALSE_VIS_TOKENS: &[&str] = &[
    "0", "false", "no", "off", "none", "hide", "exclude", "disable", "disabled",
];

const NAMED_COLORS: &[(&str, &str)] = &[
    ("red", "#E11D48"),
    ("green", "#16A34A"),
    ("emerald", "#10B981"),
    ("blue", "#2563EB"),
    ("yellow", "#EAB308"),
    ("amber", "#EA580C"),
    ("orange", "#F97316"),
    ("white", "#64748B"),
    ("warm white", "#D97706"),
    ("cool white", "#0EA5E9"),
    ("cyan", "#06B6D4"),
    ("teal", "#007C83"),
    ("purple", "#7C3AED"),
    ("violet", "#7C3AED"),
    ("magenta", "#DB2777"),
    ("pink", "#EC4899"),
    ("ir", "#7C2D12"),
    ("infrared", "#7C2D12"),
    ("uv", "#6D28D9"),
    ("ultraviolet", "#6D28D9"),
    ("black", "#111827"),
];

const LED_COLOR_INFERENCE_ORDER: &[&str] = &[
    "warm white",
    "cool white",
    "infrared",
    "ultraviolet",
    "emerald",
    "amber",
    "orange",
    "yellow",
    "green",
    "blue",
    "cyan",
    "purple",
    "violet",
    "magenta",
    "pink",
    "white",
    "red",
    "ir",
    "uv",
];

/// Canonical diode subtype.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiodeType {
    Normal,
    Led,
    Schottky,
    Zener,
    Tvs,
}

impl DiodeType {
    /// Default `(fill, stroke)` hex palette aligned with PCBE `autodoc_diode_palette.rs`.
    #[must_use]
    pub const fn default_palette(self) -> (&'static str, &'static str) {
        match self {
            Self::Normal => ("#E67E22", "#9C4A09"),
            Self::Schottky => ("#007C83", "#005A60"),
            Self::Zener => ("#C16B00", "#874B00"),
            Self::Tvs => ("#8E44AD", "#623075"),
            Self::Led => ("#74BC00", "#487400"),
        }
    }
}

/// SVG color rendering mode for virtual diode overlays.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiodeColorMode {
    #[default]
    Shaded,
    Monochrome,
}

/// Visibility mode for diode virtual layers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiodeVisibilityMode {
    #[default]
    All,
    Explicit,
}

/// Per-component diode polarity and style override.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiodeOverride {
    pub enabled: Option<bool>,
    pub cathode_pad: Option<String>,
    pub anode_pad: Option<String>,
    pub diode_type: Option<String>,
    pub color: Option<String>,
}

/// Configuration for `DIODES_TOP` and `DIODES_BOTTOM` detection and rendering.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiodeOptions {
    pub cathode_parameter: String,
    pub anode_parameter: String,
    pub type_parameter: String,
    pub color_parameter: String,
    pub visibility_parameter: String,
    pub positive_parameter: String,
    pub negative_parameter: String,
    pub default_cathode_pad: String,
    pub color_mode: DiodeColorMode,
    pub visibility_mode: DiodeVisibilityMode,
    pub designator_prefixes: Vec<String>,
    pub keywords: Vec<String>,
    pub cathode_pad_names: Vec<String>,
    pub other_family_prefixes: Vec<String>,
    pub overrides: BTreeMap<String, DiodeOverride>,
    pub excluded_designators: BTreeSet<String>,
}

impl Default for DiodeOptions {
    fn default() -> Self {
        Self {
            cathode_parameter: "CATHODE_PAD".to_owned(),
            anode_parameter: "ANODE_PAD".to_owned(),
            type_parameter: "DIODE_TYPE".to_owned(),
            color_parameter: "DIODE_COLOR".to_owned(),
            visibility_parameter: "DIODE_SYMBOL".to_owned(),
            positive_parameter: "POSITIVE_PAD".to_owned(),
            negative_parameter: "NEGATIVE_PAD".to_owned(),
            default_cathode_pad: "2".to_owned(),
            color_mode: DiodeColorMode::Shaded,
            visibility_mode: DiodeVisibilityMode::All,
            designator_prefixes: vec!["D".to_owned(), "LED".to_owned()],
            keywords: vec![
                "diode".to_owned(),
                "led".to_owned(),
                "schottky".to_owned(),
                "tvs".to_owned(),
                "zener".to_owned(),
                "1n".to_owned(),
            ],
            cathode_pad_names: DEFAULT_CATHODE_TOKENS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            other_family_prefixes: vec![
                "C".to_owned(),
                "L".to_owned(),
                "FB".to_owned(),
                "IND".to_owned(),
                "R".to_owned(),
            ],
            overrides: BTreeMap::new(),
            excluded_designators: BTreeSet::new(),
        }
    }
}

/// Resolved diode polarity, subtype, and shading palette for one component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDiode {
    pub component_id: String,
    pub designator: String,
    pub anode_pins: Vec<String>,
    pub cathode_pins: Vec<String>,
    pub diode_type: DiodeType,
    pub fill_color: String,
    pub stroke_color: String,
}

/// Semantic kind of one stroke inside a diode glyph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiodeStrokeKind {
    Shaft,
    Bar,
    LedRay,
}

/// One straight stroke segment in a diode glyph (`+Y` up, whole nm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiodeGlyphStroke {
    pub start: CoordNm,
    pub end: CoordNm,
    pub width_nm: i64,
    pub halo_width_nm: i64,
    pub kind: DiodeStrokeKind,
}

/// Complete styled vector geometry of one diode symbol (`+Y` up, whole nm).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiodeGlyph {
    pub component_id: String,
    pub designator: String,
    pub diode_type: DiodeType,
    pub fill_color: String,
    pub stroke_color: String,
    pub triangle: [CoordNm; 3],
    pub triangle_halo_width_nm: i64,
    pub triangle_outline_width_nm: i64,
    pub strokes: Vec<DiodeGlyphStroke>,
}

/// Resolve all visible diode components on `side`.
#[must_use]
pub fn resolve_diodes(
    view: &FabViewData,
    side: LayerSide,
    options: &DiodeOptions,
) -> Vec<ResolvedDiode> {
    let prefixes = upper_set(&options.designator_prefixes);
    let other_prefixes = upper_set(&options.other_family_prefixes);
    let overrides_folded = fold_overrides(&options.overrides);
    let excluded_folded = fold_set(&options.excluded_designators);

    let mut out = Vec::new();
    for comp in &view.components {
        if comp.side != side || !is_fitted(comp, &excluded_folded) {
            continue;
        }
        let ov = lookup_override(&overrides_folded, &comp.designator);
        let Some(resolved) = resolve_diode_component(comp, options, ov, &prefixes, &other_prefixes)
        else {
            continue;
        };
        if !resolve_visibility(comp, options, ov) {
            continue;
        }
        out.push(resolved);
    }
    out
}

/// Build full styled diode glyphs on `side` for SVG or Gerber lowering.
#[must_use]
pub fn build_diode_glyphs(
    view: &FabViewData,
    side: LayerSide,
    options: &DiodeOptions,
) -> Vec<DiodeGlyph> {
    let resolved_list = resolve_diodes(view, side, options);
    if resolved_list.is_empty() {
        return Vec::new();
    }
    let idx = PadIndex::collect(view, side);
    let mut glyphs = Vec::with_capacity(resolved_list.len());
    for resolved in &resolved_list {
        if let Some(glyph) = emit_diode_glyph(resolved, side, &idx) {
            glyphs.push(glyph);
        }
    }
    glyphs
}

/// Build canonical monochrome `FabLayerItems` for `DIODES_TOP` or `DIODES_BOTTOM`.
#[must_use]
pub fn build_diodes_layer(
    view: &FabViewData,
    side: LayerSide,
    options: &DiodeOptions,
) -> FabLayerItems {
    let glyphs = build_diode_glyphs(view, side, options);
    let mut out = FabLayerItems::default();
    for glyph in glyphs {
        if let Some(ring) = Ring2D::from_points_oriented(&glyph.triangle, true) {
            out.areas.push(FabArea {
                kind: AreaKind::Virtual,
                shape: AreaShape::Region {
                    outer: ring,
                    holes: Vec::new(),
                },
                placement: Placement2D::identity(),
                net: None,
                component: Some(glyph.component_id.clone()),
                source: None,
            });
        }
        for st in glyph.strokes {
            out.strokes.push(FabStroke {
                kind: StrokeKind::Virtual,
                path: StrokePath::Line {
                    start: st.start,
                    end: st.end,
                },
                width: st.width_nm,
                net: None,
                component: Some(glyph.component_id.clone()),
                source: None,
            });
        }
    }
    out
}

/// Darken a `#RRGGBB` hex color by `factor` (matching Python `_darken_hex`).
#[must_use]
pub fn darken_hex(hex_color: &str, factor: f64) -> String {
    let Some((r, g, b)) = parse_hex_rgb(hex_color) else {
        return "#111827".to_owned();
    };
    let dr = ((f64::from(r) * factor) as i32).clamp(0, 255) as u8;
    let dg = ((f64::from(g) * factor) as i32).clamp(0, 255) as u8;
    let db = ((f64::from(b) * factor) as i32).clamp(0, 255) as u8;
    format!("#{dr:02X}{dg:02X}{db:02X}")
}

fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim();
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

fn parse_color(raw: Option<&str>) -> Option<String> {
    let cleaned = raw?.trim();
    if cleaned.is_empty() {
        return None;
    }
    if parse_hex_rgb(cleaned).is_some() {
        return Some(cleaned.to_ascii_uppercase());
    }
    let lower = cleaned.to_ascii_lowercase();
    NAMED_COLORS
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, hex)| (*hex).to_owned())
}

fn normalize_diode_type(raw: Option<&str>) -> Option<DiodeType> {
    let tok = raw?.trim().to_ascii_lowercase();
    match tok.as_str() {
        "normal" | "diode" | "generic" | "rectifier" | "switching" | "signal" | "standard" => {
            Some(DiodeType::Normal)
        }
        "led" | "light_emitting" | "light-emitting" => Some(DiodeType::Led),
        "schottky" | "sbd" => Some(DiodeType::Schottky),
        "zener" => Some(DiodeType::Zener),
        "tvs" | "esd" | "transient" => Some(DiodeType::Tvs),
        _ => None,
    }
}

fn is_suppressed_value(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        SUPPRESS_VALUES.contains(&low.as_str())
    })
}

fn parse_bool_token(raw: Option<&str>) -> Option<bool> {
    let tok = raw?.trim().to_ascii_lowercase();
    if TRUE_VIS_TOKENS.contains(&tok.as_str()) {
        Some(true)
    } else if FALSE_VIS_TOKENS.contains(&tok.as_str()) {
        Some(false)
    } else {
        None
    }
}

fn designator_prefix(designator: &str) -> String {
    designator
        .trim()
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn is_fitted(comp: &FabComponent, excluded_folded: &HashSet<String>) -> bool {
    if !comp.fitted || comp.board_only {
        return false;
    }
    let des = comp.designator.trim().to_ascii_lowercase();
    des.is_empty() || !excluded_folded.contains(&des)
}

fn resolve_visibility(
    comp: &FabComponent,
    options: &DiodeOptions,
    override_entry: Option<&DiodeOverride>,
) -> bool {
    if let Some(flag) = override_entry.and_then(|ov| ov.enabled) {
        return flag;
    }
    let param_val = lookup_param(comp, &options.visibility_parameter);
    if let Some(flag) = parse_bool_token(param_val) {
        return flag;
    }
    match options.visibility_mode {
        DiodeVisibilityMode::All => true,
        DiodeVisibilityMode::Explicit => false,
    }
}

fn lookup_param<'a>(comp: &'a FabComponent, param_name: &str) -> Option<&'a str> {
    let wanted = param_name.trim();
    if wanted.is_empty() {
        return None;
    }
    comp.parameters
        .iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(wanted))
        .map(|(_, v)| v.trim())
}

fn component_text_blob(comp: &FabComponent) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for s in [
        comp.designator.as_str(),
        comp.description.as_str(),
        comp.value.as_str(),
        comp.footprint.as_str(),
    ] {
        let t = s.trim();
        if !t.is_empty() {
            parts.push(t);
        }
    }
    for v in comp.parameters.values() {
        let t = v.trim();
        if !t.is_empty() {
            parts.push(t);
        }
    }
    parts.join(" ")
}

/// ASCII prefix/word-boundary match (`(?<![a-z0-9])kw(?![a-z])`) so `"led"` does
/// not match `"enabled"` or `"drilled"`, while `"1n"` matches `"1n4148"`.
fn has_word_token(blob_lower: &str, keyword: &str) -> bool {
    let kw = keyword.trim().to_ascii_lowercase();
    if kw.is_empty() {
        return false;
    }
    let bytes = blob_lower.as_bytes();
    let kw_len = kw.len();
    let mut start = 0usize;
    while let Some(rel) = blob_lower[start..].find(&kw) {
        let idx = start + rel;
        let end = idx + kw_len;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphabetic();
        if left_ok && right_ok {
            return true;
        }
        let step = blob_lower[idx..].chars().next().map_or(1, char::len_utf8);
        start = idx + step;
    }
    false
}

fn infer_diode_type(designator: &str, blob_lower: &str) -> DiodeType {
    if designator.trim().to_ascii_uppercase().starts_with("LED")
        || has_word_token(blob_lower, "led")
    {
        return DiodeType::Led;
    }
    if ["schottky", "sbd", "bat54", "ss14", "ss24", "ss34", "mbr"]
        .iter()
        .any(|kw| has_word_token(blob_lower, kw))
    {
        return DiodeType::Schottky;
    }
    if ["zener", "mmbz", "bzt", "bzx"]
        .iter()
        .any(|kw| has_word_token(blob_lower, kw))
    {
        return DiodeType::Zener;
    }
    if ["tvs", "esd", "smaj", "smbj", "smcj", "pesd"]
        .iter()
        .any(|kw| has_word_token(blob_lower, kw))
    {
        return DiodeType::Tvs;
    }
    DiodeType::Normal
}

fn infer_led_color(blob_lower: &str) -> Option<String> {
    for token in LED_COLOR_INFERENCE_ORDER {
        if has_word_token(blob_lower, token) {
            return NAMED_COLORS
                .iter()
                .find(|(name, _)| name == token)
                .map(|(_, hex)| (*hex).to_owned());
        }
    }
    None
}

fn split_pins_by_name(pins: &[String], pad_spec: &str) -> (Vec<String>, Vec<String>) {
    let wanted: HashSet<String> = pad_spec
        .split(',')
        .map(|tok| tok.trim().to_ascii_lowercase())
        .filter(|tok| !tok.is_empty())
        .collect();
    let mut matched = Vec::new();
    let mut others = Vec::new();
    for p in pins {
        if wanted.contains(&p.trim().to_ascii_lowercase()) {
            matched.push(p.clone());
        } else {
            others.push(p.clone());
        }
    }
    (matched, others)
}

fn resolve_diode_component(
    comp: &FabComponent,
    options: &DiodeOptions,
    override_entry: Option<&DiodeOverride>,
    prefixes: &HashSet<String>,
    other_prefixes: &HashSet<String>,
) -> Option<ResolvedDiode> {
    if !comp.fitted || comp.pins.len() < 2 {
        return None;
    }
    let unique_names: HashSet<String> = comp
        .pins
        .iter()
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();

    let has_semantic_override = override_entry.is_some_and(|ov| {
        ov.cathode_pad.is_some()
            || ov.anode_pad.is_some()
            || ov.diode_type.is_some()
            || ov.color.is_some()
    });

    let cathode_param = lookup_param(comp, &options.cathode_parameter);
    let anode_param = lookup_param(comp, &options.anode_parameter);
    let type_param = lookup_param(comp, &options.type_parameter);
    let color_param = lookup_param(comp, &options.color_parameter);

    if override_entry.is_some_and(|ov| is_suppressed_value(ov.diode_type.as_deref())) {
        return None;
    }
    if !has_semantic_override && is_suppressed_value(type_param) {
        return None;
    }

    let blob_lower = component_text_blob(comp).to_ascii_lowercase();

    let (cathode_spec, anode_spec): (Option<&str>, Option<&str>) = if let Some(ov) = override_entry
        && (ov.cathode_pad.is_some() || ov.anode_pad.is_some())
    {
        if is_suppressed_value(ov.cathode_pad.as_deref())
            || is_suppressed_value(ov.anode_pad.as_deref())
        {
            return None;
        }
        (ov.cathode_pad.as_deref(), ov.anode_pad.as_deref())
    } else if cathode_param.is_some() || (anode_param.is_some() && unique_names.len() == 2) {
        if is_suppressed_value(cathode_param) || is_suppressed_value(anode_param) {
            return None;
        }
        (cathode_param, anode_param)
    } else {
        if unique_names.len() != 2 {
            return None;
        }
        let explicit_type = normalize_diode_type(type_param).is_some();
        let prefix = designator_prefix(&comp.designator);
        let prefix_hit = prefixes.contains(&prefix);
        let blocked_by_family =
            !prefix.is_empty() && !prefix_hit && other_prefixes.contains(&prefix);
        let keyword_hit = !blocked_by_family
            && options
                .keywords
                .iter()
                .any(|kw| has_word_token(&blob_lower, kw));
        if !(prefix_hit || keyword_hit || explicit_type || has_semantic_override) {
            return None;
        }
        (None, None)
    };

    let (cathodes, anodes) = resolve_pin_groups(comp, cathode_spec, anode_spec, options);
    if cathodes.is_empty() || anodes.is_empty() {
        return None;
    }

    let diode_type = normalize_diode_type(override_entry.and_then(|ov| ov.diode_type.as_deref()))
        .or_else(|| normalize_diode_type(type_param))
        .unwrap_or_else(|| infer_diode_type(&comp.designator, &blob_lower));

    let explicit_color = parse_color(override_entry.and_then(|ov| ov.color.as_deref()))
        .or_else(|| parse_color(color_param))
        .or_else(|| {
            if diode_type == DiodeType::Led {
                infer_led_color(&blob_lower)
            } else {
                None
            }
        });

    let (fill_color, stroke_color) = if let Some(fill) = explicit_color {
        let stroke = darken_hex(&fill, 0.62);
        (fill, stroke)
    } else {
        let (f, s) = diode_type.default_palette();
        (f.to_owned(), s.to_owned())
    };

    Some(ResolvedDiode {
        component_id: comp.id.clone(),
        designator: comp.designator.trim().to_owned(),
        anode_pins: anodes,
        cathode_pins: cathodes,
        diode_type,
        fill_color,
        stroke_color,
    })
}

fn resolve_pin_groups(
    comp: &FabComponent,
    cathode_spec: Option<&str>,
    anode_spec: Option<&str>,
    options: &DiodeOptions,
) -> (Vec<String>, Vec<String>) {
    let pins = &comp.pins;
    if let Some(cspec) = cathode_spec {
        let (cathodes, rest) = split_pins_by_name(pins, cspec);
        let anodes = match anode_spec {
            Some(aspec) => split_pins_by_name(pins, aspec).0,
            None => rest,
        };
        return (cathodes, anodes);
    }
    if let Some(aspec) = anode_spec {
        let (anodes, cathodes) = split_pins_by_name(pins, aspec);
        return (cathodes, anodes);
    }

    let pos_raw = lookup_param(comp, &options.positive_parameter);
    let neg_raw = lookup_param(comp, &options.negative_parameter);
    let pos_spec = if is_suppressed_value(pos_raw) {
        None
    } else {
        pos_raw
    };
    let neg_spec = if is_suppressed_value(neg_raw) {
        None
    } else {
        neg_raw
    };
    if let (Some(ps), Some(ns)) = (pos_spec, neg_spec) {
        let (anodes, _) = split_pins_by_name(pins, ps);
        let (cathodes, _) = split_pins_by_name(pins, ns);
        return (cathodes, anodes);
    }
    if let Some(ps) = pos_spec {
        let (anodes, cathodes) = split_pins_by_name(pins, ps);
        return (cathodes, anodes);
    }
    if let Some(ns) = neg_spec {
        return split_pins_by_name(pins, ns);
    }

    let mut cathode_tokens: HashSet<String> = options
        .cathode_pad_names
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    if cathode_tokens.is_empty() {
        cathode_tokens = DEFAULT_CATHODE_TOKENS
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
    }
    let token_cathodes: Vec<String> = pins
        .iter()
        .filter(|p| cathode_tokens.contains(&p.trim().to_ascii_uppercase()))
        .cloned()
        .collect();
    let token_anodes: Vec<String> = pins
        .iter()
        .filter(|p| ANODE_TOKENS.contains(&p.trim().to_ascii_uppercase().as_str()))
        .cloned()
        .collect();
    if !token_cathodes.is_empty() && !token_anodes.is_empty() {
        return (token_cathodes, token_anodes);
    }
    split_pins_by_name(pins, &options.default_cathode_pad)
}

struct PadIndex<'a> {
    lands_by_pin: HashMap<(String, String), &'a FabLand>,
    lands_by_comp: HashMap<String, Vec<&'a FabLand>>,
    holes_by_pin: HashMap<(String, String), (f64, f64)>,
}

impl<'a> PadIndex<'a> {
    fn collect(view: &'a FabViewData, side: LayerSide) -> Self {
        let layer_key = if side == LayerSide::Bottom {
            "BOTTOM"
        } else {
            "TOP"
        };
        let mut lands_by_pin: HashMap<(String, String), &'a FabLand> = HashMap::new();
        let mut lands_by_comp: HashMap<String, Vec<&'a FabLand>> = HashMap::new();
        if let Some(items) = view.layers_items.get(layer_key) {
            for land in &items.lands {
                let Some(cid) = land.component.as_deref() else {
                    continue;
                };
                lands_by_comp.entry(cid.to_owned()).or_default().push(land);
                if let Some(pin) = land.pin.as_deref() {
                    let pkey = pin.trim().to_ascii_lowercase();
                    if !pkey.is_empty() {
                        lands_by_pin.entry((cid.to_owned(), pkey)).or_insert(land);
                    }
                }
            }
        }
        let mut holes_by_pin: HashMap<(String, String), (f64, f64)> = HashMap::new();
        for hole in &view.holes {
            if let (Some(cid), Some(pin)) = (hole.component.as_deref(), hole.pin.as_deref()) {
                let pkey = pin.trim().to_ascii_lowercase();
                if !pkey.is_empty() {
                    holes_by_pin
                        .entry((cid.to_owned(), pkey))
                        .or_insert((hole.center.x as f64, hole.center.y as f64));
                }
            }
        }
        Self {
            lands_by_pin,
            lands_by_comp,
            holes_by_pin,
        }
    }

    fn pin_point(&self, comp_id: &str, pin: &str) -> Option<(f64, f64)> {
        let key = (comp_id.to_owned(), pin.trim().to_ascii_lowercase());
        if let Some(land) = self.lands_by_pin.get(&key) {
            let b = land_bounds_nm(land);
            return Some((0.5 * (b[0] + b[2]), 0.5 * (b[1] + b[3])));
        }
        self.holes_by_pin.get(&key).copied()
    }

    fn terminal_lands(&self, comp_id: &str, pins: &[String]) -> Vec<&'a FabLand> {
        let mut out = Vec::new();
        let mut seen: HashSet<*const FabLand> = HashSet::new();
        for pin in pins {
            let key = (comp_id.to_owned(), pin.trim().to_ascii_lowercase());
            if let Some(&land) = self.lands_by_pin.get(&key)
                && seen.insert(std::ptr::from_ref(land))
            {
                out.push(land);
            }
        }
        out
    }
}

fn land_bounds_nm(land: &FabLand) -> [f64; 4] {
    let pl = land.placement;
    let tx = pl.tx as f64;
    let ty = pl.ty as f64;
    match &land.shape {
        AreaShape::Disk { radius } => {
            let r = *radius as f64;
            [tx - r, ty - r, tx + r, ty + r]
        }
        AreaShape::Capsule { length, width } => {
            let r = (*width as f64) * 0.5;
            let half_spine = ((*length - *width).max(0) as f64) * 0.5;
            let p0 = pl.transform(-half_spine, 0.0);
            let p1 = pl.transform(half_spine, 0.0);
            [
                (p0.x.min(p1.x) as f64) - r,
                (p0.y.min(p1.y) as f64) - r,
                (p0.x.max(p1.x) as f64) + r,
                (p0.y.max(p1.y) as f64) + r,
            ]
        }
        AreaShape::Rect { width, height }
        | AreaShape::RoundedRect { width, height, .. }
        | AreaShape::ChamferedRect { width, height, .. } => {
            let hw = (*width as f64) * 0.5;
            let hh = (*height as f64) * 0.5;
            points_bounds(&[
                pl.transform(-hw, -hh),
                pl.transform(hw, -hh),
                pl.transform(hw, hh),
                pl.transform(-hw, hh),
            ])
        }
        AreaShape::Trapezoid {
            width,
            height,
            delta_x,
            delta_y,
        } => {
            let hw = (*width as f64) * 0.5;
            let hh = (*height as f64) * 0.5;
            let dx = (*delta_x as f64) * 0.5;
            let dy = (*delta_y as f64) * 0.5;
            points_bounds(&[
                pl.transform(-hw - dy, -hh - dx),
                pl.transform(hw + dy, -hh + dx),
                pl.transform(hw - dy, hh - dx),
                pl.transform(-hw + dy, hh + dx),
            ])
        }
        AreaShape::Region { outer, .. } => {
            let pts: Vec<CoordNm> = outer
                .points
                .iter()
                .map(|p| pl.transform(p.x as f64, p.y as f64))
                .collect();
            if pts.is_empty() {
                [tx, ty, tx, ty]
            } else {
                points_bounds(&pts)
            }
        }
    }
}

fn points_bounds(pts: &[CoordNm]) -> [f64; 4] {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for pt in pts {
        let x = pt.x as f64;
        let y = pt.y as f64;
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    [min_x, min_y, max_x, max_y]
}

fn frame_point(a: (f64, f64), u: (f64, f64), p: (f64, f64), along: f64, normal: f64) -> (f64, f64) {
    // Matches PCBE terminal_presentation_geometry.rs::Frame::point and Python _diodes.py::_frame_point
    (
        a.0 + u.0 * along - p.0 * normal,
        a.1 + u.1 * along - p.1 * normal,
    )
}

fn to_coord(pt: (f64, f64)) -> CoordNm {
    CoordNm::new(pt.0.round() as i64, pt.1.round() as i64)
}

fn push_polyline_strokes(
    out: &mut Vec<DiodeGlyphStroke>,
    pts: &[(f64, f64)],
    width_nm: f64,
    halo_width_nm: f64,
    kind: DiodeStrokeKind,
) {
    let w = width_nm.round().max(1.0) as i64;
    let hw = halo_width_nm.round().max(0.0) as i64;
    for seg in pts.windows(2) {
        let (p0, p1) = (seg[0], seg[1]);
        if (p1.0 - p0.0).hypot(p1.1 - p0.1) <= COINCIDENT_NM {
            continue;
        }
        out.push(DiodeGlyphStroke {
            start: to_coord(p0),
            end: to_coord(p1),
            width_nm: w,
            halo_width_nm: hw,
            kind,
        });
    }
}

fn emit_diode_glyph(
    resolved: &ResolvedDiode,
    side: LayerSide,
    idx: &PadIndex<'_>,
) -> Option<DiodeGlyph> {
    let a_pts: Vec<(f64, f64)> = resolved
        .anode_pins
        .iter()
        .filter_map(|pin| idx.pin_point(&resolved.component_id, pin))
        .collect();
    let c_pts: Vec<(f64, f64)> = resolved
        .cathode_pins
        .iter()
        .filter_map(|pin| idx.pin_point(&resolved.component_id, pin))
        .collect();
    if a_pts.is_empty() || c_pts.is_empty() {
        return None;
    }

    let a = (
        a_pts.iter().map(|pt| pt.0).sum::<f64>() / (a_pts.len() as f64),
        a_pts.iter().map(|pt| pt.1).sum::<f64>() / (a_pts.len() as f64),
    );
    let c = (
        c_pts.iter().map(|pt| pt.0).sum::<f64>() / (c_pts.len() as f64),
        c_pts.iter().map(|pt| pt.1).sum::<f64>() / (c_pts.len() as f64),
    );
    let dx = c.0 - a.0;
    let dy = c.1 - a.1;
    let length = dx.hypot(dy);
    if !length.is_finite() || length < MIN_SPAN_LEN_NM {
        return None;
    }
    let u = (dx / length, dy / length);
    let mut p = (-u.1, u.0);
    if side == LayerSide::Bottom {
        p = (-p.0, -p.1);
    }

    let span = compute_perpendicular_span(resolved, idx, a, p, length);
    let wing = (length * SYMBOL_HALF_WIDTH_RATIO).min(span * 0.43);
    let line_w = (wing * LINE_WIDTH_RATIO).max(MIN_LINE_WIDTH_NM);
    let base = length / 3.0;
    let tip = length * 2.0 / 3.0;

    let mut strokes = Vec::new();
    let shaft_pts = [
        frame_point(a, u, p, 0.0, 0.0),
        frame_point(a, u, p, length, 0.0),
    ];
    push_polyline_strokes(
        &mut strokes,
        &shaft_pts,
        line_w,
        line_w * 2.0,
        DiodeStrokeKind::Shaft,
    );

    let triangle = [
        to_coord(frame_point(a, u, p, base, wing)),
        to_coord(frame_point(a, u, p, base, -wing)),
        to_coord(frame_point(a, u, p, tip, 0.0)),
    ];
    let tri_halo = line_w * 2.0;
    let tri_outline = (tri_halo * 0.45).max(MIN_TRI_OUTLINE_NM);

    push_cathode_bar(
        &mut strokes,
        resolved.diode_type,
        a,
        u,
        p,
        tip,
        wing,
        line_w,
    );
    if resolved.diode_type == DiodeType::Led {
        push_led_rays(&mut strokes, a, u, p, length, line_w);
    }

    Some(DiodeGlyph {
        component_id: resolved.component_id.clone(),
        designator: resolved.designator.clone(),
        diode_type: resolved.diode_type,
        fill_color: resolved.fill_color.clone(),
        stroke_color: resolved.stroke_color.clone(),
        triangle,
        triangle_halo_width_nm: tri_halo.round().max(0.0) as i64,
        triangle_outline_width_nm: tri_outline.round().max(1.0) as i64,
        strokes,
    })
}

fn compute_perpendicular_span(
    resolved: &ResolvedDiode,
    idx: &PadIndex<'_>,
    a: (f64, f64),
    p: (f64, f64),
    length: f64,
) -> f64 {
    let all_pins: Vec<String> = resolved
        .anode_pins
        .iter()
        .chain(resolved.cathode_pins.iter())
        .cloned()
        .collect();
    let active_lands = idx.terminal_lands(&resolved.component_id, &all_pins);
    let fallback_lands = idx.lands_by_comp.get(&resolved.component_id);
    let span_lands: &[&FabLand] = if !active_lands.is_empty() {
        &active_lands
    } else if let Some(fl) = fallback_lands {
        fl.as_slice()
    } else {
        &[]
    };
    if span_lands.is_empty() {
        return length * 0.65;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for land in span_lands {
        let b = land_bounds_nm(land);
        min_x = min_x.min(b[0]);
        min_y = min_y.min(b[1]);
        max_x = max_x.max(b[2]);
        max_y = max_y.max(b[3]);
    }
    let corners = [
        (min_x, min_y),
        (min_x, max_y),
        (max_x, min_y),
        (max_x, max_y),
    ];
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (x, y) in corners {
        let pr = (x - a.0) * p.0 + (y - a.1) * p.1;
        lo = lo.min(pr);
        hi = hi.max(pr);
    }
    (hi - lo).max(length * 0.55)
}

#[allow(
    clippy::too_many_arguments,
    reason = "local frame axes (a, u, p) and scalar proportions match PCBE terminal_presentation_geometry"
)]
fn push_cathode_bar(
    strokes: &mut Vec<DiodeGlyphStroke>,
    diode_type: DiodeType,
    a: (f64, f64),
    u: (f64, f64),
    p: (f64, f64),
    tip: f64,
    wing: f64,
    line_w: f64,
) {
    let (bar_local, bar_width, bar_halo): (Vec<(f64, f64)>, f64, f64) = match diode_type {
        DiodeType::Schottky => (
            vec![
                (tip - wing * 0.52, wing * 0.55),
                (tip - wing * 0.52, wing),
                (tip, wing),
                (tip, -wing),
                (tip + wing * 0.52, -wing),
                (tip + wing * 0.52, -wing * 0.55),
            ],
            (line_w * 0.85).max(MIN_LINE_WIDTH_NM),
            line_w * 1.5,
        ),
        DiodeType::Zener | DiodeType::Tvs => (
            vec![
                (tip - wing * 0.36, wing * 1.18),
                (tip, wing),
                (tip, -wing),
                (tip + wing * 0.36, -wing * 1.18),
            ],
            line_w * 1.25,
            line_w * 2.25,
        ),
        DiodeType::Normal | DiodeType::Led => (
            vec![(tip, wing), (tip, -wing)],
            line_w * 1.25,
            line_w * 2.25,
        ),
    };
    let bar_pts: Vec<(f64, f64)> = bar_local
        .into_iter()
        .map(|(al, nm)| frame_point(a, u, p, al, nm))
        .collect();
    push_polyline_strokes(strokes, &bar_pts, bar_width, bar_halo, DiodeStrokeKind::Bar);
}

fn push_led_rays(
    strokes: &mut Vec<DiodeGlyphStroke>,
    a: (f64, f64),
    u: (f64, f64),
    p: (f64, f64),
    length: f64,
    line_w: f64,
) {
    let ray_w = (line_w * 0.5).max(MIN_RAY_WIDTH_NM);
    let ray_specs: [&[(f64, f64)]; 4] = [
        &[
            (7.0 / 15.0, -1.0 / 5.0),
            (17.0 / 30.0, -3.0 / 10.0),
            (3.0 / 5.0, -1.0 / 5.0),
            (23.0 / 30.0, -11.0 / 30.0),
            (23.0 / 30.0, -3.0 / 10.0),
        ],
        &[
            (7.0 / 15.0, -1.0 / 3.0),
            (17.0 / 30.0, -13.0 / 30.0),
            (3.0 / 5.0, -1.0 / 3.0),
            (23.0 / 30.0, -1.0 / 2.0),
            (23.0 / 30.0, -13.0 / 30.0),
        ],
        &[(23.0 / 30.0, -11.0 / 30.0), (7.0 / 10.0, -11.0 / 30.0)],
        &[(23.0 / 30.0, -1.0 / 2.0), (7.0 / 10.0, -1.0 / 2.0)],
    ];
    for spec in ray_specs {
        let world_pts: Vec<(f64, f64)> = spec
            .iter()
            .map(|&(rx, ry)| frame_point(a, u, p, rx * length, ry * length))
            .collect();
        push_polyline_strokes(strokes, &world_pts, ray_w, line_w, DiodeStrokeKind::LedRay);
    }
}

fn upper_set(values: &[String]) -> HashSet<String> {
    values
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn fold_set(values: &BTreeSet<String>) -> HashSet<String> {
    values
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn fold_overrides(overrides: &BTreeMap<String, DiodeOverride>) -> HashMap<String, &DiodeOverride> {
    overrides
        .iter()
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v))
        .collect()
}

fn lookup_override<'a>(
    overrides_folded: &HashMap<String, &'a DiodeOverride>,
    designator: &str,
) -> Option<&'a DiodeOverride> {
    let key = designator.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    overrides_folded.get(&key).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_token_respects_boundaries() {
        assert!(has_word_token("green led 0603", "led"));
        assert!(has_word_token("led_green", "led"));
        assert!(has_word_token("led1", "led"));
        assert!(!has_word_token("enabled", "led"));
        assert!(!has_word_token("drilled", "led"));
        assert!(!has_word_token("unshielded", "led"));
        assert!(has_word_token("1n4148w", "1n"));
        assert!(has_word_token("warm white led", "warm white"));
        // UTF-8 safe around multi-byte characters
        assert!(has_word_token("10µf led", "led"));
        assert!(!has_word_token("10µf enabled", "led"));
    }

    #[test]
    fn darken_hex_matches_python() {
        assert_eq!(darken_hex("#16A34A", 0.62), "#0D652D");
        assert_eq!(darken_hex("#E11D48", 0.62), "#8B112C");
        assert_eq!(darken_hex("not-a-color", 0.62), "#111827");
    }
}
