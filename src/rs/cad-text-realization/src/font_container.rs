//! Bounded caller-owned font containers. No font, path or system discovery.
//! WOFF2 support deliberately covers a single CFF face with null table transforms.

mod preflight;
#[cfg(test)]
mod tests;

use sha2::{Digest, Sha256};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FontContainerErrorKind {
    InvalidContainer,
    UnsupportedProfile,
    LimitExceeded,
}

#[derive(Debug)]
pub struct FontContainerError {
    pub kind: FontContainerErrorKind,
    message: String,
}

impl fmt::Display for FontContainerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}
impl std::error::Error for FontContainerError {}

fn error(kind: FontContainerErrorKind, message: impl Into<String>) -> FontContainerError {
    FontContainerError {
        kind,
        message: message.into(),
    }
}

/// Read-only original/derived identity. Construction requires bounded normalization.
#[derive(Debug)]
pub struct PreparedFontContainer {
    source_sha256: String,
    sfnt_sha256: String,
    sfnt: Vec<u8>,
    source_container: &'static str,
    normalization_engine: &'static str,
}

impl PreparedFontContainer {
    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }
    pub fn sfnt_sha256(&self) -> &str {
        &self.sfnt_sha256
    }
    pub fn sfnt_bytes(&self) -> &[u8] {
        &self.sfnt
    }
    pub fn into_sfnt_bytes(self) -> Vec<u8> {
        self.sfnt
    }
    pub fn source_container(&self) -> &str {
        self.source_container
    }
    pub fn normalization_engine(&self) -> &str {
        self.normalization_engine
    }
    pub fn sfnt_media_type(&self) -> &str {
        if self.sfnt.starts_with(b"OTTO") {
            "font/otf"
        } else {
            "font/ttf"
        }
    }
}

/// Normalize a font container without changing glyphs or introducing a fallback face.
/// This proves container/byte identity; shaping and face usability remain consumer checks.
pub fn prepare_font_container(raw: &[u8]) -> Result<PreparedFontContainer, FontContainerError> {
    let (sfnt, source_container, normalization_engine) = match raw.get(..4) {
        Some(b"OTTO" | b"\x00\x01\x00\x00" | b"true") => {
            preflight::sfnt(raw)?;
            (raw.to_vec(), "sfnt", "sfnt-pass-through-v1")
        }
        Some(b"wOF2") => {
            preflight::woff2_cff(raw)?;
            let bytes = wuff::decompress_woff2(raw).map_err(|cause| {
                error(FontContainerErrorKind::InvalidContainer, cause.to_string())
            })?;
            preflight::sfnt(&bytes)?;
            if !bytes.starts_with(b"OTTO") {
                return Err(error(
                    FontContainerErrorKind::InvalidContainer,
                    "CFF decoder returned another SFNT flavor",
                ));
            }
            (bytes, "woff2", "wuff-0.2.9+single-face-cff-null-v1")
        }
        _ => {
            return Err(error(
                FontContainerErrorKind::UnsupportedProfile,
                "Font container/profile is unsupported",
            ));
        }
    };
    Ok(PreparedFontContainer {
        source_sha256: digest(raw),
        sfnt_sha256: digest(&sfnt),
        sfnt,
        source_container,
        normalization_engine,
    })
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
