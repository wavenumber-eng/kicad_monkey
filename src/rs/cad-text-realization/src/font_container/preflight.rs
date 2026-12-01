use super::{FontContainerError, FontContainerErrorKind as Kind, error};

fn u32_at(raw: &[u8], offset: usize) -> Result<usize, FontContainerError> {
    raw.get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .map(|value| value as usize)
        .ok_or_else(|| error(Kind::InvalidContainer, "Font container header is truncated"))
}

fn tables(raw: &[u8], offset: usize) -> Result<usize, FontContainerError> {
    let count = raw
        .get(offset..offset + 2)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u16::from_be_bytes)
        .map(usize::from)
        .ok_or_else(|| error(Kind::InvalidContainer, "Font table count is truncated"))?;
    Ok(count)
}

pub(super) fn sfnt(raw: &[u8]) -> Result<(), FontContainerError> {
    let count = tables(raw, 4)?;
    let directory = 12_usize
        .checked_add(
            count
                .checked_mul(16)
                .ok_or_else(|| error(Kind::LimitExceeded, "SFNT directory overflows"))?,
        )
        .ok_or_else(|| error(Kind::LimitExceeded, "SFNT directory overflows"))?;
    if directory > raw.len() {
        return Err(error(Kind::InvalidContainer, "SFNT directory is truncated"));
    }
    for index in 0..count {
        let row = 12 + index * 16;
        let offset = u32_at(raw, row + 8)?;
        let size = u32_at(raw, row + 12)?;
        if offset.checked_add(size).is_none_or(|end| end > raw.len()) {
            return Err(error(
                Kind::InvalidContainer,
                "SFNT table is outside the captured bytes",
            ));
        }
    }
    Ok(())
}

pub(super) fn woff2_cff(raw: &[u8]) -> Result<(), FontContainerError> {
    if raw.len() < 48 || u32_at(raw, 8)? != raw.len() {
        return Err(error(
            Kind::InvalidContainer,
            "WOFF2 container length is invalid",
        ));
    }
    if raw.get(4..8) != Some(b"OTTO") {
        return Err(error(
            Kind::UnsupportedProfile,
            "WOFF2 normalization requires one CFF face",
        ));
    }
    let count = tables(raw, 12)?;
    // This advisory value can constrain allocation but never proves actual size.
    let mut cursor = 48;
    let mut reconstructed = 12_usize
        .checked_add(
            count
                .checked_mul(16)
                .ok_or_else(|| error(Kind::LimitExceeded, "WOFF2 directory overflows"))?,
        )
        .ok_or_else(|| error(Kind::LimitExceeded, "WOFF2 directory overflows"))?;
    let mut has_cff = false;
    for _ in 0..count {
        let flag = next(raw, &mut cursor)?;
        let index = flag & 63;
        let mut tag = [0_u8; 4];
        if index == 63 {
            for byte in &mut tag {
                *byte = next(raw, &mut cursor)?;
            }
        }
        // WOFF2's governed indices: glyf10, loca11 and CFF13. No local tag registry.
        if flag >> 6 != 0 || matches!(index, 10 | 11) || matches!(&tag, b"glyf" | b"loca") {
            return Err(error(
                Kind::UnsupportedProfile,
                "WOFF2 transformed or quadratic tables are unsupported",
            ));
        }
        has_cff |= index == 13 || &tag == b"CFF ";
        let size = base128(raw, &mut cursor)?;
        let padded = size
            .checked_add(3)
            .map(|size| size & !3)
            .ok_or_else(|| error(Kind::LimitExceeded, "WOFF2 table size overflows"))?;
        reconstructed = reconstructed
            .checked_add(padded)
            .ok_or_else(|| error(Kind::LimitExceeded, "WOFF2 reconstructed size overflows"))?;
    }
    if !has_cff {
        return Err(error(
            Kind::UnsupportedProfile,
            "WOFF2 face has no CFF table",
        ));
    }
    if cursor
        .checked_add(u32_at(raw, 20)?)
        .is_none_or(|end| end > raw.len())
    {
        return Err(error(
            Kind::InvalidContainer,
            "WOFF2 compressed payload is truncated",
        ));
    }
    Ok(())
}

fn next(raw: &[u8], cursor: &mut usize) -> Result<u8, FontContainerError> {
    let value = raw
        .get(*cursor)
        .copied()
        .ok_or_else(|| error(Kind::InvalidContainer, "WOFF2 table directory is truncated"))?;
    *cursor += 1;
    Ok(value)
}

fn base128(raw: &[u8], cursor: &mut usize) -> Result<usize, FontContainerError> {
    let mut value = 0_u32;
    for index in 0..5 {
        let byte = next(raw, cursor)?;
        if index == 0 && byte == 0x80 {
            return Err(error(
                Kind::InvalidContainer,
                "WOFF2 Base128 has leading zero continuation",
            ));
        }
        value = value
            .checked_mul(128)
            .and_then(|value| value.checked_add(u32::from(byte & 127)))
            .ok_or_else(|| error(Kind::InvalidContainer, "WOFF2 Base128 integer overflows"))?;
        if byte & 128 == 0 {
            return Ok(value as usize);
        }
    }
    Err(error(
        Kind::InvalidContainer,
        "WOFF2 Base128 integer is too long",
    ))
}
