//! Validated presentation policy shared by every direct typed SVG renderer.

use std::collections::BTreeMap;

use crate::{SvgError as SvgErrorType, SvgErrorKind};

type SvgError = SvgErrorType;

#[allow(
    non_snake_case,
    reason = "local constructor preserves concise context error call sites"
)]
fn SvgError(message: String) -> SvgErrorType {
    SvgErrorType::new(SvgErrorKind::InvalidContext, message)
}

/// SVG rendering profile governing element structure and styling semantics.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum SvgProfile {
    /// Frozen base Plotter-IR A0 profile.
    #[default]
    PlotterBaseA0,
}

/// Validated canonical uppercase `#RRGGBB` or `#RRGGBBAA` sRGB hex color.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SvgColor(String);

impl SvgColor {
    /// Parse and canonicalize a `#RRGGBB` or `#RRGGBBAA` hex color string.
    pub fn parse(value: impl Into<String>) -> Result<Self, SvgError> {
        let value = value.into();
        let bytes = value.as_bytes();
        if !matches!(bytes.len(), 7 | 9)
            || bytes.first() != Some(&b'#')
            || !bytes[1..].iter().all(u8::is_ascii_hexdigit)
        {
            return Err(SvgError(format!(
                "SVG context color must be #RRGGBB or #RRGGBBAA, got {value:?}"
            )));
        }
        Ok(Self(value.to_ascii_uppercase()))
    }

    /// Return the canonical uppercase `#RRGGBB` / `#RRGGBBAA` string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Canvas background fill policy for an emitted SVG document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SvgBackground {
    /// Fill the full viewport rectangle with an opaque color.
    Opaque(SvgColor),
    /// Emit no background rectangle (transparent canvas).
    Transparent,
}

impl Default for SvgBackground {
    fn default() -> Self {
        Self::Opaque(SvgColor("#FFFFFFFF".to_owned()))
    }
}

/// High-level CAD semantic role used to apply theme-level style overrides.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SvgSemanticRole {
    Copper,
    Drill,
    Mask,
    Silkscreen,
    Fabrication,
    Courtyard,
    BoardEdge,
    Worksheet,
    SchematicWire,
    SchematicBus,
    Junction,
    Label,
    Pin,
    SymbolBody,
    HierarchicalSheet,
    Text,
    Image,
    Other,
}

/// Source-owned primitive categories; shape alone does not identify a pad's role.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SvgPrimitiveClass {
    CopperTrace,
    Via,
    CopperPolygon,
    SurfaceMountPad,
    ThroughHolePad,
    ComponentGraphic,
    ComponentDesignator,
    BoardGraphic,
}

/// Plotter-IR drawing operation kind addressable by style overrides.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PlotterOperationKind {
    ThickSegment,
    ArcThreePoint,
    Circle,
    Rect,
    PlotPoly,
    BezierCurve,
    Text,
    PlotImage,
    FlashPadCircle,
    FlashPadOval,
    FlashPadRect,
    FlashPadRoundRect,
    FlashPadCustom,
    FlashPadTrapez,
    StartBlock,
    EndBlock,
}

/// Stroke dash-pattern override policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SvgLineStyle {
    /// Preserve the source Plotter-IR stroke dash style.
    Source,
    /// Render as a continuous solid stroke.
    Solid,
    /// Render as a dashed stroke.
    Dash,
    /// Render as a dotted stroke.
    Dot,
    /// Render as an alternating dash-dot stroke.
    DashDot,
    /// Render as a dash-dot-dot stroke.
    DashDotDot,
}

/// Shape fill override policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SvgFillMode {
    /// Preserve the source Plotter-IR fill behavior.
    Source,
    /// Suppress fill (`fill="none"`).
    None,
    /// Force solid fill.
    Solid,
}

/// Partial style override merged in precedence order during SVG emission.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvgStyleOverride {
    stroke: Option<SvgColor>,
    fill: Option<SvgColor>,
    stroke_width_nm: Option<u64>,
    line_style: Option<SvgLineStyle>,
    fill_mode: Option<SvgFillMode>,
    opacity: Option<f64>,
    visible: Option<bool>,
}

impl SvgStyleOverride {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_stroke(mut self, color: SvgColor) -> Self {
        self.stroke = Some(color);
        self
    }

    pub fn with_fill(mut self, color: SvgColor) -> Self {
        self.fill = Some(color);
        self
    }

    pub const fn with_stroke_width_nm(mut self, width_nm: u64) -> Self {
        self.stroke_width_nm = Some(width_nm);
        self
    }

    pub const fn with_line_style(mut self, line_style: SvgLineStyle) -> Self {
        self.line_style = Some(line_style);
        self
    }

    pub const fn with_fill_mode(mut self, fill_mode: SvgFillMode) -> Self {
        self.fill_mode = Some(fill_mode);
        self
    }

    pub const fn with_opacity(mut self, opacity: f64) -> Self {
        self.opacity = Some(opacity);
        self
    }

    pub const fn with_visibility(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }

    pub fn stroke(&self) -> Option<&SvgColor> {
        self.stroke.as_ref()
    }

    pub fn fill(&self) -> Option<&SvgColor> {
        self.fill.as_ref()
    }

    pub const fn stroke_width_nm(&self) -> Option<u64> {
        self.stroke_width_nm
    }

    pub const fn line_style(&self) -> Option<SvgLineStyle> {
        self.line_style
    }

    pub const fn fill_mode(&self) -> Option<SvgFillMode> {
        self.fill_mode
    }

    pub const fn opacity(&self) -> Option<f64> {
        self.opacity
    }

    pub const fn visible(&self) -> Option<bool> {
        self.visible
    }
}

/// Case-sensitive KiCad layer selector (`*`, exact name, `*.Suffix`, or `<unlayered>`).
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum LayerPattern {
    /// Match every layer and unlayered operations.
    All,
    /// Match one exact KiCad canonical layer name (e.g., `"F.Cu"`).
    Exact(String),
    /// Match any layer ending with the given dot-prefixed suffix (e.g., `".Cu"`).
    Suffix(String),
    /// Match only operations without an assigned PCB layer.
    Unlayered,
}

impl LayerPattern {
    pub fn parse(value: impl Into<String>) -> Result<Self, SvgError> {
        let value = value.into();
        if value == "*" {
            return Ok(Self::All);
        }
        if value == "<unlayered>" {
            return Ok(Self::Unlayered);
        }
        if value.is_empty()
            || value.bytes().any(|byte| byte.is_ascii_whitespace())
            || value.bytes().any(|byte| byte.is_ascii_control())
        {
            return Err(SvgError(
                "SVG layer patterns cannot be empty or contain whitespace/control bytes".to_owned(),
            ));
        }
        let stars = value.bytes().filter(|byte| *byte == b'*').count();
        if stars == 0 {
            return Ok(Self::Exact(value));
        }
        if stars == 1 && value.starts_with("*.") && value.len() > 2 {
            return Ok(Self::Suffix(value[1..].to_owned()));
        }
        Err(SvgError(format!(
            "unsupported SVG layer pattern {value:?}; use exact, *, or one leading-star suffix"
        )))
    }

    pub fn matches(&self, layer: Option<&str>) -> bool {
        match (self, layer) {
            (Self::All, _) => true,
            (Self::Unlayered, None) => true,
            (Self::Exact(pattern), Some(layer)) => pattern == layer,
            (Self::Suffix(suffix), Some(layer)) => layer.ends_with(suffix),
            _ => false,
        }
    }
}

/// Layer inclusion filter applied to PCB and footprint SVG renders.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum LayerSelection {
    /// Emit operations from all layers.
    #[default]
    All,
    /// Emit only operations matching at least one [`LayerPattern`].
    Include {
        patterns: Vec<LayerPattern>,
        /// When `true`, fail if a selected exact layer is absent from the source document.
        strict: bool,
    },
}

impl LayerSelection {
    pub fn include(patterns: Vec<LayerPattern>, strict: bool) -> Self {
        Self::Include { patterns, strict }
    }

    pub fn matches(&self, layer: Option<&str>) -> bool {
        match self {
            Self::All => true,
            Self::Include { patterns, .. } => patterns.iter().any(|pattern| pattern.matches(layer)),
        }
    }

    pub const fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }
}

/// Visibility toggles for schematic symbol pin annotations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SvgVisibility {
    pin_names: bool,
    pin_numbers: bool,
}

impl Default for SvgVisibility {
    fn default() -> Self {
        Self {
            pin_names: true,
            pin_numbers: true,
        }
    }
}

impl SvgVisibility {
    pub const fn new(pin_names: bool, pin_numbers: bool) -> Self {
        Self {
            pin_names,
            pin_numbers,
        }
    }

    pub const fn pin_names(self) -> bool {
        self.pin_names
    }

    pub const fn pin_numbers(self) -> bool {
        self.pin_numbers
    }
}

/// Controls whether source UUID/object identity attributes are emitted on SVG elements.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SvgIdentityMode {
    /// Emit full `id` and `data-*` source identity attributes.
    #[default]
    Full,
    /// Omit source identity attributes for minimal presentation-only output.
    None,
}

/// Unvalidated SVG presentation policy; call [`SvgRenderContextA1::validate`] before rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgRenderContextA1 {
    profile: SvgProfile,
    background: SvgBackground,
    fallback_style: SvgStyleOverride,
    semantic_styles: BTreeMap<SvgSemanticRole, SvgStyleOverride>,
    layer_styles: Vec<(LayerPattern, SvgStyleOverride)>,
    operation_styles: BTreeMap<PlotterOperationKind, SvgStyleOverride>,
    raw_color_remap: BTreeMap<SvgColor, SvgColor>,
    primitive_styles: BTreeMap<SvgPrimitiveClass, SvgStyleOverride>,
    layer_selection: LayerSelection,
    visibility: SvgVisibility,
    identity_mode: SvgIdentityMode,
    font_face_override: Option<String>,
}

impl Default for SvgRenderContextA1 {
    fn default() -> Self {
        SvgRenderContextBuilder::new().build()
    }
}

impl SvgRenderContextA1 {
    pub fn builder() -> SvgRenderContextBuilder {
        SvgRenderContextBuilder::new()
    }

    pub fn validate(self) -> Result<ValidatedSvgRenderContextA1, SvgError> {
        validate_context(&self)?;
        Ok(ValidatedSvgRenderContextA1(self))
    }
}

/// Validated, immutable SVG render context shared across direct typed renderers.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedSvgRenderContextA1(SvgRenderContextA1);

impl ValidatedSvgRenderContextA1 {
    pub fn defaults() -> Self {
        SvgRenderContextA1::default()
            .validate()
            .expect("built-in SVG context is valid")
    }

    pub const fn profile(&self) -> SvgProfile {
        self.0.profile
    }

    pub fn background(&self) -> &SvgBackground {
        &self.0.background
    }

    pub fn fallback_style(&self) -> &SvgStyleOverride {
        &self.0.fallback_style
    }

    pub fn semantic_style(&self, role: SvgSemanticRole) -> Option<&SvgStyleOverride> {
        self.0.semantic_styles.get(&role)
    }

    pub fn layer_styles(&self) -> &[(LayerPattern, SvgStyleOverride)] {
        &self.0.layer_styles
    }

    pub fn operation_style(&self, kind: PlotterOperationKind) -> Option<&SvgStyleOverride> {
        self.0.operation_styles.get(&kind)
    }

    pub fn primitive_style(&self, class: SvgPrimitiveClass) -> Option<&SvgStyleOverride> {
        self.0.primitive_styles.get(&class)
    }

    pub fn remap_color<'a>(&'a self, color: &'a SvgColor) -> &'a SvgColor {
        self.0.raw_color_remap.get(color).unwrap_or(color)
    }

    pub fn layer_selection(&self) -> &LayerSelection {
        &self.0.layer_selection
    }

    pub const fn visibility(&self) -> SvgVisibility {
        self.0.visibility
    }

    pub const fn identity_mode(&self) -> SvgIdentityMode {
        self.0.identity_mode
    }

    pub fn font_face_override(&self) -> Option<&str> {
        self.0.font_face_override.as_deref()
    }

    pub(crate) fn has_style_overrides(&self) -> bool {
        self.0.fallback_style != SvgStyleOverride::default()
            || !self.0.semantic_styles.is_empty()
            || !self.0.layer_styles.is_empty()
            || !self.0.operation_styles.is_empty()
            || !self.0.raw_color_remap.is_empty()
            || !self.0.primitive_styles.is_empty()
    }
}

/// Fluent builder for constructing an [`SvgRenderContextA1`].
#[derive(Clone, Debug)]
pub struct SvgRenderContextBuilder(SvgRenderContextA1);

impl Default for SvgRenderContextBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SvgRenderContextBuilder {
    pub fn new() -> Self {
        Self(SvgRenderContextA1 {
            profile: SvgProfile::PlotterBaseA0,
            background: SvgBackground::default(),
            fallback_style: SvgStyleOverride::default(),
            semantic_styles: BTreeMap::new(),
            layer_styles: Vec::new(),
            operation_styles: BTreeMap::new(),
            raw_color_remap: BTreeMap::new(),
            primitive_styles: BTreeMap::new(),
            layer_selection: LayerSelection::All,
            visibility: SvgVisibility::default(),
            identity_mode: SvgIdentityMode::Full,
            font_face_override: None,
        })
    }

    pub fn profile(mut self, profile: SvgProfile) -> Self {
        self.0.profile = profile;
        self
    }

    pub fn background(mut self, background: SvgBackground) -> Self {
        self.0.background = background;
        self
    }

    pub fn fallback_style(mut self, style: SvgStyleOverride) -> Self {
        self.0.fallback_style = style;
        self
    }

    pub fn semantic_style(mut self, role: SvgSemanticRole, style: SvgStyleOverride) -> Self {
        self.0.semantic_styles.insert(role, style);
        self
    }

    pub fn layer_style(mut self, pattern: LayerPattern, style: SvgStyleOverride) -> Self {
        self.0.layer_styles.push((pattern, style));
        self
    }

    pub fn operation_style(mut self, kind: PlotterOperationKind, style: SvgStyleOverride) -> Self {
        self.0.operation_styles.insert(kind, style);
        self
    }

    pub fn primitive_style(mut self, class: SvgPrimitiveClass, style: SvgStyleOverride) -> Self {
        self.0.primitive_styles.insert(class, style);
        self
    }

    pub fn raw_color_remap(mut self, source: SvgColor, target: SvgColor) -> Self {
        self.0.raw_color_remap.insert(source, target);
        self
    }

    pub fn layer_selection(mut self, selection: LayerSelection) -> Self {
        self.0.layer_selection = selection;
        self
    }

    pub fn visibility(mut self, visibility: SvgVisibility) -> Self {
        self.0.visibility = visibility;
        self
    }

    pub fn identity_mode(mut self, mode: SvgIdentityMode) -> Self {
        self.0.identity_mode = mode;
        self
    }

    pub fn font_face_override(mut self, font_face: impl Into<String>) -> Self {
        self.0.font_face_override = Some(font_face.into());
        self
    }

    pub fn build(self) -> SvgRenderContextA1 {
        self.0
    }
}

fn validate_context(context: &SvgRenderContextA1) -> Result<(), SvgError> {
    for (pattern, _) in &context.layer_styles {
        validate_layer_pattern(pattern)?;
    }
    ensure_unique_patterns(
        &context
            .layer_styles
            .iter()
            .map(|(pattern, _)| pattern.clone())
            .collect::<Vec<_>>(),
    )?;
    if let LayerSelection::Include { patterns, .. } = &context.layer_selection {
        if patterns.is_empty() {
            return Err(SvgError(
                "SVG context layer selection cannot be empty".to_owned(),
            ));
        }
        for pattern in patterns {
            validate_layer_pattern(pattern)?;
        }
        ensure_unique_patterns(patterns)?;
    }
    validate_style(&context.fallback_style)?;
    for style in context
        .semantic_styles
        .values()
        .chain(context.layer_styles.iter().map(|(_, style)| style))
        .chain(context.operation_styles.values())
        .chain(context.primitive_styles.values())
    {
        validate_style(style)?;
    }
    if context
        .font_face_override
        .as_ref()
        .is_some_and(|value| value.is_empty() || value.chars().any(char::is_control))
    {
        return Err(SvgError(
            "SVG context font override cannot be empty or contain control characters".to_owned(),
        ));
    }
    Ok(())
}

fn validate_layer_pattern(pattern: &LayerPattern) -> Result<(), SvgError> {
    let valid_text = |value: &str| {
        !value.is_empty()
            && !value.bytes().any(|byte| byte.is_ascii_whitespace())
            && !value.bytes().any(|byte| byte.is_ascii_control())
    };
    match pattern {
        LayerPattern::All | LayerPattern::Unlayered => Ok(()),
        LayerPattern::Exact(value) if valid_text(value) && !value.contains('*') => Ok(()),
        LayerPattern::Suffix(value)
            if valid_text(value)
                && value.starts_with('.')
                && value.len() > 1
                && !value.contains('*') =>
        {
            Ok(())
        }
        _ => Err(SvgError(
            "SVG context contains a malformed layer pattern; construct patterns with LayerPattern::parse"
                .to_owned(),
        )),
    }
}

fn validate_style(style: &SvgStyleOverride) -> Result<(), SvgError> {
    if style
        .opacity
        .is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value))
    {
        return Err(SvgError(
            "SVG context style opacity must be finite and in [0,1]".to_owned(),
        ));
    }
    if style
        .stroke_width_nm
        .is_some_and(|width| i64::try_from(width).is_err())
    {
        return Err(SvgError(
            "SVG context stroke width exceeds the renderer numeric range".to_owned(),
        ));
    }
    Ok(())
}

fn ensure_unique_patterns(patterns: &[LayerPattern]) -> Result<(), SvgError> {
    let mut sorted = patterns.to_vec();
    sorted.sort();
    if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SvgError(
            "SVG context layer patterns must be unique".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_exact_layer_patterns_are_case_sensitive() {
        let context = SvgRenderContextA1::default().validate().unwrap();
        assert!(context.layer_selection().is_all());
        assert!(LayerPattern::parse("*.Cu").unwrap().matches(Some("F.Cu")));
        assert!(!LayerPattern::parse("*.Cu").unwrap().matches(Some("F.cu")));
        assert!(LayerPattern::parse("<unlayered>").unwrap().matches(None));
        assert!(LayerPattern::parse("F.*.Cu").is_err());
    }

    #[test]
    fn colors_are_canonical_and_duplicate_selectors_fail_closed() {
        assert_eq!(SvgColor::parse("#aabbcc80").unwrap().as_str(), "#AABBCC80");
        assert!(SvgColor::parse("blue").is_err());
        let exact = LayerPattern::parse("F.Cu").unwrap();
        let context = SvgRenderContextA1::builder()
            .layer_selection(LayerSelection::include(vec![exact.clone(), exact], false))
            .build();
        assert!(context.validate().is_err());
        assert!(
            SvgRenderContextA1::builder()
                .layer_style(LayerPattern::Suffix(String::new()), SvgStyleOverride::new(),)
                .build()
                .validate()
                .is_err()
        );
    }
}
