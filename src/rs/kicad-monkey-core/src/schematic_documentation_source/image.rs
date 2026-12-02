//! Bounded payload and header approximation; never a native image decoder.
use super::*;
use crate::schematic_plotter_ir::image_decode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationImageFormat {
    Png,
    Jpeg,
    Bmp,
}
impl SchematicDocumentationImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Bmp => "bmp",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationImageHeader {
    pub format: SchematicDocumentationImageFormat,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub horizontal_ppi: Option<u32>,
    pub vertical_ppi: Option<u32>,
}
/// Header-derived approximation in the native +Y-down coordinate frame. This
/// does not prove successful wx decoding, decoded PPI or native image bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicDocumentationHeaderImagePlacement {
    pub center: SchematicNativeLoadedPoint,
    pub width_nm: i64,
    pub height_nm: i64,
    pub authored_rotate: Option<f64>,
    pub authored_scale: Option<f64>,
    pub header_scale: f64,
    pub horizontal_ppi: u32,
    pub used_fallback_ppi: bool,
    pub required_file_version: u32,
    pub legacy_header_scale_adjustment: bool,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationImageData {
    /// Exact base64-decoded original file bytes, not decompressed pixel data.
    pub bytes: Vec<u8>,
    pub header: Result<SchematicDocumentationImageHeader, SourceBundleError>,
    pub header_placement: Result<SchematicDocumentationHeaderImagePlacement, SourceBundleError>,
}

impl SchematicDocumentationReader<'_, '_> {
    pub fn image_data(
        &mut self,
        source: &SchematicDocumentationImageSource<'_>,
    ) -> Result<SchematicDocumentationImageData, SourceBundleError> {
        let owned = std::ptr::eq(source.source.as_ptr(), self.view.source.as_ptr())
            && source.source.len() == self.view.source.len()
            && source.path == self.view.path
            && source.selector.kind == SchematicDocumentationKind::Image
            && self
                .view
                .index
                .get(&source.selector)
                .is_some_and(|&index| self.view.rows[index].1.range == source.range);
        if !owned {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "image handle belongs to a different documentation source",
            ));
        }
        self.budget.row()?;
        let fields = Fields::new(
            &self.view.source[source.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        let encoded = encoded_data(&fields, &mut self.budget)?;
        let bytes = image_decode::decode_base64(&encoded)
            .map_err(|error| sexpr_error(self.view.path, error))?;
        self.budget.scan(bytes.len())?;
        let header = facet(
            image_decode::image_metadata(&bytes)
                .map_err(|error| sexpr_error(self.view.path, error))
                .and_then(|header| {
                    self.budget.image_header(header.width, header.height)?;
                    Ok(SchematicDocumentationImageHeader {
                        format: match header.format {
                            image_decode::ImageFormat::Png => {
                                SchematicDocumentationImageFormat::Png
                            }
                            image_decode::ImageFormat::Jpeg => {
                                SchematicDocumentationImageFormat::Jpeg
                            }
                            image_decode::ImageFormat::Bmp => {
                                SchematicDocumentationImageFormat::Bmp
                            }
                        },
                        pixel_width: header.width,
                        pixel_height: header.height,
                        horizontal_ppi: header.ppi_x,
                        vertical_ppi: header.ppi_y,
                    })
                }),
        )?;
        let header_placement = facet(match header {
            Ok(header) => (|| {
                let version = self.original_image_version()?;
                header_placement(&fields, header, version, &mut self.budget)
            })(),
            Err(ref error) => Err(error.clone()),
        })?;
        Ok(SchematicDocumentationImageData {
            bytes,
            header,
            header_placement,
        })
    }

    fn original_image_version(&mut self) -> Result<u32, SourceBundleError> {
        if let Some(result) = &self.image_version {
            return result.clone();
        }
        // Read once per session, from original bounded source. The generic
        // root child index is capped before allocation; no full-file AST.
        let result = (|| {
            let root = Fields::new(self.view.source, self.view.path, &mut self.budget)?;
            let form = root
                .form("version", &mut self.budget)?
                .ok_or_else(|| content(self.view.path, "image placement needs a file version"))?;
            match list(&form) {
                [_, Sexp::Integer(value)] => u32::try_from(*value)
                    .map_err(|_| content(self.view.path, "image file version must be u32")),
                _ => Err(content(self.view.path, "image file version must be u32")),
            }
        })();
        // Fatal categories are never cached or changed into optional content.
        let result = facet(result)?;
        self.image_version = Some(result.clone());
        result
    }
}

fn encoded_data(fields: &Fields<'_>, budget: &mut Budget<'_>) -> Result<String, SourceBundleError> {
    let mut matching = fields
        .spans
        .iter()
        .filter(|span| span.head.as_deref() == Some("data"));
    let span = matching
        .next()
        .ok_or_else(|| content(fields.path, "image is missing data"))?;
    if matching.next().is_some() {
        return Err(content(fields.path, "image has competing data blocks"));
    }
    let raw = &fields.source[span.range.clone()];
    budget.preflight(raw)?;
    let mut total = 0usize;
    for token in Lexer::new(raw).skip(2) {
        let token = token.map_err(|error| sexpr_error(fields.path, error))?;
        let length = match token.kind {
            TokenKind::Right => break,
            TokenKind::Left => {
                return Err(content(fields.path, "image data requires scalar chunks"));
            }
            TokenKind::QuotedString => token.lexeme.len().saturating_sub(2),
            _ => token.lexeme.len(),
        };
        total = total
            .checked_add(length)
            .ok_or_else(|| resource(fields.path, "image encoded byte count overflow"))?;
        if total > budget.limits.max_image_encoded_bytes {
            return Err(resource(fields.path, "image encoded byte ceiling exceeded"));
        }
    }
    // Upper bound before concatenation/base64 output allocation, including
    // malformed payloads. Quoted escape decoding can only shorten each chunk.
    let upper = total
        .div_ceil(4)
        .checked_mul(3)
        .ok_or_else(|| resource(fields.path, "image decoded byte count overflow"))?;
    budget.image_bytes(upper)?;
    budget.scan(raw.len())?;
    let mut encoded = String::with_capacity(total);
    for token in Lexer::new(raw).skip(2) {
        let token = token.map_err(|error| sexpr_error(fields.path, error))?;
        match token.kind {
            TokenKind::Right => break,
            TokenKind::Left => {
                return Err(content(fields.path, "image data requires scalar chunks"));
            }
            TokenKind::QuotedString => encoded.push_str(&decode_quoted(token.lexeme)),
            _ => encoded.push_str(token.lexeme),
        }
    }
    if encoded.is_empty() {
        return Err(content(fields.path, "image data is empty"));
    }
    Ok(encoded)
}

fn header_placement(
    fields: &Fields<'_>,
    header: SchematicDocumentationImageHeader,
    version: u32,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationHeaderImagePlacement, SourceBundleError> {
    let Some(SchematicDocumentationGeometry::Image { at: Some(center) }) =
        facts::geometry(fields, SchematicDocumentationKind::Image, budget)?
    else {
        return Err(content(
            fields.path,
            "header image placement requires an explicit center",
        ));
    };
    let authored_rotate = fields
        .form("rotate", budget)?
        .map(|form| {
            if list(&form).len() != 2 {
                return Err(content(fields.path, "image rotate requires one number"));
            }
            number(list(&form).get(1), fields.path)
        })
        .transpose()?;
    let authored_scale = fields
        .form("scale", budget)?
        .map(|form| {
            if list(&form).len() != 2 {
                return Err(content(fields.path, "image scale requires one number"));
            }
            number(list(&form).get(1), fields.path)
        })
        .transpose()?;
    let mut scale = authored_scale.unwrap_or(1.);
    if !scale.is_finite() || scale <= 0. {
        return Err(content(
            fields.path,
            "header image scale must be positive and finite",
        ));
    }
    // Native uses decoded horizontal PPI for both axes. This profile uses
    // header-derived horizontal PPI; absent/<=1 resolution falls back to300.
    let horizontal_ppi = header.horizontal_ppi.filter(|value| *value > 1);
    let ppi = horizontal_ppi.unwrap_or(300);
    let legacy = version <= 20230121;
    if legacy {
        scale *= f64::from(ppi) / 300.;
    }
    let extent = |pixels: u32| {
        let nm = (f64::from(pixels) * scale * 25_400_000. / f64::from(ppi)).round();
        if !scale.is_finite() || !nm.is_finite() || nm < 1. || nm >= -(i64::MIN as f64) {
            return Err(content(
                fields.path,
                "header image extent exceeds positive nm range",
            ));
        }
        Ok(nm as i64)
    };
    Ok(SchematicDocumentationHeaderImagePlacement {
        center,
        width_nm: extent(header.pixel_width)?,
        height_nm: extent(header.pixel_height)?,
        authored_rotate,
        authored_scale,
        header_scale: scale,
        horizontal_ppi: ppi,
        used_fallback_ppi: horizontal_ppi.is_none(),
        required_file_version: version,
        legacy_header_scale_adjustment: legacy,
    })
}

impl Budget<'_> {
    fn image_bytes(&mut self, count: usize) -> Result<(), SourceBundleError> {
        if count > self.limits.max_image_decoded_bytes {
            return Err(resource(self.path, "image decoded byte ceiling exceeded"));
        }
        self.image_decoded = self
            .image_decoded
            .checked_add(count)
            .ok_or_else(|| resource(self.path, "image aggregate decoded byte overflow"))?;
        if self.image_decoded > self.limits.max_image_total_decoded_bytes {
            return Err(resource(
                self.path,
                "image aggregate decoded byte ceiling exceeded",
            ));
        }
        Ok(())
    }
    fn image_header(&mut self, width: u32, height: u32) -> Result<(), SourceBundleError> {
        let pixels = u64::from(width) * u64::from(height);
        if pixels == 0 {
            return Err(content(
                self.path,
                "image header dimensions must be positive",
            ));
        }
        if pixels > self.limits.max_image_pixels {
            return Err(resource(self.path, "image header pixel ceiling exceeded"));
        }
        let raster = pixels
            .checked_mul(4)
            .ok_or_else(|| resource(self.path, "image estimated RGBA byte overflow"))?;
        self.image_raster = self
            .image_raster
            .checked_add(raster)
            .ok_or_else(|| resource(self.path, "image aggregate estimated RGBA byte overflow"))?;
        if self.image_raster > self.limits.max_image_total_raster_bytes {
            return Err(resource(
                self.path,
                "image aggregate estimated RGBA byte ceiling exceeded",
            ));
        }
        Ok(())
    }
}
