//! Typed native KiCad text render-cache generation and S-expression I/O.

use crate::{
    Lexer, TextBlockLayoutRequest, TextContour, TextContourError, TextContourErrorKind,
    TextLayoutRequest, TextPoint, Token, TokenKind, fracture_text_contours_a0,
    layout_single_line_text_a0, layout_single_line_text_hinted_a0, layout_text_block_hinted_a0,
};
use std::fmt::{self, Write};

#[derive(Clone, Debug, PartialEq)]
pub struct TextRenderCachePolygon {
    pub contours: Vec<TextContour>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRenderCache {
    pub text: String,
    pub angle_degrees: f64,
    pub polygons: Vec<TextRenderCachePolygon>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextRenderCacheErrorKind {
    ResourceLimit,
    InvalidInput,
    Syntax,
    TextPipeline,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextRenderCacheError {
    pub kind: TextRenderCacheErrorKind,
    pub path: String,
    pub message: &'static str,
}

impl fmt::Display for TextRenderCacheError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at {}", self.message, self.path)
    }
}

impl std::error::Error for TextRenderCacheError {}

/// Compose horizontal layout and cache topology into one typed cache document.
pub fn generate_text_render_cache_a0(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
) -> Result<TextRenderCache, TextRenderCacheError> {
    generate_text_render_cache_with_outline_mode(font_bytes, request, false)
}

/// Compose a KiCad-compatible embedded-hinted layout and cache topology.
pub fn generate_text_render_cache_hinted_a0(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
) -> Result<TextRenderCache, TextRenderCacheError> {
    generate_text_render_cache_with_outline_mode(font_bytes, request, true)
}

/// Compose KiCad-compatible multiline/tabbed hinted layout and cache topology.
pub fn generate_text_render_cache_block_hinted_a0(
    font_bytes: &[u8],
    request: TextBlockLayoutRequest<'_>,
) -> Result<TextRenderCache, TextRenderCacheError> {
    let layout = layout_text_block_hinted_a0(font_bytes, request).map_err(map_contour_error)?;
    cache_from_contours(
        request.shaping.text.clone(),
        request.angle_degrees,
        layout.contours,
        &layout.contour_group_sizes,
    )
}

fn generate_text_render_cache_with_outline_mode(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
    hinted: bool,
) -> Result<TextRenderCache, TextRenderCacheError> {
    let layout = if hinted {
        layout_single_line_text_hinted_a0(font_bytes, request)
    } else {
        layout_single_line_text_a0(font_bytes, request)
    }
    .map_err(map_contour_error)?;
    cache_from_contours(
        request.shaping.text.clone(),
        request.angle_degrees,
        layout.contours,
        &layout.contour_group_sizes,
    )
}

fn cache_from_contours(
    text: String,
    angle_degrees: f64,
    contours: Vec<TextContour>,
    group_sizes: &[usize],
) -> Result<TextRenderCache, TextRenderCacheError> {
    // KiCad's saved-cache writer fractures each drawn glyph's polygon set
    // independently, so hole fracture and the Simplify seam and outer
    // reordering are all scoped to one glyph group; glyph draw order itself
    // is preserved.
    let mut polygons: Vec<TextRenderCachePolygon> = Vec::new();
    let mut output_points = 0usize;
    let mut start = 0usize;
    for &size in group_sizes {
        let group = start
            .checked_add(size)
            .and_then(|end| contours.get(start..end))
            .ok_or_else(|| {
                invalid(
                    "$.contours",
                    "contour group sizes overrun the layout contours",
                )
            })?;
        let topology = fracture_text_contours_a0(group).map_err(map_contour_error)?;
        let fractured = topology.contours;
        let group_points = fractured.iter().try_fold(0usize, |total, contour| {
            total.checked_add(contour.points.len())
        });
        output_points = group_points
            .and_then(|points| output_points.checked_add(points))
            .ok_or_else(|| limit("$.points", "render-cache point limit exceeded"))?;
        polygons.extend(fractured.into_iter().map(|contour| TextRenderCachePolygon {
            contours: vec![contour],
        }));
        start += size;
    }
    if start != contours.len() {
        return Err(invalid(
            "$.contours",
            "contour group sizes do not partition the layout contours",
        ));
    }
    Ok(TextRenderCache {
        text,
        angle_degrees,
        polygons,
    })
}

/// Parse exactly one `(render_cache ...)` form without building a generic tree.
pub fn read_text_render_cache_a0(source: &[u8]) -> Result<TextRenderCache, TextRenderCacheError> {
    let text = std::str::from_utf8(source)
        .map_err(|_| syntax("$", "render-cache source must be UTF-8"))?;
    CacheParser::new(text).parse()
}

/// Emit one typed cache using KiCad-compatible nested S-expression layout.
pub fn write_text_render_cache_a0(
    cache: &TextRenderCache,
) -> Result<Vec<u8>, TextRenderCacheError> {
    validate_cache(cache)?;
    let mut output = BoundedText::new();
    output.push_str("(render_cache \"")?;
    escape_quoted(&cache.text, &mut output)?;
    output.push_str("\" ")?;
    write_number(cache.angle_degrees, &mut output)?;
    for polygon in &cache.polygons {
        output.push_str("\n\t(polygon")?;
        for contour in &polygon.contours {
            output.push_str("\n\t\t(pts")?;
            for point in &contour.points {
                output.push_str("\n\t\t\t(xy ")?;
                write_number(point.x, &mut output)?;
                output.push(' ')?;
                write_number(point.y, &mut output)?;
                output.push(')')?;
            }
            output.push_str("\n\t\t)")?;
        }
        output.push_str("\n\t)")?;
    }
    output.push_str("\n)")?;
    Ok(output.text.into_bytes())
}

fn validate_cache(cache: &TextRenderCache) -> Result<(), TextRenderCacheError> {
    if !cache.angle_degrees.is_finite() {
        return Err(invalid("$.angle", "render-cache angle must be finite"));
    }
    let mut contours = 0usize;
    let mut points = 0usize;
    for (polygon_index, polygon) in cache.polygons.iter().enumerate() {
        charge(
            &mut contours,
            polygon.contours.len(),
            "$.polygons[*].contours",
            "render-cache contour limit exceeded",
        )?;
        for (contour_index, contour) in polygon.contours.iter().enumerate() {
            charge(
                &mut points,
                contour.points.len(),
                "$.polygons[*].contours[*].points",
                "render-cache point limit exceeded",
            )?;
            if contour
                .points
                .iter()
                .any(|point| !point.x.is_finite() || !point.y.is_finite())
            {
                return Err(invalid_owned(
                    format!("$.polygons[{polygon_index}].contours[{contour_index}].points"),
                    "render-cache coordinates must be finite",
                ));
            }
        }
    }
    Ok(())
}

struct CacheParser<'a> {
    tokens: Lexer<'a>,
    contour_count: usize,
    point_count: usize,
}

impl<'a> CacheParser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            tokens: Lexer::new(source),
            contour_count: 0,
            point_count: 0,
        }
    }

    fn parse(mut self) -> Result<TextRenderCache, TextRenderCacheError> {
        self.expect(TokenKind::Left, "expected render-cache opening parenthesis")?;
        self.expect_atom("render_cache")?;
        let text_token = self.next("expected render-cache text")?;
        let text = self.parse_text(text_token)?;
        let angle_token = self.next("expected render-cache angle")?;
        let angle_degrees = parse_number(angle_token, "$.angle")?;
        let mut polygons = Vec::new();
        loop {
            let token = self.next("expected polygon or render-cache closing parenthesis")?;
            match token.kind {
                TokenKind::Right => break,
                TokenKind::Left => {
                    self.expect_atom("polygon")?;
                    polygons.push(self.parse_polygon()?);
                }
                _ => return Err(syntax("$.polygons", "expected render-cache polygon")),
            }
        }
        if self.tokens.next().is_some() {
            return Err(syntax("$", "unexpected trailing render-cache tokens"));
        }
        Ok(TextRenderCache {
            text,
            angle_degrees,
            polygons,
        })
    }

    fn parse_polygon(&mut self) -> Result<TextRenderCachePolygon, TextRenderCacheError> {
        let mut contours = Vec::new();
        loop {
            let token = self.next("expected points or polygon closing parenthesis")?;
            match token.kind {
                TokenKind::Right => break,
                TokenKind::Left => {
                    self.expect_atom("pts")?;
                    charge(
                        &mut self.contour_count,
                        1,
                        "$.polygons[*].contours",
                        "render-cache contour limit exceeded",
                    )?;
                    contours.push(self.parse_points()?);
                }
                _ => return Err(syntax("$.polygons[*]", "expected points contour")),
            }
        }
        Ok(TextRenderCachePolygon { contours })
    }

    fn parse_points(&mut self) -> Result<TextContour, TextRenderCacheError> {
        let mut points = Vec::new();
        loop {
            let token = self.next("expected point or points closing parenthesis")?;
            match token.kind {
                TokenKind::Right => break,
                TokenKind::Left => {
                    self.expect_atom("xy")?;
                    charge(
                        &mut self.point_count,
                        1,
                        "$.polygons[*].contours[*].points",
                        "render-cache point limit exceeded",
                    )?;
                    let x = self.next("expected point x coordinate")?;
                    let y = self.next("expected point y coordinate")?;
                    let point = TextPoint {
                        x: parse_number(x, "$.point.x")?,
                        y: parse_number(y, "$.point.y")?,
                    };
                    self.expect(TokenKind::Right, "expected point closing parenthesis")?;
                    points.push(point);
                }
                _ => return Err(syntax("$.points", "expected xy point")),
            }
        }
        Ok(TextContour { points })
    }

    fn parse_text(&self, token: Token<'_>) -> Result<String, TextRenderCacheError> {
        match token.kind {
            TokenKind::QuotedString => Ok(crate::sexpr::decode_quoted(token.lexeme)),
            TokenKind::Atom => Ok(token.lexeme.to_owned()),
            _ => Err(syntax("$.text", "expected render-cache text scalar")),
        }
    }

    fn expect_atom(&mut self, expected: &'static str) -> Result<(), TextRenderCacheError> {
        let token = self.next("expected S-expression head")?;
        if token.kind == TokenKind::Atom && token.lexeme == expected {
            Ok(())
        } else {
            Err(syntax("$", "unexpected render-cache S-expression head"))
        }
    }

    fn expect(
        &mut self,
        expected: TokenKind,
        message: &'static str,
    ) -> Result<(), TextRenderCacheError> {
        if self.next(message)?.kind == expected {
            Ok(())
        } else {
            Err(syntax("$", message))
        }
    }

    fn next(&mut self, message: &'static str) -> Result<Token<'a>, TextRenderCacheError> {
        self.tokens
            .next()
            .ok_or_else(|| syntax("$", message))?
            .map_err(|_| syntax("$", "invalid render-cache token"))
    }
}

fn parse_number(token: Token<'_>, path: &'static str) -> Result<f64, TextRenderCacheError> {
    if !matches!(token.kind, TokenKind::Integer | TokenKind::Float) {
        return Err(syntax(path, "expected finite numeric scalar"));
    }
    let value = token
        .lexeme
        .parse::<f64>()
        .map_err(|_| syntax(path, "invalid numeric scalar"))?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid(path, "numeric scalar must be finite"))
    }
}

struct BoundedText {
    text: String,
}

impl BoundedText {
    fn new() -> Self {
        Self {
            text: String::new(),
        }
    }

    fn push(&mut self, character: char) -> Result<(), TextRenderCacheError> {
        self.reserve(character.len_utf8())?;
        self.text.push(character);
        Ok(())
    }

    fn push_str(&mut self, value: &str) -> Result<(), TextRenderCacheError> {
        self.reserve(value.len())?;
        self.text.push_str(value);
        Ok(())
    }

    fn reserve(&self, _additional: usize) -> Result<(), TextRenderCacheError> {
        Ok(())
    }
}

impl Write for BoundedText {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.push_str(value).map_err(|_| fmt::Error)
    }
}

fn write_number(value: f64, output: &mut BoundedText) -> Result<(), TextRenderCacheError> {
    if !value.is_finite() {
        return Err(invalid("$", "cannot write nonfinite render-cache scalar"));
    }
    if value == 0.0 {
        output.push('0')
    } else {
        write!(output, "{value}").map_err(|_| limit("$", "render-cache output byte limit exceeded"))
    }
}

fn escape_quoted(value: &str, output: &mut BoundedText) -> Result<(), TextRenderCacheError> {
    for character in value.chars() {
        match character {
            '\n' => output.push_str("\\n")?,
            '\r' => output.push_str("\\r")?,
            '\\' => output.push_str("\\\\")?,
            '"' => output.push_str("\\\"")?,
            _ => output.push(character)?,
        }
    }
    Ok(())
}

fn charge(
    value: &mut usize,
    amount: usize,
    path: &'static str,
    message: &'static str,
) -> Result<(), TextRenderCacheError> {
    let next = value
        .checked_add(amount)
        .ok_or_else(|| limit(path, message))?;
    *value = next;
    Ok(())
}

fn map_contour_error(error: TextContourError) -> TextRenderCacheError {
    TextRenderCacheError {
        kind: match error.kind {
            TextContourErrorKind::ResourceLimit => TextRenderCacheErrorKind::ResourceLimit,
            TextContourErrorKind::InvalidInput => TextRenderCacheErrorKind::InvalidInput,
            TextContourErrorKind::Shaping | TextContourErrorKind::Outline => {
                TextRenderCacheErrorKind::TextPipeline
            }
        },
        path: error.path,
        message: error.message,
    }
}

fn limit(path: &'static str, message: &'static str) -> TextRenderCacheError {
    TextRenderCacheError {
        kind: TextRenderCacheErrorKind::ResourceLimit,
        path: path.to_owned(),
        message,
    }
}

fn invalid(path: &'static str, message: &'static str) -> TextRenderCacheError {
    invalid_owned(path.to_owned(), message)
}

fn invalid_owned(path: String, message: &'static str) -> TextRenderCacheError {
    TextRenderCacheError {
        kind: TextRenderCacheErrorKind::InvalidInput,
        path,
        message,
    }
}

fn syntax(path: &'static str, message: &'static str) -> TextRenderCacheError {
    TextRenderCacheError {
        kind: TextRenderCacheErrorKind::Syntax,
        path: path.to_owned(),
        message,
    }
}
