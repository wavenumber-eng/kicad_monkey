//! Bounded composition of native shaping and outlines into positioned contours.

use crate::contract::{OutlineCommand, ShapedGlyph, ShapingInput};
use crate::text_shaping::TextShapingFace;
use crate::{
    FontOutlineError, FontOutlineErrorKind, FontOutlineFace, FontOutlineFaceRequest,
    HintedFontOutlineFace, TextBezierError, TextBezierErrorKind, TextPoint, TextShapingError,
    TextShapingErrorKind, TextShapingOutput, flatten_cubic_bezier, flatten_quadratic_bezier,
    shape_text_a0,
};
use std::fmt;

/// Outline layout profile (the one KiCad's renderer uses): the truncated
/// `16 * 64 * 1.4` outline face size, in face units per em. Outlines are
/// flattened and hinted on this grid; the requested em scales it to caller
/// units. Any source's size convention (KiCad's 1.4 em per text size) is
/// applied by that source's adapter before a request reaches the realizer.
pub const OUTLINE_FACE_SCALER: f64 = 1433.0;
/// Outline layout profile: default curve error in outline-face coordinate units.
pub const TEXT_BEZIER_ERROR: f64 = 2.0;
/// Outline layout profile: subscript/superscript glyph size ratio (KiCad `outline_font.h`).
pub const SUBSCRIPT_SUPERSCRIPT_SIZE_RATIO: f64 = 0.64;
/// Outline layout profile: rounded subscript/superscript face size, `round(1433 * 0.64)`.
pub const SUBSCRIPT_FACE_SCALER: f64 = 917.0;
/// Outline layout profile: subscript baseline offset as a fraction of the styled face size.
pub const SUBSCRIPT_VERTICAL_OFFSET_RATIO: f64 = -0.25;
/// Outline layout profile: superscript baseline offset as a fraction of the styled face size.
pub const SUPERSCRIPT_VERTICAL_OFFSET_RATIO: f64 = 0.45;

/// One raw text run before alignment, markup, mirroring, or rotation.
#[derive(Clone, Copy, Debug)]
pub struct TextContourRequest<'a> {
    pub shaping: &'a ShapingInput,
    /// Horizontal em size in caller units.
    pub em_x: f64,
    /// Vertical em size in caller units.
    pub em_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
    pub max_error: f64,
    pub fake_bold: bool,
    pub fake_italic: bool,
}

/// Ordered contour points preserving the outline callback's closing edge.
#[derive(Clone, Debug, PartialEq)]
pub struct TextContour {
    pub points: Vec<TextPoint>,
}

/// Positioned contours plus the final run advance in caller coordinates.
#[derive(Clone, Debug)]
pub struct TextContourOutput {
    pub contours: Vec<TextContour>,
    /// Contiguous per-glyph contour counts in glyph order, summing to
    /// `contours.len()`. KiCad fractures each drawn glyph's polygon set
    /// independently, so cache composition must scope reordering per glyph.
    pub contour_group_sizes: Vec<usize>,
    /// Each group's glyph origin in caller coordinates, parallel to
    /// `contour_group_sizes`: its pen position plus its shaped offset, where
    /// its outline's own origin lands.
    pub contour_group_origins: Vec<TextPoint>,
    pub advance_x: f64,
    pub advance_y: f64,
    pub units_per_em: u16,
    pub glyphs: usize,
    /// Shaped glyphs using glyph id zero. Exact-fidelity consumers can reject
    /// the result without invoking the shaping engine a second time.
    pub missing_glyphs: usize,
    /// Shaped non-whitespace glyphs for which the selected face returned no
    /// outline. Whitespace legitimately advances without an outline; other
    /// outline-less glyphs must not disappear silently in exact consumers.
    pub outline_less_glyphs: usize,
    pub outline_commands: usize,
    pub bezier_work_items: usize,
    pub peak_temporary_bezier_points: usize,
}

/// Reusable hinted shaping/outline state for one bounded internal text block.
#[doc(hidden)]
pub struct HintedTextContourSession<'a> {
    shaping: TextShapingFace<'a>,
    outline: HintedFontOutlineFace<'a>,
    subscript_outline: Option<HintedFontOutlineFace<'a>>,
}

/// KiCad text-run style selecting the face scaler and baseline offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[doc(hidden)]
pub enum TextRunStyle {
    Normal,
    Subscript,
    Superscript,
}

impl TextRunStyle {
    /// Internal-unit face scaler used for cursor and offset conversion.
    fn face_scaler(self) -> f64 {
        match self {
            Self::Normal => OUTLINE_FACE_SCALER,
            Self::Subscript | Self::Superscript => SUBSCRIPT_FACE_SCALER,
        }
    }

    /// Baseline offset as a fraction of the styled face scaler.
    fn vertical_offset_ratio(self) -> f64 {
        match self {
            Self::Normal => 0.0,
            Self::Subscript => SUBSCRIPT_VERTICAL_OFFSET_RATIO,
            Self::Superscript => SUPERSCRIPT_VERTICAL_OFFSET_RATIO,
        }
    }
}

/// Stable failure categories for native contour composition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextContourErrorKind {
    ResourceLimit,
    InvalidInput,
    Shaping,
    Outline,
}

/// Fail-closed text contour error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextContourError {
    pub kind: TextContourErrorKind,
    pub path: String,
    pub message: &'static str,
}

impl fmt::Display for TextContourError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at {}", self.message, self.path)
    }
}

impl std::error::Error for TextContourError {}

/// Shape and place one plain text run using one reusable outline face.
pub fn shape_text_contours_a0(
    font_bytes: &[u8],
    request: TextContourRequest<'_>,
) -> Result<TextContourOutput, TextContourError> {
    shape_text_contours_with_outline_mode(font_bytes, request, OutlineMode::Unhinted)
}

/// Shape and place one plain text run using KiCad-compatible embedded hinting.
pub fn shape_text_contours_hinted_a0(
    font_bytes: &[u8],
    request: TextContourRequest<'_>,
) -> Result<TextContourOutput, TextContourError> {
    shape_text_contours_with_outline_mode(font_bytes, request, OutlineMode::Hinted)
}

/// One validated font face, shaped and outlined unhinted, reusable for every
/// run of plain text in it: the font buffer is checked against its declared
/// identity (SHA-256, face, variations) once, when the session is built, not
/// once per run. Each run's input must name the same identity.
pub struct TextContourSession<'a> {
    shaping: TextShapingFace<'a>,
    outline: FontOutlineFace<'a>,
}

impl<'a> TextContourSession<'a> {
    /// Validate `font_bytes` against `shaping`'s font identity and prepare
    /// the face.
    pub fn new(font_bytes: &'a [u8], shaping: &ShapingInput) -> Result<Self, TextContourError> {
        let shaping_face = TextShapingFace::new(font_bytes, shaping).map_err(map_shaping_error)?;
        let outline = FontOutlineFace::new(
            font_bytes,
            FontOutlineFaceRequest {
                font_id: shaping.font_id.as_str(),
                font_sha256: &shaping.font_sha256.0,
                face_index: shaping.face_index,
                variations: &shaping.variations,
            },
        )
        .map_err(map_outline_error)?;
        Ok(Self {
            shaping: shaping_face,
            outline,
        })
    }

    /// [`shape_text_contours_a0`] for one run in this session's face.
    pub fn shape(
        &self,
        request: TextContourRequest<'_>,
    ) -> Result<TextContourOutput, TextContourError> {
        validate_request(request)?;
        let shaped = self
            .shaping
            .shape_input(request.shaping)
            .map_err(map_shaping_error)?;
        compose_shaped_contours(&self.outline, &shaped, request, TextRunStyle::Normal)
    }
}

impl<'a> HintedTextContourSession<'a> {
    #[doc(hidden)]
    pub fn new(font_bytes: &'a [u8], shaping: &ShapingInput) -> Result<Self, TextContourError> {
        let shaping_face = TextShapingFace::new(font_bytes, shaping).map_err(map_shaping_error)?;
        let face_request = FontOutlineFaceRequest {
            font_id: shaping.font_id.as_str(),
            font_sha256: &shaping.font_sha256.0,
            face_index: shaping.face_index,
            variations: &shaping.variations,
        };
        let outline =
            HintedFontOutlineFace::new(font_bytes, face_request).map_err(map_outline_error)?;
        // The styled face is built only when the block can request styled runs,
        // so plain blocks keep exactly one hinting instance.
        let subscript_outline = if shaping.text.contains("_{") || shaping.text.contains("^{") {
            Some(
                HintedFontOutlineFace::new_subscript(font_bytes, face_request)
                    .map_err(map_outline_error)?,
            )
        } else {
            None
        };
        Ok(Self {
            shaping: shaping_face,
            outline,
            subscript_outline,
        })
    }

    #[doc(hidden)]
    pub fn shape_input_styled(
        &self,
        request: TextContourRequest<'_>,
        style: TextRunStyle,
    ) -> Result<TextContourOutput, TextContourError> {
        validate_request(request)?;
        let shaped = self
            .shaping
            .shape_input(request.shaping)
            .map_err(map_shaping_error)?;
        let face = match style {
            TextRunStyle::Normal => &self.outline,
            TextRunStyle::Subscript | TextRunStyle::Superscript => {
                self.subscript_outline.as_ref().ok_or_else(|| {
                    contour_error(
                        TextContourErrorKind::InvalidInput,
                        "$.markup",
                        "styled run requested without a styled outline face",
                    )
                })?
            }
        };
        compose_shaped_contours(face, &shaped, request, style)
    }
}

#[derive(Clone, Copy)]
enum OutlineMode {
    Unhinted,
    Hinted,
}

trait ContourOutlineFace {
    fn units_per_em(&self) -> u16;

    fn outline_to_internal(&self) -> f64;

    fn quantizes_cursor_to_internal_units(&self) -> bool;

    fn extract_glyph(&self, glyph_id: u32) -> Result<crate::FontOutlineOutput, FontOutlineError>;
}

impl ContourOutlineFace for FontOutlineFace<'_> {
    fn units_per_em(&self) -> u16 {
        FontOutlineFace::units_per_em(self)
    }

    fn outline_to_internal(&self) -> f64 {
        OUTLINE_FACE_SCALER / f64::from(self.units_per_em())
    }

    fn quantizes_cursor_to_internal_units(&self) -> bool {
        false
    }

    fn extract_glyph(&self, glyph_id: u32) -> Result<crate::FontOutlineOutput, FontOutlineError> {
        FontOutlineFace::extract_glyph(self, glyph_id)
    }
}

impl ContourOutlineFace for HintedFontOutlineFace<'_> {
    fn units_per_em(&self) -> u16 {
        HintedFontOutlineFace::units_per_em(self)
    }

    fn outline_to_internal(&self) -> f64 {
        1.0
    }

    fn quantizes_cursor_to_internal_units(&self) -> bool {
        true
    }

    fn extract_glyph(&self, glyph_id: u32) -> Result<crate::FontOutlineOutput, FontOutlineError> {
        HintedFontOutlineFace::extract_glyph(self, glyph_id)
    }
}

fn shape_text_contours_with_outline_mode(
    font_bytes: &[u8],
    request: TextContourRequest<'_>,
    outline_mode: OutlineMode,
) -> Result<TextContourOutput, TextContourError> {
    validate_request(request)?;
    let shaped = shape_text_a0(font_bytes, request.shaping).map_err(map_shaping_error)?;
    let face_request = FontOutlineFaceRequest {
        font_id: request.shaping.font_id.as_str(),
        font_sha256: &request.shaping.font_sha256.0,
        face_index: request.shaping.face_index,
        variations: &request.shaping.variations,
    };
    match outline_mode {
        OutlineMode::Unhinted => {
            let face = FontOutlineFace::new(font_bytes, face_request).map_err(map_outline_error)?;
            compose_shaped_contours(&face, &shaped, request, TextRunStyle::Normal)
        }
        OutlineMode::Hinted => {
            let face =
                HintedFontOutlineFace::new(font_bytes, face_request).map_err(map_outline_error)?;
            compose_shaped_contours(&face, &shaped, request, TextRunStyle::Normal)
        }
    }
}

fn compose_shaped_contours(
    face: &impl ContourOutlineFace,
    shaped: &TextShapingOutput,
    request: TextContourRequest<'_>,
    style: TextRunStyle,
) -> Result<TextContourOutput, TextContourError> {
    if face.units_per_em() != shaped.units_per_em {
        return Err(contour_error(
            TextContourErrorKind::InvalidInput,
            "$.face_index",
            "shaping and outline backends disagree on units per em",
        ));
    }

    let transform = PlacementTransform::of_run(face, request, style);
    let PlacementTransform {
        position_x_to_internal,
        position_y_to_internal,
        internal_to_x,
        internal_to_y,
        ..
    } = transform;
    // `ratio * face_scaler` internal units divided by `face_scaler / scale_y`
    // internal units per position unit leaves `ratio * scale_y` position units.
    let style_offset_y = style.vertical_offset_ratio() * f64::from(request.shaping.scale_y);

    let mut output = ContourBuilder::new(request.max_error, transform);
    let mut cursor_x = 0.0;
    let mut cursor_y = 0.0;
    let mut outline_less_glyphs = 0usize;
    for glyph in &shaped.glyphs {
        let position_x = cursor_x + glyph.x_offset.get() as f64;
        let position_y = cursor_y + glyph.y_offset.get() as f64 + style_offset_y;
        match extract_styled_outline(face, glyph.glyph_id, request)? {
            Some(outline) => {
                output.charge_commands(outline.commands.len())?;
                output.append_outline(&outline.commands, position_x, position_y)?;
                output.glyph_origin =
                    output.placed(TextPoint { x: 0.0, y: 0.0 }, position_x, position_y);
            }
            // Whitespace advances without an outline; other glyphs count.
            None if glyph.glyph_id != 0
                && !cluster_source(request.shaping, glyph)?.is_whitespace() =>
            {
                outline_less_glyphs = outline_less_glyphs.checked_add(1).ok_or_else(|| {
                    resource_error("$.glyphs", "outline-less glyph count overflowed")
                })?;
            }
            None => {}
        }
        output.close_group();
        cursor_x = advance_cursor(
            cursor_x,
            glyph.x_advance.get() as f64,
            position_x_to_internal,
            face.quantizes_cursor_to_internal_units(),
        );
        cursor_y = advance_cursor(
            cursor_y,
            glyph.y_advance.get() as f64,
            position_y_to_internal,
            face.quantizes_cursor_to_internal_units(),
        );
        if !cursor_x.is_finite() || !cursor_y.is_finite() {
            return Err(contour_error(
                TextContourErrorKind::InvalidInput,
                "$.glyphs",
                "shaped cursor accumulation is not finite",
            ));
        }
    }
    let advance_x = cursor_x * position_x_to_internal * internal_to_x;
    let advance_y = -cursor_y * position_y_to_internal * internal_to_y;
    if !advance_x.is_finite() || !advance_y.is_finite() {
        return Err(contour_error(
            TextContourErrorKind::InvalidInput,
            "$.advance",
            "text run advance is not finite",
        ));
    }
    Ok(output.finish(
        advance_x,
        advance_y,
        shaped.units_per_em,
        shaped.glyphs.len(),
        shaped
            .glyphs
            .iter()
            .filter(|glyph| glyph.glyph_id == 0)
            .count(),
        outline_less_glyphs,
    ))
}

/// The source character a shaped glyph's cluster starts at.
fn cluster_source(shaping: &ShapingInput, glyph: &ShapedGlyph) -> Result<char, TextContourError> {
    let cluster = usize::try_from(glyph.cluster).map_err(|_| {
        contour_error(
            TextContourErrorKind::InvalidInput,
            "$.glyphs.cluster",
            "shaped glyph cluster does not fit the host index type",
        )
    })?;
    shaping
        .text
        .get(cluster..)
        .and_then(|suffix| suffix.chars().next())
        .ok_or_else(|| {
            contour_error(
                TextContourErrorKind::InvalidInput,
                "$.glyphs.cluster",
                "shaped glyph cluster is outside the source text",
            )
        })
}

/// Extract one glyph outline and apply any requested fake bold/italic pass.
///
/// A missing outline (for example whitespace) yields `Ok(None)`. Fake styles
/// are defined on FreeType's hinted 26.6 grid, so the unhinted design-unit
/// path rejects them.
fn extract_styled_outline(
    face: &impl ContourOutlineFace,
    glyph_id: u32,
    request: TextContourRequest<'_>,
) -> Result<Option<crate::FontOutlineOutput>, TextContourError> {
    match face.extract_glyph(glyph_id) {
        Ok(mut outline) => {
            if request.fake_bold || request.fake_italic {
                if !face.quantizes_cursor_to_internal_units() {
                    return Err(contour_error(
                        TextContourErrorKind::InvalidInput,
                        "$.fake_style",
                        "fake bold/italic synthesis requires the hinted outline path",
                    ));
                }
                crate::fake_style::apply_fake_style(
                    &mut outline.commands,
                    request.fake_bold,
                    request.fake_italic,
                )?;
            }
            Ok(Some(outline))
        }
        Err(error) if error.kind == FontOutlineErrorKind::MissingOutline => Ok(None),
        Err(error) => Err(map_outline_error(error)),
    }
}

fn advance_cursor(current: f64, advance: f64, to_internal: f64, quantize: bool) -> f64 {
    let next = current + advance;
    if quantize {
        (next * to_internal).trunc() / to_internal
    } else {
        next
    }
}

#[derive(Clone, Copy)]
struct PlacementTransform {
    outline_to_internal: f64,
    position_x_to_internal: f64,
    position_y_to_internal: f64,
    internal_to_x: f64,
    internal_to_y: f64,
    origin_x: f64,
    origin_y: f64,
}

impl PlacementTransform {
    /// How one run's outlines and shaped positions reach caller coordinates.
    fn of_run(
        face: &impl ContourOutlineFace,
        request: TextContourRequest<'_>,
        style: TextRunStyle,
    ) -> Self {
        // Styled runs live on KiCad's rounded 917-unit face, so shaped positions
        // convert through the styled scaler while the mm conversion below stays on
        // the base 1433-unit scale, yielding the 0.64 visual size ratio.
        Self {
            outline_to_internal: face.outline_to_internal(),
            position_x_to_internal: style.face_scaler() / f64::from(request.shaping.scale_x),
            position_y_to_internal: style.face_scaler() / f64::from(request.shaping.scale_y),
            internal_to_x: request.em_x / OUTLINE_FACE_SCALER,
            internal_to_y: request.em_y / OUTLINE_FACE_SCALER,
            origin_x: request.origin_x,
            origin_y: request.origin_y,
        }
    }
}

struct ContourBuilder {
    contours: Vec<TextContour>,
    group_sizes: Vec<usize>,
    group_origins: Vec<TextPoint>,
    /// The origin of the glyph whose contours the open group holds.
    glyph_origin: TextPoint,
    grouped_contours: usize,
    current: Vec<TextPoint>,
    last_outline_point: TextPoint,
    max_error: f64,
    transform: PlacementTransform,
    retained_points: usize,
    outline_commands: usize,
    bezier_work_items: usize,
    peak_temporary_bezier_points: usize,
}

impl ContourBuilder {
    fn new(max_error: f64, transform: PlacementTransform) -> Self {
        Self {
            contours: Vec::with_capacity(256),
            group_sizes: Vec::new(),
            group_origins: Vec::new(),
            glyph_origin: TextPoint { x: 0.0, y: 0.0 },
            grouped_contours: 0,
            current: Vec::new(),
            last_outline_point: TextPoint { x: 0.0, y: 0.0 },
            max_error,
            transform,
            retained_points: 0,
            outline_commands: 0,
            bezier_work_items: 0,
            peak_temporary_bezier_points: 0,
        }
    }

    /// Close the current glyph's contiguous contour group.
    fn close_group(&mut self) {
        let size = self.contours.len().saturating_sub(self.grouped_contours);
        if size > 0 {
            self.group_sizes.push(size);
            self.group_origins.push(self.glyph_origin);
            self.grouped_contours = self.contours.len();
        }
    }

    fn charge_commands(&mut self, count: usize) -> Result<(), TextContourError> {
        self.outline_commands = self.outline_commands.checked_add(count).ok_or_else(|| {
            resource_error("$.outline_commands", "outline command limit exceeded")
        })?;
        Ok(())
    }

    fn append_outline(
        &mut self,
        commands: &[OutlineCommand],
        position_x: f64,
        position_y: f64,
    ) -> Result<(), TextContourError> {
        for command in commands {
            match command {
                OutlineCommand::MoveTo(command) => {
                    self.flush()?;
                    self.last_outline_point = self.outline_point(command.x.get(), command.y.get());
                    self.push_transformed(self.last_outline_point, position_x, position_y)?;
                }
                OutlineCommand::LineTo(command) => {
                    self.last_outline_point = self.outline_point(command.x.get(), command.y.get());
                    self.push_transformed(self.last_outline_point, position_x, position_y)?;
                }
                OutlineCommand::QuadTo(command) => {
                    let end = self.outline_point(command.x.get(), command.y.get());
                    let control =
                        self.outline_point(command.control_x.get(), command.control_y.get());
                    let flattened = flatten_quadratic_bezier(
                        [self.last_outline_point, control, end],
                        self.max_error,
                    )
                    .map_err(map_bezier_error)?;
                    self.bezier_work_items += flattened.work_items;
                    self.peak_temporary_bezier_points = self
                        .peak_temporary_bezier_points
                        .max(flattened.points.len());
                    for point in flattened.points {
                        self.push_transformed(point, position_x, position_y)?;
                    }
                    self.last_outline_point = end;
                }
                OutlineCommand::CurveTo(command) => {
                    let end = self.outline_point(command.x.get(), command.y.get());
                    let control1 =
                        self.outline_point(command.control1_x.get(), command.control1_y.get());
                    let control2 =
                        self.outline_point(command.control2_x.get(), command.control2_y.get());
                    let flattened = flatten_cubic_bezier(
                        [self.last_outline_point, control1, control2, end],
                        self.max_error,
                    )
                    .map_err(map_bezier_error)?;
                    self.bezier_work_items += flattened.work_items;
                    self.peak_temporary_bezier_points = self
                        .peak_temporary_bezier_points
                        .max(flattened.points.len());
                    for point in flattened.points {
                        self.push_transformed(point, position_x, position_y)?;
                    }
                    self.last_outline_point = end;
                }
                OutlineCommand::Close(_) => self.flush()?,
            }
        }
        self.flush()
    }

    fn outline_point(&self, x: f64, y: f64) -> TextPoint {
        TextPoint {
            x: x * self.transform.outline_to_internal,
            y: y * self.transform.outline_to_internal,
        }
    }

    /// An internal-unit outline point of a glyph at this shaped position, in
    /// caller coordinates.
    fn placed(&self, point: TextPoint, position_x: f64, position_y: f64) -> TextPoint {
        TextPoint {
            x: self.transform.origin_x
                + (point.x + position_x * self.transform.position_x_to_internal)
                    * self.transform.internal_to_x,
            y: self.transform.origin_y
                - (point.y + position_y * self.transform.position_y_to_internal)
                    * self.transform.internal_to_y,
        }
    }

    fn push_transformed(
        &mut self,
        point: TextPoint,
        position_x: f64,
        position_y: f64,
    ) -> Result<(), TextContourError> {
        let transformed = self.placed(point, position_x, position_y);
        if !transformed.x.is_finite() || !transformed.y.is_finite() {
            return Err(contour_error(
                TextContourErrorKind::InvalidInput,
                "$.contours",
                "positioned contour coordinate is not finite",
            ));
        }
        if self.current.last() == Some(&transformed) {
            return Ok(());
        }
        self.current.push(transformed);
        self.retained_points += 1;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TextContourError> {
        if self.current.is_empty() {
            return Ok(());
        }
        self.contours.push(TextContour {
            points: std::mem::take(&mut self.current),
        });
        Ok(())
    }

    fn finish(
        self,
        advance_x: f64,
        advance_y: f64,
        units_per_em: u16,
        glyphs: usize,
        missing_glyphs: usize,
        outline_less_glyphs: usize,
    ) -> TextContourOutput {
        TextContourOutput {
            contours: self.contours,
            contour_group_sizes: self.group_sizes,
            contour_group_origins: self.group_origins,
            advance_x,
            advance_y,
            units_per_em,
            glyphs,
            missing_glyphs,
            outline_less_glyphs,
            outline_commands: self.outline_commands,
            bezier_work_items: self.bezier_work_items,
            peak_temporary_bezier_points: self.peak_temporary_bezier_points,
        }
    }
}

fn validate_request(request: TextContourRequest<'_>) -> Result<(), TextContourError> {
    if !request.em_x.is_finite()
        || !request.em_y.is_finite()
        || !request.origin_x.is_finite()
        || !request.origin_y.is_finite()
        || !request.max_error.is_finite()
        || request.em_x <= 0.0
        || request.em_y <= 0.0
        || request.shaping.scale_x <= 0
        || request.shaping.scale_y <= 0
    {
        return Err(contour_error(
            TextContourErrorKind::InvalidInput,
            "$",
            "text contour sizes and scales must be positive; origins and tolerance must be finite",
        ));
    }
    Ok(())
}

fn map_shaping_error(error: TextShapingError) -> TextContourError {
    TextContourError {
        kind: if error.kind == TextShapingErrorKind::ResourceLimit {
            TextContourErrorKind::ResourceLimit
        } else {
            TextContourErrorKind::Shaping
        },
        path: error.path,
        message: error.message,
    }
}

fn map_outline_error(error: FontOutlineError) -> TextContourError {
    TextContourError {
        kind: if error.kind == FontOutlineErrorKind::ResourceLimit {
            TextContourErrorKind::ResourceLimit
        } else {
            TextContourErrorKind::Outline
        },
        path: error.path,
        message: error.message,
    }
}

fn map_bezier_error(error: TextBezierError) -> TextContourError {
    TextContourError {
        kind: if error.kind == TextBezierErrorKind::ResourceLimit {
            TextContourErrorKind::ResourceLimit
        } else {
            TextContourErrorKind::InvalidInput
        },
        path: "$.contours".to_owned(),
        message: error.message,
    }
}

fn resource_error(path: &'static str, message: &'static str) -> TextContourError {
    contour_error(TextContourErrorKind::ResourceLimit, path, message)
}

fn contour_error(
    kind: TextContourErrorKind,
    path: impl Into<String>,
    message: &'static str,
) -> TextContourError {
    TextContourError {
        kind,
        path: path.into(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::advance_cursor;

    #[test]
    fn hinted_cursor_quantizes_each_advance_to_internal_units() {
        let to_internal = 1433.0 / 2048.0;
        let first = advance_cursor(0.0, 1366.0, to_internal, true);
        let second = advance_cursor(first, 1366.0, to_internal, true);

        let expected_first = (1366.0_f64 * to_internal).trunc() / to_internal;
        let expected_second = ((expected_first + 1366.0) * to_internal).trunc() / to_internal;
        assert_eq!(first, expected_first);
        assert_eq!(second, expected_second);
        assert_ne!(second, advance_cursor(0.0, 2732.0, to_internal, true));
    }

    #[test]
    fn hinted_cursor_truncates_negative_internal_positions_toward_zero() {
        let to_internal = 1433.0 / 2048.0;
        let position = advance_cursor(0.0, -1366.0, to_internal, true);

        assert_eq!(position, (-1366.0_f64 * to_internal).trunc() / to_internal);
        assert!(position > -1366.0);
    }

    #[test]
    fn unhinted_cursor_preserves_the_shaping_position() {
        assert_eq!(advance_cursor(12.5, 3.25, 0.75, false), 15.75);
    }
}
