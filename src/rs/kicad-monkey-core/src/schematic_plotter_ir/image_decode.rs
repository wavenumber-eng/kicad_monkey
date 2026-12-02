//! Strict bitmap metadata decoding shared by schematic carriers.

use super::*;

const DEFAULT_DPI: f64 = 300.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ImageFormat {
    Png,
    Jpeg,
    Bmp,
}

impl ImageFormat {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Bmp => "bmp",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ImageMetadata {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub ppi_x: Option<u32>,
    pub ppi_y: Option<u32>,
    /// Pre-20260623 PNG PPI computed via integer-truncated pixels/cm (`BITMAP_BASE::GetLegacyPPI`).
    pub legacy_ppi_x: Option<u32>,
}

impl ImageMetadata {
    /// Effective horizontal PPI used for both axes (`BITMAP_BASE::m_ppi`, fallback 300).
    pub(crate) fn effective_ppi(&self) -> u32 {
        self.ppi_x.filter(|&ppi| ppi > 1).unwrap_or(300)
    }

    /// Legacy truncated horizontal PPI (`BITMAP_BASE::GetLegacyPPI`).
    pub(crate) fn effective_legacy_ppi(&self) -> u32 {
        self.legacy_ppi_x
            .filter(|&ppi| ppi > 1)
            .unwrap_or_else(|| self.effective_ppi())
    }
}

/// Apply KiCad's 3-era schematic image scale migration (`sch_io_kicad_sexpr_parser.cpp:4306-4320`).
pub(crate) fn migrated_schematic_scale(scale: f64, version: i64, metadata: &ImageMetadata) -> f64 {
    let ppi = metadata.effective_ppi();
    if version <= 20_230_121 {
        scale * f64::from(ppi) / 300.0
    } else if version < 20_260_623 {
        let legacy = metadata.effective_legacy_ppi();
        if legacy > 0 && ppi != legacy {
            scale * f64::from(ppi) / f64::from(legacy)
        } else {
            scale
        }
    } else {
        scale
    }
}

pub(crate) fn decode_base64(value: &str) -> Result<Vec<u8>, Error> {
    let bytes = value.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(model_error("Invalid schematic image base64 length"));
    }
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return Err(model_error("Invalid schematic image base64 padding"));
    }
    let decoded_len = (bytes.len() / 4)
        .checked_mul(3)
        .and_then(|length| length.checked_sub(padding))
        .ok_or_else(|| model_error("Invalid schematic image base64 length"))?;
    let mut output = Vec::with_capacity(decoded_len);
    for (block_index, encoded) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let mut block = [0u8; 4];
        for (index, byte) in encoded.iter().copied().enumerate() {
            block[index] = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => 64,
                _ => return Err(model_error("Invalid schematic image base64")),
            };
        }
        let last = block_index + 1 == bytes.len() / 4;
        if block[0] == 64
            || block[1] == 64
            || (!last && block[3] == 64)
            || (block[2] == 64 && block[3] != 64)
            || (block[2] == 64 && block[1] & 0x0f != 0)
            || (block[3] == 64 && block[2] != 64 && block[2] & 0x03 != 0)
        {
            return Err(model_error("Invalid schematic image base64 padding"));
        }
        output.push((block[0] << 2) | (block[1] >> 4));
        if block[2] != 64 {
            output.push((block[1] << 4) | (block[2] >> 2));
        }
        if block[3] != 64 {
            output.push((block[2] << 6) | block[3]);
        }
    }
    Ok(output)
}

pub(crate) fn image_metadata(data: &[u8]) -> Result<ImageMetadata, Error> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_metadata(data)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg_metadata(data)
    } else if data.starts_with(b"BM") {
        bmp_metadata(data)
    } else {
        Err(model_error("Unsupported or malformed schematic image"))
    }
}

pub(crate) fn extent_nm(size: u32, scale: f64, ppi: Option<u32>) -> Result<i64, Error> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(model_error(
            "Schematic image scale must be finite and positive",
        ));
    }
    let mm = size as f64 * scale * 25.4 / ppi.map_or(DEFAULT_DPI, f64::from);
    mm_to_nm(mm)
}

fn png_metadata(data: &[u8]) -> Result<ImageMetadata, Error> {
    if data.len() < 33 {
        return Err(model_error("Malformed schematic PNG"));
    }
    let first_length = be_u32(data, 8)? as usize;
    if first_length != 13 || data.get(12..16) != Some(b"IHDR") {
        return Err(model_error(
            "Schematic PNG must begin with a canonical IHDR",
        ));
    }
    let (mut width, mut height, mut ppm_x, mut ppm_y) = (0, 0, None, None);
    let mut offset = 8usize;
    while offset.checked_add(8).is_some_and(|end| end <= data.len()) {
        let length = be_u32(data, offset)? as usize;
        let end = offset
            .checked_add(12)
            .and_then(|value| value.checked_add(length))
            .ok_or_else(|| model_error("Malformed schematic PNG"))?;
        if end > data.len() {
            return Err(model_error("Malformed schematic PNG"));
        }
        let kind = &data[offset + 4..offset + 8];
        let chunk = &data[offset + 8..offset + 8 + length];
        if offset == 8 && kind == b"IHDR" {
            width = be_u32(chunk, 0)?;
            height = be_u32(chunk, 4)?;
        } else if kind == b"pHYs" && length >= 9 && chunk[8] == 1 {
            ppm_x = nonzero(be_u32(chunk, 0)?);
            ppm_y = nonzero(be_u32(chunk, 4)?);
        }
        if kind == b"IEND" {
            break;
        }
        offset = end;
    }
    if width == 0 || height == 0 {
        return Err(model_error("Malformed schematic PNG dimensions"));
    }
    Ok(ImageMetadata {
        format: ImageFormat::Png,
        width,
        height,
        ppi_x: ppm_x.and_then(ppm_to_ppi),
        ppi_y: ppm_y.and_then(ppm_to_ppi),
        legacy_ppi_x: ppm_x.and_then(legacy_png_ppm_to_ppi),
    })
}

fn jpeg_metadata(data: &[u8]) -> Result<ImageMetadata, Error> {
    let mut offset = 2usize;
    let (mut ppi_x, mut ppi_y) = (None, None);
    while offset.checked_add(9).is_some_and(|end| end <= data.len()) {
        if data[offset] != 0xff {
            offset += 1;
            continue;
        }
        let marker = data[offset + 1];
        offset += 2;
        if marker == 0xd8 || marker == 0xd9 {
            continue;
        }
        let length = be_u16(data, offset)? as usize;
        if length < 2 {
            return Err(model_error("Malformed schematic JPEG segment"));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| model_error("Malformed schematic JPEG segment"))?;
        if end > data.len() {
            return Err(model_error("Malformed schematic JPEG segment"));
        }
        let segment = &data[offset + 2..end];
        if marker == 0xe0 && segment.starts_with(b"JFIF\0") && segment.len() >= 12 {
            let x = u16::from_be_bytes([segment[8], segment[9]]) as u32;
            let y = u16::from_be_bytes([segment[10], segment[11]]) as u32;
            if x > 0 && y > 0 {
                match segment[7] {
                    1 => {
                        ppi_x = (x > 1).then_some(x);
                        ppi_y = (y > 1).then_some(y);
                    }
                    2 => {
                        ppi_x = (x > 1).then(|| kiround_u32(x as f64 * 2.54)).flatten();
                        ppi_y = (y > 1).then(|| kiround_u32(y as f64 * 2.54)).flatten();
                    }
                    _ => {}
                }
            }
        }
        if matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        ) {
            if segment.len() < 5 {
                return Err(model_error("Malformed schematic JPEG dimensions"));
            }
            let height = u16::from_be_bytes([segment[1], segment[2]]) as u32;
            let width = u16::from_be_bytes([segment[3], segment[4]]) as u32;
            if width == 0 || height == 0 {
                return Err(model_error("Malformed schematic JPEG dimensions"));
            }
            return Ok(ImageMetadata {
                format: ImageFormat::Jpeg,
                width,
                height,
                ppi_x,
                ppi_y,
                legacy_ppi_x: None,
            });
        }
        offset = end;
    }
    Err(model_error("Malformed schematic JPEG dimensions"))
}

fn bmp_metadata(data: &[u8]) -> Result<ImageMetadata, Error> {
    if data.len() < 26 {
        return Err(model_error("Malformed schematic BMP"));
    }
    let dib = le_u32(data, 14)?;
    let (width, height, ppi_x, ppi_y) = if dib == 12 {
        (
            le_u16(data, 18)? as u32,
            le_u16(data, 20)? as u32,
            None,
            None,
        )
    } else if dib >= 40 && data.len() >= 54 {
        let width = le_i32(data, 18)?.unsigned_abs();
        let height = le_i32(data, 22)?.unsigned_abs();
        let ppm_x = le_i32(data, 38)?;
        let ppm_y = le_i32(data, 42)?;
        (width, height, bmp_ppm_to_ppi(ppm_x), bmp_ppm_to_ppi(ppm_y))
    } else {
        return Err(model_error("Unsupported schematic BMP header"));
    };
    if width == 0 || height == 0 {
        return Err(model_error("Malformed schematic BMP dimensions"));
    }
    Ok(ImageMetadata {
        format: ImageFormat::Bmp,
        width,
        height,
        ppi_x,
        ppi_y,
        legacy_ppi_x: None,
    })
}

fn kiround_u32(value: f64) -> Option<u32> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    nonzero((value + 0.5).floor() as u32)
}

fn ppm_to_ppi(ppm: u32) -> Option<u32> {
    if ppm <= 100 {
        return None;
    }
    kiround_u32(ppm as f64 * 0.0254)
}

fn legacy_png_ppm_to_ppi(ppm: u32) -> Option<u32> {
    let px_per_cm = ppm / 100;
    if px_per_cm <= 1 {
        return None;
    }
    kiround_u32(px_per_cm as f64 * 2.54)
}

fn bmp_ppm_to_ppi(ppm: i32) -> Option<u32> {
    if ppm <= 0 {
        return None;
    }
    let pixels_per_cm = ppm as u32 / 100;
    if pixels_per_cm <= 1 {
        return None;
    }
    kiround_u32(pixels_per_cm as f64 * 2.54)
}

fn nonzero(value: u32) -> Option<u32> {
    (value > 0).then_some(value)
}

fn be_u16(data: &[u8], offset: usize) -> Result<u16, Error> {
    let bytes = data
        .get(offset..offset.saturating_add(2))
        .ok_or_else(|| model_error("Malformed schematic image metadata"))?;
    Ok(u16::from_be_bytes(bytes.try_into().unwrap()))
}

fn be_u32(data: &[u8], offset: usize) -> Result<u32, Error> {
    let bytes = data
        .get(offset..offset.saturating_add(4))
        .ok_or_else(|| model_error("Malformed schematic image metadata"))?;
    Ok(u32::from_be_bytes(bytes.try_into().unwrap()))
}

fn le_u16(data: &[u8], offset: usize) -> Result<u16, Error> {
    let bytes = data
        .get(offset..offset.saturating_add(2))
        .ok_or_else(|| model_error("Malformed schematic image metadata"))?;
    Ok(u16::from_le_bytes(bytes.try_into().unwrap()))
}

fn le_u32(data: &[u8], offset: usize) -> Result<u32, Error> {
    let bytes = data
        .get(offset..offset.saturating_add(4))
        .ok_or_else(|| model_error("Malformed schematic image metadata"))?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn le_i32(data: &[u8], offset: usize) -> Result<i32, Error> {
    let bytes = data
        .get(offset..offset.saturating_add(4))
        .ok_or_else(|| model_error("Malformed schematic image metadata"))?;
    Ok(i32::from_le_bytes(bytes.try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_metadata_matches_python_lenient_terminator_handling() {
        let mut png =
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x02\x08\x06\0\0\0\0\0\0\0".to_vec();
        let without_iend = image_metadata(&png).expect("dimensions before IEND");
        assert_eq!((without_iend.width, without_iend.height), (1, 2));

        png.extend_from_slice(b"\0\0\0\x01IENDx\0\0\0\0trailing");
        let malformed_iend = image_metadata(&png).expect("malformed IEND payload");
        assert_eq!(
            (malformed_iend.width, malformed_iend.height),
            (without_iend.width, without_iend.height)
        );
    }
}
